pub mod demo;
pub mod runtime;

pub use runtime::{TickReport, ValueOSRuntime};

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use valueos_core::density::DensityCalculator;
use valueos_core::priority::PriorityScheduler;
use valueos_core::types::{ScheduleDecision, SystemStatus, TaskContext, ValueVector};
use valueos_core::value::ValueAssessor;

/// ValueOS调度器配置
#[derive(Debug, Clone)]
pub struct SchedulerConfig {
    /// 评估模型路径
    pub model_path: Option<String>,
    /// 是否使用规则引擎
    pub use_rule_engine: bool,
    /// 是否使用ML模型
    pub use_ml_model: bool,
    /// 资源权重
    pub resource_weights: Option<valueos_core::density::ResourceWeights>,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            model_path: None,
            use_rule_engine: true,
            use_ml_model: false,
            resource_weights: None,
        }
    }
}

/// ValueOS调度器
pub struct ValueOSScheduler {
    /// 价值评估器
    assessor: Arc<dyn ValueAssessor>,
    /// 密度计算器
    density_calc: DensityCalculator,
    /// 优先级调度器
    priority_scheduler: PriorityScheduler,
    /// 任务评分缓存
    score_cache: Arc<Mutex<HashMap<String, (ValueVector, f64)>>>,
    /// 维度权重
    dimension_weights: HashMap<String, f64>,
    /// 调度统计
    stats: Arc<Mutex<SchedulerStats>>,
}

/// 调度统计
#[derive(Debug, Default)]
struct SchedulerStats {
    total_assessments: u64,
    total_decisions: u64,
    avg_inference_time_ms: f64,
    tasks_by_priority: HashMap<String, u32>,
}

impl ValueOSScheduler {
    /// 创建新的调度器
    pub fn new(config: SchedulerConfig) -> anyhow::Result<Self> {
        // 创建评估器
        let assessor: Arc<dyn ValueAssessor> = if config.use_ml_model {
            if let Some(path) = &config.model_path {
                let mut ml = valueos_model::MLAssessor::new(path);
                ml.load()?;
                Arc::new(ml)
            } else {
                anyhow::bail!("ML model path required");
            }
        } else {
            Arc::new(valueos_core::value::RuleBasedAssessor::new())
        };

        // 创建密度计算器
        let mut density_calc = DensityCalculator::new();
        if let Some(weights) = config.resource_weights {
            density_calc = density_calc.with_weights(weights);
        }

        // 维度权重
        let mut dimension_weights = HashMap::new();
        dimension_weights.insert("value".to_string(), 0.4);
        dimension_weights.insert("importance".to_string(), 0.35);
        dimension_weights.insert("emotion".to_string(), 0.25);

        Ok(Self {
            assessor,
            density_calc,
            priority_scheduler: PriorityScheduler::new(),
            score_cache: Arc::new(Mutex::new(HashMap::new())),
            dimension_weights,
            stats: Arc::new(Mutex::new(SchedulerStats::default())),
        })
    }

    /// 评估任务价值
    pub fn assess_task(&self, task: &TaskContext) -> ValueVector {
        let start = std::time::Instant::now();
        let result = self.assessor.assess(task);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;

        // 更新统计
        if let Ok(mut stats) = self.stats.lock() {
            stats.total_assessments += 1;
            stats.avg_inference_time_ms =
                (stats.avg_inference_time_ms * (stats.total_assessments - 1) as f64 + elapsed)
                    / stats.total_assessments as f64;
        }

        result
    }

    /// 计算价值密度
    pub fn calculate_density(&self, value_vector: &ValueVector, task: &TaskContext) -> f64 {
        self.density_calc
            .calculate(value_vector, task, &self.dimension_weights)
    }

    /// 生成调度决策
    pub fn schedule(&self, task: &TaskContext) -> ScheduleDecision {
        let value_vector = self.assess_task(task);
        let density = self.calculate_density(&value_vector, task);
        let decision = self.priority_scheduler.decide(task, value_vector, density);

        // 更新缓存
        if let Ok(mut cache) = self.score_cache.lock() {
            cache.insert(
                task.task_id.clone(),
                (decision.value_vector.clone(), density),
            );
        }

        // 更新统计
        if let Ok(mut stats) = self.stats.lock() {
            stats.total_decisions += 1;
            let priority_name = format!("{:?}", decision.priority);
            *stats.tasks_by_priority.entry(priority_name).or_insert(0) += 1;
        }

        decision
    }

    /// 获取系统状态
    pub fn status(&self) -> SystemStatus {
        let stats = self.stats.lock().unwrap();
        let cache = self.score_cache.lock().unwrap();

        SystemStatus {
            active_tasks: cache.len() as u32,
            tasks_by_priority: stats.tasks_by_priority.clone(),
            avg_inference_latency_ms: stats.avg_inference_time_ms,
            scheduler_overhead_percent: 0.0, // TODO: 实际测量
            uptime_seconds: 0,               // TODO: 记录启动时间
        }
    }

    /// 获取评估器名称
    pub fn assessor_name(&self) -> &str {
        self.assessor.name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scheduler_creation() {
        let config = SchedulerConfig::default();
        let scheduler = ValueOSScheduler::new(config);
        assert!(scheduler.is_ok());
    }

    #[test]
    fn test_task_scheduling() {
        let config = SchedulerConfig::default();
        let scheduler = ValueOSScheduler::new(config).unwrap();

        let task = TaskContext {
            task_id: "test-1".to_string(),
            task_type: "interactive".to_string(),
            pid: 1234,
            ppid: 1,
            command: "nginx".to_string(),
            cpu_usage: 0.3,
            memory_usage: 0.2,
            io_wait: 0.1,
            runtime: 10.0,
            user_id: Some(1000),
            features: HashMap::new(),
        };

        let decision = scheduler.schedule(&task);
        assert_eq!(decision.task_id, "test-1");
        assert!(decision.density > 0.0);
    }
}
