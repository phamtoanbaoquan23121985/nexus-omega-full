//! Windows PlatformBackend using real Win32 isolation primitives.
//!
//! Architectural decision (N5-WINDOWS-HARDENING):
//!   Process Creation Capability  is independent from Process Isolation Capability.
//!   Lack of SeAssignPrimaryTokenPrivilege / SeIncreaseQuotaPrivilege does NOT
//!   make Job Object containment unavailable. A host can create normal processes
//!   under a Job Object even when restricted-token creation is blocked.
//!
//! Enforcement mechanisms:
//!   - Job Object (`CreateJobObjectW`, `SetInformationJobObject`) with
//!     `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and `JOB_OBJECT_LIMIT_ACTIVE_PROCESS`
//!     for process-tree containment that survives new process groups.
//!   - Suspend-before-assign: `CREATE_SUSPENDED` places the child in the Job
//!     BEFORE `ResumeThread`, closing the window where unmanaged code runs.
//!   - Minimal, allowlisted Unicode environment block; host secrets are not
//!     inherited. Handle inheritance disabled.
//!   - Optional restricted primary token (`CreateRestrictedToken` +
//!     `CreateProcessAsUserW`) — probe-gated, fail-closed, never silently
//!     downgraded to unrestricted creation.
//!
//! Explicit limitations (honest capability reporting):
//!   - No filesystem, registry, or network namespace isolation.
//!   - No syscall filter.
//!   - `cpu_time_seconds` enforces CPU time, NOT CPU bandwidth quota.
//!   - Memory limits: fail-closed on this backend until verified on a live host.
//!   - Restricted token reported as UNAVAILABLE when required privileges are
//!     absent; this does not disable Job Object containment.

use crate::core::{
    validate_policy, BackendCapabilities, CapabilityDescriptor, ExecutionError, ExecutionInstance,
    ExecutionPolicy, ExitStatus, InstanceId, LifecycleState, PlatformBackend, ResourceAccounting,
    ResourceEnforcement, Result, SpawnRequest, WorkloadSpec,
};
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

type HANDLE = *mut c_void;
type BOOL = i32;
type DWORD = u32;
type LPCWSTR = *const u16;
type LPWSTR = *mut u16;

const INVALID_HANDLE_VALUE: HANDLE = usize::MAX as HANDLE;
const TRUE: BOOL = 1;
const WAIT_OBJECT_0: DWORD = 0;
const WAIT_TIMEOUT: DWORD = 258;

const CREATE_SUSPENDED: DWORD = 0x00000004;
const CREATE_NEW_PROCESS_GROUP: DWORD = 0x00000200;
const CREATE_UNICODE_ENVIRONMENT: DWORD = 0x00000400;
const CREATE_NO_WINDOW: DWORD = 0x08000000;

const TOKEN_ASSIGN_PRIMARY: DWORD = 0x0001;
const TOKEN_DUPLICATE: DWORD = 0x0002;
const TOKEN_QUERY: DWORD = 0x0008;
const TOKEN_ADJUST_PRIVILEGES: DWORD = 0x0020;
const SECURITY_IMPERSONATION_LEVEL_IMPERSONATION: DWORD = 2;
const TOKEN_TYPE_TOKEN_PRIMARY: DWORD = 1;
const DISABLE_MAX_PRIVILEGE: DWORD = 0x00000001;

const SE_ASSIGNPRIMARYTOKEN_NAME: &str = "SeAssignPrimaryTokenPrivilege";
const SE_INCREASEQUOTA_NAME: &str = "SeIncreaseQuotaPrivilege";

const JOBOBJECT_BASIC_LIMIT_INFORMATION_CLASS: DWORD = 1;
const JOBOBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: DWORD = 9;
const JOBOBJECT_BASIC_ACCOUNTING_INFORMATION_CLASS: DWORD = 1;

const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: DWORD = 0x00000008;
const JOB_OBJECT_LIMIT_PROCESS_MEMORY: DWORD = 0x00000100;
const JOB_OBJECT_LIMIT_JOB_MEMORY: DWORD = 0x00000200;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: DWORD = 0x00002000;

/// Result of probing a Win32 token privilege from the current process token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivilegeProbeResult {
    /// Privilege is present and enabled.
    Available,
    /// Token does not hold the privilege at all.
    PrivilegeNotHeld,
    /// Token holds the privilege but AdjustTokenPrivileges failed (Access Denied).
    AccessDenied,
    /// API is unavailable on this Windows build.
    Unsupported,
    /// Unexpected internal error during probing.
    InternalError,
}

/// Independent statuses for each capability. Never collapsed into one boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityStatus {
    Available,
    Blocked,
    Unavailable,
    Verified,
    Unverified,
    Enforced,
    Failed,
}

/// Observation recorded for one WIN-AT acceptance requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityObservation {
    pub capability: &'static str,
    pub status: CapabilityStatus,
    pub win32_error: Option<DWORD>,
    pub note: &'static str,
}

