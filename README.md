# ValueOS Scheduler

> A value-aware Linux kernel scheduling framework — making the OS *understand* the value of every task.

[English](README.md) | [中文](README.zh-CN.md)

[![CI](https://github.com/jianzhuguo/valueos/actions/workflows/ci.yml/badge.svg)](https://github.com/jianzhuguo/valueos/actions)
[![Crates.io](https://img.shields.io/crates/v/valueos-core.svg)](https://crates.io/crates/valueos-core)
[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

## What is ValueOS?

ValueOS is a machine-learning-driven Linux kernel scheduling framework that performs **value-aware task scheduling** via [eBPF](https://ebpf.io/) and [SCHED_EXT](https://github.com/sched-ext/scx).

Traditional schedulers treat all tasks equally. ValueOS evaluates each task's **value**, **importance**, and **urgency** in real time, then allocates CPU priority and time slices based on **value density** — giving critical workloads more resources without manual tuning.

**Key Features:**

- **ML-driven value assessment** — 3-dimensional scoring (value / importance / urgency)
- **Sub-2ms kernel-level scheduling decisions** — meets real-time constraints
- **Zero-overhead data collection** — eBPF probes, no kernel code modifications
- **Value density scheduling algorithm** — `D = V / (R + ε)` drives priority assignment
- **ONNX Runtime inference** — 18KB model, <0.5ms latency on CPU
- **Extensible** — plug in custom ONNX models trained on your own workload data

## Architecture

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

**Data flow:**

1. **eBPF probes** collect CPU usage, memory pressure, I/O wait, and other per-task metrics from the kernel — no code changes required.
2. **Value engine** (rule-based or ML) scores each task on three dimensions: value, importance, and urgency.
3. **Density scheduler** computes value density `D = V / (R + ε)`, maps it to a priority tier (Critical → Background), and assigns time slices (2–20ms).
4. **SCHED_EXT** injects scheduling decisions back into the kernel in real time (Linux 6.12+).

## Quick Start

### Prerequisites

| Dependency | Version | Notes |
|------------|---------|-------|
| Rust | 1.75+ | Build framework |
| Linux kernel | 6.12+ | SCHED_EXT support (required only for kernel-level scheduling) |
| Python | 3.10+ | Model training (optional) |

> **Windows / macOS**: The CLI and core libraries compile and run on all platforms (rule engine + ML inference). Kernel-level SCHED_EXT scheduling requires Linux.

### Install

```bash
# Install CLI from crates.io
cargo install valueos-cli

# Or build from source
git clone https://github.com/jianzhuguo/valueos.git
cd valueos
cargo build --release
cargo install --path crates/valueos-cli
```

Verify:

```bash
valueos version
# Output:
# valueos 0.1.0
# Value-aware scheduling framework for Linux
# License: Apache-2.0
```

### Evaluate a Task

```bash
valueos score --pid 1234
```

Sample output:

```
Task 1234 (process-1234):
  Value:       0.50
  Importance:  0.70
  Emotion:     0.26
  Density:     0.6219
  Priority:    High
  Time slice:  Some(15)ms
```

### Run the Scheduling Loop

```bash
valueos start                              # run until Ctrl+C
valueos start --ticks 3 --interval 1       # finite run
```

Sample output (demo adapters):

```text
Loading assessment engine... OK (rule-based)
Starting assessment service... OK
ValueOS scheduler is running (demo adapters).
Running 3 tick(s), interval 1s.

[tick   1] tasks=3 avg_infer=0.03ms uptime=0s
[tick   2] tasks=3 avg_infer=0.02ms uptime=1s
[tick   3] tasks=3 avg_infer=0.02ms uptime=2s
```

Each tick runs `TaskSource::sample → ValueOSScheduler::schedule → ScheduleBackend`.
For a kernel-facing demo with the SCHED_EXT wire table, see
[valueos-openeuler](https://github.com/jianzhuguo/valueos-openeuler).

### Run Benchmarks

```bash
valueos benchmark --scenario financial
```

### Use the ML Model (Optional)

```bash
# Train a model
cd tools/model-training
pip install torch numpy onnx onnxruntime
python train.py --output models/

# Start with ML
valueos start --model tools/model-training/models/community-3d-v1.onnx --ml
```

## Usage as a Rust Library

Add to your `Cargo.toml`:

```toml
[dependencies]
valueos-core = { git = "https://github.com/jianzhuguo/valueos.git" }
valueos-scheduler = { git = "https://github.com/jianzhuguo/valueos.git" }
```

```rust
use std::collections::HashMap;
use valueos_core::types::TaskContext;
use valueos_scheduler::{SchedulerConfig, ValueOSScheduler};

fn main() -> anyhow::Result<()> {
    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config)?;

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
        features: HashMap::new(),
    };

    let decision = scheduler.schedule(&task);
    println!("Priority: {:?}", decision.priority);
    println!("Density:  {:.4}", decision.density);

    Ok(())
}
```

See the [Quickstart Guide](docs/quickstart.md) for more examples, including custom ONNX models and standalone assessor usage.

## Project Structure

```
valueos/
├── crates/
│   ├── valueos-core/       # Core library (types, value engine, density calc)
│   ├── valueos-model/      # ML model inference (ONNX Runtime)
│   ├── valueos-scheduler/  # Decision pipeline + ValueOSRuntime + demo adapters
│   └── valueos-cli/        # CLI tool (score / benchmark / start)
├── tools/
│   └── model-training/     # Python model training scripts
├── benchmark/
│   └── scenarios/          # Benchmark scenarios
├── docs/                   # Documentation
└── scripts/                # Helper scripts
```

OS-specific kernel policy and packaging live in adapter repositories:

| Adapter | Target |
|---------|--------|
| [valueos-openeuler](https://github.com/jianzhuguo/valueos-openeuler) | Linux / openEuler (eBPF + SCHED_EXT, distro packaging) |
| [valueos-openharmony](https://github.com/jianzhuguo/valueos-openharmony) | OpenHarmony / LiteOS-M (Ability/QoS kernel policy) |

### Scheduling loop

`ValueOSRuntime` (in `valueos-scheduler`) drives one tick as:

```text
TaskSource::sample  →  ValueOSScheduler::schedule  →  ScheduleBackend
        │                        │                         │
   OS task state          core scoring              kernel policy
                          D = V / (R + ε)
```

Adapters plug in via the `TaskSource` / `ScheduleBackend` traits from `valueos-core::backend`.
`valueos start` runs this loop against demo adapters; swap in `valueos-openeuler` or
`valueos-openharmony` for real scheduling. See [architecture](docs/architecture.md).

## Crates

| Crate | Description | crates.io |
|-------|-------------|-----------|
| `valueos-core` | Core types and algorithms | [![crates.io](https://img.shields.io/crates/v/valueos-core.svg)](https://crates.io/crates/valueos-core) |
| `valueos-model` | ONNX model inference | [![crates.io](https://img.shields.io/crates/v/valueos-model.svg)](https://crates.io/crates/valueos-model) |
| `valueos-scheduler` | Decision pipeline + `ValueOSRuntime` | [![crates.io](https://img.shields.io/crates/v/valueos-scheduler.svg)](https://crates.io/crates/valueos-scheduler) |
| `valueos-cli` | CLI tool | [![crates.io](https://img.shields.io/crates/v/valueos-cli.svg)](https://crates.io/crates/valueos-cli) |

## Tech Stack

| Component | Technology | Purpose |
|-----------|-----------|---------|
| Core framework | Rust | Performance, safety, modern systems language |
| eBPF | aya-rs | Rust-native eBPF framework |
| ML inference | ONNX Runtime | Model loading and inference |
| CLI | clap | Argument parsing |
| Async runtime | tokio | Async I/O |

## Performance Targets

| Metric | Target |
|--------|--------|
| Scheduling decision latency | < 2ms |
| ML model inference latency | < 1ms |
| CPU overhead | < 1% |
| Memory footprint | < 100MB |

## How It Works: Value Density

The core scheduling formula:

```
D(p) = V(p) / (R(p) + ε)
```

- **V(p)** — composite value score = γ₁ × value + γ₂ × importance + γ₃ × urgency
- **R(p)** — resource cost = λ₁ × CPU + λ₂ × memory + λ₃ × I/O
- **ε** — anti-division constant (default 0.5)

Higher density → higher priority → longer time slice.

| Density Range | Priority | Time Slice |
|---------------|----------|------------|
| ≥ 0.8 | Critical | 20ms |
| ≥ 0.6 | High | 15ms |
| ≥ 0.4 | Medium | 10ms |
| ≥ 0.2 | Low | 5ms |
| < 0.2 | Background | 2ms |

## Use Cases

- **Data centers** — distinguish critical services from background batch jobs, boosting throughput for high-value workloads
- **Financial trading** — ultra-low-latency scheduling for time-critical transaction pipelines
- **Cloud-native / Kubernetes** — node-level intelligent scheduling beyond cgroup limits
- **Mixed workloads** — automatically prioritize interactive tasks over background processing
- **Real-time systems** — kernel-level <2ms scheduling decisions for latency-sensitive applications

## Documentation

- [Quickstart Guide](docs/quickstart.md) — get running in 30 minutes
- [Architecture](docs/architecture.md) — system design deep dive
- [API Reference](docs/api-reference.md) — complete interface docs
- [Changelog](CHANGELOG.md)

## Contributing

Contributions are welcome! Please see [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines.

## Community

- [GitHub Discussions](https://github.com/jianzhuguo/valueos/discussions)

## License

Apache License 2.0 — see [LICENSE](LICENSE) for details.
