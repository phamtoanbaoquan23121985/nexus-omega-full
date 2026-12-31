use crate::core::error::Result;
use crate::core::resource::ResourceAccounting;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InstanceId(pub String);

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LifecycleState {
    Created,
    Validated,
    Reserved,
    Running,
    Stopped,
    Failed,
    Recovering,
    Destroyed,
}

impl fmt::Display for LifecycleState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitStatus {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

/// Universal execution unit covering Native processes, TERNIS-24 workloads,
/// and future WASM / MicroVM / GPU / Distributed backends.
pub trait ExecutionInstance: Send {
    fn id(&self) -> &InstanceId;
    fn state(&self) -> LifecycleState;
    fn wait(&mut self) -> Result<ExitStatus>;
    fn terminate(&mut self) -> Result<()>;
    fn kill(&mut self) -> Result<()>;
    fn accounting(&self) -> ResourceAccounting;
    fn destroy(&mut self) -> Result<()>;
}
