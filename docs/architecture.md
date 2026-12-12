# ValueOS 架构文档

## 系统架构

```
┌─────────────────────────────────────────────────────────────┐
│                        ValueOS                               │
│                                                              │
│  ┌────────────────┐    ┌──────────────────────────────────┐ │
│  │  价值评估引擎    │    │         调度决策层                │ │
│  │                │    │                                  │ │
│  │ ┌────────────┐ │    │  ┌────────────┐  ┌────────────┐ │ │
│  │ │ 规则引擎    │ │    │  │ 密度计算器  │  │ 优先级调度  │ │ │
│  │ │ (默认)     │ │    │  │ D=V/(R+ε)  │  │ 时间片分配  │ │ │
│  │ └────────────┘ │    │  └────────────┘  └────────────┘ │ │
│  │ ┌────────────┐ │    │                                  │ │
│  │ │ ML 模型    │ │    └──────────────────────────────────┘ │
│  │ │ (ONNX)    │ │                  ▲                       │
│  │ └────────────┘ │                  │                       │
│  └───────┬────────┘                  │                       │
│          │                           │                       │
│          ▼                           │                       │
│  ┌────────────────┐    ┌──────────────────────────────────┐ │
│  │  特征提取       │    │        SCHED_EXT 集成             │ │
│  │ TaskContext →   │    │        (Linux 6.12+)              │ │
│  │ feature_vector  │    └──────────────────────────────────┘ │
│  └────────────────┘                  ▲                       │
│          ▲                           │                       │
│          │                           │                       │
│  ┌──────────────────────────────────────────────────────┐   │
│  │              eBPF 数据采集层                           │   │
│  │  sched_switch │ mm_page_alloc │ block_rq │ ...        │   │
│  └──────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
                        Linux 内核
```

## Crate 依赖关系

```
valueos-cli
    └── valueos-scheduler
            ├── valueos-core
            └── valueos-model
                    └── valueos-core
```

### valueos-core

核心数据类型和算法，无外部 ML 依赖。

| 模块 | 职责 |
|------|------|
| `types.rs` | TaskContext, ValueVector, Priority, ScheduleDecision |
| `value.rs` | ValueAssessor trait, RuleBasedAssessor, CompositeAssessor |
| `density.rs` | DensityCalculator（D = V / (R + ε)） |
| `priority.rs` | PriorityScheduler（密度 → 优先级 → 时间片） |

### valueos-model

ONNX Runtime 推理引擎。

| 组件 | 说明 |
|------|------|
| `OnnxModel` | 加载 ONNX 模型，执行推理 |
| `MLAssessor` | 实现 ValueAssessor trait，桥接 ONNX 推理和核心框架 |

### valueos-scheduler

调度器，整合评估、密度计算、优先级分配。

| 组件 | 说明 |
|------|------|
| `ValueOSScheduler` | 主调度器，串联完整调度流程 |
| `SchedulerConfig` | 配置（模型路径、引擎选择、权重） |

### valueos-cli

命令行工具，基于 clap。

## 核心数据流

### 1. 任务评估流程

```
TaskContext
    │
    ├─ 规则引擎路径:
    │   compute_value()      → 基于任务类型 + CPU/IO 加权
    │   compute_importance() → 基于任务类型 + 类型加成
    │   compute_emotion()    → 基于 IO + CPU 紧急度
    │
    └─ ML 模型路径:
        to_feature_vector() → 32 维 float 特征
        OnnxModel.infer()   → ONNX Runtime 推理
        输出: value, importance, emotion (各 [0,1])
    │
    ▼
ValueVector { dimensions: {value, importance, emotion}, confidence }
```

### 2. 密度计算

```
V_composite = Σ(γᵢ × Scoreᵢ)
    γ_value = 0.4, γ_importance = 0.35, γ_emotion = 0.25

R(p) = λ₁×CPU + λ₂×内存 + λ₃×IO
    λ_cpu = 0.4, λ_mem = 0.3, λ_io = 0.3

D(p) = V_composite / (R(p) + ε)
    ε = 0.5
```

### 3. 优先级映射

```
D(p) ≥ 0.8  → Critical (20ms)
D(p) ≥ 0.6  → High     (15ms)
D(p) ≥ 0.4  → Medium   (10ms)
D(p) ≥ 0.2  → Low      (5ms)
D(p) < 0.2  → Background (2ms)
```

## 模型架构

```
输入: [batch, 32] float32
         │
    Linear(32, 64) + ReLU
         │
    Linear(64, 32) + ReLU
         │
    ┌────┼────┐
    │    │    │
 Linear Linear Linear
 (32,1) (32,1) (32,1)
  Sig   Sig   Sig
    │    │    │
    ▼    ▼    ▼
 value imp  emo
 [0,1] [0,1] [0,1]
```

参数量: 4,291

## 线程安全

- `ValueOSScheduler` 通过 `Arc<Mutex<...>>` 保护内部状态，支持多线程共享
- `ValueAssessor` trait 要求 `Send + Sync`
- `OnnxModel` 使用 `Mutex<Session>` 实现内部可变性
