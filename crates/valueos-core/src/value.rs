use crate::types::{TaskContext, ValueVector};
use std::collections::HashMap;

/// 价值评估引擎
pub trait ValueAssessor: Send + Sync {
    /// 评估任务价值
    fn assess(&self, task: &TaskContext) -> ValueVector;

    /// 评估器名称
    fn name(&self) -> &str;
}

/// 规则引擎评估器 (基于规则的价值评估)
pub struct RuleBasedAssessor {
    /// 任务类型基准分
    type_scores: HashMap<String, f64>,
}

impl Default for RuleBasedAssessor {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleBasedAssessor {
    pub fn new() -> Self {
        let mut type_scores = HashMap::new();
        type_scores.insert("system".to_string(), 0.9);
        type_scores.insert("interactive".to_string(), 0.8);
        type_scores.insert("user".to_string(), 0.6);
        type_scores.insert("batch".to_string(), 0.4);
        type_scores.insert("background".to_string(), 0.2);
        type_scores.insert("idle".to_string(), 0.1);

        Self { type_scores }
    }

    /// 计算价值分数
    fn compute_value(&self, task: &TaskContext) -> f64 {
        let base = self
            .type_scores
            .get(&task.task_type)
            .copied()
            .unwrap_or(0.5);
        let cpu_factor = 1.0 - task.cpu_usage * 0.3; // CPU占用越低，价值越高
        let io_factor = 1.0 - task.io_wait * 0.2;
        (base * cpu_factor * io_factor).clamp(0.0, 1.0)
    }

    /// 计算重要性分数
    fn compute_importance(&self, task: &TaskContext) -> f64 {
        let base = self
            .type_scores
            .get(&task.task_type)
            .copied()
            .unwrap_or(0.5);
        // 系统任务和交互任务更重要
        let type_bonus = match task.task_type.as_str() {
            "system" => 0.3,
            "interactive" => 0.2,
            "user" => 0.1,
            _ => 0.0,
        };
        (base + type_bonus).clamp(0.0, 1.0)
    }

    /// 计算情感强度 (紧急程度)
    fn compute_emotion(&self, task: &TaskContext) -> f64 {
        // 基于IO等待和CPU使用率判断紧急程度
        let urgency = task.io_wait * 0.6 + task.cpu_usage * 0.4;
        urgency.clamp(0.0, 1.0)
    }
}

impl ValueAssessor for RuleBasedAssessor {
    fn assess(&self, task: &TaskContext) -> ValueVector {
        let value = self.compute_value(task);
        let importance = self.compute_importance(task);
        let emotion = self.compute_emotion(task);

        ValueVector::new()
            .with_dimension("value", value)
            .with_dimension("importance", importance)
            .with_dimension("emotion", emotion)
            .with_confidence(0.7) // 规则引擎置信度较低
            .with_timestamp(chrono::Utc::now().timestamp() as f64)
    }

    fn name(&self) -> &str {
        "rule-based"
    }
}

/// ML模型评估器 (基于机器学习的价值评估)
pub struct MLModelAssessor {
    /// 模型路径
    model_path: String,
    /// 模型是否已加载
    loaded: bool,
    /// 模型名称
    name: String,
}

impl MLModelAssessor {
    pub fn new(model_path: &str) -> Self {
        Self {
            model_path: model_path.to_string(),
            loaded: false,
            name: "ml-model".to_string(),
        }
    }

    /// 加载模型
    pub fn load(&mut self) -> Result<(), String> {
        // TODO: 实际加载ONNX模型
        tracing::info!("Loading ML model from: {}", self.model_path);
        self.loaded = true;
        Ok(())
    }

    /// 检查模型是否已加载
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }
}

impl ValueAssessor for MLModelAssessor {
    fn assess(&self, task: &TaskContext) -> ValueVector {
        if !self.loaded {
            tracing::warn!("ML model not loaded, using default scores");
            return ValueVector::new()
                .with_dimension("value", 0.5)
                .with_dimension("importance", 0.5)
                .with_dimension("emotion", 0.5)
                .with_confidence(0.1);
        }

        // TODO: 实际调用模型推理
        // 这里先用简单的启发式方法作为placeholder
        let features = task.to_feature_vector();
        let feature_sum: f64 = features.iter().sum();
        let normalized = (feature_sum / features.len() as f64).clamp(0.0, 1.0);

        ValueVector::new()
            .with_dimension("value", normalized)
            .with_dimension("importance", normalized * 0.9)
            .with_dimension("emotion", normalized * 0.8)
            .with_confidence(0.9)
            .with_timestamp(chrono::Utc::now().timestamp() as f64)
    }

    fn name(&self) -> &str {
        &self.name
    }
}

/// 组合评估器 (组合多个评估器的结果)
pub struct CompositeAssessor {
    assessors: Vec<Box<dyn ValueAssessor>>,
    weights: Vec<f64>,
}

impl Default for CompositeAssessor {
    fn default() -> Self {
        Self::new()
    }
}

impl CompositeAssessor {
    pub fn new() -> Self {
        Self {
            assessors: Vec::new(),
            weights: Vec::new(),
        }
    }

    /// 添加评估器
    pub fn add_assessor(&mut self, assessor: Box<dyn ValueAssessor>, weight: f64) {
        self.assessors.push(assessor);
        self.weights.push(weight);
    }
}

impl ValueAssessor for CompositeAssessor {
    fn assess(&self, task: &TaskContext) -> ValueVector {
        if self.assessors.is_empty() {
            return ValueVector::new();
        }

        let mut combined = HashMap::new();
        let total_weight: f64 = self.weights.iter().sum();

        for (assessor, weight) in self.assessors.iter().zip(self.weights.iter()) {
            let result = assessor.assess(task);
            for (dim, score) in &result.dimensions {
                let entry = combined.entry(dim.clone()).or_insert(0.0);
                *entry += score * weight / total_weight;
            }
        }

        let mut vector = ValueVector::new();
        for (dim, score) in combined {
            vector = vector.with_dimension(&dim, score);
        }
        vector
            .with_confidence(0.8)
            .with_timestamp(chrono::Utc::now().timestamp() as f64)
    }

    fn name(&self) -> &str {
        "composite"
    }
}
