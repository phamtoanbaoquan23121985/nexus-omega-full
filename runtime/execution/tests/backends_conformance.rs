use execution::backends::macos::MacOSBackend;
use execution::backends::oci::{generate_oci_config, OCIBackend};
use execution::backends::wasm::WASMBackend;
#[cfg(target_os = "windows")]
use execution::backends::windows::WindowsBackend;
use execution::core::backend::{PlatformBackend, SpawnRequest, WorkloadSpec};
use execution::core::capability::{BackendCapabilities, ResourceEnforcement};
use execution::core::error::ExecutionError;
use execution::core::policy::{ExecutionPolicy, SecurityTier};
use execution::core::resource::ResourceBudget;
use tempfile::tempdir;

fn sample_native_request(id: &str) -> SpawnRequest {
    SpawnRequest {
        id: id.into(),
        workload: WorkloadSpec::Native {
            executable: "/bin/echo".into(),
            args: vec!["hello".into(), "nexus".into()],
            pid_namespace: true,
            net_namespace: true,
            no_new_privs: true,
            cwd: None,
            env: vec![],
        },
        budget: ResourceBudget {
            memory_max_bytes: Some(64 * 1024 * 1024),
            hard_memory_max_bytes: Some(32 * 1024 * 1024),
            cpu_time_seconds: Some(10),
            cpu_quota_us: Some(50_000),
            cpu_period_us: Some(100_000),
            pids_max: Some(32),
            gpu_memory_bytes: None,
        },
        policy: ExecutionPolicy {
            tier: SecurityTier::Standard,
            require_pid_isolation: true,
            require_net_isolation: true,
            require_syscall_filter: false,
            allow_privileged: false,
        },
    }
}