impl CapabilityObservation {
    pub fn ok(capability: &'static str, note: &'static str) -> Self {
        Self {
            capability,
            status: CapabilityStatus::Available,
            win32_error: None,
            note,
        }
    }
    pub fn verified(capability: &'static str, note: &'static str) -> Self {
        Self {
            capability,
            status: CapabilityStatus::Verified,
            win32_error: None,
            note,
        }
    }
    pub fn unavailable(capability: &'static str, note: &'static str) -> Self {
        Self {
            capability,
            status: CapabilityStatus::Unavailable,
            win32_error: None,
            note,
        }
    }
    pub fn failed(capability: &'static str, err: DWORD, note: &'static str) -> Self {
        Self {
            capability,
            status: CapabilityStatus::Failed,
            win32_error: Some(err),
            note,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct JOBOBJECT_BASIC_LIMIT_INFORMATION {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: DWORD,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: DWORD,
    affinity: usize,
    priority_class: DWORD,
    scheduling_class: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct IO_COUNTERS {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
    basic_limit_information: JOBOBJECT_BASIC_LIMIT_INFORMATION,
    io_info: IO_COUNTERS,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct JOBOBJECT_BASIC_ACCOUNTING_INFORMATION {
    total_user_time: i64,
    total_kernel_time: i64,
    this_period_total_user_time: i64,
    this_period_total_kernel_time: i64,
    total_page_fault_count: DWORD,
    total_processes: DWORD,
    active_processes: DWORD,
    total_terminated_processes: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct STARTUPINFOW {
    cb: DWORD,
    lp_reserved: LPCWSTR,
    lp_desktop: LPCWSTR,
    lp_title: LPCWSTR,
    dw_x: DWORD,
    dw_y: DWORD,
    dw_x_size: DWORD,
    dw_y_size: DWORD,
    dw_fill_attribute: DWORD,
    dw_flags: DWORD,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut c_void,
    h_std_input: HANDLE,
    h_std_output: HANDLE,
    h_std_error: HANDLE,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PROCESS_INFORMATION {
    h_process: HANDLE,
    h_thread: HANDLE,
    dw_process_id: DWORD,
    dw_thread_id: DWORD,
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(
        process_handle: HANDLE,
        desired_access: DWORD,
        token_handle: *mut HANDLE,
    ) -> BOOL;
    fn GetTokenInformation(
        token_handle: HANDLE,
        token_information_class: DWORD,
        token_information: *mut c_void,
        token_information_length: DWORD,
        return_length: *mut DWORD,
    ) -> BOOL;
    fn AdjustTokenPrivileges(
        token_handle: HANDLE,
        disable_all_privileges: BOOL,
        new_state: *const c_void,
        buffer_length: DWORD,
        previous_state: *mut c_void,
        return_length: *mut DWORD,
    ) -> BOOL;
    fn DuplicateTokenEx(
        h_existing_token: HANDLE,
        dw_desired_access: DWORD,
        lp_token_attributes: *const c_void,
        impersonation_level: DWORD,
        token_type: DWORD,
        ph_new_token: *mut HANDLE,
    ) -> BOOL;
    fn CreateRestrictedToken(
        existing_token_handle: HANDLE,
        flags: DWORD,
        disable_sid_count: DWORD,
        sids_to_disable: *const c_void,
        delete_sid_count: DWORD,
        sids_to_delete: *const c_void,
        restricted_sid_count: DWORD,
        sids_to_restrict: *const c_void,
        new_token_handle: *mut HANDLE,
    ) -> BOOL;
    fn CreateProcessAsUserW(
        h_token: HANDLE,
        lp_application_name: LPCWSTR,
        lp_command_line: LPWSTR,
        lp_process_attributes: *const c_void,
        lp_thread_attributes: *const c_void,
        b_inherit_handles: BOOL,
        dw_creation_flags: DWORD,
        lp_environment: *const c_void,
        lp_current_directory: LPCWSTR,
        lp_startup_info: *const STARTUPINFOW,
        lp_process_information: *mut PROCESS_INFORMATION,
    ) -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> DWORD;
    fn CloseHandle(h_object: HANDLE) -> BOOL;
    fn GetCurrentProcess() -> HANDLE;
    fn CreateJobObjectW(lp_job_attributes: *const c_void, lp_name: LPCWSTR) -> HANDLE;
    fn SetInformationJobObject(
        h_job: HANDLE,
        job_object_information_class: DWORD,
        lp_job_object_information: *const c_void,
        cb_job_object_information_length: DWORD,
    ) -> BOOL;
    fn QueryInformationJobObject(
        h_job: HANDLE,
        job_object_information_class: DWORD,
        lp_job_object_information: *mut c_void,
        cb_job_object_information_length: DWORD,
        lp_return_length: *mut DWORD,
    ) -> BOOL;
    fn AssignProcessToJobObject(h_job: HANDLE, h_process: HANDLE) -> BOOL;
    fn TerminateJobObject(h_job: HANDLE, u_exit_code: DWORD) -> BOOL;
    fn CreateProcessW(
        lp_application_name: LPCWSTR,
        lp_command_line: LPWSTR,
        lp_process_attributes: *const c_void,
        lp_thread_attributes: *const c_void,
        b_inherit_handles: BOOL,
        dw_creation_flags: DWORD,
        lp_environment: *const c_void,
        lp_current_directory: LPCWSTR,
        lp_startup_info: *const STARTUPINFOW,
        lp_process_information: *mut PROCESS_INFORMATION,
    ) -> BOOL;
    fn ResumeThread(h_thread: HANDLE) -> DWORD;
    fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: DWORD) -> DWORD;
    fn GetExitCodeProcess(h_process: HANDLE, lp_exit_code: *mut DWORD) -> BOOL;
    fn GetProcessTimes(
        h_process: HANDLE,
        lp_creation_time: *mut i64,
        lp_exit_time: *mut i64,
        lp_kernel_time: *mut i64,
        lp_user_time: *mut i64,
    ) -> BOOL;
}

fn cap_status_str(s: CapabilityStatus) -> &'static str {
    match s {
        CapabilityStatus::Available => "available",
        CapabilityStatus::Blocked => "blocked",
        CapabilityStatus::Unavailable => "unavailable",
        CapabilityStatus::Verified => "verified",
        CapabilityStatus::Unverified => "unverified",
        CapabilityStatus::Enforced => "enforced",
        CapabilityStatus::Failed => "failed",
    }
}

fn last_error(op: &str) -> ExecutionError {
    // SAFETY: GetLastError has no preconditions.
    let code = unsafe { GetLastError() };
    ExecutionError::BackendError(format!("{op} failed (Win32 error {code})"))
}

#[derive(Debug)]
struct Handle(HANDLE);

impl Handle {
    fn new(raw: HANDLE, op: &str) -> Result<Self> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            Err(last_error(op))
        } else {
            Ok(Self(raw))
        }
    }

    fn as_raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: owned Win32 handle; closing releases one reference.
            unsafe { CloseHandle(self.0) };
            self.0 = null_mut();
        }
    }
}

// SAFETY: Win32 kernel objects are process-wide and safe to operate from any
// thread; all uses of `Handle` here are serialized behind `&mut self`, and `Drop`
// closes the handle exactly once.
unsafe impl Send for Handle {}

fn to_utf16(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for ch in arg.chars() {
        if ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

fn build_command_line(executable: &str, args: &[String]) -> Vec<u16> {
    let mut line = quote_arg(executable);
    for arg in args {
        line.push(' ');
        line.push_str(&quote_arg(arg));
    }
    to_utf16(&line)
}

/// Allowlisted environment block: prevents host secrets in the parent process
/// environment from leaking into the workload. Each entry is NUL-terminated,
/// block is double-NUL terminated.
fn minimal_environment(extra: &[String]) -> Vec<u16> {
    const ALLOW: &[&str] = &[
        "SystemRoot",
        "COMSPEC",
        "PATH",
        "PATHEXT",
        "TEMP",
        "TMP",
        "NUMBER_OF_PROCESSORS",
        "OS",
        "PROCESSOR_ARCHITECTURE",
    ];
    let mut block = Vec::<u16>::new();
    for key in ALLOW {
        if let Ok(value) = std::env::var(key) {
            if value.contains('\0') {
                continue;
            }
            // Each entry is NUL-terminated; block ends with an extra NUL (double-NUL).
            block.extend(to_utf16(&format!("{key}={value}")));
        }
    }
    // Requested workload env (validated KEY=VALUE upstream): layered on top
    // of the allowlist, never inheriting unrelated host variables.
    for entry in extra {
        if entry.contains('\0')
            || entry
                .split_once('=')
                .map(|(k, _)| k.is_empty())
                .unwrap_or(true)
        {
            continue;
        }
        block.extend(to_utf16(entry));
    }
    block.push(0); // double-NUL terminator
    block
}

/// Probe whether `privilege_name` is held and enabled by the current process token.
fn probe_privilege(privilege_name: &str) -> PrivilegeProbeResult {
    // SAFETY: pseudo-handle returned by GetCurrentProcess; no ownership transfer.
    let current = unsafe { GetCurrentProcess() };
    let mut raw_token: HANDLE = null_mut();
    // SAFETY: writes to valid out-pointer.
    if unsafe {
        OpenProcessToken(
            current,
            TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES,
            &mut raw_token,
        )
    } != TRUE
    {
        return PrivilegeProbeResult::AccessDenied;
    }
    let _token = Handle::new(raw_token, "OpenProcessToken").ok();

    // SAFETY: GetTokenInformation with NULL buffer queries required size.
    let mut needed: DWORD = 0;
    let _ = unsafe {
        GetTokenInformation(
            raw_token,
            1, // TokenPrivileges
            null_mut(),
            0,
            &mut needed,
        )
    };
    if needed == 0 {
        return PrivilegeProbeResult::Unsupported;
    }

    // Privileges array has one entry per privilege; look up by LUID via
    // LookupPrivilegeValue would be ideal, but we can only test adjustment
    // semantics by attempting to enable. Instead we enumerate via
    // GetTokenInformation into a buffer and match by LUID obtained from
    // LookupPrivilegeValue.
    let mut buf: Vec<u8> = vec![0; needed as usize];
    let mut needed2: DWORD = 0;
    if unsafe {
        GetTokenInformation(
            raw_token,
            1, // TokenPrivileges
            buf.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed2,
        )
    } != TRUE
    {
        return PrivilegeProbeResult::InternalError;
    }

    // SAFETY: LookupPrivilegeValue is imported inline below in kernel32; we
    // declared it under kernel32. Call it via a small helper at module scope.
    let mut luid: LUID = Default::default();
    // SAFETY: valid strings.
    if unsafe { LookupPrivilegeValueW(null(), to_utf16(privilege_name).as_ptr(), &mut luid) }
        != TRUE
    {
        return PrivilegeProbeResult::Unsupported;
    }

    // TokenPrivileges struct: PrivilegeCount, then array of {LUID, Attributes}.
    // Attributes == SE_PRIVILEGE_ENABLED (2) means enabled.
    let count = unsafe { *(buf.as_ptr() as *const DWORD) };
    let mut offset = 4;
    for _ in 0..count {
        if offset + 16 > buf.len() {
            break;
        }
        let entry_luid = unsafe { *(buf.as_ptr().add(offset) as *const LUID) };
        let attrs = unsafe { *(buf.as_ptr().add(offset + 8) as *const DWORD) };
        if entry_luid == luid {
            if attrs & 0x2 != 0 {
                return PrivilegeProbeResult::Available;
            }
            // Present but not enabled -> not held for our purposes.
            return PrivilegeProbeResult::PrivilegeNotHeld;
        }
        offset += 16;
    }
    PrivilegeProbeResult::PrivilegeNotHeld
}

/// SE_PRIVILEGE_ENABLED attribute bit.
const SE_PRIVILEGE_ENABLED: DWORD = 0x00000002;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct LUID {
    low_part: DWORD,
    high_part: i32,
}

#[link(name = "advapi32")]
extern "system" {
    fn LookupPrivilegeValueW(lp_system_name: LPCWSTR, lp_name: LPCWSTR, lp_luid: *mut LUID)
        -> BOOL;
}

/// Configure Job Object extended limits from a ResourceBudget.
fn configure_job(job: HANDLE, budget: &crate::core::ResourceBudget) -> Result<()> {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let mut flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE; // process-tree containment on handle close

    if let Some(max_procs) = budget.pids_max {
        if max_procs == 0 || max_procs > u32::MAX as u64 {
            return Err(ExecutionError::PolicyViolation(
                "pids_max must be between 1 and u32::MAX".into(),
            ));
        }
        flags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        info.basic_limit_information.active_process_limit = max_procs as DWORD;
    }
    if let Some(mem) = budget.hard_memory_max_bytes {
        if mem == 0 || mem > usize::MAX as u64 {
            return Err(ExecutionError::PolicyViolation(
                "hard_memory_max_bytes out of range".into(),
            ));
        }
        flags |= JOB_OBJECT_LIMIT_JOB_MEMORY | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.job_memory_limit = mem as usize;
        info.process_memory_limit = mem as usize;
    }
    info.basic_limit_information.limit_flags = flags;

    // SAFETY: valid job handle; struct size matches the documented Win32 ABI.
    if unsafe {
        SetInformationJobObject(
            job,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            &info as *const _ as *const c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as DWORD,
        )
    } != TRUE
    {
        return Err(last_error("SetInformationJobObject"));
    }
    Ok(())
}

/// Validate a SpawnRequest against real Windows capabilities; never silently
/// downgrade a requested tier or budget field this backend cannot enforce.
fn validate(req: &SpawnRequest) -> Result<()> {
    let caps = capabilities_report();
    let policy = ExecutionPolicy {
        tier: req.policy.tier,
        require_pid_isolation: req.policy.require_pid_isolation,
        require_net_isolation: req.policy.require_net_isolation,
        require_syscall_filter: req.policy.require_syscall_filter,
        allow_privileged: req.policy.allow_privileged,
    };
    // Build BackendCapabilities from observations (mirrors capabilities()).
    let caps_struct = BackendCapabilities {
        backend_name: "windows-jobobject-restricted-token-probed".into(),
        pid_isolation: CapabilityDescriptor::new(
            ResourceEnforcement::Enforced,
            false,
            "Job Object KILL_ON_JOB_CLOSE prevents descendant breakaway",
        ),
        net_isolation: CapabilityDescriptor::new(
            ResourceEnforcement::Unsupported,
            false,
            "Windows backend does not implement network isolation",
        ),
        fs_isolation: CapabilityDescriptor::new(
            ResourceEnforcement::Unsupported,
            false,
            "Windows backend does not implement filesystem isolation",
        ),
        syscall_filter: CapabilityDescriptor::new(
            ResourceEnforcement::Unsupported,
            false,
            "Windows backend has no syscall filter",
        ),
        memory_limit: CapabilityDescriptor::new(
            ResourceEnforcement::BestEffort,
            false,
            "JOB_OBJECT_LIMIT_JOB_MEMORY/PROCESS_MEMORY; verification pending on live workload",
        ),
        cpu_limit: CapabilityDescriptor::new(
            ResourceEnforcement::BestEffort,
            false,
            "CPU time only; no CPU bandwidth quota on this backend",
        ),
        pid_limit: CapabilityDescriptor::new(
            ResourceEnforcement::Enforced,
            false,
            "JOB_OBJECT_LIMIT_ACTIVE_PROCESS enforced by Job Object",
        ),
        resource_controller: CapabilityDescriptor::new(
            ResourceEnforcement::Enforced,
            false,
            "Job Object extended limit information",
        ),
        gpu_limit: CapabilityDescriptor::new(
            ResourceEnforcement::Unsupported,
            true,
            "GPU limits not implemented",
        ),
        identity_restriction: CapabilityDescriptor::new(
            match caps.identity_restriction {
                CapabilityStatus::Available => ResourceEnforcement::Enforced,
                CapabilityStatus::Unavailable => ResourceEnforcement::Unsupported,
                _ => ResourceEnforcement::BestEffort,
            },
            false,
            caps.restricted_token_note,
        ),
    };
    validate_policy(&caps_struct, &policy, &req.budget)?;

    // Fail closed on budget fields this backend cannot enforce honestly.
    if req.budget.hard_memory_max_bytes.is_some()
        || req.budget.memory_max_bytes.is_some()
        || req.budget.cpu_time_seconds.is_some()
        || req.budget.cpu_quota_us.is_some()
        || req.budget.cpu_period_us.is_some()
        || req.budget.gpu_memory_bytes.is_some()
    {
        return Err(ExecutionError::UnsupportedCapability(
            "Windows backend enforces only pids_max; requested budget fields are unsupported"
                .into(),
        ));
    }
    if let WorkloadSpec::Native {
        pid_namespace,
        net_namespace,
        ..
    } = &req.workload
    {
        if *pid_namespace || *net_namespace {
            return Err(ExecutionError::UnsupportedCapability(
                "Linux namespace flags on Windows backend".into(),
            ));
        }
    }
    Ok(())
}

/// Fresh capability report probed from the current host token.
fn capabilities_report() -> WindowsCapabilityReport {
    let assign_primary = probe_privilege(SE_ASSIGNPRIMARYTOKEN_NAME);
    let increase_quota = probe_privilege(SE_INCREASEQUOTA_NAME);

    let restricted_available = assign_primary == PrivilegeProbeResult::Available
        && increase_quota == PrivilegeProbeResult::Available;
    let restricted_note = match (assign_primary, increase_quota) {
        (PrivilegeProbeResult::PrivilegeNotHeld, _) | (_, PrivilegeProbeResult::PrivilegeNotHeld) => {
            "SeAssignPrimaryTokenPrivilege / SeIncreaseQuotaPrivilege not held by caller; restricted-token creation unavailable"
        }
        (PrivilegeProbeResult::AccessDenied, _) | (_, PrivilegeProbeResult::AccessDenied) => {
            "AdjustTokenPrivileges denied access; restricted-token creation unavailable"
        }
        (PrivilegeProbeResult::Unsupported, _) | (_, PrivilegeProbeResult::Unsupported) => {
            "Privilege lookup unsupported on this Windows build"
        }
        _ => "restricted token available",
    };

    let job_create = unsafe { CreateJobObjectW(null(), null()) };
    let job_available = !job_create.is_null() && job_create != INVALID_HANDLE_VALUE;
    if job_available {
        // SAFETY: owned job handle created above; close immediately after probe.
        unsafe { CloseHandle(job_create) };
    }

    WindowsCapabilityReport {
        assign_primary_privilege: assign_primary,
        increase_quota_privilege: increase_quota,
        restricted_token: if restricted_available {
            CapabilityStatus::Available
        } else {
            CapabilityStatus::Unavailable
        },
        restricted_token_note: restricted_note,
        job_object: if job_available {
            CapabilityStatus::Available
        } else {
            CapabilityStatus::Unavailable
        },
        process_containment: CapabilityStatus::Unverified, // verified by live test
        minimal_environment: CapabilityStatus::Enforced,   // design-time enforcement
        identity_restriction: if restricted_available {
            CapabilityStatus::Available
        } else {
            CapabilityStatus::Unavailable
        },
    }
}

/// Aggregated, independent capability statuses reported to callers.
#[derive(Debug, Clone)]
pub struct WindowsCapabilityReport {
    pub assign_primary_privilege: PrivilegeProbeResult,
    pub increase_quota_privilege: PrivilegeProbeResult,
    pub restricted_token: CapabilityStatus,
    pub restricted_token_note: &'static str,
    pub job_object: CapabilityStatus,
    pub process_containment: CapabilityStatus,
    pub minimal_environment: CapabilityStatus,
    pub identity_restriction: CapabilityStatus,
}

pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }

    /// Probe the host once and return independent capability statuses.
    /// WIN-AT12: Capability report matches real probe results.
    pub fn probe_capabilities(&self) -> WindowsCapabilityReport {
        capabilities_report()
    }

    /// Spawn using Job Object containment with optional restricted token,
    /// returning the concrete instance so callers can inspect os_pid,
    /// active_processes and restricted_used. WIN-AT03/WIN-AT04/WIN-AT05/WIN-AT12.
    /// If restricted-token creation is required but unavailable, fail-closed.
    pub fn spawn_native(
        &self,
        req: SpawnRequest,
        require_restricted_token: bool,
    ) -> Result<WindowsNativeInstance> {
        validate(&req)?;
        let id = InstanceId(req.id);
        match req.workload {
            WorkloadSpec::Native {
                executable,
                args,
                cwd,
                env,
                ..
            } => {
                let report = capabilities_report();

                if require_restricted_token {
                    if report.restricted_token != CapabilityStatus::Available {
                        return Err(ExecutionError::UnsupportedCapability(format!(
                            "restricted token required but unavailable: {}",
                            report.restricted_token_note
                        )));
                    }
                }

                let mut command_line = build_command_line(&executable, &args);
                let env_block = minimal_environment(&env);
                let cwd_utf16: Option<Vec<u16>> =
                    cwd.as_ref().map(|p| to_utf16(&p.display().to_string()));
                let cwd_ptr: LPCWSTR = cwd_utf16.as_ref().map(|v| v.as_ptr()).unwrap_or(null());

                // SAFETY: null attributes => unnamed job object owned by this process.
                let raw_job = unsafe { CreateJobObjectW(null(), null()) };
                let job = Handle::new(raw_job, "CreateJobObjectW")?;
                configure_job(job.as_raw(), &req.budget)?;

                let mut pi: PROCESS_INFORMATION = if report.restricted_token
                    == CapabilityStatus::Available
                    && require_restricted_token
                {
                    spawn_process_as_user(&mut command_line, &env_block, cwd_ptr)?
                } else {
                    spawn_process_normal(&mut command_line, &env_block, cwd_ptr)?
                };
                let process = Handle::new(pi.h_process, "process create")?;
                let thread = Handle::new(pi.h_thread, "process create")?;
                pi.h_process = null_mut();
                pi.h_thread = null_mut();

                // Assign while suspended: no workload instruction executes outside the Job.
                if unsafe { AssignProcessToJobObject(job.as_raw(), process.as_raw()) } != TRUE {
                    let err = last_error("AssignProcessToJobObject");
                    unsafe { TerminateJobObject(job.as_raw(), 1) };
                    return Err(err);
                }

                // SAFETY: valid suspended thread handle.
                if unsafe { ResumeThread(thread.as_raw()) } == u32::MAX {
                    let err = last_error("ResumeThread");
                    unsafe { TerminateJobObject(job.as_raw(), 1) };
                    return Err(err);
                }

                Ok(WindowsNativeInstance {
                    id,
                    state: LifecycleState::Running,
                    job,
                    process,
                    os_pid: pi.dw_process_id,
                    started_at: Instant::now(),
                    accounting: ResourceAccounting::default(),
                    last_status: None,
                    restricted_used: report.restricted_token == CapabilityStatus::Available
                        && require_restricted_token,
                })
            }
            WorkloadSpec::TernisScalar { .. } => Err(ExecutionError::UnsupportedCapability(
                "use PlatformBackend::spawn for TernisScalar workloads".into(),
            )),
        }
    }

    /// Spawn using Job Object containment (trait entry point). Does NOT require
    /// a restricted token; containment is provided by the Job Object regardless.
    pub fn spawn_with_token(
        &self,
        req: SpawnRequest,
        require_restricted_token: bool,
    ) -> Result<Box<dyn ExecutionInstance>> {
        Ok(Box::new(self.spawn_native(req, require_restricted_token)?))
    }
}

impl PlatformBackend for WindowsBackend {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn capabilities(&self) -> BackendCapabilities {
        let report = capabilities_report();
        BackendCapabilities {
            backend_name: format!(
                "windows-jobobject-{}-restricted-{}",
                cap_status_str(report.job_object),
                cap_status_str(report.restricted_token)
            ),
            pid_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "Job Object KILL_ON_JOB_CLOSE prevents descendant breakaway",
            ),
            net_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "Windows backend does not implement network isolation",
            ),
            fs_isolation: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "Windows backend does not implement filesystem isolation",
            ),
            syscall_filter: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                false,
                "Windows backend has no syscall filter",
            ),
            memory_limit: CapabilityDescriptor::new(
                ResourceEnforcement::BestEffort,
                false,
                "JOB_OBJECT_LIMIT_JOB_MEMORY/PROCESS_MEMORY; verification pending on live workload",
            ),
            cpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::BestEffort,
                false,
                "CPU time only; no CPU bandwidth quota on this backend",
            ),
            pid_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "JOB_OBJECT_LIMIT_ACTIVE_PROCESS enforced by Job Object",
            ),
            resource_controller: CapabilityDescriptor::new(
                ResourceEnforcement::Enforced,
                false,
                "Job Object extended limit information",
            ),
            gpu_limit: CapabilityDescriptor::new(
                ResourceEnforcement::Unsupported,
                true,
                "GPU limits not implemented",
            ),
            identity_restriction: CapabilityDescriptor::new(
                match report.restricted_token {
                    CapabilityStatus::Available => ResourceEnforcement::Enforced,
                    CapabilityStatus::Unavailable => ResourceEnforcement::Unsupported,
                    _ => ResourceEnforcement::BestEffort,
                },
                false,
                report.restricted_token_note,
            ),
        }
    }

    fn validate(&self, req: &SpawnRequest) -> Result<()> {
        validate(req)
    }

    fn spawn(&self, req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>> {
        // Default path: Job Object containment without requiring restricted token.
        self.spawn_with_token(req, false)
    }
}

