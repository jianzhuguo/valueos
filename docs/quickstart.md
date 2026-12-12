# ValueOS 快速开始指南

> 从零开始，30分钟跑通价值感知调度的完整流程

---

## ValueOS 是什么

ValueOS 是一个基于 ML 的 Linux 内核调度框架。它通过 eBPF 采集任务特征，用 ML 模型评估每个任务的**价值**、**重要性**和**紧急度**，然后按**价值密度**（D = V / R）分配调度优先级。

```
┌──────────────┐     ┌──────────────┐     ┌──────────────┐
│  eBPF 采集   │────▶│  价值评估    │────▶│  优先级调度  │
│ CPU/内存/IO  │     │ ML/规则引擎  │     │ 价值密度排序  │
└──────────────┘     └──────────────┘     └──────────────┘
```

---

## 第一步：安装

### 环境要求

| 依赖 | 版本 | 说明 |
|------|------|------|
| Rust | 1.75+ | 编译框架 |
| OS | Linux (内核 6.12+) | SCHED_EXT 支持（仅完整调度需要） |

> **Windows/macOS 用户**：CLI 工具和库可以在所有平台编译运行（规则引擎 + ML 推理）。SCHED_EXT 内核集成仅限 Linux。

### 编译安装

```bash
git clone https://github.com/valueos/valueos-scheduler.git
cd valueos-scheduler

# 编译 release 版本
cargo build --release

# 安装 CLI 到 PATH
cargo install --path crates/valueos-cli
```

验证安装：

```bash
valueos version
# 输出: valueos 0.1.0
#       Value-aware scheduling framework for Linux
#       License: Apache-2.0
```

---

## 第二步：评估任务价值（规则引擎）

无需模型文件，使用内置规则引擎即可体验：

```bash
valueos score --pid 1234
```

输出示例：

```
Task 1234 (process-1234):
  Value:       0.50
  Importance:  0.70
  Emotion:     0.26
  Density:     0.6219
  Priority:    High
  Time slice:  Some(15)ms
```

### 理解输出

| 指标 | 含义 | 范围 |
|------|------|------|
| Value | 任务的价值分数 | 0-1 |
| Importance | 任务的重要程度 | 0-1 |
| Emotion | 任务的紧急程度 | 0-1 |
| Density | 价值密度 = V / (R + ε) | 0+ |
| Priority | 调度优先级 | Critical > High > Medium > Low > Background |
| Time slice | 分配的时间片 | 2-20ms |

---

## 第三步：运行基准测试

```bash
valueos benchmark --scenario financial
```

输出示例：

```
Running benchmark: financial

Task            Type            Value      Density    Priority
----------------------------------------------------------------------
critical-1      system          0.68       0.7658     High
high-1          interactive     0.67       0.8018     Critical
low-1           background      0.16       0.3274     Low

Benchmark Results:
  Active tasks: 3
  Avg inference time: 0.01ms
  Tasks by priority: {"High": 1, "Critical": 1, "Low": 1}
```

---

## 第四步：使用 ML 模型（可选）

### 训练模型

```bash
cd tools/model-training

# 安装 Python 依赖
pip install torch numpy onnx onnxruntime

# 训练并导出模型
python train.py --output models/
```

输出：

```
[1/5] Generating synthetic training data...
  Samples: 10000, Feature dim: 32
[2/5] Training model (epochs=100)...
  Parameters: 4,291
[3/5] Exporting ONNX model...
  ONNX model saved: models/community-3d-v1.onnx (18.7 KB)
[4/5] Quantizing to INT8...
  INT8 model saved: models/community-3d-v1-int8.onnx (12.5 KB)
[5/5] Benchmarking inference latency...
  avg=0.021ms  p50=0.019ms  p99=0.030ms
  PASS: avg latency 0.021ms < 2ms target
```

### 用 ML 模型评估

```bash
valueos start --model tools/model-training/models/community-3d-v1.onnx --ml
```

---

## 第五步：在 Rust 项目中使用

### 添加依赖

```toml
[dependencies]
valueos-core = { git = "https://github.com/valueos/valueos-scheduler.git" }
valueos-model = { git = "https://github.com/valueos/valueos-scheduler.git" }
valueos-scheduler = { git = "https://github.com/valueos/valueos-scheduler.git" }
```

### 基本用法（规则引擎）

```rust
use std::collections::HashMap;
use valueos_core::types::TaskContext;
use valueos_scheduler::{SchedulerConfig, ValueOSScheduler};

fn main() -> anyhow::Result<()> {
    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config)?;

    let task = TaskContext {
        task_id: "1234".to_string(),
        task_type: "interactive".to_string(),
        pid: 1234,
        ppid: 1,
        command: "nginx".to_string(),
        cpu_usage: 0.3,
        memory_usage: 0.2,
        io_wait: 0.1,
        runtime: 60.0,
        user_id: Some(1000),
        features: HashMap::new(),
    };

    let decision = scheduler.schedule(&task);

    println!("Priority: {:?}", decision.priority);
    println!("Density:  {:.4}", decision.density);
    println!("Value:    {:.2}", decision.value_vector.get("value").unwrap());

    Ok(())
}
```

