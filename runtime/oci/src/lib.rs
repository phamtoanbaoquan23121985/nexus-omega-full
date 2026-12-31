//! OCI bundle validation (slice 1).
//!
//! Scope honesty: this crate validates an OCI bundle directory
//! (`config.json` + rootfs). It does **not** execute workloads — there is
//! no OCI runtime path yet (no namespaces/rootfs setup/lifecycle). Execution
//! remains NOT IMPLEMENTED until a backend spawns real processes from a
//! validated bundle and passes lifecycle tests.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum OciError {
    #[error("bundle config.json not found in {0}")]
    ConfigMissing(PathBuf),
    #[error("bundle config.json read/parse failed: {0}")]
    ConfigInvalid(String),
    #[error("invalid bundle: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, OciError>;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OciConfig {
    pub oci_version: String,
    pub root: Root,
    #[serde(default)]
    pub process: Option<Process>,
    #[serde(default)]
    pub linux: Option<Linux>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Root {
    pub path: String,
    #[serde(default)]
    pub readonly: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Process {
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Linux {
    #[serde(default)]
    pub namespaces: Vec<Namespace>,
    #[serde(default)]
    pub resources: Option<LinuxResources>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LinuxResources {
    #[serde(default)]
    pub memory: Option<MemoryRes>,
    #[serde(default)]
    pub pids: Option<PidsRes>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MemoryRes {
    #[serde(default)]
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PidsRes {
    #[serde(default)]
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Namespace {
    #[serde(rename = "type")]
    pub typ: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ValidatedBundle {
    pub bundle_dir: PathBuf,
    pub config: OciConfig,
    pub rootfs_path: PathBuf,
    /// Host path for `process.cwd`, guaranteed inside `rootfs_path` when set.
    pub cwd: Option<PathBuf>,
}

const KNOWN_NAMESPACES: &[&str] = &[
    "pid", "network", "mount", "ipc", "uts", "user", "cgroup", "time",
];

/// Map bundle `linux.namespaces` to backend flags.
/// Only `pid` and `network` are wired; every other known namespace type
/// (mount/ipc/uts/user/cgroup/time) is rejected fail-closed instead of
/// being silently ignored — the caller must not believe isolation exists.
pub fn namespace_flags(config: &OciConfig) -> Result<(bool, bool)> {
    let (mut pid, mut net) = (false, false);
    if let Some(linux) = &config.linux {
        for ns in &linux.namespaces {
            match ns.typ.as_str() {
                "pid" => pid = true,
                "network" => net = true,
                other => {
                    return Err(OciError::Invalid(format!(
                        "linux namespace {other} not yet applied by backends (fail-closed)"
                    )));
                }
            }
        }
    }
    Ok((pid, net))
}

/// Load and validate `<bundle>/config.json` plus rootfs existence.
/// Fail-closed: any missing/invalid field is an error, never a default.
pub fn validate_bundle<P: AsRef<Path>>(bundle_dir: P) -> Result<ValidatedBundle> {
    let dir = bundle_dir.as_ref().to_path_buf();
    let config_path = dir.join("config.json");
    if !config_path.is_file() {
        return Err(OciError::ConfigMissing(config_path));
    }
    let text = std::fs::read_to_string(&config_path)
        .map_err(|e| OciError::ConfigInvalid(e.to_string()))?;
    let config: OciConfig =
        serde_json::from_str(&text).map_err(|e| OciError::ConfigInvalid(e.to_string()))?;

    if config.oci_version.trim().is_empty() {
        return Err(OciError::Invalid("ociVersion must not be empty".into()));
    }
    if config.root.path.trim().is_empty() {
        return Err(OciError::Invalid("root.path must not be empty".into()));
    }
    let rootfs = {
        let p = Path::new(&config.root.path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            // OCI: relative root.path is relative to the bundle directory.
            dir.join(p)
        }
    };
    if !rootfs.is_dir() {
        return Err(OciError::Invalid(format!(
            "rootfs directory does not exist: {}",
            rootfs.display()
        )));
    }
    if let Some(proc) = &config.process {
        if proc.args.is_empty() {
            return Err(OciError::Invalid(
                "process.args must not be empty when process is present".into(),
            ));
        }
        if proc.args.iter().any(|a| a.is_empty()) {
            return Err(OciError::Invalid(
                "process.args must not contain empty entries".into(),
            ));
        }
        for entry in &proc.env {
            let valid = entry.contains('\0') == false
                && entry
                    .split_once('=')
                    .map(|(k, _)| !k.is_empty())
                    .unwrap_or(false);
            if !valid {
                return Err(OciError::Invalid(format!(
                    "process.env entry must be KEY=VALUE with non-empty key: {entry:?}"
                )));
            }
        }
    }
    // cwd containment: container-absolute cwd is mapped under rootfs;
    // any `..` that would escape rootfs is rejected (no silent clamp).
    let cwd = match &config.process {
        Some(proc) => match &proc.cwd {
            Some(c) => {
                let mut resolved = rootfs.clone();
                for comp in Path::new(c).components() {
                    use std::path::Component::*;
                    match comp {
                        RootDir | CurDir => {}
                        Normal(part) => resolved.push(part),
                        ParentDir => {
                            if resolved == rootfs {
                                return Err(OciError::Invalid(format!(
                                    "process.cwd escapes rootfs: {c}"
                                )));
                            }
                            resolved.pop();
                        }
                        Prefix(_) => {
                            return Err(OciError::Invalid(format!(
                                "process.cwd has host prefix: {c}"
                            )));
                        }
                    }
                }
                if resolved != rootfs && !resolved.starts_with(&rootfs) {
                    return Err(OciError::Invalid(format!(
                        "process.cwd escapes rootfs: {c}"
                    )));
                }
                Some(resolved)
            }
            None => None,
        },
        None => None,
    };
    if let Some(linux) = &config.linux {
        for ns in &linux.namespaces {
            if !KNOWN_NAMESPACES.contains(&ns.typ.as_str()) {
                return Err(OciError::Invalid(format!(
                    "unknown linux namespace type: {}",
                    ns.typ
                )));
            }
        }
    }
    Ok(ValidatedBundle {
        bundle_dir: dir,
        config,
        rootfs_path: rootfs,
        cwd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_bundle(dir: &Path, config_json: &str, make_rootfs: bool) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("config.json"), config_json).unwrap();
        if make_rootfs {
            fs::create_dir_all(dir.join("rootfs")).unwrap();
        }
    }

    const VALID: &str = r#"{"ociVersion":"1.0.2","root":{"path":"rootfs","readonly":true},"process":{"args":["/bin/sh"],"cwd":"/"},"linux":{"namespaces":[{"type":"pid"},{"type":"network"}]}}"#;

    #[test]
    fn oci_valid_bundle() {
        let td = tempfile::tempdir().unwrap();
        write_bundle(td.path(), VALID, true);
        let b = validate_bundle(td.path()).expect("valid bundle");
        assert_eq!(b.config.oci_version, "1.0.2");
        assert!(b.rootfs_path.is_dir());
    }

    #[test]
    fn oci_missing_config_fails() {
        let td = tempfile::tempdir().unwrap();
        assert!(matches!(
            validate_bundle(td.path()),
            Err(OciError::ConfigMissing(_))
        ));
    }

    #[test]
    fn oci_missing_rootfs_fails() {
        let td = tempfile::tempdir().unwrap();
        write_bundle(td.path(), VALID, false);
        assert!(matches!(
            validate_bundle(td.path()),
            Err(OciError::Invalid(_))
        ));
    }

    #[test]
    fn oci_empty_args_fails() {
        let td = tempfile::tempdir().unwrap();
        let bad = VALID.replace("\"/bin/sh\"", "\"\"");
        write_bundle(td.path(), &bad, true);
        assert!(validate_bundle(td.path()).is_err());
    }

    #[test]
    fn oci_unknown_namespace_fails() {
        let td = tempfile::tempdir().unwrap();
        let bad = VALID.replace("\"network\"", "\"bogusns\"");
        write_bundle(td.path(), &bad, true);
        assert!(validate_bundle(td.path()).is_err());
    }

    #[test]
    fn oci_cwd_inside_rootfs_resolved() {
        let td = tempfile::tempdir().unwrap();
        write_bundle(td.path(), VALID, true);
        fs::create_dir_all(td.path().join("rootfs/app")).unwrap();
        let b = validate_bundle(td.path()).expect("valid");
        let cwd = b.cwd.expect("cwd resolved");
        assert!(cwd.starts_with(&b.rootfs_path), "cwd must be inside rootfs");
    }

    #[test]
    fn oci_cwd_escape_fails() {
        let td = tempfile::tempdir().unwrap();
        let bad = VALID.replace("\"cwd\":\"/\"", "\"cwd\":\"/../../etc\"");
        write_bundle(td.path(), &bad, true);
        assert!(matches!(
            validate_bundle(td.path()),
            Err(OciError::Invalid(_))
        ));
    }

    #[test]
    fn oci_env_bad_format_fails() {
        let td = tempfile::tempdir().unwrap();
        let bad = VALID.replace("\"cwd\":\"/\"", "\"cwd\":\"/\",\"env\":[\"NOEQUALS\"]");
        write_bundle(td.path(), &bad, true);
        assert!(matches!(
            validate_bundle(td.path()),
            Err(OciError::Invalid(_))
        ));
    }

    #[test]
    fn oci_namespace_flags_map_and_reject_unsupported() {
        let td = tempfile::tempdir().unwrap();
        write_bundle(td.path(), VALID, true); // pid + network
        let b = validate_bundle(td.path()).expect("valid");
        assert_eq!(namespace_flags(&b.config).expect("flags"), (true, true));

        let bad = VALID.replace("\"network\"", "\"mount\"");
        write_bundle(td.path(), &bad, true);
        let b2 = validate_bundle(td.path()).expect("known ns validates");
        assert!(matches!(
            namespace_flags(&b2.config),
            Err(OciError::Invalid(_))
        ));
    }

    #[test]
    fn oci_malformed_json_fails() {
        let td = tempfile::tempdir().unwrap();
        write_bundle(td.path(), "{not json", true);
        assert!(matches!(
            validate_bundle(td.path()),
            Err(OciError::ConfigInvalid(_))
        ));
    }
}
