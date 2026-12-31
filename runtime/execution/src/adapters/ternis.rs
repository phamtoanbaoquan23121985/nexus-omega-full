//! TERNIS-24 Compute Substrate adapter implementing `ExecutionInstance`.
//! Scalar-only in Phase N4; SIMD/GPU remain fail-closed inside `ternis-adapter`.

use crate::core::{
    ExecutionError, ExecutionInstance, ExitStatus, InstanceId, LifecycleState, ResourceAccounting,
    Result,
};
use ciu_spec::schema::Ciu;
use ternis_adapter::{execute_scalar, ExecutionReceipt};

struct PendingTernisWorkload {
    ciu: Box<Ciu>,
    model_bytes: Vec<u8>,
    num_groups: usize,
    activations: Vec<i32>,
    scale: f32,
}

pub struct TernisInstance {
    id: InstanceId,
    state: LifecycleState,
    receipt: Option<ExecutionReceipt>,
    accounting: ResourceAccounting,
    pending: Option<PendingTernisWorkload>,
}

impl TernisInstance {
    pub fn new(
        id: InstanceId,
        ciu: Box<Ciu>,
        model_bytes: Vec<u8>,
        num_groups: usize,
        activations: Vec<i32>,
        scale: f32,
    ) -> Self {
        Self {
            id,
            state: LifecycleState::Running,
            receipt: None,
            accounting: ResourceAccounting::default(),
            pending: Some(PendingTernisWorkload {
                ciu,
                model_bytes,
                num_groups,
                activations,
                scale,
            }),
        }
    }

    pub fn receipt(&self) -> Option<&ExecutionReceipt> {
        self.receipt.as_ref()
    }
}

impl ExecutionInstance for TernisInstance {
    fn id(&self) -> &InstanceId {
        &self.id
    }

    fn state(&self) -> LifecycleState {
        self.state
    }

    fn wait(&mut self) -> Result<ExitStatus> {
        if let Some(p) = self.pending.take() {
            match execute_scalar(
                &p.ciu,
                &p.model_bytes,
                p.num_groups,
                &p.activations,
                p.scale,
            ) {
                Ok(receipt) => {
                    self.accounting = ResourceAccounting {
                        peak_memory_bytes: receipt.memory_breakdown.total_bytes(),
                        cpu_time_us: receipt.elapsed_us,
                        elapsed_us: receipt.elapsed_us,
                    };
                    self.receipt = Some(receipt);
                    self.state = LifecycleState::Stopped;
                    Ok(ExitStatus {
                        code: Some(0),
                        signal: None,
                    })
                }
                Err(e) => {
                    self.state = LifecycleState::Failed;
                    Err(ExecutionError::TernisError(e.to_string()))
                }
            }
        } else {
            Ok(ExitStatus {
                code: Some(if self.state == LifecycleState::Stopped {
                    0
                } else {
                    1
                }),
                signal: None,
            })
        }
    }

    fn terminate(&mut self) -> Result<()> {
        self.pending = None;
        self.state = LifecycleState::Stopped;
        Ok(())
    }

    fn kill(&mut self) -> Result<()> {
        self.terminate()
    }

    fn accounting(&self) -> ResourceAccounting {
        self.accounting
    }

    fn destroy(&mut self) -> Result<()> {
        self.pending = None;
        self.state = LifecycleState::Destroyed;
        Ok(())
    }
}
