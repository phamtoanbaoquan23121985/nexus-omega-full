use crate::core::capability::BackendCapabilities;
use crate::core::error::Result;
use crate::core::instance::ExecutionInstance;
use crate::core::policy::ExecutionPolicy;
use crate::core::resource::ResourceBudget;
use ciu_spec::schema::Ciu;

pub enum WorkloadSpec {
    Native {
        executable: String,
        args: Vec<String>,
        pid_namespace: bool,
        net_namespace: bool,
        no_new_privs: bool,
        /// Host working directory for the child; `None` inherits backend default.
        cwd: Option<std::path::PathBuf>,
        /// Extra `KEY=VALUE` environment entries layered over the backend's
        /// minimal environment (never replaces backend security defaults).
        env: Vec<String>,
    },
    TernisScalar {
        ciu: Box<Ciu>,
        model_bytes: Vec<u8>,
        num_groups: usize,
        activations: Vec<i32>,
        scale: f32,
    },
}

pub struct SpawnRequest {
    pub id: String,
    pub workload: WorkloadSpec,
    pub budget: ResourceBudget,
    pub policy: ExecutionPolicy,
}

/// Platform Backend contract implemented by LinuxBackend and future Windows/macOS/MicroVM backends.
pub trait PlatformBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn capabilities(&self) -> BackendCapabilities;
    fn validate(&self, req: &SpawnRequest) -> Result<()>;
    fn spawn(&self, req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>>;
}
