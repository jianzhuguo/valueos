# How We Built a Value-Aware Linux Kernel Scheduler with ML and eBPF

> What if your OS could *understand* the difference between a latency-critical trading engine and a background log uploader — and schedule them accordingly, automatically?

## The Problem: All Tasks Are Not Equal

Linux's default scheduler (CFS — Completely Fair Scheduler) does exactly what it promises: it's *fair*. Every task gets an equal share of CPU time. But fairness isn't always what you want.

Consider a typical server running:

- A real-time trading engine (latency-sensitive, high business value)
- An Nginx reverse proxy (interactive, user-facing)
- A log aggregation service (background, can wait)
- A batch ML training job (throughput-oriented, resource-hungry)

CFS treats them all the same. The trading engine competes for CPU time with the log uploader. The result? Unpredictable latency spikes for critical workloads, while low-value tasks burn cycles that could be better spent elsewhere.

sysctl tweaks, `nice` values, and cgroups can help — but they require manual tuning per workload and don't adapt when conditions change. What we wanted was a scheduler that *understands* task value at runtime and allocates resources accordingly.

So we built one.

## Introducing ValueOS

ValueOS is an open-source Linux kernel scheduling framework that evaluates each task's **value**, **importance**, and **urgency** in real time, then allocates CPU priority based on **value density**.

The core idea is a single formula:

```
D(p) = V(p) / (R(p) + ε)
```

Where:
- **D(p)** is the task's value density (what drives scheduling decisions)
- **V(p)** is a composite value score across multiple dimensions
- **R(p)** is the task's resource consumption
- **ε** is an anti-division constant (default 0.5)

A high-value task consuming few resources gets a high density → priority boost. A low-value resource hog gets penalized. Simple in principle, powerful in practice.

## Architecture: Four Layers

```
┌─────────────────────────────────────────────┐
│                 ValueOS                      │
│                                              │
│  ┌──────────────┐  ┌────────────────────┐   │
│  │ Value Engine  │  │ Density Scheduler  │   │
│  │  (ML / Rules) │──▶ D = V / (R + ε)  │   │
│  └──────────────┘  └────────────────────┘   │
│          ▲                    │              │
│          │                    ▼              │
│  ┌──────────────┐  ┌────────────────────┐   │
│  │ eBPF Collector│  │ SCHED_EXT Engine   │   │
│  └──────────────┘  └────────────────────┘   │
└─────────────────────────────────────────────┘
              Linux Kernel
```

### Layer 1: eBPF Data Collection

We use eBPF tracepoints to collect per-task metrics from the kernel with zero code modifications — no recompiling the kernel, no kernel modules:

- `sched_switch` — context switches, CPU usage
- `mm_page_alloc` — memory pressure
- `block_rq_issue` — I/O wait time

