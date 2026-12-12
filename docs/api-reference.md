# ValueOS API 参考

## Crate: valueos-core

### 数据类型

#### `TaskContext`

任务上下文，包含评估所需的全部信息。

```rust
pub struct TaskContext {
    pub task_id: String,          // 任务 ID
    pub task_type: String,        // 任务类型: system/interactive/user/batch/background/idle
    pub pid: u32,                 // 进程 ID
    pub ppid: u32,                // 父进程 ID
    pub command: String,          // 命令行
    pub cpu_usage: f64,           // CPU 使用率 [0, 1]
    pub memory_usage: f64,        // 内存使用率 [0, 1]
    pub io_wait: f64,             // IO 等待比例 [0, 1]
    pub runtime: f64,             // 已运行时间（秒）
    pub user_id: Option<u32>,     // 用户 ID
    pub features: HashMap<String, f64>,  // 额外特征
}
```

**方法：**

| 方法 | 返回 | 说明 |
|------|------|------|
| `to_feature_vector()` | `Vec<f64>` | 转换为 32 维特征向量（ML 模型输入） |

#### `ValueVector`

多维价值评分结果。

```rust
pub struct ValueVector {
    pub dimensions: HashMap<String, f64>,  // 维度名 → 分数 [0, 1]
    pub confidence: f64,                    // 评估置信度 [0, 1]
    pub timestamp: f64,                     // Unix 时间戳
}
```

**方法：**

| 方法 | 返回 | 说明 |
|------|------|------|
| `new()` | `ValueVector` | 创建空向量 |
| `with_dimension(name, score)` | `ValueVector` | 添加维度（链式调用） |
| `with_confidence(c)` | `ValueVector` | 设置置信度 |
| `get(dimension)` | `Option<f64>` | 获取指定维度分数 |
| `composite_score(weights)` | `f64` | 加权综合分数 |
| `len()` | `usize` | 维度数量 |

#### `Priority`

调度优先级枚举。

```rust
pub enum Priority {
    Critical = 0,   // 最高
    High = 1,
    Medium = 2,
    Low = 3,
    Background = 4, // 最低
}
```

#### `ScheduleDecision`

调度决策输出。

```rust
pub struct ScheduleDecision {
    pub task_id: String,
    pub priority: Priority,
    pub density: f64,
    pub value_vector: ValueVector,
    pub time_slice_ms: Option<u64>,
    pub cpu_affinity: Option<Vec<u32>>,
}
```

#### `SystemStatus`

系统运行状态。

```rust
pub struct SystemStatus {
    pub active_tasks: u32,
    pub tasks_by_priority: HashMap<String, u32>,
    pub avg_inference_latency_ms: f64,
    pub scheduler_overhead_percent: f64,
    pub uptime_seconds: u64,
}
```

### 评估引擎

#### `ValueAssessor` trait

```rust
pub trait ValueAssessor: Send + Sync {
    fn assess(&self, task: &TaskContext) -> ValueVector;
    fn name(&self) -> &str;
}
```

#### `RuleBasedAssessor`

基于规则的价值评估器（无需模型文件）。

```rust
let assessor = RuleBasedAssessor::new();
let score = assessor.assess(&task);
```

评分逻辑：
- **value**: 基于任务类型基准分 × CPU/IO 因子
- **importance**: 基于任务类型 + 类型加成（system +0.3, interactive +0.2）
- **emotion**: IO×0.6 + CPU×0.4（紧急度）

#### `CompositeAssessor`

组合多个评估器的结果。

```rust
let mut composite = CompositeAssessor::new();
composite.add_assessor(Box::new(RuleBasedAssessor::new()), 0.3);
composite.add_assessor(Box::new(ml_assessor), 0.7);
```

### 密度计算

#### `DensityCalculator`

```rust
let calc = DensityCalculator::new()
    .with_weights(ResourceWeights { cpu: 0.4, memory: 0.3, io: 0.3 })
    .with_epsilon(0.5);

// 计算价值密度
let density = calc.calculate(&value_vector, &task, &dimension_weights);

// 带等待时间补偿
let density = calc.calculate_with_wait_time(&value_vector, &task, &weights, wait_time, alpha);
```

### 优先级调度

#### `PriorityScheduler`

```rust
let scheduler = PriorityScheduler::new()
    .with_thresholds(PriorityThresholds {
        critical: 0.8,
        high: 0.6,
        medium: 0.4,
        low: 0.2,
    })
    .with_time_slices(HashMap::from([
        (Priority::Critical, 20),
        (Priority::High, 15),
    ]));

let priority = scheduler.determine_priority(density);
let decision = scheduler.decide(&task, value_vector, density);
```

---

## Crate: valueos-model

### `OnnxModel`

ONNX 推理引擎。

```rust
let mut model = OnnxModel::new("model.onnx");
model.load()?;

let output = model.infer(&features)?;
// output: ModelOutput { value, importance, emotion, inference_time_ms }
```

### `MLAssessor`

实现 `ValueAssessor` trait 的 ML 评估器。

```rust
let mut assessor = MLAssessor::new("model.onnx");
assessor.load()?;

let score = assessor.assess(&task);  // 返回 ValueVector
```

---

## Crate: valueos-scheduler

### `SchedulerConfig`

```rust
pub struct SchedulerConfig {
    pub model_path: Option<String>,       // ONNX 模型路径
    pub use_rule_engine: bool,            // 使用规则引擎（默认 true）
    pub use_ml_model: bool,               // 使用 ML 模型（默认 false）
    pub resource_weights: Option<ResourceWeights>,  // 资源权重
}
```

### `ValueOSScheduler`

主调度器。

```rust
// 创建（规则引擎）
let config = SchedulerConfig::default();
let scheduler = ValueOSScheduler::new(config)?;

// 创建（ML 模型）
let config = SchedulerConfig {
    model_path: Some("model.onnx".to_string()),
    use_ml_model: true,
    ..Default::default()
};
let scheduler = ValueOSScheduler::new(config)?;

// 完整调度流程
let decision = scheduler.schedule(&task);

// 单独评估
let score = scheduler.assess_task(&task);

// 单独计算密度
let density = scheduler.calculate_density(&score, &task);

// 获取系统状态
let status = scheduler.status();
```

---

## Crate: valueos-cli

### 命令

| 命令 | 说明 |
|------|------|
| `valueos version` | 显示版本信息 |
| `valueos status` | 显示调度器状态 |
| `valueos score --pid <PID>` | 评估指定进程的价值 |
| `valueos start [--model <PATH>] [--ml]` | 启动调度服务 |
| `valueos benchmark --scenario <NAME>` | 运行基准测试 |
