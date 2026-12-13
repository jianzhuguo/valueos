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

---

## 多 OS 接入架构

ValueOS 的目标是价值感知调度成为操作系统的一部分——策略在内核里跑，智能在 core 里迭代。为避免各 OS 各自复制一套打分逻辑，仓库按 **core + 薄接入层** 拆分。

### 三库边界

| | **valueos** (core) | **valueos-openeuler** | **valueos-openharmony** |
|---|---|---|---|
| **职责** | 价值智能：公式、模型、决策流水线 | Linux 内核策略 + openEuler 集成 | OpenHarmony 内核策略 + 系统集成 |
| **代码** | `ValueAssessor` / density / priority / types / ONNX | Linux kernel policy（BPF / sched_ext 或调度类）、`TaskSource` 采样、`ScheduleBackend::apply` | LiteOS-M / OHOS 内核钩子、Ability/QoS 采样、`ScheduleBackend::apply` |
| **打包** | 无（库 + CLI） | RPM / SIG / openEuler 发行物 | OpenHarmony 系统组件 / 板级集成 |
| **依赖方向** | 不依赖 OS | → core | → core |
| **内核形态** | 不碰内核 | 策略部分跟 Linux 内核一起跑 | 策略部分跟 OHOS 内核一起跑 |

### 进内核的边界

**进内核的**：策略执行（优先级、时间片、抢占点）。可实现为 sched_ext 的 BPF 程序、CFS/EAS 式调度类补丁，或 OpenHarmony 内核的调度钩子，与内核一同编译、开机即生效。

**不进内核的**：ONNX 推理与训练。内核态无法运行 ONNX Runtime，强行移植是安全与维护灾难。现实形态是「内核侧只跑简化打分（预计算分数 + 规则 / BPF），复杂评估留在用户态定期刷新分数表」——延迟打到内核级，智能仍可迭代。

### 接入契约

两个接入库只实现 core 对外暴露的两个口，不实现第二套打分逻辑：

```rust
// 采集：把 OS 的任务状态采成 core 认识的形状
trait TaskSource {
    fn sample(&mut self) -> Vec<TaskContext>;
}

// 生效：把 core 的决策落成该 OS 的调度动作
trait ScheduleBackend {
    fn apply(&mut self, decision: &ScheduleDecision) -> Result<()>;
    fn refresh_scores(&mut self, scores: &[(TaskId, f64)]) -> Result<()>;
}
```

### 不变的铁律

价值公式 `D = V / (R + ε)`、ONNX 模型、优先级语义**只存在于 core**。接入库禁止各自实现一套打分，只允许做「采样 → 调 core → 写回内核」。

### 决策与生效路径

```
        ┌─────────────────────────────────────┐
        │              valueos core            │
        │  ValueAssessor → density → priority  │
        └───────────────┬─────────────────────┘
                        │ ScheduleDecision
        ┌───────────────┴─────────────────────┐
        │                                     │
┌───────▼────────┐                 ┌──────────▼─────────┐
│ valueos-       │                 │ valueos-           │
│ openeuler      │                 │ openharmony        │
│                │                 │                    │
│ TaskSource     │                 │ TaskSource         │
│  (eBPF/proc)   │                 │  (Ability/QoS)     │
│       │        │                 │       │            │
│       ▼        │                 │       ▼            │
│ Linux kernel   │                 │ OHOS / LiteOS-M    │
│ policy         │                 │ kernel policy      │
│ (sched_ext /   │                 │ (调度钩子)          │
│  调度类补丁)    │                 │                    │
└────────────────┘                 └────────────────────┘
```

### 未来接入其他 Linux（Ubuntu / Debian / …）

Ubuntu 与 openEuler 同属 Linux，内核策略层通用，差别只在打包（RPM vs DEB）与发行渠道。因此 **valueos-openeuler 中的内核策略层必须写成 Linux 通用，不绑死 openEuler**。接入 Ubuntu 时复用该 Linux 策略层，新增薄打包层即可，不需要第四套逻辑。

OpenHarmony（LiteOS-M）不是 Linux，属于新内核移植，走 valueos-openharmony 独立接入。
