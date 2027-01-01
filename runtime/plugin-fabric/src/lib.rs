//! NEXUS Ω Adaptive Plugin Fabric (APF) — Stages APF-1 (NXP Contract),
//! APF-2 (Plugin Registry), and APF-5 (Adaptive Binding).
//!
//! Core invariants:
//! - `DECLARED` MUST NOT be treated as `VERIFIED` or `PROBED`.
//! - `QUARANTINED` and `REVOKED` plugins are never eligible for binding.
//! - Adaptive binding fails closed if no eligible plugin satisfies policy and capabilities.

pub mod discovery;
pub mod resolver;
pub mod trust;

use execution::core::{
    hellgate_evaluate, validate_policy, BackendCapabilities, ExecutionPolicy, HellgateProfile,
    ResourceBudget,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use thiserror::Error;

/// Reserved capabilities that no plugin may ever declare or request.
const FORBIDDEN_CAPABILITIES: &[&str] = &[
    "hellgate.bypass",
    "policy.mutate",
    "policy.override",
    "core.policy.write",
];

#[derive(Error, Debug)]
pub enum ApfError {
    #[error("plugin not found: {0}")]
    NotFound(String),

    #[error("duplicate plugin registration: {0}")]
    Duplicate(String),

    #[error("illegal plugin state transition from {from:?} to {to:?}")]
    IllegalTransition { from: PluginState, to: PluginState },

    #[error("no eligible plugin satisfies capability '{capability}' and policy (fail-closed)")]
    NoEligiblePlugin { capability: String },

    #[error("plugin manifest validation failed: {0}")]
    InvalidManifest(String),

    #[error("plugin '{plugin_id}' is not authorized for capability '{capability}'")]
    Unauthorized {
        plugin_id: String,
        capability: String,
    },

    #[error("plugin '{plugin_id}' is missing required dependency '{dependency}'")]
    MissingDependency {
        plugin_id: String,
        dependency: String,
    },

    #[error("cyclic plugin dependency detected: {}", cycle.join(" -> "))]
    CyclicDependency { cycle: Vec<String> },

    #[error("plugin '{plugin_id}' declared forbidden reserved capability '{capability}'")]
    ForbiddenCapability {
        plugin_id: String,
        capability: String,
    },

    #[error("HELLGATE denied plugin '{plugin_id}': {reason}")]
    HellgateDenied { plugin_id: String, reason: String },
}

pub type Result<T> = std::result::Result<T, ApfError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginState {
    Declared,
    Discovered,
    Verified,
    Probed,
    Available,
    Quarantined,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginCategory {
    Compute,
    Runtime,
    Infrastructure,
    Security,
    Ai,
    Storage,
    Network,
    Developer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NxpManifest {
    pub id: String,
    pub version: String,
    pub publisher: String,
    pub category: PluginCategory,
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<String>,
    pub signature_hex: Option<String>,
}

impl NxpManifest {
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty() {
            return Err(ApfError::InvalidManifest("id must not be empty".into()));
        }
        if self.version.trim().is_empty() {
            return Err(ApfError::InvalidManifest(
                "version must not be empty".into(),
            ));
        }
        if self.capabilities.is_empty() {
            return Err(ApfError::InvalidManifest(
                "capabilities must not be empty".into(),
            ));
        }
        for cap in &self.capabilities {
            if FORBIDDEN_CAPABILITIES.contains(&cap.as_str()) {
                return Err(ApfError::ForbiddenCapability {
                    plugin_id: self.id.clone(),
                    capability: cap.clone(),
                });
            }
        }
        Ok(())
    }

    /// Canonical SHA-256 identity digest for the plugin manifest.
    pub fn identity_digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.id.as_bytes());
        h.update(b"|");
        h.update(self.version.as_bytes());
        h.update(b"|");
        h.update(self.publisher.as_bytes());
        h.update(b"|");
        h.update(format!("{:?}", self.category).as_bytes());
        for cap in &self.capabilities {
            h.update(b"|");
            h.update(cap.as_bytes());
        }
        if !self.dependencies.is_empty() {
            h.update(b"|deps:");
            let mut sorted_deps: Vec<&String> = self.dependencies.iter().collect();
            sorted_deps.sort();
            for dep in sorted_deps {
                h.update(b"|");
                h.update(dep.as_bytes());
            }
        }
        hex::encode(h.finalize())
    }
}

#[derive(Debug, Clone)]
pub struct PluginRecord {
    pub manifest: NxpManifest,
    pub state: PluginState,
    pub probed_capabilities: Option<BackendCapabilities>,
    pub trust_score: u8,
    pub quarantine_reason: Option<String>,
    pub failure_count: u32,
}

/// Binding request evaluated by Adaptive Binding (APF-5).
#[derive(Debug, Clone)]
pub struct BindingRequest {
    pub required_capability: String,
    pub policy: ExecutionPolicy,
    pub budget: ResourceBudget,
}

