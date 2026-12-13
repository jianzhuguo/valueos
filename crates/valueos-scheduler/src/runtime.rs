//! End-to-end scheduling runtime.
//!
//! Ties the valueos-core integration contract to the decision pipeline:
//!
//! ```text
//! TaskSource::sample  →  ValueOSScheduler::schedule  →  ScheduleBackend
//! ```
//!
//! Adapters (openEuler / OpenHarmony / mocks) plug in via the boxed traits;
//! this module never talks to a specific OS.

use valueos_core::backend::{BackendError, ScheduleBackend, TaskId, TaskSource};
use valueos_core::types::{ScheduleDecision, SystemStatus, TaskContext};

use crate::ValueOSScheduler;

/// Result of one scheduling tick.
#[derive(Debug, Clone, Default)]
pub struct TickReport {
    /// Tick index since the runtime was created (starting at 1).
    pub tick: u64,
    /// Tasks sampled from the OS this tick.
    pub sampled: usize,
    /// Decisions produced and applied.
    pub applied: usize,
    /// Score pairs pushed to the kernel-side table.
    pub scores_refreshed: usize,
}

/// Drives the sample → decide → apply loop against pluggable adapters.
pub struct ValueOSRuntime {
    scheduler: ValueOSScheduler,
    source: Box<dyn TaskSource>,
    backend: Box<dyn ScheduleBackend>,
    ticks: u64,
    started_at: std::time::Instant,
}

impl ValueOSRuntime {
    pub fn new(
        scheduler: ValueOSScheduler,
        source: Box<dyn TaskSource>,
        backend: Box<dyn ScheduleBackend>,
    ) -> Self {
        Self {
            scheduler,
            source,
            backend,
            ticks: 0,
            started_at: std::time::Instant::now(),
        }
    }

    /// Borrow the decision engine (for status / config queries).
    pub fn scheduler(&self) -> &ValueOSScheduler {
        &self.scheduler
    }

    /// Number of ticks completed so far.
    pub fn ticks_completed(&self) -> u64 {
        self.ticks
    }

    /// Run one scheduling tick.
    ///
    /// 1. Sample tasks from the OS.
    /// 2. Score and decide each task through core.
    /// 3. Apply decisions to the backend.
    /// 4. Refresh the kernel-side score table with densities.
    pub fn tick(&mut self) -> Result<TickReport, BackendError> {
        let tasks = self.source.sample()?;
        let decisions = self.decide_all(&tasks);

        for decision in &decisions {
            self.backend.apply(decision)?;
        }

        let scores = score_pairs(&decisions);
        self.backend.refresh_scores(&scores)?;

        self.ticks += 1;
        Ok(TickReport {
            tick: self.ticks,
            sampled: tasks.len(),
            applied: decisions.len(),
            scores_refreshed: scores.len(),
        })
    }

    /// Run `n` ticks, stopping at the first adapter error.
    pub fn run_ticks(&mut self, n: usize) -> Result<Vec<TickReport>, BackendError> {
        let mut reports = Vec::with_capacity(n);
        for _ in 0..n {
            reports.push(self.tick()?);
        }
        Ok(reports)
    }

    /// Status snapshot including runtime uptime.
    pub fn status(&self) -> SystemStatus {
        let mut status = self.scheduler.status();
        status.uptime_seconds = self.started_at.elapsed().as_secs();
        status
    }

    fn decide_all(&self, tasks: &[TaskContext]) -> Vec<ScheduleDecision> {
        tasks.iter().map(|t| self.scheduler.schedule(t)).collect()
    }
}

