# 我们如何用 ML + eBPF 构建了一个"价值感知"的 Linux 内核调度器

> 如果操作系统能自动分辨：哪个是延迟敏感的交易引擎，哪个是无关紧要的日志上传服务——然后按"价值"分配 CPU 时间，会怎样？

## 问题：所有任务并不平等

Linux 默认调度器 CFS（完全公平调度器）名副其实——它追求的是**公平**。每个任务获得等量的 CPU 时间。

但公平并不总是你想要的。

想象一台典型的服务器，同时跑着：

- 实时交易引擎（延迟敏感，业务价值极高）
- Nginx 反向代理（交互式，面向用户）
- 日志采集服务（后台，可以等）
- ML 批处理训练任务（吞吐导向，吃资源）

CFS 对它们一视同仁。交易引擎和日志上传器抢同一块 CPU 时间。结果？关键任务出现不可预测的延迟毛刺，低价值任务却在白白消耗算力。

`nice` 值、cgroups、sysctl 调优可以帮忙——但需要手动配置，且无法随负载变化自适应。

我们想要的是一个**能理解任务价值、自动分配资源**的调度器。

于是我们造了一个。

## ValueOS：价值感知调度框架

ValueOS 是一个开源的 Linux 内核级调度框架。它实时评估每个任务的**价值**、**重要性**和**紧急度**，然后基于**价值密度**分配 CPU 优先级。

核心就是一个公式：

```
D(p) = V(p) / (R(p) + ε)
```

- **D(p)**：任务的价值密度（决定调度优先级的核心指标）
- **V(p)**：多维度综合价值评分
- **R(p)**：任务的资源消耗
- **ε**：防除零常数（默认 0.5）

高价值 + 低资源消耗 → 高密度 → 优先级提升。反之则被降级。原理简单，效果显著。

## 架构：四层流水线

```
┌─────────────────────────────────────────────┐
│                 ValueOS                      │
│                                              │
│  ┌──────────────┐  ┌────────────────────┐   │
│  │ 价值评估引擎  │  │ 价值密度调度器      │   │
│  │ (ML / 规则)   │──▶ D = V / (R + ε)  │   │
│  └──────────────┘  └────────────────────┘   │
│          ▲                    │              │
│          │                    ▼              │
│  ┌──────────────┐  ┌────────────────────┐   │
│  │ eBPF 采集层  │  │ SCHED_EXT 引擎     │   │
│  └──────────────┘  └────────────────────┘   │
└─────────────────────────────────────────────┘
              Linux 内核
```

### 第一层：eBPF 零侵入数据采集

我们通过 eBPF tracepoint 从内核采集每个任务的运行指标——**不需要修改内核代码，不需要内核模块**：

- `sched_switch` — 上下文切换、CPU 使用率
- `mm_page_alloc` — 内存压力
- `block_rq_issue` — I/O 等待时间

