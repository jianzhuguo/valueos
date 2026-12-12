# Contributing to ValueOS

感谢你对 ValueOS 的兴趣！以下是参与贡献的方式。

## 开发环境

```bash
# 克隆仓库
git clone https://github.com/valueos/valueos-scheduler.git
cd valueos-scheduler

# 编译
cargo build

# 运行测试
cargo test
```

### 环境要求

- Rust 1.75+
- （可选）Python 3.10+ 用于模型训练
- （可选）Linux 6.12+ 用于 SCHED_EXT 开发

## 提交代码

1. Fork 仓库
2. 创建特性分支 (`git checkout -b feature/my-feature`)
3. 提交更改 (`git commit -m 'Add my feature'`)
4. 推送分支 (`git push origin feature/my-feature`)
5. 创建 Pull Request

## 代码规范

- 运行 `cargo fmt` 格式化代码
- 运行 `cargo clippy` 检查 lint
- 确保 `cargo test` 全部通过
- 新功能需要添加测试

## 提交信息格式

```
<类型>: <简短描述>

<详细说明（可选）>
```

类型：`feat` / `fix` / `docs` / `refactor` / `test` / `chore`

## 报告 Bug

使用 GitHub Issues 报告 Bug，请包含：
- 操作系统和内核版本
- Rust 版本 (`rustc --version`)
- 复现步骤
- 期望行为 vs 实际行为

## 许可证

提交的代码将按 Apache License 2.0 发布。