fn score_pairs(decisions: &[ScheduleDecision]) -> Vec<(TaskId, f64)> {
    decisions
        .iter()
        .map(|d| (d.task_id.clone(), d.density))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use valueos_core::types::{Priority, ValueVector};

    /// In-memory task source for tests.
    struct StaticSource {
        tasks: Vec<TaskContext>,
    }

    impl TaskSource for StaticSource {
        fn sample(&mut self) -> Result<Vec<TaskContext>, BackendError> {
            Ok(self.tasks.clone())
        }
    }

    /// Recording backend for tests.
    #[derive(Default)]
    struct RecordingBackend {
        applied: Vec<String>,
        scores: Vec<(TaskId, f64)>,
    }

    impl ScheduleBackend for RecordingBackend {
        fn apply(&mut self, decision: &ScheduleDecision) -> Result<(), BackendError> {
            self.applied.push(decision.task_id.clone());
            Ok(())
        }

        fn refresh_scores(&mut self, scores: &[(TaskId, f64)]) -> Result<(), BackendError> {
            self.scores.extend_from_slice(scores);
            Ok(())
        }
    }

    fn task(id: &str, task_type: &str) -> TaskContext {
        TaskContext {
            task_id: id.into(),
            task_type: task_type.into(),
            pid: id.parse().unwrap_or(1),
            ppid: 1,
            command: format!("cmd-{id}"),
            cpu_usage: 0.4,
            memory_usage: 0.2,
            io_wait: 0.1,
            runtime: 30.0,
            user_id: Some(1000),
            features: HashMap::new(),
        }
    }

    #[test]
    fn tick_samples_decides_and_applies() {
        let scheduler = ValueOSScheduler::new(crate::SchedulerConfig::default()).unwrap();
        let source = StaticSource {
            tasks: vec![task("1", "system"), task("2", "background")],
        };

        // Use raw counters via a channel-free pattern: run ticks then inspect through
        // a shared Arc is overkill — instead verify the TickReport and that schedule works.
        let mut runtime = ValueOSRuntime::new(
            scheduler,
            Box::new(source),
            Box::new(RecordingBackend::default()),
        );

        let report = runtime.tick().unwrap();
        assert_eq!(report.tick, 1);
        assert_eq!(report.sampled, 2);
        assert_eq!(report.applied, 2);
        assert_eq!(report.scores_refreshed, 2);
        assert_eq!(runtime.ticks_completed(), 1);
    }

    #[test]
    fn run_ticks_accumulates_reports() {
        let scheduler = ValueOSScheduler::new(crate::SchedulerConfig::default()).unwrap();
        let source = StaticSource {
            tasks: vec![task("7", "interactive")],
        };
        let mut runtime = ValueOSRuntime::new(
            scheduler,
            Box::new(source),
            Box::new(RecordingBackend::default()),
        );

        let reports = runtime.run_ticks(3).unwrap();
        assert_eq!(reports.len(), 3);
        assert_eq!(reports.last().unwrap().tick, 3);
        assert_eq!(runtime.ticks_completed(), 3);
    }

    #[test]
    fn status_includes_uptime() {
        let scheduler = ValueOSScheduler::new(crate::SchedulerConfig::default()).unwrap();
        let runtime = ValueOSRuntime::new(
            scheduler,
            Box::new(StaticSource { tasks: vec![] }),
            Box::new(RecordingBackend::default()),
        );
        let status = runtime.status();
        assert!(status.uptime_seconds < 5);
    }

    #[test]
    fn score_pairs_use_density() {
        let decisions = vec![ScheduleDecision {
            task_id: "3".into(),
            priority: Priority::High,
            density: 0.75,
            value_vector: ValueVector::new(),
            time_slice_ms: Some(15),
            cpu_affinity: None,
        }];
        let pairs = score_pairs(&decisions);
        assert_eq!(pairs, vec![(TaskId::from("3"), 0.75)]);
    }

    #[test]
    fn empty_sample_produces_empty_tick() {
        let scheduler = ValueOSScheduler::new(crate::SchedulerConfig::default()).unwrap();
        let mut runtime = ValueOSRuntime::new(
            scheduler,
            Box::new(StaticSource { tasks: vec![] }),
            Box::new(RecordingBackend::default()),
        );
        let report = runtime.tick().unwrap();
        assert_eq!(report.sampled, 0);
        assert_eq!(report.applied, 0);
    }
}
