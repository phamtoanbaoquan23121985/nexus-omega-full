//! APF-3: Local Plugin Directory Discovery Engine.
//!
//! Scans an authorized local directory for `*.nxp.json` manifests, validates each
//! manifest, and registers it as `PluginState::Discovered` (never `Verified` or
//! `Available` without explicit verification and probing).

use crate::{ApfError, NxpManifest, PluginRegistry, PluginState, Result};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct DiscoveryReport {
    pub discovered: Vec<String>,
    pub rejected: Vec<(PathBuf, String)>,
}

/// Scan `dir` (non-recursive) for `*.nxp.json` files and register valid manifests
/// into `registry` in the `Discovered` state.
pub fn discover_local_dir(dir: &Path, registry: &mut PluginRegistry) -> Result<DiscoveryReport> {
    let entries = fs::read_dir(dir)
        .map_err(|e| ApfError::InvalidManifest(format!("read_dir {}: {e}", dir.display())))?;
    let mut report = DiscoveryReport::default();

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                report.rejected.push((dir.to_path_buf(), e.to_string()));
                continue;
            }
        };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_nxp = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".nxp.json"));
        if !is_nxp {
            continue;
        }

        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                report.rejected.push((path, e.to_string()));
                continue;
            }
        };
        let manifest: NxpManifest = match serde_json::from_str(&raw) {
            Ok(m) => m,
            Err(e) => {
                report.rejected.push((path, format!("invalid JSON: {e}")));
                continue;
            }
        };
        let id = manifest.id.clone();
        if let Err(e) = registry.register_declared(manifest) {
            report.rejected.push((path, e.to_string()));
            continue;
        }
        if let Err(e) = registry.transition(&id, PluginState::Discovered) {
            report.rejected.push((path, e.to_string()));
            continue;
        }
        report.discovered.push(id);
    }

    Ok(report)
}
