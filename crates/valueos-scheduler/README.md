# valueos-scheduler

Value-aware scheduler for [ValueOS](https://github.com/valueos/valueos-scheduler) — combines value assessment, density calculation, and priority scheduling.

## Usage

```rust
use valueos_scheduler::{SchedulerConfig, ValueOSScheduler};

// Rule-based (no model file needed)
let config = SchedulerConfig::default();
let scheduler = ValueOSScheduler::new(config).unwrap();

let decision = scheduler.schedule(&task);
println!("priority={:?} density={:.4}", decision.priority, decision.density);

// ML model
let config = SchedulerConfig {
    model_path: Some("model.onnx".to_string()),
    use_ml_model: true,
    ..Default::default()
};
```

License: Apache-2.0
