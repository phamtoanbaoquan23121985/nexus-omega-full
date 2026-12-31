use crate::core::error::{ExecutionError, Result};
use crate::core::instance::{ExecutionInstance, ExitStatus, InstanceId, LifecycleState};
use crate::core::resource::ResourceAccounting;
use std::sync::Mutex;

/// Thread-safe Lifecycle Manager enforcing atomic state transitions,
/// idempotent `terminate()` / `destroy()`, and Security Invariant #6:
/// if `instance.destroy()` fails, the state becomes `Failed` (never `Destroyed`).
pub struct LifecycleManager {
    inner: Mutex<(LifecycleState, Box<dyn ExecutionInstance>)>,
}

impl LifecycleManager {
    pub fn new(instance: Box<dyn ExecutionInstance>) -> Self {
        let initial = instance.state();
        Self {
            inner: Mutex::new((initial, instance)),
        }
    }

    pub fn id(&self) -> InstanceId {
        let guard = self.inner.lock().unwrap();
        guard.1.id().clone()
    }

    pub fn state(&self) -> LifecycleState {
        let guard = self.inner.lock().unwrap();
        guard.0
    }

    pub fn accounting(&self) -> ResourceAccounting {
        let guard = self.inner.lock().unwrap();
        guard.1.accounting()
    }

    pub fn wait(&self) -> Result<ExitStatus> {
        let mut guard = self.inner.lock().unwrap();
        match guard.1.wait() {
            Ok(status) => {
                guard.0 = if status.code == Some(0) {
                    LifecycleState::Stopped
                } else {
                    LifecycleState::Failed
                };
                Ok(status)
            }
            Err(e) => {
                guard.0 = LifecycleState::Failed;
                Err(e)
            }
        }
    }

    /// Idempotent terminate: calling on `Stopped` or `Destroyed` is a no-op.
    pub fn terminate(&self) -> Result<()> {
        let mut guard = self.inner.lock().unwrap();
        if matches!(guard.0, LifecycleState::Stopped | LifecycleState::Destroyed) {
            return Ok(());
        }
        guard.1.terminate()?;
        guard.0 = LifecycleState::Stopped;
        Ok(())
    }

    /// Idempotent destroy with Security Invariant #6:
    /// failure transitions to `Failed`, NEVER `Destroyed`.
    pub fn destroy(&self) -> Result<()> {
        let mut guard = self.inner.lock().unwrap();
        if guard.0 == LifecycleState::Destroyed {
            return Ok(());
        }
        match guard.1.destroy() {
            Ok(()) => {
                guard.0 = LifecycleState::Destroyed;
                Ok(())
            }
            Err(e) => {
                guard.0 = LifecycleState::Failed;
                Err(ExecutionError::CleanupFailed(e.to_string()))
            }
        }
    }

    /// Attempt recovery from `Failed` back to `Stopped` or remain `Failed`.
    pub fn recover(&self) -> Result<LifecycleState> {
        let mut guard = self.inner.lock().unwrap();
        if guard.0 != LifecycleState::Failed {
            return Err(ExecutionError::InvalidTransition {
                from: guard.0.to_string(),
                to: LifecycleState::Recovering.to_string(),
            });
        }
        guard.0 = LifecycleState::Recovering;
        match guard.1.terminate() {
            Ok(()) => {
                guard.0 = LifecycleState::Stopped;
                Ok(LifecycleState::Stopped)
            }
            Err(e) => {
                guard.0 = LifecycleState::Failed;
                Err(e)
            }
        }
    }
}
