use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 多维价值向量
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValueVector {
    /// 各维度评分 (维度名 -> 分数[0,1])
    pub dimensions: HashMap<String, f64>,
    /// 评估置信度 [0,1]
    pub confidence: f64,
    /// 评估时间戳 (Unix timestamp)
    pub timestamp: f64,
}

impl Default for ValueVector {
    fn default() -> Self {
        Self::new()
    }
}

impl ValueVector {
    /// 创建新的价值向量
    pub fn new() -> Self {
        Self {
            dimensions: HashMap::new(),
            confidence: 0.0,
            timestamp: 0.0,
        }
    }

    /// 添加维度评分
    pub fn with_dimension(mut self, name: &str, score: f64) -> Self {
        self.dimensions
            .insert(name.to_string(), score.clamp(0.0, 1.0));
        self
    }

    /// 设置置信度
    pub fn with_confidence(mut self, confidence: f64) -> Self {
        self.confidence = confidence.clamp(0.0, 1.0);
        self
    }

    /// 设置时间戳
    pub fn with_timestamp(mut self, timestamp: f64) -> Self {
        self.timestamp = timestamp;
        self
    }

    /// 获取指定维度的分数
    pub fn get(&self, dimension: &str) -> Option<f64> {
        self.dimensions.get(dimension).copied()
    }

    /// 计算综合分数 (简单加权平均)
    pub fn composite_score(&self, weights: &HashMap<String, f64>) -> f64 {
        let mut total_weight = 0.0;
        let mut weighted_sum = 0.0;

        for (dim, score) in &self.dimensions {
            let weight = weights.get(dim).copied().unwrap_or(1.0);
            weighted_sum += score * weight;
            total_weight += weight;
        }

        if total_weight > 0.0 {
            weighted_sum / total_weight
        } else {
            0.0
        }
    }

    /// 标准化维度数量
    pub fn len(&self) -> usize {
        self.dimensions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.dimensions.is_empty()
    }
}

/// 调度优先级
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Priority {
    Critical = 0, // 最高优先级
    High = 1,
    Medium = 2,
    Low = 3,
    Background = 4, // 最低优先级
}

impl Priority {
    /// 从价值密度映射到优先级
    pub fn from_density(density: f64, thresholds: &PriorityThresholds) -> Self {
        if density >= thresholds.critical {
            Priority::Critical
        } else if density >= thresholds.high {
            Priority::High
        } else if density >= thresholds.medium {
            Priority::Medium
        } else if density >= thresholds.low {
            Priority::Low
        } else {
            Priority::Background
        }
    }
}

/// 优先级阈值配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriorityThresholds {
    pub critical: f64,
    pub high: f64,
    pub medium: f64,
    pub low: f64,
}

impl Default for PriorityThresholds {
    fn default() -> Self {
        Self {
            critical: 0.8,
            high: 0.6,
            medium: 0.4,
            low: 0.2,
        }
    }
}

/// 任务上下文
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskContext {
    /// 任务ID
    pub task_id: String,
    /// 任务类型 (system/user/background/...)
    pub task_type: String,
    /// 进程ID
    pub pid: u32,
    /// 父进程ID
    pub ppid: u32,
    /// 命令行
    pub command: String,
    /// CPU使用率 [0,1]
    pub cpu_usage: f64,
    /// 内存使用率 [0,1]
    pub memory_usage: f64,
    /// IO等待比例 [0,1]
    pub io_wait: f64,
    /// 已运行时间 (秒)
    pub runtime: f64,
    /// 用户ID
    pub user_id: Option<u32>,
    /// 额外特征
    pub features: HashMap<String, f64>,
}

impl TaskContext {
    /// 转换为特征向量 (用于ML模型输入)
    pub fn to_feature_vector(&self) -> Vec<f64> {
        let mut features = vec![
            self.cpu_usage,
            self.memory_usage,
            self.io_wait,
            self.runtime.min(3600.0) / 3600.0, // 归一化到 [0,1]
            self.user_id.unwrap_or(0) as f64 / 65535.0, // 归一化
        ];

        // 添加额外特征
        let mut extra: Vec<f64> = self.features.values().copied().collect();
        extra.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        features.extend(extra);

        features
    }
}

/// 调度决策
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleDecision {
    /// 任务ID
    pub task_id: String,
    /// 调度优先级
    pub priority: Priority,
    /// 价值密度
    pub density: f64,
    /// 价值评分
    pub value_vector: ValueVector,
    /// 时间片 (毫秒)
    pub time_slice_ms: Option<u64>,
    /// CPU亲和性 (None = 不限制；由了解硬件拓扑的 adapter 填写后执行)
    pub cpu_affinity: Option<Vec<u32>>,
}

/// 系统状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemStatus {
    /// 活跃任务数
    pub active_tasks: u32,
    /// 各优先级任务数
    pub tasks_by_priority: HashMap<String, u32>,
    /// 平均推理延迟 (毫秒)
    pub avg_inference_latency_ms: f64,
    /// 调度器开销百分比
    pub scheduler_overhead_percent: f64,
    /// 运行时间 (秒)
    pub uptime_seconds: u64,
}

/// eBPF事件数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskEvent {
    /// 进程ID
    pub pid: u32,
    /// 优先级
    pub priority: i32,
    /// 时间戳 (纳秒)
    pub timestamp_ns: u64,
    /// CPU使用率
    pub cpu_usage: f64,
    /// 内存使用
    pub memory_usage: f64,
    /// IO等待时间
    pub io_wait: f64,
    /// 事件类型 (sched_switch/mm_alloc/block_rq)
    pub event_type: String,
}
