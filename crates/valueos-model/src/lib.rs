use ndarray::Array2;
use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;
use valueos_core::types::{TaskContext, ValueVector};
use valueos_core::value::ValueAssessor;

/// ONNX模型推理引擎
pub struct OnnxModel {
    session: Option<Mutex<Session>>,
    model_path: String,
    input_dim: usize,
}

/// 模型输出
#[derive(Debug, Clone)]
pub struct ModelOutput {
    pub value: f64,
    pub importance: f64,
    pub emotion: f64,
    pub inference_time_ms: f64,
}

impl OnnxModel {
    pub fn new(model_path: &str) -> Self {
        Self {
            session: None,
            model_path: model_path.to_string(),
            input_dim: 32,
        }
    }

    /// 加载ONNX模型
    pub fn load(&mut self) -> anyhow::Result<()> {
        let path = Path::new(&self.model_path);
        if !path.exists() {
            anyhow::bail!("Model file not found: {}", self.model_path);
        }

        tracing::info!("Loading ONNX model from: {}", self.model_path);

        let session = Session::builder()
            .map_err(|e| anyhow::anyhow!("{}", e))?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow::anyhow!("{}", e))?
            .commit_from_file(path)
            .map_err(|e| anyhow::anyhow!("{}", e))?;

        // 从模型元数据读取输入维度
        if let Some(input) = session.inputs().first() {
            if let Some(shape) = input.dtype().tensor_shape() {
                if shape.len() >= 2 {
                    self.input_dim = shape[1] as usize;
                }
            }
        }

        tracing::info!(
            "Model loaded: input_dim={}, outputs={}",
            self.input_dim,
            session.outputs().len()
        );

        self.session = Some(Mutex::new(session));
        Ok(())
    }

    /// 执行推理
    pub fn infer(&self, features: &[f64]) -> anyhow::Result<ModelOutput> {
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Model not loaded"))?;
        let mut session = session
            .lock()
            .map_err(|e| anyhow::anyhow!("Lock error: {}", e))?;

        let start = Instant::now();

        // 准备输入张量 [1, input_dim]
        let input_dim = self.input_dim;
        let mut padded = vec![0.0f32; input_dim];
        for (i, &f) in features.iter().enumerate().take(input_dim) {
            padded[i] = f as f32;
        }

        let input_array = Array2::from_shape_vec((1, input_dim), padded)?;
        let input_tensor = Tensor::from_array(input_array)?;

        // 执行推理
        let outputs: SessionOutputs = session.run(ort::inputs![input_tensor])?;

        // 解析输出: 模型输出3个标量 [value, importance, emotion]
        let mut value = 0.5f64;
        let mut importance = 0.5f64;
        let mut emotion = 0.5f64;

        // 按索引解析输出
        for (i, (_name, output)) in outputs.iter().enumerate() {
            if let Ok((_shape, slice)) = output.try_extract_tensor::<f32>() {
                let score = slice.first().copied().unwrap_or(0.5).clamp(0.0, 1.0) as f64;
                match i {
                    0 => value = score,
                    1 => importance = score,
                    2 => emotion = score,
                    _ => {}
                }
            }
        }

        let inference_time_ms = start.elapsed().as_secs_f64() * 1000.0;

        Ok(ModelOutput {
            value,
            importance,
            emotion,
            inference_time_ms,
        })
    }

    pub fn is_loaded(&self) -> bool {
        self.session.is_some()
    }

    pub fn input_dim(&self) -> usize {
        self.input_dim
    }
}

/// ML模型评估器 (使用ONNX推理)
pub struct MLAssessor {
    model: OnnxModel,
}

impl MLAssessor {
    pub fn new(model_path: &str) -> Self {
        Self {
            model: OnnxModel::new(model_path),
        }
    }

    pub fn load(&mut self) -> anyhow::Result<()> {
        self.model.load()
    }

    pub fn is_loaded(&self) -> bool {
        self.model.is_loaded()
    }
}

impl ValueAssessor for MLAssessor {
    fn assess(&self, task: &TaskContext) -> ValueVector {
        let features = task.to_feature_vector();

        match self.model.infer(&features) {
            Ok(output) => {
                tracing::debug!(
                    "ML inference: value={:.3}, importance={:.3}, emotion={:.3}, time={:.2}ms",
                    output.value,
                    output.importance,
                    output.emotion,
                    output.inference_time_ms
                );
                ValueVector::new()
                    .with_dimension("value", output.value)
                    .with_dimension("importance", output.importance)
                    .with_dimension("emotion", output.emotion)
                    .with_confidence(0.9)
            }
            Err(e) => {
                tracing::error!("Model inference failed: {}", e);
                ValueVector::new()
                    .with_dimension("value", 0.5)
                    .with_dimension("importance", 0.5)
                    .with_dimension("emotion", 0.5)
                    .with_confidence(0.1)
            }
        }
    }

    fn name(&self) -> &str {
        "ml-onnx"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_model_creation() {
        let model = OnnxModel::new("test.onnx");
        assert!(!model.is_loaded());
        assert_eq!(model.input_dim(), 32);
    }

    #[test]
    fn test_load_and_infer_real_model() {
        let model_path = "../../tools/model-training/models/community-3d-v1.onnx";
        if !Path::new(model_path).exists() {
            eprintln!("Skipping: model file not found at {}", model_path);
            return;
        }

        let mut model = OnnxModel::new(model_path);
        model.load().expect("Failed to load ONNX model");
        assert!(model.is_loaded());

        let features = vec![0.5; 32];
        let output = model.infer(&features).expect("Inference failed");

        assert!(output.value >= 0.0 && output.value <= 1.0);
        assert!(output.importance >= 0.0 && output.importance <= 1.0);
        assert!(output.emotion >= 0.0 && output.emotion <= 1.0);
        assert!(
            output.inference_time_ms < 2.0,
            "Inference too slow: {}ms",
            output.inference_time_ms
        );

        println!(
            "Inference result: value={:.3}, importance={:.3}, emotion={:.3}, time={:.3}ms",
            output.value, output.importance, output.emotion, output.inference_time_ms
        );
    }

    #[test]
    fn test_ml_assessor_with_real_model() {
        let model_path = "../../tools/model-training/models/community-3d-v1.onnx";
        if !Path::new(model_path).exists() {
            eprintln!("Skipping: model file not found at {}", model_path);
            return;
        }

        let mut assessor = MLAssessor::new(model_path);
        assessor.load().expect("Failed to load model");

        let task = TaskContext {
            task_id: "test".to_string(),
            task_type: "interactive".to_string(),
            pid: 1234,
            ppid: 1,
            command: "nginx".to_string(),
            cpu_usage: 0.5,
            memory_usage: 0.3,
            io_wait: 0.1,
            runtime: 60.0,
            user_id: Some(1000),
            features: std::collections::HashMap::new(),
        };

        let result = assessor.assess(&task);
        assert_eq!(result.len(), 3);
        assert!(result.get("value").unwrap() > 0.0);
        assert_eq!(assessor.name(), "ml-onnx");
    }
}