fn assert_all_unsupported(caps: &BackendCapabilities) {
    assert_eq!(
        caps.pid_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.net_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.fs_isolation.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.syscall_filter.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(
        caps.memory_limit.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(caps.cpu_limit.enforcement, ResourceEnforcement::Unsupported);
    assert_eq!(caps.pid_limit.enforcement, ResourceEnforcement::Unsupported);
    assert_eq!(
        caps.resource_controller.enforcement,
        ResourceEnforcement::Unsupported
    );
    assert_eq!(caps.gpu_limit.enforcement, ResourceEnforcement::Unsupported);
}

#[test]
fn oci_backend_discovery_reports_honest_capabilities() {
    let backend = OCIBackend::discover();
    assert_eq!(backend.name(), "oci");
    let caps = backend.capabilities();
    assert_eq!(caps.backend_name, "oci");

    if let Some(info) = backend.runtime_info() {
        assert!(info.binary_path.is_file());
        assert!(!info.version_output.is_empty());
        assert!(
            info.version_output.contains("version"),
            "unexpected OCI version output: {}",
            info.version_output
        );
        // When discovered, capabilities are BestEffort (never falsely Verified).
        assert_eq!(
            caps.pid_isolation.enforcement,
            ResourceEnforcement::BestEffort
        );
        assert_eq!(caps.gpu_limit.enforcement, ResourceEnforcement::Unsupported);
    } else {
        assert_all_unsupported(&caps);
    }
}

#[test]
fn oci_backend_missing_binary_reports_unsupported_and_fails_closed() {
    let backend = OCIBackend::with_binary("/nonexistent/path/to/runc-missing");
    assert!(!backend.is_available());
    assert!(backend.runtime_info().is_none());

    let caps = backend.capabilities();
    assert_all_unsupported(&caps);

    let req = sample_native_request("oci-missing");
    assert!(matches!(
        backend.validate(&req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
    assert!(matches!(
        backend.spawn(req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}

#[test]
fn oci_backend_creates_valid_bundle_and_config_json() {
    let tmp = tempdir().expect("tempdir");
    let bundle_dir = tmp.path().join("bundle");
    let req = sample_native_request("oci-bundle-test");

    let config_path =
        OCIBackend::create_bundle(&bundle_dir, &req, "rootfs").expect("create_bundle");
    assert!(config_path.is_file());

    let raw = std::fs::read_to_string(&config_path).expect("read config.json");
    let spec: serde_json::Value = serde_json::from_str(&raw).expect("parse config.json");

    assert_eq!(spec["ociVersion"], "1.0.2");
    assert_eq!(spec["hostname"], "oci-bundle-test");
    assert_eq!(spec["process"]["args"][0], "/bin/echo");
    assert_eq!(spec["process"]["args"][1], "hello");
    assert_eq!(spec["process"]["args"][2], "nexus");
    assert_eq!(spec["process"]["noNewPrivileges"], true);
    assert_eq!(spec["root"]["path"], "rootfs");
    assert_eq!(spec["root"]["readonly"], true);

    assert_eq!(
        spec["linux"]["resources"]["memory"]["limit"],
        32 * 1024 * 1024
    );
    assert_eq!(spec["linux"]["resources"]["cpu"]["quota"], 50_000);
    assert_eq!(spec["linux"]["resources"]["cpu"]["period"], 100_000);
    assert_eq!(spec["linux"]["resources"]["pids"]["limit"], 32);

    let direct = generate_oci_config(&req, "rootfs").expect("generate_oci_config");
    assert_eq!(spec, direct);
}

#[cfg(target_os = "linux")]
#[test]
fn oci_backend_with_explicit_runc_binary_reports_best_effort() {
    let runc_path = std::path::Path::new("/usr/bin/runc");
    if !runc_path.is_file() {
        return;
    }

    let backend = OCIBackend::with_binary(runc_path);
    assert!(backend.is_available());

    let info = backend
        .runtime_info()
        .expect("runtime_info should be populated for /usr/bin/runc");
    assert_eq!(info.binary_path, runc_path);
    assert!(
        info.version_output.contains("version"),
        "unexpected runc --version output: {}",
        info.version_output
    );

    let caps = backend.capabilities();
    assert_eq!(caps.backend_name, "oci");
    assert_eq!(
        caps.pid_isolation.enforcement,
        ResourceEnforcement::BestEffort
    );
    assert_eq!(
        caps.net_isolation.enforcement,
        ResourceEnforcement::BestEffort
    );
    assert_eq!(
        caps.fs_isolation.enforcement,
        ResourceEnforcement::BestEffort
    );
    assert_eq!(
        caps.memory_limit.enforcement,
        ResourceEnforcement::BestEffort
    );
    assert_eq!(caps.cpu_limit.enforcement, ResourceEnforcement::BestEffort);
    assert_eq!(caps.pid_limit.enforcement, ResourceEnforcement::BestEffort);
    assert_eq!(caps.gpu_limit.enforcement, ResourceEnforcement::Unsupported);
    assert_ne!(
        caps.pid_isolation.enforcement,
        ResourceEnforcement::Verified
    );

    // spawn() must not fake container execution when rootfs is absent.
    let req = sample_native_request("oci-explicit-runc-spawn");
    assert!(matches!(
        backend.spawn(req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn oci_backend_bundle_emits_namespaces_rejected_by_oci_namespace_flags() {
    let tmp = tempdir().expect("tempdir");
    let bundle_dir = tmp.path().join("bundle");
    std::fs::create_dir_all(bundle_dir.join("rootfs")).expect("create rootfs");
    let req = sample_native_request("oci-ns-inspect");

    let config_path =
        OCIBackend::create_bundle(&bundle_dir, &req, "rootfs").expect("create_bundle");
    let raw = std::fs::read_to_string(&config_path).expect("read config.json");
    let spec: serde_json::Value = serde_json::from_str(&raw).expect("parse config.json");

    assert_eq!(spec["ociVersion"], "1.0.2");
    assert_eq!(spec["root"]["path"], "rootfs");
    assert!(bundle_dir.join("rootfs").is_dir());

    let namespaces = spec["linux"]["namespaces"]
        .as_array()
        .expect("linux.namespaces must be an array");
    let ns_types: Vec<&str> = namespaces
        .iter()
        .filter_map(|n| n["type"].as_str())
        .collect();

    // OCIBackend emits mount/ipc/uts namespaces which runtime/oci::namespace_flags()
    // rejects fail-closed; it does not emit a user namespace for rootless execution.
    for required in ["mount", "ipc", "uts"] {
        assert!(
            ns_types.contains(&required),
            "expected namespace '{required}' in {ns_types:?}"
        );
    }
    assert!(
        !ns_types.contains(&"user"),
        "unexpected user namespace in {ns_types:?}"
    );
    assert!(spec["linux"].get("uidMappings").is_none());
    assert!(spec["linux"].get("gidMappings").is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn real_runc_list_with_temp_root_exits_zero() {
    let runc_path = std::path::Path::new("/usr/bin/runc");
    if !runc_path.is_file() {
        return;
    }

    let tmp = tempdir().expect("tempdir");
    let output = std::process::Command::new(runc_path)
        .args(["--root"])
        .arg(tmp.path())
        .arg("list")
        .output()
        .expect("execute /usr/bin/runc --root <tmp> list");

    assert!(
        output.status.success(),
        "runc list failed: status={:?} stdout={} stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("ID") && stdout.contains("STATUS"),
        "unexpected runc list header: {stdout}"
    );
}

#[test]
fn wasm_backend_reports_unsupported_and_fails_closed() {
    let backend = WASMBackend::discover();
    assert_eq!(backend.name(), "wasm");
    let caps = backend.capabilities();
    assert_eq!(caps.backend_name, "wasm");
    assert_all_unsupported(&caps);

    let req = sample_native_request("wasm-test");
    assert!(matches!(
        backend.validate(&req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
    assert!(matches!(
        backend.spawn(req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}

#[test]
fn wasmtime_live_module_fuel_and_memory_limits() {
    let bin = match ["wasmtime"].into_iter().find(|c| {
        std::process::Command::new(c)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }) {
        Some(b) => b,
        None => {
            eprintln!("SKIPPED: wasmtime not found on PATH");
            return;
        }
    };

    let dir = tempfile::tempdir().expect("tempdir");
    let ok_wat = dir.path().join("ok.wat");
    let loop_wat = dir.path().join("loop.wat");
    std::fs::write(&ok_wat, "(module (memory 1) (func (export \"_start\")))").unwrap();
    std::fs::write(
        &loop_wat,
        "(module (func (export \"_start\") (loop $l (br $l))))",
    )
    .unwrap();

    // 1. Valid module with memory limit -> exit 0
    let ok_out = std::process::Command::new(bin)
        .args(["run", "-W", "max-memory-size=65536"])
        .arg(&ok_wat)
        .output()
        .expect("run wasmtime ok.wat");
    assert!(
        ok_out.status.success(),
        "expected exit 0, got {:?}",
        ok_out.status
    );

    // 2. Infinite loop with fuel limit -> non-zero trap
    let fuel_out = std::process::Command::new(bin)
        .args(["run", "-W", "fuel=1000"])
        .arg(&loop_wat)
        .output()
        .expect("run wasmtime loop.wat");
    assert!(!fuel_out.status.success(), "expected fuel trap, got exit 0");
    let stderr = String::from_utf8_lossy(&fuel_out.stderr);
    assert!(
        stderr.contains("fuel"),
        "expected fuel exhaustion message in stderr, got: {stderr}"
    );

    // 3. Memory exhaustion: attempting memory.grow(1) beyond 64KiB returns -1 (denied)
    let mem_grow_wat = dir.path().join("mem_grow.wat");
    std::fs::write(
        &mem_grow_wat,
        r#"(module
            (memory 1)
            (func (export "_start")
                (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1))
                    (then (unreachable))
                )
            )
        )"#,
    )
    .unwrap();
    let mem_out = std::process::Command::new(bin)
        .args(["run", "-W", "max-memory-size=65536"])
        .arg(&mem_grow_wat)
        .output()
        .expect("run wasmtime mem_grow.wat");
    assert!(
        mem_out.status.success(),
        "expected memory.grow to return -1 under 64KiB cap, got {:?}",
        mem_out.status
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_backend_reports_unsupported_and_fails_closed() {
    let backend = WindowsBackend::new();
    assert_eq!(backend.name(), "windows");
    let caps = backend.capabilities();
    assert_eq!(caps.backend_name, "windows");
    assert_all_unsupported(&caps);

    let req = sample_native_request("win-test");
    assert!(matches!(
        backend.validate(&req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
    assert!(matches!(
        backend.spawn(req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}

#[test]
fn macos_backend_reports_unsupported_and_fails_closed() {
    let backend = MacOSBackend::new();
    assert_eq!(backend.name(), "macos");
    let caps = backend.capabilities();
    assert_eq!(caps.backend_name, "macos");
    assert_all_unsupported(&caps);

    let req = sample_native_request("mac-test");
    assert!(matches!(
        backend.validate(&req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
    assert!(matches!(
        backend.spawn(req),
        Err(ExecutionError::UnsupportedCapability(_))
    ));
}
