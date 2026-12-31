//! CIU Specification v0.1 — Core Types
//!
//! Design rules (Architecture Freeze):
//! - Identity is SHA-256 of Canonical Execution Specification only
//! - name, labels, signature are NOT part of execution identity
//! - Fail-closed isolation policy
//! - Rootless-first

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Top-level CIU document
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ciu {
    pub ciu_version: String, // must be "0.1"
    pub identity: IdentityMeta,
    pub execution: Execution,
    pub isolation: Isolation,
    pub resources: Resources,
    pub filesystem: Filesystem,
    #[serde(default)]
    pub networking: Networking,
    #[serde(default)]
    pub lifecycle: Lifecycle,
    #[serde(default)]
    pub accounting: Accounting,
    #[serde(default)]
    pub integrity: Integrity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compute: Option<ComputeWorkload>,
}

/// Human / metadata identity (NOT included in execution digest)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityMeta {
    /// Optional human-readable name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    /// Optional labels
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,

    /// Optional cryptographic signature of the whole CIU
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
}

/// Everything that affects actual execution behaviour
/// This is the only part used for Identity calculation
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionSpec {
    pub execution: Execution,
    pub isolation: Isolation,
    pub resources: Resources,
    pub filesystem: Filesystem,
    pub networking: Networking,
    pub lifecycle: Lifecycle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compute: Option<ComputeWorkload>,
}

/// Compute workload contract (e.g. TERNIS-24 substrate) — separate from process isolation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ComputeWorkload {
    pub engine: String,
    pub format_version: String,
    pub model_digest: String,
    pub encoding: ComputeEncoding,
    pub backend: ComputeBackend,
    pub scale_format: String,
    pub max_memory: u64,
    pub deterministic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ComputeEncoding {
    Compact,
    Native,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ComputeBackend {
    Auto,
    Scalar,
    Avx2,
    Neon,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Execution {
    pub r#type: ExecutionType,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_workdir")]
    pub working_dir: String,
    pub user: User,
    #[serde(default)]
    pub terminal: bool,
}

fn default_workdir() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionType {
    Native,
    Oci,
    Microvm,
    Agent,
    Gpu,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub uid: u32,
    pub gid: u32,
    #[serde(default)]
    pub additional_gids: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Isolation {
    pub namespaces: Namespaces,
    pub seccomp: Seccomp,
    #[serde(default)]
    pub landlock: Landlock,
    pub capabilities: Capabilities,
    #[serde(default = "default_true")]
    pub no_new_privileges: bool,
    #[serde(default)]
    pub masked_paths: Vec<String>,
    #[serde(default)]
    pub readonly_paths: Vec<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Namespaces {
    #[serde(default = "default_true")]
    pub pid: bool,
    #[serde(default = "default_true")]
    pub mount: bool,
    #[serde(default = "default_true")]
    pub uts: bool,
    #[serde(default = "default_true")]
    pub ipc: bool,
    #[serde(default = "default_true")]
    pub user: bool,
    #[serde(default = "default_true")]
    pub cgroup: bool,
    #[serde(default = "default_net")]
    pub net: NetNamespace,
}

fn default_net() -> NetNamespace {
    NetNamespace::None
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NetNamespace {
    True, // isolated network namespace
    Host,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seccomp {
    pub profile: SeccompProfile,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_profile: Option<String>, // content-id or path
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SeccompProfile {
    Default,
    Strict,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Landlock {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub rules: Vec<LandlockRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LandlockRule {
    pub path: String,
    pub access: Vec<String>, // "read", "write", "execute", ...
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    #[serde(default)]
    pub bounding: Vec<String>,
    #[serde(default)]
    pub effective: Vec<String>,
    #[serde(default)]
    pub permitted: Vec<String>,
    #[serde(default)]
    pub inheritable: Vec<String>,
    #[serde(default)]
    pub ambient: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    #[serde(default)]
    pub cpu: CpuResources,
    #[serde(default)]
    pub memory: MemoryResources,
    #[serde(default)]
    pub io: IoResources,
    #[serde(default)]
    pub gpu: GpuResources,
    #[serde(default)]
    pub pids: PidsResources,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CpuResources {
    pub shares: Option<u64>,
    pub quota: Option<i64>,
    pub period: Option<u64>,
    pub cpus: Option<String>,
    pub mems: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MemoryResources {
    pub limit: Option<u64>,
    pub swap: Option<u64>,
    pub reservation: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IoResources {
    pub weight: Option<u16>,
    #[serde(default)]
    pub throttle: Vec<IoThrottle>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IoThrottle {
    pub major: u32,
    pub minor: u32,
    pub read_bps: Option<u64>,
    pub write_bps: Option<u64>,
    pub read_iops: Option<u64>,
    pub write_iops: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GpuResources {
    #[serde(default)]
    pub devices: Vec<String>,
    pub memory: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PidsResources {
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filesystem {
    pub root: Rootfs,
    #[serde(default)]
    pub mounts: Vec<Mount>,
    #[serde(default)]
    pub overlays: Vec<Overlay>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rootfs {
    pub r#type: RootfsType,
    /// Content-addressed ID or path depending on type
    pub content_id: String,
    #[serde(default = "default_true")]
    pub readonly: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RootfsType {
    ContentGraph,
    OciLayers,
    Bind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mount {
    pub source: String,
    pub destination: String,
    pub r#type: String,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overlay {
    pub lower: Vec<String>,
    pub upper: String,
    pub work: String,
    pub destination: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Networking {
    #[serde(default = "default_net_mode")]
    pub mode: NetworkMode,
    #[serde(default)]
    pub interfaces: Vec<String>,
    #[serde(default)]
    pub dns: BTreeMap<String, String>,
    #[serde(default)]
    pub hosts: BTreeMap<String, String>,
}

fn default_net_mode() -> NetworkMode {
    NetworkMode::None
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum NetworkMode {
    #[default]
    None,
    Host,
    Cni,
    Isolated,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Lifecycle {
    pub timeout: Option<u64>, // seconds
    #[serde(default = "default_restart")]
    pub restart_policy: RestartPolicy,
    #[serde(default)]
    pub pre_start: Vec<String>,
    #[serde(default)]
    pub post_stop: Vec<String>,
}

fn default_restart() -> RestartPolicy {
    RestartPolicy::Never
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RestartPolicy {
    #[default]
    Never,
    OnFailure,
    Always,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Accounting {
    #[serde(default = "default_true")]
    pub collect_cpu: bool,
    #[serde(default = "default_true")]
    pub collect_memory: bool,
    #[serde(default = "default_true")]
    pub collect_io: bool,
    #[serde(default)]
    pub collect_network: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Integrity {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    #[serde(default)]
    pub expected_kernel_features: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_kernel_version: Option<String>,
}
