//! Ordered, monotonic execution event recording (OS-agnostic).

use crate::core::instance::InstanceId;
use serde::{Deserialize, Serialize};

/// Category of an execution event.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventKind {
    Created,
    Validating,
    Preparing,
    Starting,
    Running,
    Terminating,
    Stopping,
    Destroying,
    Destroyed,
    Failed,
    PolicyEvaluated,
    ResourceUpdated,
    SecurityEvent,
    CleanupCompleted,
    CleanupFailed,
}

/// A single ordered event associated with an execution instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionEvent {
    pub sequence: u64,
    pub timestamp_unix_ms: u64,
    pub instance_id: InstanceId,
    pub kind: EventKind,
    pub message: String,
}

/// In-memory append-only event recorder assigning monotonic sequence numbers.
#[derive(Debug, Clone, Default)]
pub struct EventLog {
    next_seq: u64,
    events: Vec<ExecutionEvent>,
}

impl EventLog {
    pub fn new() -> Self {
        Self {
            next_seq: 1,
            events: Vec::new(),
        }
    }

    /// Records a new event with the next monotonic sequence number.
    pub fn record(
        &mut self,
        instance_id: InstanceId,
        kind: EventKind,
        timestamp_unix_ms: u64,
        message: impl Into<String>,
    ) -> &ExecutionEvent {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.events.push(ExecutionEvent {
            sequence: seq,
            timestamp_unix_ms,
            instance_id,
            kind,
            message: message.into(),
        });
        self.events.last().expect("event was just pushed")
    }

    pub fn events(&self) -> &[ExecutionEvent] {
        &self.events
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}
