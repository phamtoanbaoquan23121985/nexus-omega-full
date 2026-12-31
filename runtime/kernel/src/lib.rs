//! Linux kernel capability probing, `no_new_privs`, `rlimit`, and `seccomp-BPF` wrappers.

#![cfg(target_os = "linux")]

use std::fs;
use std::io;
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum KernelError {
    #[error("syscall {op} failed: {source}")]
    Syscall {
        op: &'static str,
        #[source]
        source: io::Error,
    },

    #[error("seccomp-BPF only implemented for x86_64 in Phase N3")]
    UnsupportedArch,
}

pub type Result<T> = std::result::Result<T, KernelError>;

#[derive(Debug, Clone)]
pub struct KernelCapabilities {
    pub kernel_release: String,
    pub cgroup_v2_mounted: bool,
    pub cgroup_v2_writable: bool,
    pub seccomp_supported: bool,
    pub no_new_privs: bool,
}

/// Probe current Linux kernel isolation capabilities from `/proc` and `/sys/fs/cgroup`.
pub fn probe_kernel_features() -> KernelCapabilities {
    let kernel_release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".into());

    let cgroup_path = Path::new("/sys/fs/cgroup");
    let cgroup_v2_mounted = cgroup_path.join("cgroup.controllers").exists();
    let cgroup_v2_writable = cgroup_v2_mounted
        && fs::metadata(cgroup_path)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(false)
        && cgroup_path
            .join(".nexus_probe_write")
            .parent()
            .map(|p| {
                // Attempt non-destructive writability check via access(W_OK)
                use std::ffi::CString;
                use std::os::unix::ffi::OsStrExt;
                if let Ok(c) = CString::new(p.as_os_str().as_bytes()) {
                    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
                } else {
                    false
                }
            })
            .unwrap_or(false);

    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let seccomp_supported = status.lines().any(|l| l.starts_with("Seccomp:"));
    let no_new_privs = status.lines().any(|l| l.trim() == "NoNewPrivs:\t1");

    KernelCapabilities {
        kernel_release,
        cgroup_v2_mounted,
        cgroup_v2_writable,
        seccomp_supported,
        no_new_privs,
    }
}

/// Enable `PR_SET_NO_NEW_PRIVS` so the process and its descendants cannot gain privileges.
pub fn set_no_new_privileges() -> Result<()> {
    let rc = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if rc != 0 {
        return Err(KernelError::Syscall {
            op: "prctl(PR_SET_NO_NEW_PRIVS)",
            source: io::Error::last_os_error(),
        });
    }
    Ok(())
}

/// Apply a POSIX resource limit (`RLIMIT_AS`, `RLIMIT_CPU`, `RLIMIT_NPROC`, `RLIMIT_FSIZE`, etc.).
pub fn set_rlimit(resource: libc::__rlimit_resource_t, soft: u64, hard: u64) -> Result<()> {
    let lim = libc::rlimit {
        rlim_cur: soft,
        rlim_max: hard,
    };
    let rc = unsafe { libc::setrlimit(resource, &lim) };
    if rc != 0 {
        return Err(KernelError::Syscall {
            op: "setrlimit",
            source: io::Error::last_os_error(),
        });
    }
    Ok(())
}

/// Install a real classic `seccomp-BPF` filter that:
/// 1. Enables `PR_SET_NO_NEW_PRIVS`
/// 2. Validates `seccomp_data.arch == AUDIT_ARCH_X86_64` (kills process on mismatch)
/// 3. Denies `denied_nr` with `SECCOMP_RET_ERRNO | EPERM`
/// 4. Allows all other syscalls
#[cfg(target_arch = "x86_64")]
pub fn install_seccomp_deny_syscall(denied_nr: u32) -> Result<()> {
    set_no_new_privileges()?;

    const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
    const OFFSET_NR: u32 = 0;
    const OFFSET_ARCH: u32 = 4;

    const BPF_LD: u16 = 0x00;
    const BPF_W: u16 = 0x00;
    const BPF_ABS: u16 = 0x20;
    const BPF_JMP: u16 = 0x05;
    const BPF_JEQ: u16 = 0x10;
    const BPF_K: u16 = 0x00;
    const BPF_RET: u16 = 0x06;

    const SECCOMP_RET_KILL_PROCESS: u32 = 0x8000_0000;
    const SECCOMP_RET_ERRNO: u32 = 0x0005_0000;
    const SECCOMP_RET_ALLOW: u32 = 0x7fff_0000;

    let mut filter = [
        // 0: A = seccomp_data.arch
        libc::sock_filter {
            code: BPF_LD | BPF_W | BPF_ABS,
            jt: 0,
            jf: 0,
            k: OFFSET_ARCH,
        },
        // 1: if A == AUDIT_ARCH_X86_64 goto 3 else goto 2
        libc::sock_filter {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: 1,
            jf: 0,
            k: AUDIT_ARCH_X86_64,
        },
        // 2: kill process on arch mismatch
        libc::sock_filter {
            code: BPF_RET | BPF_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_KILL_PROCESS,
        },
        // 3: A = seccomp_data.nr
        libc::sock_filter {
            code: BPF_LD | BPF_W | BPF_ABS,
            jt: 0,
            jf: 0,
            k: OFFSET_NR,
        },
        // 4: if A == denied_nr goto 5 else goto 6
        libc::sock_filter {
            code: BPF_JMP | BPF_JEQ | BPF_K,
            jt: 0,
            jf: 1,
            k: denied_nr,
        },
        // 5: return EPERM
        libc::sock_filter {
            code: BPF_RET | BPF_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_ERRNO | (libc::EPERM as u32),
        },
        // 6: allow
        libc::sock_filter {
            code: BPF_RET | BPF_K,
            jt: 0,
            jf: 0,
            k: SECCOMP_RET_ALLOW,
        },
    ];

    let prog = libc::sock_fprog {
        len: filter.len() as u16,
        filter: filter.as_mut_ptr(),
    };

    let rc = unsafe {
        libc::prctl(
            libc::PR_SET_SECCOMP,
            libc::SECCOMP_MODE_FILTER,
            &prog as *const libc::sock_fprog,
            0,
            0,
        )
    };
    if rc != 0 {
        return Err(KernelError::Syscall {
            op: "prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER)",
            source: io::Error::last_os_error(),
        });
    }
    Ok(())
}

#[cfg(not(target_arch = "x86_64"))]
pub fn install_seccomp_deny_syscall(_denied_nr: u32) -> Result<()> {
    Err(KernelError::UnsupportedArch)
}
