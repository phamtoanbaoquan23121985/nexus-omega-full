//! APF-3 Discovery Engine tests.

use plugin_fabric::discovery::discover_local_dir;
use plugin_fabric::{NxpManifest, PluginCategory, PluginRegistry, PluginState};
use std::fs;

#[test]
fn apf3_discovers_valid_manifest_and_rejects_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let valid = NxpManifest {
        id: "plugin.valid".into(),
        version: "0.2.0".into(),
        publisher: "nexus".into(),
        category: PluginCategory::Runtime,
        capabilities: vec!["runtime.linux".into()],
        dependencies: vec![],
        signature_hex: None,
    };
    fs::write(
        dir.path().join("valid.nxp.json"),
        serde_json::to_string(&valid).unwrap(),
    )
    .unwrap();
    fs::write(dir.path().join("corrupt.nxp.json"), "{not valid json").unwrap();
    fs::write(dir.path().join("ignored.txt"), "hello").unwrap();

    let mut reg = PluginRegistry::new();
    let report = discover_local_dir(dir.path(), &mut reg).unwrap();
    assert_eq!(report.discovered, vec!["plugin.valid"]);
    assert_eq!(report.rejected.len(), 1);
    assert_eq!(
        reg.get("plugin.valid").unwrap().state,
        PluginState::Discovered
    );
}
