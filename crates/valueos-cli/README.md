# valueos-cli

CLI tool for the [ValueOS](https://github.com/jianzhuguo/valueos) value-aware scheduling framework.

## Install

```bash
cargo install valueos-cli
```

## Commands

```bash
valueos version                          # Version info
valueos score --pid <PID>                # Assess task value
valueos benchmark --scenario financial   # Run benchmark
valueos start [--model <PATH>] [--ml] [--ticks N] [--interval SECS]
valueos status                           # Scheduler status
```

License: Apache-2.0
