use crate::types::{TaskContext, ValueVector};
use std::collections::HashMap;

/// 价值密度计算器
pub struct DensityCalculator {
    /// 资源权重
    resource_weights: ResourceWeights,
    /// 防止除零的常数
    epsilon: f64,
}

/// 资源权重配置
#[derive(Debug, Clone)]
pub struct ResourceWeights {
    pub cpu: f64,
    pub memory: f64,
    pub io: f64,
    /// 能耗压力（`TaskContext::features["energy"]`，缺省 0）
    pub energy: f64,
    /// 热压力（`TaskContext::features["thermal"]`，缺省 0）
    pub thermal: f64,
}

impl Default for ResourceWeights {
    fn default() -> Self {
        Self {
            cpu: 0.4,
            memory: 0.3,
            io: 0.3,
            // 兼容旧行为：默认不计能耗/热
            energy: 0.0,
            thermal: 0.0,
        }
    }
}

impl ResourceWeights {
    /// 具身智能档（架构草案 §3.2）：能耗/热进入资源消耗。
    pub fn embodied() -> Self {
        Self {
            cpu: 0.35,
            memory: 0.15,
            io: 0.15,
            energy: 0.20,
            thermal: 0.15,
        }
    }
}

impl Default for DensityCalculator {
    fn default() -> Self {
        Self::new()
    }
}

impl DensityCalculator {
    pub fn new() -> Self {
        Self {
            resource_weights: ResourceWeights::default(),
            epsilon: 0.5,
        }
    }

    pub fn with_weights(mut self, weights: ResourceWeights) -> Self {
        self.resource_weights = weights;
        self
    }

    pub fn with_epsilon(mut self, epsilon: f64) -> Self {
        self.epsilon = epsilon;
        self
    }

    /// 计算综合价值分数
    /// V_composite = Σ(γᵢ × Scoreᵢ)
    pub fn composite_value(
        &self,
        value_vector: &ValueVector,
        weights: &HashMap<String, f64>,
    ) -> f64 {
        value_vector.composite_score(weights)
    }

    /// 计算资源消耗
    /// R(p) = λ₁×CPU + λ₂×内存 + λ₃×IO + λ₄×能耗 + λ₅×热
    pub fn resource_consumption(&self, task: &TaskContext) -> f64 {
        let get = |k: &str| task.features.get(k).copied().unwrap_or(0.0);
        self.resource_weights.cpu * task.cpu_usage
            + self.resource_weights.memory * task.memory_usage
            + self.resource_weights.io * task.io_wait
            + self.resource_weights.energy * get("energy")
            + self.resource_weights.thermal * get("thermal")
    }

    /// 计算价值密度
    /// D(p) = V_composite(p) / (R(p) + ε)
    pub fn calculate(
        &self,
        value_vector: &ValueVector,
        task: &TaskContext,
        weights: &HashMap<String, f64>,
    ) -> f64 {
        let v = self.composite_value(value_vector, weights);
        let r = self.resource_consumption(task);
        self.density_of(v, r)
    }

    /// 由已聚合的 V 与 R 计算密度 D = V / (R + ε)。
    ///
    /// 供反馈修正等场景在 R 上做调整后复算密度。
    pub fn density_of(&self, value: f64, resource: f64) -> f64 {
        value / (resource + self.epsilon)
    }

    /// 带等待时间补偿的价值密度
    /// P(p) = D(p) + α × wait_time(p)
    pub fn calculate_with_wait_time(
        &self,
        value_vector: &ValueVector,
        task: &TaskContext,
        weights: &HashMap<String, f64>,
        wait_time: f64,
        alpha: f64,
    ) -> f64 {
        let d = self.calculate(value_vector, task, weights);
        d + alpha * wait_time
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_density_calculation() {
        let calc = DensityCalculator::new();
        let mut weights = HashMap::new();
        weights.insert("value".to_string(), 0.4);
        weights.insert("importance".to_string(), 0.35);
        weights.insert("emotion".to_string(), 0.25);

        let value_vector = ValueVector::new()
            .with_dimension("value", 0.9)
            .with_dimension("importance", 0.8)
            .with_dimension("emotion", 0.3);

        let task = TaskContext {
            task_id: "test".to_string(),
            task_type: "interactive".to_string(),
            pid: 1234,
            ppid: 1,
            command: "test".to_string(),
            cpu_usage: 0.3,
            memory_usage: 0.2,
            io_wait: 0.1,
            runtime: 10.0,
            user_id: Some(1000),
            features: HashMap::new(),
        };

        let density = calc.calculate(&value_vector, &task, &weights);
        assert!(density > 0.0);
        assert!(density.is_finite());
    }

    #[test]
    fn test_resource_consumption() {
        let calc = DensityCalculator::new();
        let task = TaskContext {
            task_id: "test".to_string(),
            task_type: "user".to_string(),
            pid: 1234,
            ppid: 1,
            command: "test".to_string(),
            cpu_usage: 0.5,
            memory_usage: 0.3,
            io_wait: 0.2,
            runtime: 10.0,
            user_id: Some(1000),
            features: HashMap::new(),
        };

        let r = calc.resource_consumption(&task);
        // R = 0.4*0.5 + 0.3*0.3 + 0.3*0.2 = 0.2 + 0.09 + 0.06 = 0.35
        assert!((r - 0.35).abs() < 1e-6);
    }
}
