use crate::types::{Priority, PriorityThresholds, ScheduleDecision, TaskContext, ValueVector};
use std::collections::HashMap;

/// 优先级调度器
pub struct PriorityScheduler {
    /// 优先级阈值
    thresholds: PriorityThresholds,
    /// 各优先级对应的时间片 (毫秒)
    time_slices: HashMap<Priority, u64>,
}

impl Default for PriorityScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl PriorityScheduler {
    pub fn new() -> Self {
        let mut time_slices = HashMap::new();
        time_slices.insert(Priority::Critical, 20); // 20ms
        time_slices.insert(Priority::High, 15); // 15ms
        time_slices.insert(Priority::Medium, 10); // 10ms
        time_slices.insert(Priority::Low, 5); // 5ms
        time_slices.insert(Priority::Background, 2); // 2ms

        Self {
            thresholds: PriorityThresholds::default(),
            time_slices,
        }
    }

    pub fn with_thresholds(mut self, thresholds: PriorityThresholds) -> Self {
        self.thresholds = thresholds;
        self
    }

    pub fn with_time_slices(mut self, slices: HashMap<Priority, u64>) -> Self {
        self.time_slices = slices;
        self
    }

    /// 从价值密度确定优先级
    pub fn determine_priority(&self, density: f64) -> Priority {
        Priority::from_density(density, &self.thresholds)
    }

    /// 获取优先级对应的时间片
    pub fn get_time_slice(&self, priority: Priority) -> u64 {
        self.time_slices.get(&priority).copied().unwrap_or(10)
    }

    /// 生成完整的调度决策
    pub fn decide(
        &self,
        task: &TaskContext,
        value_vector: ValueVector,
        density: f64,
    ) -> ScheduleDecision {
        let priority = self.determine_priority(density);
        let time_slice = self.get_time_slice(priority);

        ScheduleDecision {
            task_id: task.task_id.clone(),
            priority,
            density,
            value_vector,
            time_slice_ms: Some(time_slice),
            // Core never touches hardware topology: affinity stays
            // unconstrained here. Adapters that know the machine (NUMA,
            // big.LITTLE, ...) may fill this in before actuating.
            cpu_affinity: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_priority_determination() {
        let scheduler = PriorityScheduler::new();

        assert_eq!(scheduler.determine_priority(0.9), Priority::Critical);
        assert_eq!(scheduler.determine_priority(0.7), Priority::High);
        assert_eq!(scheduler.determine_priority(0.5), Priority::Medium);
        assert_eq!(scheduler.determine_priority(0.3), Priority::Low);
        assert_eq!(scheduler.determine_priority(0.1), Priority::Background);
    }

    #[test]
    fn test_time_slice() {
        let scheduler = PriorityScheduler::new();

        assert_eq!(scheduler.get_time_slice(Priority::Critical), 20);
        assert_eq!(scheduler.get_time_slice(Priority::Background), 2);
    }
}
