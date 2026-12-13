//! OS integration contract.
//!
//! Adapter crates (`valueos-openeuler`, `valueos-openharmony`, ...) implement
//! these traits to plug ValueOS into a target kernel. Adapters must never
//! redefine scoring: the value formula, ONNX model, and priority semantics
//! live only in `valueos-core` / `valueos-model`.
//!
//! Split of responsibility:
//! - **In-kernel**: policy execution (priority, time slice, preemption).
//! - **Userspace**: ONNX inference and training; adapters refresh in-kernel
//!   score tables periodically via [`ScheduleBackend::refresh_scores`].

use crate::types::{ScheduleDecision, TaskContext};

/// Task identifier shared by sampling and scheduling decisions.
///
/// Matches [`TaskContext::task_id`] and [`ScheduleDecision::task_id`].
pub type TaskId = String;

/// Errors surfaced by OS integration points.
#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    /// Sampling live task state from the OS failed.
    #[error("failed to sample tasks from the OS: {0}")]
    Sample(String),

    /// Applying a schedule decision to the OS failed.
    #[error("failed to apply schedule decision: {0}")]
    Apply(String),

    /// Pushing precomputed scores into the kernel failed.
    #[error("failed to refresh in-kernel scores: {0}")]
    RefreshScores(String),

    /// The backend cannot run in the current environment.
    #[error("backend unavailable: {0}")]
    Unavailable(String),
}

/// Collects live task state from the target OS into core types.
///
/// Implementations read whatever the OS exposes (eBPF probes, `/proc`,
/// Ability/QoS records, ...) and normalize into [`TaskContext`].
pub trait TaskSource: Send {
    /// Sample the tasks currently relevant for scheduling.
    ///
    /// Returning an empty vector means there is nothing to schedule this tick.
    /// This is a system boundary, so failures are reported rather than panicking.
    fn sample(&mut self) -> Result<Vec<TaskContext>, BackendError>;
}

/// Applies core scheduling decisions to the target OS.
///
/// Implementations translate a [`ScheduleDecision`] into the OS's own
/// scheduling action (sched_ext dispatch, sched-class patch, OHOS hook, ...).
pub trait ScheduleBackend: Send {
    /// Apply a single scheduling decision.
    fn apply(&mut self, decision: &ScheduleDecision) -> Result<(), BackendError>;

    /// Refresh precomputed scores the kernel-side policy consults.
    ///
    /// Used to keep inference in userspace while policy runs in kernel:
    /// `(task_id, score)` pairs are written into a score table (e.g. BPF map)
    /// that the in-kernel policy reads on each scheduling point.
    fn refresh_scores(&mut self, scores: &[(TaskId, f64)]) -> Result<(), BackendError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Priority, ValueVector};
    use std::collections::HashMap;

    struct EmptySource;

    impl TaskSource for EmptySource {
        fn sample(&mut self) -> Result<Vec<TaskContext>, BackendError> {
            Ok(Vec::new())
        }
    }

    struct RecordingBackend {
        applied: usize,
        scores: Vec<(TaskId, f64)>,
    }

    impl RecordingBackend {
        fn new() -> Self {
            Self {
                applied: 0,
                scores: Vec::new(),
            }
        }
    }

    impl ScheduleBackend for RecordingBackend {
        fn apply(&mut self, _decision: &ScheduleDecision) -> Result<(), BackendError> {
            self.applied += 1;
            Ok(())
        }

        fn refresh_scores(&mut self, scores: &[(TaskId, f64)]) -> Result<(), BackendError> {
            self.scores.extend_from_slice(scores);
            Ok(())
        }
    }

    fn sample_decision() -> ScheduleDecision {
        ScheduleDecision {
            task_id: "t-1".into(),
            priority: Priority::High,
            density: 0.7,
            value_vector: ValueVector::new(),
            time_slice_ms: Some(15),
            cpu_affinity: None,
        }
    }

    #[test]
    fn task_source_is_object_safe() {
        let mut source: Box<dyn TaskSource> = Box::new(EmptySource);
        assert!(source.sample().unwrap().is_empty());
    }

    #[test]
    fn schedule_backend_is_object_safe() {
        let mut backend: Box<dyn ScheduleBackend> = Box::new(RecordingBackend::new());
        backend.apply(&sample_decision()).unwrap();
        backend
            .refresh_scores(&[(TaskId::from("t-1"), 0.7)])
            .unwrap();
    }

    #[test]
    fn backend_error_display() {
        let err = BackendError::Apply("no such task".into());
        assert!(err.to_string().contains("no such task"));
    }

    #[test]
    fn task_id_matches_context_and_decision() {
        let ctx = TaskContext {
            task_id: TaskId::from("t-42"),
            task_type: "user".into(),
            pid: 42,
            ppid: 1,
            command: "demo".into(),
            cpu_usage: 0.1,
            memory_usage: 0.1,
            io_wait: 0.0,
            runtime: 1.0,
            user_id: None,
            features: HashMap::new(),
        };
        let mut decision = sample_decision();
        decision.task_id = ctx.task_id.clone();
        assert_eq!(ctx.task_id, decision.task_id);
    }
}
