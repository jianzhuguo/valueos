# ValueOS v0.1.0 发布清单

> 状态标记: [ ] 待办 / [x] 已完成 / [~] 进行中

---

## 一、代码

- [x] 核心框架编译通过（valueos-core）
- [x] ML 模型推理可用（valueos-model + ONNX）
- [x] 调度器完整流程（valueos-scheduler）
- [x] CLI 工具可用（valueos-cli: version/score/benchmark/start/status）
- [x] eBPF 数据采集骨架（已迁至 [valueos-openeuler](https://github.com/jianzhuguo/valueos-openeuler)：collector + sched_ext）
- [x] 密度公式调优（epsilon=0.5）
- [ ] SCHED_EXT BPF 程序编译（需 Linux 6.12+ 内核 + bpf-linker）
- [ ] SCHED_EXT 内核集成测试（需 Linux 6.12+ 环境）
- [ ] 代码风格检查通过（cargo clippy）
- [ ] 敏感信息扫描（无 API key / token 泄露）

## 二、模型

- [x] 社区版 3 维模型训练完成（4,291 参数）
- [x] ONNX 导出（community-3d-v1.onnx, 18.7KB）
- [x] INT8 量化（community-3d-v1-int8.onnx, 12.5KB）
- [x] 推理延迟达标（< 0.5ms，目标 < 2ms）
- [x] 训练脚本可用（tools/model-training/train.py）
- [ ] 模型 LICENSE 文件（与项目 Apache 2.0 一致）

## 三、测试

- [x] 单元测试：valueos-core（4 个）
- [x] 单元测试：valueos-model（3 个，含真实模型加载）
- [x] 单元测试：valueos-scheduler（2 个）
- [x] 单元测试：valueos-ebpf（3 个，随适配层迁至 valueos-openeuler）
- [x] 集成测试：端到端流程（4 个：规则引擎/ML 模型/状态追踪/密度排序）
- [x] 所有测试通过（16/16）

## 四、文档

- [x] 快速开始指南（docs/quickstart.md）
- [x] 架构文档（docs/architecture.md）
- [x] API 参考（docs/api-reference.md）
- [x] 贡献指南（CONTRIBUTING.md）
- [x] 变更日志（CHANGELOG.md）
- [x] README.md（架构图/快速开始/项目结构/链接）

## 五、GitHub 仓库

- [ ] 仓库设为公开
- [ ] Issue 模板（Bug 报告 / 功能请求）
- [ ] PR 模板
- [ ] GitHub Actions CI（.github/workflows/ci.yml）
- [ ] 分支保护规则（main 分支需 PR review）
- [ ] Release tag v0.1.0 + GitHub Release

## 六、社区

- [ ] Discord 服务器创建
- [ ] GitHub Discussions 开启
- [ ] 首篇技术博客（项目介绍 + 性能数据）
- [ ] Twitter/X 账号 + 首条推文

## 七、法务

- [x] Apache 2.0 LICENSE 文件

---

## 发布阻塞项

只有以下两项是发布 v0.1.0 的**硬阻塞**：

1. **SCHED_EXT 内核集成测试** - 需要 Linux 6.12+ 环境。代码已就绪，待环境验证。
2. **GitHub Actions CI** - 确保每次 PR 自动跑测试。

其余为发布后持续完善项。

---

## 下一步优先级

| 优先级 | 任务                | 前置条件            |
| --- | ----------------- | --------------- |
| P0  | SCHED_EXT 内核测试    | Linux 6.12+ 开发机 |
| P0  | GitHub Actions CI | 无               |
| P1  | 首篇技术博客            | 无               |
| P1  | Discord + Twitter | 无               |
| P2  | Issue/PR 模板       | GitHub 公开       |
