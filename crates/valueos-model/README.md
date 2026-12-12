# valueos-model

ONNX Runtime ML model inference for [ValueOS](https://github.com/valueos/valueos-scheduler) value assessment.

## Components

- `OnnxModel` — Load and run ONNX models
- `MLAssessor` — Implements ValueAssessor trait via ONNX inference

## Usage

```rust
use valueos_model::MLAssessor;
use valueos_core::value::ValueAssessor;

let mut assessor = MLAssessor::new("community-3d-v1.onnx");
assessor.load().unwrap();

let score = assessor.assess(&task);
println!("value={:.3}", score.get("value").unwrap());
```

## Supported Models

Any ONNX model with input `[batch, 32]` float32 and 3 scalar outputs (value, importance, emotion).

License: Apache-2.0