采集器通过 [aya-rs](https://aya-rs.dev/)（纯 Rust eBPF 框架）挂载到内核 tracepoint：

```rust
// 挂载到内核 tracepoint
let program: &mut TracePoint = bpf
    .program_mut("handle_sched_switch")
    .ok_or_else(|| anyhow!("handle_sched_switch not found"))?
    .try_into()?;
program.load()?;
program.attach("sched", "sched_switch")?;
```

事件通过 ring buffer + tokio channel 异步传递到用户态——无轮询，无忙等。

### 第二层：价值评估引擎

这是"智能"所在。每个任务在三个维度上被打分：

| 维度 | 衡量什么 | 计算方式 |
|------|---------|---------|
| **价值 (Value)** | 任务的业务价值 | 任务类型基准分 × CPU/IO 因子 |
| **重要性 (Importance)** | 任务的关键程度 | 任务类型 + 加成（system +0.3, interactive +0.2） |
| **紧急度 (Urgency)** | 任务的时间敏感度 | IO 等待 × 0.6 + CPU 使用 × 0.4 |

两套评估引擎可选，通过 trait 无缝切换：

```rust
pub trait ValueAssessor: Send + Sync {
    fn assess(&self, task: &TaskContext) -> ValueVector;
    fn name(&self) -> &str;
}
```

**规则引擎** — 零依赖，跨平台，确定性输出：

```rust
let assessor = RuleBasedAssessor::new();
let score = assessor.assess(&task);
// score.dimensions["value"]      → 0.50
// score.dimensions["importance"] → 0.70
// score.dimensions["urgency"]    → 0.26
```

**ML 引擎** — ONNX Runtime 推理，约 4200 参数，CPU 推理延迟 <0.5ms：

```python
# 模型架构 (PyTorch)
encoder = nn.Sequential(nn.Linear(32, 64), nn.ReLU(), nn.Linear(64, 32), nn.ReLU())
value_head      = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
importance_head = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
urgency_head    = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
```

模型输入 32 维特征向量（CPU、内存、I/O、运行时间、用户 ID 等），输出三个 [0, 1] 分数。整个 ONNX 模型只有 **18KB**——比大多数网站的 favicon 还小。

两套引擎还可以**加权融合**：

```rust
let mut composite = CompositeAssessor::new();
composite.add_assessor(Box::new(RuleBasedAssessor::new()), 0.3);
composite.add_assessor(Box::new(ml_assessor), 0.7);
```

### 第三层：价值密度调度算法

拿到价值评分后，计算价值密度：

```
V_composite = 0.4 × value + 0.35 × importance + 0.25 × urgency

R(p) = 0.4 × cpu_usage + 0.3 × memory_usage + 0.3 × io_wait

D(p) = V_composite / (R(p) + 0.5)
```

密度直接映射到优先级和时间片：

| 密度范围 | 优先级 | 时间片 | 典型任务 |
|---------|--------|--------|---------|
| ≥ 0.8 | Critical | 20ms | 交易引擎、内核线程 |
| ≥ 0.6 | High | 15ms | Nginx、数据库 |
| ≥ 0.4 | Medium | 10ms | 普通用户应用 |
| ≥ 0.2 | Low | 5ms | 批处理任务 |
| < 0.2 | Background | 2ms | 日志上传、空闲任务 |

还有一个**等待时间补偿**变体，防止低价值任务被永久饿死：

```
P(p) = D(p) + α × wait_time(p)
```

低价值任务等待时间越长，补偿越大，最终会被调度执行。

### 第四层：SCHED_EXT 内核集成

[SCHED_EXT](https://github.com/sched-ext/scx) 是 Linux 6.12+ 引入的新特性，允许用 BPF 程序实现自定义调度策略。ValueOS 将调度决策写入 BPF map，内核端的 dispatch 函数读取并执行：

```rust
pub fn process_event(&mut self, task: TaskContext) -> SchedDecision {
    let value_vector = self.assessor.assess(&task);
    let density = self.density_calc.calculate(&value_vector, &task, &weights);
    let decision = self.priority_scheduler.decide(&task, value_vector, density);

    // 转换为 BPF 友好的整数格式（内核态避免浮点运算）
    SchedDecision {
        pid: decision.task_id.parse().unwrap_or(0),
        priority: priority_to_u8(decision.priority),
        slice_us: decision.time_slice_ms.unwrap_or(10) * 1000,
        density_x10000: (density * 10000.0) as u32,
    }
}
```

BPF 端调度器直接读取决策并执行——快速路径无需切换到用户态。

## 性能指标

| 指标 | 目标值 | 实测值 |
|------|--------|--------|
| 调度决策延迟 | < 2ms | — |
| ML 模型推理 | < 1ms | 0.021ms（平均） |
| CPU 开销 | < 1% | — |
| 内存占用 | < 100MB | — |
| 模型大小 | — | 18KB (FP32) / 12.5KB (INT8) |

ML 模型故意做得极小。4291 个参数，推理本质上就是几次矩阵乘法——开销比一次上下文切换（约 1-5μs）还小。

## 快速体验

### CLI（任意平台）

```bash
cargo install valueos-cli

# 评估运行中的进程
valueos score --pid 1234

# 运行基准测试
valueos benchmark --scenario financial
```

### 作为 Rust 库使用

```rust
use valueos_scheduler::{SchedulerConfig, ValueOSScheduler};
use valueos_core::types::TaskContext;

let scheduler = ValueOSScheduler::new(SchedulerConfig::default())?;

let task = TaskContext {
    task_id: "1234".into(),
    task_type: "interactive".into(),
    pid: 1234,
    ppid: 1,
    command: "nginx".into(),
    cpu_usage: 0.3,
    memory_usage: 0.2,
    io_wait: 0.1,
    runtime: 60.0,
    user_id: Some(1000),
    features: Default::default(),
};

let decision = scheduler.schedule(&task);
// decision.priority → High
// decision.density  → 0.6219
// decision.time_slice_ms → Some(15)
```

### 训练自己的模型

```bash
cd tools/model-training
pip install torch numpy onnx onnxruntime
python train.py --output models/ --epochs 200 --samples 50000
```

替换为你自己的业务数据，即可训练生产环境定制的价值评估模型。

## 设计决策：为什么这样选

**为什么用 Rust？** 调度路径必须快且安全。Rust 提供零开销抽象、无 GC 停顿、无运行时的内存安全。eBPF 生态通过 aya-rs 也是 Rust 原生的。

**为什么用 ONNX？** 模型框架无关。PyTorch 训练，导出 ONNX，onnxruntime 推理。运行时无 Python 依赖。18KB 的模型加载只需微秒级。

**为什么用公式而不是纯 ML？** 密度公式 `D = V / (R + ε)` 是可解释的——你能分析出一个任务**为什么**获得优先级提升。纯 ML 调度器是黑盒。我们的方式是：ML 负责打分，确定性公式负责最终决策。

**为什么用 SCHED_EXT？** 这是 Linux 调度的未来。在 SCHED_EXT 之前，写自定义调度器意味着维护内核补丁。现在它是一个运行时加载的 BPF 程序。这让 ValueOS 真正具备了生产可用性。

## 下一步规划

- **5 维价值模型** — 增加公平性和依赖追踪维度
- **NUMA 感知调度** — 基于内存拓扑设置 CPU 亲和性
- **容器集成** — 通过 Pod 注解实现 Kubernetes 感知的价值标签
- **真实负载基准测试** — 在生产流量下测量尾延迟改善

## 链接

- **GitHub**：[github.com/jianzhuguo/valueos](https://github.com/jianzhuguo/valueos)
- **文档**：[架构设计](https://github.com/jianzhuguo/valueos/blob/main/docs/architecture.md) | [快速开始](https://github.com/jianzhuguo/valueos/blob/main/docs/quickstart.md) | [API 参考](https://github.com/jianzhuguo/valueos/blob/main/docs/api-reference.md)
- **协议**：Apache 2.0

---

*ValueOS 是一个开源项目，欢迎 Star、Issue 和 PR。如果你也在研究 Linux 调度、eBPF 或 ML 系统，欢迎来 [GitHub Discussions](https://github.com/jianzhuguo/valueos/discussions) 交流。*