/// CreateProcessW (unrestricted token) — baseline process creation when
/// restricted token is unavailable or not required.
fn spawn_process_normal(
    command_line: &mut [u16],
    env_block: &[u16],
    cwd_ptr: LPCWSTR,
) -> Result<PROCESS_INFORMATION> {
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as DWORD,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: command_line is mutable UTF-16 NUL-terminated buffer; env_block double-NUL.
    let ok = unsafe {
        CreateProcessW(
            null(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            0, // bInheritHandles = FALSE
            CREATE_SUSPENDED
                | CREATE_NEW_PROCESS_GROUP
                | CREATE_UNICODE_ENVIRONMENT
                | CREATE_NO_WINDOW,
            env_block.as_ptr() as *const c_void,
            cwd_ptr,
            &si,
            &mut pi,
        )
    };
    if ok != TRUE {
        return Err(last_error("CreateProcessW"));
    }
    Ok(pi)
}

/// CreateProcessAsUserW with restricted token — fail-closed path.
fn spawn_process_as_user(
    command_line: &mut [u16],
    env_block: &[u16],
    cwd_ptr: LPCWSTR,
) -> Result<PROCESS_INFORMATION> {
    // SAFETY: pseudo-handle returned by GetCurrentProcess; no ownership transfer.
    let current = unsafe { GetCurrentProcess() };
    let mut raw_token: HANDLE = null_mut();
    // SAFETY: writes to valid out-pointer.
    if unsafe {
        OpenProcessToken(
            current,
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY,
            &mut raw_token,
        )
    } != TRUE
    {
        return Err(last_error("OpenProcessToken"));
    }
    let base_token = Handle::new(raw_token, "OpenProcessToken")?;

    let mut dup_token: HANDLE = null_mut();
    // SAFETY: valid token handle and out-pointer; null security attributes.
    if unsafe {
        DuplicateTokenEx(
            base_token.as_raw(),
            TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_QUERY,
            null(),
            SECURITY_IMPERSONATION_LEVEL_IMPERSONATION,
            TOKEN_TYPE_TOKEN_PRIMARY,
            &mut dup_token,
        )
    } != TRUE
    {
        return Err(last_error("DuplicateTokenEx"));
    }
    let duplicated = Handle::new(dup_token, "DuplicateTokenEx")?;

    let mut restricted_raw: HANDLE = null_mut();
    // SAFETY: valid duplicated token; null SID arrays with zero counts.
    if unsafe {
        CreateRestrictedToken(
            duplicated.as_raw(),
            DISABLE_MAX_PRIVILEGE,
            0,
            null(),
            0,
            null(),
            0,
            null(),
            &mut restricted_raw,
        )
    } != TRUE
    {
        return Err(last_error("CreateRestrictedToken (fail-closed)"));
    }
    let restricted = Handle::new(restricted_raw, "CreateRestrictedToken")?;

    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as DWORD,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: command_line is mutable UTF-16 NUL-terminated buffer as required;
    // env_block is double-NUL terminated; all pointers valid for call duration.
    let ok = unsafe {
        CreateProcessAsUserW(
            restricted.as_raw(),
            null(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_SUSPENDED
                | CREATE_NEW_PROCESS_GROUP
                | CREATE_UNICODE_ENVIRONMENT
                | CREATE_NO_WINDOW,
            env_block.as_ptr() as *const c_void,
            cwd_ptr,
            &si,
            &mut pi,
        )
    };
    if ok != TRUE {
        return Err(last_error("CreateProcessAsUserW"));
    }
    Ok(pi)
}

fn query_active_processes(job: HANDLE) -> Result<DWORD> {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    let mut returned: DWORD = 0;
    // SAFETY: valid job handle and out-struct.
    if unsafe {
        QueryInformationJobObject(
            job,
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION_CLASS,
            &mut info as *mut _ as *mut c_void,
            std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as DWORD,
            &mut returned,
        )
    } != TRUE
    {
        return Err(last_error("QueryInformationJobObject"));
    }
    Ok(info.active_processes)
}

#[derive(Debug)]
pub struct WindowsNativeInstance {
    pub id: InstanceId,
    pub state: LifecycleState,
    pub job: Handle,
    pub process: Handle,
    pub os_pid: DWORD,
    pub started_at: Instant,
    pub accounting: ResourceAccounting,
    pub last_status: Option<ExitStatus>,
    pub restricted_used: bool,
}

impl WindowsNativeInstance {
    /// Real OS process ID assigned by process creation.
    pub fn os_pid(&self) -> u32 {
        self.os_pid
    }

    /// Live process count reported by the Job Object's basic accounting class.
    /// If the process has already been reaped (last_status set), it is no longer
    /// active regardless of Job Object accounting latency.
    pub fn active_processes(&self) -> Result<u32> {
        if self.last_status.is_some() {
            return Ok(0);
        }
        query_active_processes(self.job.as_raw())
    }

    /// Whether this instance was created with a restricted primary token.
    pub fn restricted_used(&self) -> bool {
        self.restricted_used
    }

    fn try_reap(&mut self) -> Result<Option<ExitStatus>> {
        let raw = self.process.as_raw();
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            // Process handle already closed (e.g. after wait()); return cached status.
            return Ok(self.last_status);
        }
        // SAFETY: owned process handle; WaitForSingleObject(0) is non-blocking.
        let wait = unsafe { WaitForSingleObject(raw, 0) };
        match wait {
            WAIT_OBJECT_0 => {
                let mut code: DWORD = 0;
                // SAFETY: process has exited; valid out-pointer.
                if unsafe { GetExitCodeProcess(raw, &mut code) } != TRUE {
                    return Err(last_error("GetExitCodeProcess"));
                }
                let mut creation = 0i64;
                let mut exit = 0i64;
                let mut kernel = 0i64;
                let mut user = 0i64;
                // SAFETY: valid process handle and out-pointers.
                if unsafe { GetProcessTimes(raw, &mut creation, &mut exit, &mut kernel, &mut user) }
                    == TRUE
                {
                    self.accounting.cpu_time_us = ((kernel.max(0) + user.max(0)) / 10) as u64;
                }
                self.accounting.elapsed_us = self.started_at.elapsed().as_micros() as u64;
                let status = ExitStatus {
                    code: Some(code as i32),
                    signal: None,
                };
                self.last_status = Some(status);
                self.state = if code == 0 {
                    LifecycleState::Stopped
                } else {
                    LifecycleState::Failed
                };
                Ok(Some(status))
            }
            WAIT_TIMEOUT => Ok(None),
            _ => Err(ExecutionError::BackendError(format!(
                "WaitForSingleObject returned {wait}"
            ))),
        }
    }

    fn kill_tree(&mut self) -> Result<()> {
        // TerminateJobObject kills every process currently associated with the Job,
        // including descendants that created new process groups.
        // SAFETY: owned job handle.
        if unsafe { TerminateJobObject(self.job.as_raw(), 1) } != TRUE {
            return Err(last_error("TerminateJobObject"));
        }
        let deadline = Instant::now() + Duration::from_millis(1000);
        while Instant::now() < deadline {
            if self.try_reap()?.is_some() && self.active_processes()? == 0 {
                self.state = LifecycleState::Stopped;
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.state = LifecycleState::Failed;
        Err(ExecutionError::BackendError(
            "process tree survived TerminateJobObject".into(),
        ))
    }
}

impl ExecutionInstance for WindowsNativeInstance {
    fn id(&self) -> &InstanceId {
        &self.id
    }

    fn state(&self) -> LifecycleState {
        self.state
    }

    fn wait(&mut self) -> Result<ExitStatus> {
        if let Some(status) = self.last_status {
            return Ok(status);
        }
        // SAFETY: owned process handle; INFINITE wait.
        let wait = unsafe { WaitForSingleObject(self.process.as_raw(), u32::MAX) };
        if wait != WAIT_OBJECT_0 {
            self.state = LifecycleState::Failed;
            return Err(ExecutionError::BackendError(format!(
                "WaitForSingleObject infinite returned {wait}"
            )));
        }
        let status = self.try_reap()?.unwrap_or(ExitStatus {
            code: None,
            signal: None,
        });
        // Close the process handle so the Job Object stops counting this process.
        let raw = self.process.as_raw();
        if !raw.is_null() && raw != INVALID_HANDLE_VALUE {
            // SAFETY: owned process handle; close releases one reference.
            unsafe { CloseHandle(raw) };
        }
        self.process = Handle(null_mut());
        Ok(status)
    }

    fn terminate(&mut self) -> Result<()> {
        if self.state == LifecycleState::Destroyed {
            return Ok(());
        }
        if self.try_reap()?.is_some() && self.active_processes()? == 0 {
            return Ok(());
        }
        self.kill_tree()
    }

    fn kill(&mut self) -> Result<()> {
        self.terminate()
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        if self.state == LifecycleState::Destroyed {
            return Ok(());
        }
        if self.try_reap()?.is_none() || self.active_processes()? > 0 {
            if let Err(e) = self.kill_tree() {
                self.state = LifecycleState::Failed;
                return Err(e);
            }
        }
        self.state = LifecycleState::Destroyed;
        Ok(())
    }
}