### 使用 ML 模型

```rust
use valueos_scheduler::{SchedulerConfig, ValueOSScheduler};

let config = SchedulerConfig {
    model_path: Some("models/community-3d-v1.onnx".to_string()),
    use_rule_engine: false,
    use_ml_model: true,
    resource_weights: None,
};
let scheduler = ValueOSScheduler::new(config)?;
// 之后用法相同
```

### 作为评估器单独使用

```rust
use valueos_core::value::{RuleBasedAssessor, ValueAssessor};
use valueos_core::types::TaskContext;

let assessor = RuleBasedAssessor::new();
let task = TaskContext { /* ... */ };
let score = assessor.assess(&task);

println!("Value: {}", score.get("value").unwrap());
```

---

## 模型说明

### 社区版 3 维模型

| 属性 | 值 |
|------|-----|
| 输入 | 32 维特征向量 |
| 输出 | 3 个分数：value / importance / emotion |
| 参数量 | 4,291 |
| 模型大小 | 18.7 KB (FP32) / 12.5 KB (INT8) |
| 推理延迟 | < 0.5ms (CPU) |
| 训练数据 | 合成数据（基于任务特征的专家规则） |

### 特征向量格式

```
维度 0:   CPU 使用率      [0, 1]
维度 1:   内存使用率       [0, 1]
维度 2:   IO 等待比例      [0, 1]
维度 3:   运行时间（归一化） [0, 1]
维度 4:   用户 ID（归一化） [0, 1]
维度 5-31: 额外特征        [0, 1]
```

### 训练自定义模型

```bash
python tools/model-training/train.py \
  --output my-models/ \
  --epochs 200 \
  --samples 50000 \
  --batch-size 512 \
  --lr 0.0005
```

---

## 项目结构

```
valueos/
├── crates/
│   ├── valueos-core/         # 核心库
│   │   ├── types.rs          # 数据类型（TaskContext, ValueVector, Priority）
│   │   ├── value.rs          # 评估引擎（规则引擎 + ML 接口）
│   │   ├── density.rs        # 价值密度计算
│   │   └── priority.rs       # 优先级调度
│   ├── valueos-model/        # ONNX 模型推理
│   │   └── lib.rs            # OnnxModel + MLAssessor
│   ├── valueos-scheduler/    # 调度器
│   │   └── lib.rs            # ValueOSScheduler（整合所有组件）
│   └── valueos-cli/          # CLI 工具
│       └── main.rs           # 命令行入口
├── tools/
│   └── model-training/       # 模型训练工具
│       ├── train.py          # 训练脚本
│       └── models/           # 预训练模型
├── benchmark/
│   └── scenarios/            # 基准测试场景
├── docs/                     # 文档
└── Cargo.toml                # Workspace 配置
```

---

## 核心概念

### 价值密度

ValueOS 的核心调度公式：

```
D(p) = V(p) / (R(p) + ε)
```

- **D(p)**：任务 p 的价值密度
- **V(p)**：综合价值分数 = γ₁×value + γ₂×importance + γ₃×emotion
- **R(p)**：资源消耗 = λ₁×CPU + λ₂×内存 + λ₃×IO
- **ε**：防除零常数（默认 0.5）

价值密度越高，获得的调度优先级越高、时间片越长。

### 优先级映射

| 密度范围 | 优先级 | 时间片 |
|----------|--------|--------|
| ≥ 0.8 | Critical | 20ms |
| ≥ 0.6 | High | 15ms |
| ≥ 0.4 | Medium | 10ms |
| ≥ 0.2 | Low | 5ms |
| < 0.2 | Background | 2ms |

---

## 运行测试

```bash
# 运行所有测试
cargo test

# 运行集成测试（端到端流程）
cargo test -p valueos-scheduler --test integration -- --nocapture

# 运行模型测试（需要模型文件）
cargo test -p valueos-model -- --nocapture
```

---

## 常见问题

### Q: 没有 Linux 6.12+ 内核能用吗？

可以。规则引擎和 ML 推理在所有平台工作。SCHED_EXT 内核集成需要 Linux 6.12+，目前处于开发阶段。

### Q: 模型推理延迟多少？

社区版模型在 CPU 上推理延迟 < 0.5ms，远低于 2ms 的设计目标。

### Q: 如何用自己的数据训练模型？

参考 `tools/model-training/train.py` 中的 `generate_synthetic_data()` 函数格式，替换为你的真实数据即可。输入是 32 维 float 数组，输出是 3 个 [0,1] 的分数。

### Q: 支持哪些 ONNX 模型？

任何输入为 `[batch, 32]` float32、输出为 3 个标量的 ONNX 模型都支持。你可以用自己的模型替换社区版。

---

## 下一步

- 阅读 [架构文档](architecture.md) 了解详细设计
- 查看 [API 参考](api-reference.md) 了解完整接口
- 加入 [GitHub Discussions](https://github.com/valueos/valueos-scheduler/discussions) 参与讨论
- 参与贡献：查看 [CONTRIBUTING.md](../CONTRIBUTING.md)

---

*文档版本：v0.1.0 | 2026年8月*
