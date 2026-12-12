# Changelog

## v0.1.0 (2026-08)

### 核心框架

- 价值评估引擎：规则引擎 + ML 模型双模式
- 价值密度计算：D = V / (R + ε)
- 优先级调度：5 级优先级（Critical → Background）+ 时间片分配
- 数据类型：TaskContext、ValueVector、ScheduleDecision、SystemStatus

### ML 模型

- ONNX Runtime 推理引擎（ort 2.0.0-rc.13）
- 社区版 3 维模型：4,291 参数，推理延迟 < 0.5ms
- 模型训练脚本：合成数据生成、训练、ONNX 导出、INT8 量化

### CLI 工具

- `valueos version` - 版本信息
- `valueos status` - 调度器状态
- `valueos score --pid <PID>` - 任务价值评估
- `valueos start [--model <PATH>] [--ml]` - 启动调度服务
- `valueos benchmark --scenario <NAME>` - 基准测试

### 测试

- 单元测试覆盖所有核心模块
- 集成测试：端到端调度流程（规则引擎 + ML 模型）
- 推理延迟基准测试

### 待完成

- SCHED_EXT 内核集成（需要 Linux 6.12+）
- eBPF 数据采集模块
- 在线学习机制
- K8s 调度插件