The collector attaches via [aya-rs](https://aya-rs.dev/), a pure-Rust eBPF framework:

```rust
// Attach to kernel tracepoints
let program: &mut TracePoint = bpf
    .program_mut("handle_sched_switch")
    .ok_or_else(|| anyhow!("handle_sched_switch not found"))?
    .try_into()?;
program.load()?;
program.attach("sched", "sched_switch")?;
```

Events flow through a ring buffer to userspace via `tokio` channels — no polling, no busy-waiting.

### Layer 2: Value Assessment Engine

This is where the "intelligence" lives. We score each task on three dimensions:

| Dimension | What it measures | How |
|-----------|-----------------|-----|
| **Value** | Business value of the task | Task type base score × CPU/IO factors |
| **Importance** | How critical the task is | Task type + bonus (system +0.3, interactive +0.2) |
| **Urgency** | How time-sensitive it is | IO wait × 0.6 + CPU usage × 0.4 |

Two engines are available, and they're interchangeable via a trait:

```rust
pub trait ValueAssessor: Send + Sync {
    fn assess(&self, task: &TaskContext) -> ValueVector;
    fn name(&self) -> &str;
}
```

**Rule-based engine** — zero dependencies, works everywhere, deterministic:

```rust
let assessor = RuleBasedAssessor::new();
let score = assessor.assess(&task);
// score.dimensions["value"]      → 0.50
// score.dimensions["importance"] → 0.70
// score.dimensions["urgency"]    → 0.26
```

**ML engine** — ONNX Runtime, ~4,200 parameters, <0.5ms inference on CPU:

```python
# Model architecture (PyTorch)
encoder = nn.Sequential(nn.Linear(32, 64), nn.ReLU(), nn.Linear(64, 32), nn.ReLU())
value_head      = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
importance_head = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
urgency_head    = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
```

The model takes a 32-dimensional feature vector (CPU, memory, I/O, runtime, user ID, and 27 additional features) and outputs three scores in [0, 1]. The entire model is 18KB as ONNX — smaller than most web page favicons.

You can also **composite** both engines with weighted blending:

```rust
let mut composite = CompositeAssessor::new();
composite.add_assessor(Box::new(RuleBasedAssessor::new()), 0.3);
composite.add_assessor(Box::new(ml_assessor), 0.7);
```

### Layer 3: Value Density Scheduling

Once we have the value scores, we compute density:

```
V_composite = 0.4 × value + 0.35 × importance + 0.25 × urgency

R(p) = 0.4 × cpu_usage + 0.3 × memory_usage + 0.3 × io_wait

D(p) = V_composite / (R(p) + 0.5)
```

Density maps directly to priority tiers and time slices:

| Density | Priority | Time Slice | Example |
|---------|----------|------------|---------|
| ≥ 0.8 | Critical | 20ms | Trading engine, kernel threads |
| ≥ 0.6 | High | 15ms | Nginx, database |
| ≥ 0.4 | Medium | 10ms | User applications |
| ≥ 0.2 | Low | 5ms | Batch jobs |
| < 0.2 | Background | 2ms | Log uploaders, idle tasks |

There's also a **wait-time compensation** variant that boosts starving tasks:

```
P(p) = D(p) + α × wait_time(p)
```

This prevents low-value tasks from being starved indefinitely — they'll eventually accumulate enough wait time to get scheduled.

### Layer 4: SCHED_EXT Kernel Integration

[SCHED_EXT](https://github.com/sched-ext/scx) is a Linux 6.12+ feature that lets you write custom schedulers as BPF programs. ValueOS writes scheduling decisions into a BPF map that the kernel-side dispatch function reads:

```rust
pub fn process_event(&mut self, task: TaskContext) -> SchedDecision {
    let value_vector = self.assessor.assess(&task);
    let density = self.density_calc.calculate(&value_vector, &task, &weights);
    let decision = self.priority_scheduler.decide(&task, value_vector, density);

    // Convert to BPF-friendly integer format
    SchedDecision {
        pid: decision.task_id.parse().unwrap_or(0),
        priority: priority_to_u8(decision.priority),
        slice_us: decision.time_slice_ms.unwrap_or(10) * 1000,
        density_x10000: (density * 10000.0) as u32,
    }
}
```

The BPF-side scheduler picks up the decision and enforces it — no context switch to userspace required for the fast path.

## Performance

| Metric | Target | Measured |
|--------|--------|----------|
| Scheduling decision latency | < 2ms | — |
| ML model inference | < 1ms | 0.021ms avg |
| CPU overhead | < 1% | — |
| Memory footprint | < 100MB | — |
| Model size | — | 18KB (FP32) / 12.5KB (INT8) |

The ML model is deliberately tiny. At 4,291 parameters, inference is essentially a few matrix multiplications — the overhead is negligible compared to a single context switch (~1-5μs).

## Try It

### CLI (any platform)

```bash
cargo install valueos-cli

# Evaluate a running process
valueos score --pid 1234

# Run benchmark
valueos benchmark --scenario financial
```

### As a Rust Library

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

### Train Your Own Model

```bash
cd tools/model-training
pip install torch numpy onnx onnxruntime
python train.py --output models/ --epochs 200 --samples 50000
```

Swap in your own workload data for production-tuned value assessment.

## Design Decisions

A few things we debated along the way:

**Why Rust?** The scheduling path must be fast and safe. Rust gives us zero-cost abstractions, no GC pauses, and memory safety without a runtime. The eBPF story via aya-rs is also Rust-native.

**Why ONNX?** We wanted framework-agnostic model deployment. Train in PyTorch, export to ONNX, infer with onnxruntime. No Python dependency at runtime. The 18KB model loads in microseconds.

**Why a formula instead of just ML?** The density formula `D = V / (R + ε)` is interpretable. You can reason about *why* a task got a priority boost. Pure ML schedulers are opaque — ours combines ML for scoring with a deterministic formula for the final decision.

**Why SCHED_EXT?** It's the future of Linux scheduling. Before SCHED_EXT, writing a custom scheduler meant maintaining a kernel patch. Now it's a BPF program that loads at runtime. This is what makes ValueOS practical for production use.

## What's Next

- **5-dimensional value model** — adding fairness and dependency tracking
- **NUMA-aware scheduling** — CPU affinity based on memory topology
- **Container integration** — Kubernetes-aware value labels via pod annotations
- **Real workload benchmarks** — measuring tail latency improvements under production traffic

## Links

- **GitHub**: [github.com/jianzhuguo/valueos](https://github.com/jianzhuguo/valueos)
- **Docs**: [architecture](https://github.com/jianzhuguo/valueos/blob/main/docs/architecture.md) | [quickstart](https://github.com/jianzhuguo/valueos/blob/main/docs/quickstart.md) | [API reference](https://github.com/jianzhuguo/valueos/blob/main/docs/api-reference.md)
- **License**: Apache 2.0

---

*ValueOS is an open-source project. We'd love your feedback, contributions, and ideas. If you're working on Linux scheduling, eBPF, or ML systems — come say hi on [GitHub Discussions](https://github.com/jianzhuguo/valueos/discussions).*
