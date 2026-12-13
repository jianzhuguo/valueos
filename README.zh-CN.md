# ValueOS Scheduler

> 价值感知的Linux内核调度框架——让操作系统"理解"每个任务的价值

[English](README.md) | [中文](README.zh-CN.md)

[![CI](https://github.com/jianzhuguo/valueos/actions/workflows/ci.yml/badge.svg)](https://github.com/jianzhuguo/valueos/actions)
[![Crates.io](https://img.shields.io/crates/v/valueos-core.svg)](https://crates.io/crates/valueos-core)
[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)

## 什么是ValueOS？

ValueOS是一个基于机器学习的Linux内核级调度框架，通过eBPF和SCHED_EXT实现价值感知的任务调度。

**核心特性：**
- ML驱动的价值评估（3维/5维评分）
- 内核级实时调度（<2ms延迟）
- eBPF零侵入数据采集
- 价值密度调度算法

## 架构

```
┌─────────────────────────────────────────────┐
│                ValueOS                       │
│                                              │
│  ┌──────────────┐  ┌────────────────────┐   │
│  │ 价值评估引擎   │  │ 价值密度调度器      │   │
│  │ (ML/规则)     │─▶│ D = V / (R + ε)   │   │
│  └──────────────┘  └────────────────────┘   │
│          ▲                    │              │
│          │                    ▼              │
│  ┌──────────────┐  ┌────────────────────┐   │
│  │ eBPF数据采集  │  │ SCHED_EXT集成      │   │
│  └──────────────┘  └────────────────────┘   │
└─────────────────────────────────────────────┘
              Linux内核
```

## 快速开始

### 环境要求
- Linux内核 6.12+（支持SCHED_EXT）
- Rust 1.75+
- Ubuntu 24.04 LTS 或其他支持的发行版

### 安装

```bash
# 从 crates.io 安装 CLI
cargo install valueos-cli

# 或从源码编译
git clone https://github.com/jianzhuguo/valueos.git
cd valueos
cargo build --release
cargo install --path crates/valueos-cli
```

### 使用

```bash
# 查看帮助
valueos --help

# 评估任务价值
valueos score --pid 1234

# 运行基准测试
valueos benchmark --scenario financial

# 查看版本
valueos version

# 运行调度循环（demo 适配器）
valueos start                              # 一直跑到 Ctrl+C
valueos start --ticks 3 --interval 1       # 跑固定 tick 数
```

### 运行调度循环示例输出

```text
Loading assessment engine... OK (rule-based)
Starting assessment service... OK
ValueOS scheduler is running (demo adapters).
Running 3 tick(s), interval 1s.

[tick   1] tasks=3 avg_infer=0.03ms uptime=0s
[tick   2] tasks=3 avg_infer=0.02ms uptime=1s
[tick   3] tasks=3 avg_infer=0.02ms uptime=2s
```

每个 tick 执行 `TaskSource::sample → ValueOSScheduler::schedule → ScheduleBackend`。
带 SCHED_EXT wire 表的内核侧 demo 见
[valueos-openeuler](https://github.com/jianzhuguo/valueos-openeuler)。

## 项目结构

```
valueos/
├── crates/
│   ├── valueos-core/       # 核心库（价值评估、密度计算）
│   ├── valueos-model/      # ML模型推理（ONNX Runtime）
│   ├── valueos-scheduler/  # 决策流水线 + ValueOSRuntime + demo 适配
│   └── valueos-cli/        # 命令行工具（score / benchmark / start）
├── tools/
│   └── model-training/     # Python模型训练工具
├── benchmark/
│   └── scenarios/          # 基准测试场景
├── docs/                   # 文档
└── scripts/                # 脚本
```

面向具体操作系统的内核策略与打包在适配仓库中：

| 适配仓库 | 目标 |
|---------|------|
| [valueos-openeuler](https://github.com/jianzhuguo/valueos-openeuler) | Linux / openEuler（eBPF + SCHED_EXT、发行打包） |
| [valueos-openharmony](https://github.com/jianzhuguo/valueos-openharmony) | OpenHarmony / LiteOS-M（Ability/QoS 内核策略） |

### 调度循环

`ValueOSRuntime`（位于 `valueos-scheduler`）驱动每个 tick：

```text
TaskSource::sample  →  ValueOSScheduler::schedule  →  ScheduleBackend
        │                        │                         │
   操作系统任务状态          core 打分                   内核策略
                          D = V / (R + ε)
```

接入层只实现 `valueos-core::backend` 中的 `TaskSource` / `ScheduleBackend`。
`valueos start` 用 demo 适配器跑该循环；换成 `valueos-openeuler` 或
`valueos-openharmony` 即可作用于真实调度。详见 [architecture](docs/architecture.md)。

## Crates

| Crate | 说明 | crates.io |
|-------|------|-----------|
| `valueos-core` | 核心类型和算法 | [![ crates.io](https://img.shields.io/crates/v/valueos-core.svg)](https://crates.io/crates/valueos-core) |
| `valueos-model` | ONNX 模型推理 | [![crates.io](https://img.shields.io/crates/v/valueos-model.svg)](https://crates.io/crates/valueos-model) |
| `valueos-scheduler` | 决策流水线 + `ValueOSRuntime` | [![crates.io](https://img.shields.io/crates/v/valueos-scheduler.svg)](https://crates.io/crates/valueos-scheduler) |
| `valueos-cli` | CLI 工具 | [![crates.io](https://img.shields.io/crates/v/valueos-cli.svg)](https://crates.io/crates/valueos-cli) |

## 技术栈

| 组件 | 技术 | 说明 |
|------|------|------|
| 核心框架 | Rust | 性能、安全、现代系统语言 |
| eBPF | aya-rs | Rust eBPF框架 |
| ML推理 | ONNX Runtime | 模型推理 |
| CLI | clap | 命令行解析 |
| 异步运行时 | tokio | 异步IO |

## 性能指标

| 指标 | 目标值 |
|------|-------|
| 调度决策延迟 | < 2ms |
| 模型推理延迟 | < 1ms |
| CPU开销 | < 1% |
| 内存占用 | < 100MB |

## 文档

- [快速开始指南](docs/quickstart.md) - 30分钟跑通
- [架构文档](docs/architecture.md) - 系统设计详解
- [API 参考](docs/api-reference.md) - 完整接口文档
- [变更日志](CHANGELOG.md)

## 贡献

欢迎贡献！请查看 [CONTRIBUTING.md](CONTRIBUTING.md) 了解如何参与。

## 社区

- [GitHub Discussions](https://github.com/jianzhuguo/valueos/discussions)

## 许可证

Apache License 2.0 - 详见 [LICENSE](LICENSE)
