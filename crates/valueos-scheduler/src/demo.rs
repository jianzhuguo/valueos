//! Demo adapters for CLI and off-device development.
//!
//! Real deployments plug in `valueos-openeuler` or `valueos-openharmony`
//! instead. These types let `valueos start` run the full runtime loop
//! without kernel access.

use std::collections::HashMap;

use valueos_core::backend::{BackendError, ScheduleBackend, TaskId, TaskSource};
use valueos_core::types::{ScheduleDecision, TaskContext};

/// Synthetic task source with a fixed demo workload.
#[derive(Debug)]
pub struct DemoTaskSource {
    tasks: Vec<TaskContext>,
    cycles: u64,
}

impl Default for DemoTaskSource {
    fn default() -> Self {
        Self::with_demo_workload()
    }
}

impl DemoTaskSource {
    pub fn new(tasks: Vec<TaskContext>) -> Self {
        Self { tasks, cycles: 0 }
    }

    /// A three-task workload matching the benchmark scenario shape.
    pub fn with_demo_workload() -> Self {
        Self::new(vec![
            demo_task("1001", "system", "trading-engine", 0.8, 0.05),
            demo_task("1002", "interactive", "api-server", 0.5, 0.1),
            demo_task("1003", "background", "log-collector", 0.1, 0.8),
        ])
    }

    pub fn cycles(&self) -> u64 {
        self.cycles
    }
}

impl TaskSource for DemoTaskSource {
    fn sample(&mut self) -> Result<Vec<TaskContext>, BackendError> {
        self.cycles += 1;
        Ok(self.tasks.clone())
    }
}

/// Backend that records decisions and logs them at debug level.
#[derive(Debug, Default)]
pub struct LoggingBackend {
    applied: u64,
    last_decisions: Vec<ScheduleDecision>,
    scores: HashMap<TaskId, f64>,
}

impl LoggingBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn applied_count(&self) -> u64 {
        self.applied
    }

    pub fn last_decisions(&self) -> &[ScheduleDecision] {
        &self.last_decisions
    }

    pub fn scores(&self) -> &HashMap<TaskId, f64> {
        &self.scores
    }
}

impl ScheduleBackend for LoggingBackend {
    fn apply(&mut self, decision: &ScheduleDecision) -> Result<(), BackendError> {
        self.applied += 1;
        tracing::debug!(
            "apply pid={} priority={:?} density={:.4} slice={:?}ms",
            decision.task_id,
            decision.priority,
            decision.density,
            decision.time_slice_ms
        );
        self.last_decisions.push(decision.clone());
        Ok(())
    }

    fn refresh_scores(&mut self, scores: &[(TaskId, f64)]) -> Result<(), BackendError> {
        for (id, score) in scores {
            self.scores.insert(id.clone(), *score);
        }
        tracing::debug!("refreshed {} scores", scores.len());
        Ok(())
    }
}

fn demo_task(
    task_id: &str,
    task_type: &str,
    command: &str,
    cpu_usage: f64,
    io_wait: f64,
) -> TaskContext {
    TaskContext {
        task_id: task_id.into(),
        task_type: task_type.into(),
        pid: task_id.parse().unwrap_or(0),
        ppid: 1,
        command: command.into(),
        cpu_usage,
        memory_usage: 0.2,
        io_wait,
        runtime: 120.0,
        user_id: Some(1000),
        features: std::collections::HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valueos_core::types::Priority;

    #[test]
    fn demo_source_yields_three_tasks() {
        let mut source = DemoTaskSource::with_demo_workload();
        let tasks = source.sample().unwrap();
        assert_eq!(tasks.len(), 3);
        assert_eq!(source.cycles(), 1);
    }

    #[test]
    fn logging_backend_records_decisions() {
        let mut backend = LoggingBackend::new();
        let decision = ScheduleDecision {
            task_id: "1".into(),
            priority: Priority::High,
            density: 0.7,
            value_vector: valueos_core::types::ValueVector::new(),
            time_slice_ms: Some(15),
            cpu_affinity: None,
        };
        backend.apply(&decision).unwrap();
        backend.refresh_scores(&[(TaskId::from("1"), 0.7)]).unwrap();

        assert_eq!(backend.applied_count(), 1);
        assert_eq!(backend.last_decisions().len(), 1);
        assert_eq!(backend.scores().get("1"), Some(&0.7));
    }
}
