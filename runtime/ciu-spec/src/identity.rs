//! CIU Identity Calculation
//!
//! Identity = SHA-256 of Canonical Execution Specification
//! (name, labels, signature are deliberately excluded)

use crate::canonical::canonical_execution_bytes;
use crate::error::Result;
use crate::schema::Ciu;
use sha2::{Digest, Sha256};

/// Compute the content-addressed identity of a CIU.
/// Format: "sha256:<hex>"
pub fn compute_identity(ciu: &Ciu) -> Result<String> {
    let canonical = canonical_execution_bytes(ciu)?;
    let mut hasher = Sha256::new();
    hasher.update(&canonical);
    let digest = hasher.finalize();
    Ok(format!("sha256:{}", hex::encode(digest)))
}

/// Verify that a claimed identity matches the CIU content
pub fn verify_identity(ciu: &Ciu, claimed: &str) -> Result<bool> {
    let actual = compute_identity(ciu)?;
    Ok(actual == claimed)
}

/// Compute identity and return both the digest and the canonical bytes (useful for debugging)
pub fn compute_identity_with_bytes(ciu: &Ciu) -> Result<(String, Vec<u8>)> {
    let canonical = canonical_execution_bytes(ciu)?;
    let mut hasher = Sha256::new();
    hasher.update(&canonical);
    let digest = hasher.finalize();
    let id = format!("sha256:{}", hex::encode(digest));
    Ok((id, canonical))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::*;

    fn minimal_ciu() -> Ciu {
        Ciu {
            ciu_version: "0.1".into(),
            identity: IdentityMeta {
                name: Some("test".into()),
                labels: Default::default(),
                signature: None,
            },
            execution: Execution {
                r#type: ExecutionType::Native,
                executable: "/bin/true".into(),
                args: vec![],
                env: Default::default(),
                working_dir: "/".into(),
                user: User {
                    uid: 0,
                    gid: 0,
                    additional_gids: vec![],
                },
                terminal: false,
            },
            isolation: Isolation {
                namespaces: Namespaces {
                    pid: true,
                    mount: true,
                    uts: true,
                    ipc: true,
                    user: true,
                    cgroup: true,
                    net: NetNamespace::None,
                },
                seccomp: Seccomp {
                    profile: SeccompProfile::Default,
                    custom_profile: None,
                },
                landlock: Default::default(),
                capabilities: Capabilities {
                    bounding: vec![],
                    effective: vec![],
                    permitted: vec![],
                    inheritable: vec![],
                    ambient: vec![],
                },
                no_new_privileges: true,
                masked_paths: vec![],
                readonly_paths: vec![],
            },
            resources: Default::default(),
            filesystem: Filesystem {
                root: Rootfs {
                    r#type: RootfsType::Bind,
                    content_id: "/".into(),
                    readonly: true,
                },
                mounts: vec![],
                overlays: vec![],
            },
            networking: Default::default(),
            lifecycle: Default::default(),
            accounting: Default::default(),
            integrity: Default::default(),
            compute: None,
        }
    }

    #[test]
    fn identity_is_deterministic() {
        let ciu = minimal_ciu();
        let id1 = compute_identity(&ciu).unwrap();
        let id2 = compute_identity(&ciu).unwrap();
        assert_eq!(id1, id2);
        assert!(id1.starts_with("sha256:"));
    }

    #[test]
    fn name_does_not_affect_identity() {
        let mut ciu1 = minimal_ciu();
        let mut ciu2 = minimal_ciu();
        ciu1.identity.name = Some("name-a".into());
        ciu2.identity.name = Some("name-b".into());
        assert_eq!(
            compute_identity(&ciu1).unwrap(),
            compute_identity(&ciu2).unwrap()
        );
    }

    #[test]
    fn compute_contract_affects_identity() {
        let mut ciu1 = minimal_ciu();
        ciu1.compute = Some(ComputeWorkload {
            engine: "ternis24".into(),
            format_version: "0.1".into(),
            model_digest: "sha256:aaaa".into(),
            encoding: ComputeEncoding::Compact,
            backend: ComputeBackend::Scalar,
            scale_format: "per-channel-f32".into(),
            max_memory: 1024 * 1024,
            deterministic: true,
        });
        let mut ciu2 = ciu1.clone();
        ciu2.compute.as_mut().unwrap().model_digest = "sha256:bbbb".into();
        assert_ne!(
            compute_identity(&ciu1).unwrap(),
            compute_identity(&ciu2).unwrap(),
            "model_digest must affect CIU identity"
        );

        let mut ciu3 = ciu1.clone();
        ciu3.compute.as_mut().unwrap().encoding = ComputeEncoding::Native;
        assert_ne!(
            compute_identity(&ciu1).unwrap(),
            compute_identity(&ciu3).unwrap(),
            "encoding must affect CIU identity"
        );
    }
}
