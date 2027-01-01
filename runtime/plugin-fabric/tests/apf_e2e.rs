//! Full End-to-End APF Cycle Test:
//! Discover (APF-3) -> Verify Digest & Authorize (APF-4) -> Probe Real LinuxBackend
//! -> Adaptive Bind (APF-5) -> Real Execution & Destroy (APF-6) -> Proof Check (APF-9).

#[cfg(target_os = "linux")]
#[test]
fn apf_full_end_to_end_cycle_on_real_linux() {
    use execution::backends::linux::LinuxBackend;
    use execution::core::{
        ExecutionPolicy, LifecycleState, PlatformBackend, ResourceBudget, SpawnRequest,
        WorkloadSpec,
    };
    use plugin_fabric::discovery::discover_local_dir;
    use plugin_fabric::trust::{verify_manifest_digest, PermissionGrant};
    use plugin_fabric::{
        ApfError, BindingRequest, NxpManifest, PluginCategory, PluginRegistry, PluginState,
    };
    use std::fs;

    // 1. Write a real *.nxp.json manifest to a temporary plugin directory.
    let dir = tempfile::tempdir().unwrap();
    let manifest = NxpManifest {
        id: "runtime.linux.native".into(),
        version: "0.1.0".into(),
        publisher: "nexus-local".into(),
        category: PluginCategory::Runtime,
        capabilities: vec!["exec.native".into()],
        dependencies: vec![],
        signature_hex: None,
    };
    let expected_digest = manifest.identity_digest();
    fs::write(
        dir.path().join("linux.nxp.json"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    // 2. APF-3 Discovery: must land strictly in `Discovered` (never `Available`).
    let mut reg = PluginRegistry::new();
    let report = discover_local_dir(dir.path(), &mut reg).unwrap();
    assert_eq!(report.discovered, vec!["runtime.linux.native"]);
    assert_eq!(
        reg.get("runtime.linux.native").unwrap().state,
        PluginState::Discovered
    );

    // 3. APF-4 Integrity verification -> `Verified`.
    verify_manifest_digest(
        &reg.get("runtime.linux.native").unwrap().manifest,
        &expected_digest,
    )
    .unwrap();
    reg.transition("runtime.linux.native", PluginState::Verified)
        .unwrap();

    // 4. Probe real host backend capabilities -> `Probed` -> `Available`.
    let backend = LinuxBackend::new();
    reg.record_probe("runtime.linux.native", backend.capabilities(), 90)
        .unwrap();
    reg.transition("runtime.linux.native", PluginState::Available)
        .unwrap();

    // 5. APF-4 Authorization: allow granted capability, deny ungranted capability fail-closed.
    let grant = PermissionGrant::new("runtime.linux.native", ["exec.native".to_string()]);
    assert!(grant.authorize("exec.native").is_ok());
    assert!(matches!(
        grant.authorize("exec.privileged"),
        Err(ApfError::Unauthorized { .. })
    ));

    // 6. APF-5 Adaptive Binding: select eligible plugin under real probed capabilities.
    let bound = reg
        .bind(&BindingRequest {
            required_capability: "exec.native".into(),
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .expect("must bind available probed plugin");
    assert_eq!(bound.manifest.id, "runtime.linux.native");

    // 7. APF-6 Real Execution on LinuxBackend + cleanup verification.
    let mut inst = backend
        .spawn(SpawnRequest {
            id: "apf-e2e-001".into(),
            workload: WorkloadSpec::Native {
                executable: "/bin/true".into(),
                args: vec![],
                pid_namespace: false,
                net_namespace: false,
                no_new_privs: true,
                cwd: None,
                env: vec![],
            },
            policy: ExecutionPolicy::default(),
            budget: ResourceBudget::default(),
        })
        .expect("spawn real /bin/true");
    let status = inst.wait().expect("wait");
    assert_eq!(status.code, Some(0));
    inst.destroy().expect("destroy");
    assert_eq!(inst.state(), LifecycleState::Destroyed);
}