/// APF-2: Plugin Registry enforcing strict state transitions and fail-closed binding.
#[derive(Default)]
pub struct PluginRegistry {
    plugins: BTreeMap<String, PluginRecord>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_declared(&mut self, manifest: NxpManifest) -> Result<()> {
        manifest.validate()?;
        if self.plugins.contains_key(&manifest.id) {
            return Err(ApfError::Duplicate(manifest.id));
        }
        let id = manifest.id.clone();
        self.plugins.insert(
            id,
            PluginRecord {
                manifest,
                state: PluginState::Declared,
                probed_capabilities: None,
                trust_score: 0,
                quarantine_reason: None,
                failure_count: 0,
            },
        );
        Ok(())
    }

    pub fn transition(&mut self, id: &str, to: PluginState) -> Result<()> {
        let rec = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| ApfError::NotFound(id.into()))?;
        let legal = matches!(
            (rec.state, to),
            (PluginState::Declared, PluginState::Discovered)
                | (PluginState::Discovered, PluginState::Verified)
                | (PluginState::Verified, PluginState::Probed)
                | (PluginState::Probed, PluginState::Available)
                | (_, PluginState::Quarantined)
                | (_, PluginState::Revoked)
        ) && rec.state != PluginState::Revoked;
        if !legal {
            return Err(ApfError::IllegalTransition {
                from: rec.state,
                to,
            });
        }
        rec.state = to;
        Ok(())
    }

    pub fn record_probe(
        &mut self,
        id: &str,
        caps: BackendCapabilities,
        trust_score: u8,
    ) -> Result<()> {
        let rec = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| ApfError::NotFound(id.into()))?;
        if rec.state != PluginState::Verified && rec.state != PluginState::Probed {
            return Err(ApfError::IllegalTransition {
                from: rec.state,
                to: PluginState::Probed,
            });
        }
        rec.probed_capabilities = Some(caps);
        rec.trust_score = trust_score;
        rec.state = PluginState::Probed;
        Ok(())
    }

    /// Automatically quarantine a plugin after a probe failure and cascade
    /// quarantine to any dependent `Available` plugins. `Revoked` remains terminal.
    pub fn record_probe_failure(&mut self, id: &str, reason: impl Into<String>) -> Result<()> {
        self.quarantine_with_cascade(id, format!("probe failure: {}", reason.into()))
    }

    /// Automatically quarantine a plugin after an execution failure and cascade
    /// quarantine to any dependent `Available` plugins. `Revoked` remains terminal.
    pub fn record_execution_failure(&mut self, id: &str, reason: impl Into<String>) -> Result<()> {
        self.quarantine_with_cascade(id, format!("execution failure: {}", reason.into()))
    }

    fn quarantine_with_cascade(&mut self, id: &str, reason: String) -> Result<()> {
        let rec = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| ApfError::NotFound(id.into()))?;
        if rec.state == PluginState::Revoked {
            return Err(ApfError::IllegalTransition {
                from: PluginState::Revoked,
                to: PluginState::Quarantined,
            });
        }
        rec.failure_count = rec.failure_count.saturating_add(1);
        rec.quarantine_reason = Some(reason.clone());
        rec.state = PluginState::Quarantined;

        let dependents = resolver::dependents_of(self, id);
        for dep_id in dependents {
            if let Some(dep_rec) = self.plugins.get_mut(&dep_id) {
                if dep_rec.state == PluginState::Available {
                    dep_rec.state = PluginState::Quarantined;
                    dep_rec.quarantine_reason = Some(format!(
                        "cascaded quarantine: dependency '{id}' quarantined ({reason})"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Explicitly recover a `Quarantined` plugin back to `Verified`, clearing its
    /// quarantine reason and requiring a fresh probe before becoming `Available` again.
    /// `Revoked` plugins remain strictly terminal.
    pub fn recover_from_quarantine(&mut self, id: &str) -> Result<()> {
        let rec = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| ApfError::NotFound(id.into()))?;
        if rec.state != PluginState::Quarantined {
            return Err(ApfError::IllegalTransition {
                from: rec.state,
                to: PluginState::Verified,
            });
        }
        rec.state = PluginState::Verified;
        rec.quarantine_reason = None;
        rec.probed_capabilities = None;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&PluginRecord> {
        self.plugins.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &PluginRecord)> {
        self.plugins.iter()
    }

    /// APF-5: Select the highest-trust `Available` plugin whose *probed* capabilities
    /// satisfy the requested capability, policy, HELLGATE profile, and resource budget.
    /// Fails closed otherwise.
    pub fn bind(&self, req: &BindingRequest) -> Result<&PluginRecord> {
        let hellgate_profile = HellgateProfile::for_tier(req.policy.tier);
        self.plugins
            .values()
            .filter(|rec| rec.state == PluginState::Available)
            .filter(|rec| {
                rec.manifest
                    .capabilities
                    .iter()
                    .any(|c| c == &req.required_capability)
            })
            .filter(|rec| {
                let Some(ref caps) = rec.probed_capabilities else {
                    return false;
                };
                validate_policy(caps, &req.policy, &req.budget).is_ok()
                    && hellgate_evaluate(&hellgate_profile, caps).is_ok()
            })
            .max_by_key(|rec| rec.trust_score)
            .ok_or_else(|| ApfError::NoEligiblePlugin {
                capability: req.required_capability.clone(),
            })
    }
}
