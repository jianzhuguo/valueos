use clap::{Parser, Subcommand};
use std::collections::HashMap;
use valueos_core::types::TaskContext;
use valueos_scheduler::{SchedulerConfig, ValueOSRuntime, ValueOSScheduler};

/// ValueOS - 价值感知调度框架
#[derive(Parser)]
#[command(name = "valueos")]
#[command(version = "0.1.0")]
#[command(about = "Value-aware scheduling framework for Linux", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 查看系统状态
    Status,
    /// 评估任务价值
    Score {
        /// 进程ID
        #[arg(short, long)]
        pid: u32,
    },
    /// 启动调度服务
    Start {
        /// 模型路径
        #[arg(short, long)]
        model: Option<String>,
        /// 使用ML模型
        #[arg(long)]
        ml: bool,
        /// Number of scheduling ticks to run (0 = run until Ctrl+C)
        #[arg(short, long, default_value_t = 0)]
        ticks: u64,
        /// Seconds between ticks
        #[arg(short, long, default_value_t = 1)]
        interval: u64,
    },
    /// 运行基准测试
    Benchmark {
        /// 测试场景
        #[arg(short, long, default_value = "financial")]
        scenario: String,
    },
    /// 显示版本信息
    Version,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 初始化日志
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Status => cmd_status(),
        Commands::Score { pid } => cmd_score(pid),
        Commands::Start {
            model,
            ml,
            ticks,
            interval,
        } => cmd_start(model, ml, ticks, interval).await,
        Commands::Benchmark { scenario } => cmd_benchmark(&scenario),
        Commands::Version => cmd_version(),
    }
}

fn cmd_status() -> anyhow::Result<()> {
    println!("ValueOS Scheduler");
    println!("=================");
    println!("Version:  {}", env!("CARGO_PKG_VERSION"));
    println!("Engine:   rule-based (default); ML via --ml --model <path>");
    println!("Runtime:  ValueOSRuntime — sample → decide → apply → refresh_scores");
    println!("Adapters: demo (built-in); real actuation in valueos-openeuler (valueos-linux-demo --apply nice|cgroup|sched-ext)");
    println!();
    println!("Commands:");
    println!("  valueos start [--ml --model <path>] [--ticks N] [--interval SECS]");
    println!("  valueos score --pid <PID>");
    println!("  valueos benchmark [--scenario <name>]");
    Ok(())
}

fn cmd_score(pid: u32) -> anyhow::Result<()> {
    // 创建调度器
    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config)?;

    // 模拟任务上下文 (实际应从/proc读取)
    let task = TaskContext {
        task_id: pid.to_string(),
        task_type: "user".to_string(),
        pid,
        ppid: 1,
        command: format!("process-{}", pid),
        cpu_usage: 0.5,
        memory_usage: 0.3,
        io_wait: 0.1,
        runtime: 60.0,
        user_id: Some(1000),
        features: HashMap::new(),
    };

    let decision = scheduler.schedule(&task);

    println!("Task {} ({}):", pid, task.command);
    println!(
        "  Value:       {:.2}",
        decision.value_vector.get("value").unwrap_or(0.0)
    );
    println!(
        "  Importance:  {:.2}",
        decision.value_vector.get("importance").unwrap_or(0.0)
    );
    println!(
        "  Emotion:     {:.2}",
        decision.value_vector.get("emotion").unwrap_or(0.0)
    );
    println!("  Density:     {:.4}", decision.density);
    println!("  Priority:    {:?}", decision.priority);
    println!("  Time slice:  {:?}ms", decision.time_slice_ms);

    Ok(())
}

async fn cmd_start(
    model: Option<String>,
    ml: bool,
    ticks: u64,
    interval_secs: u64,
) -> anyhow::Result<()> {
    println!("Starting ValueOS scheduler...");
    println!();

    let config = SchedulerConfig {
        model_path: model,
        use_rule_engine: !ml,
        use_ml_model: ml,
        resource_weights: None,
    };

    let scheduler = ValueOSScheduler::new(config)?;

    println!(
        "Loading assessment engine... OK ({})",
        scheduler.assessor_name()
    );

    // Demo adapters: full runtime loop without kernel access.
    // Swap in valueos-openeuler / valueos-openharmony for real scheduling.
    let mut runtime = ValueOSRuntime::new(
        scheduler,
        Box::new(valueos_scheduler::demo::DemoTaskSource::with_demo_workload()),
        Box::new(valueos_scheduler::demo::LoggingBackend::new()),
    );

    println!("Starting assessment service... OK");
    println!("ValueOS scheduler is running (demo adapters).");
    if ticks == 0 {
        println!();
        println!("Press Ctrl+C to stop.");
    } else {
        println!(
            "Running {} tick(s), interval {}s.",
            ticks,
            interval_secs.max(1)
        );
    }

    let mut remaining = ticks;
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(1)));
    interval.tick().await; // first immediate tick

    loop {
        if ticks != 0 && remaining == 0 {
            break;
        }

        let report = runtime.tick()?;
        tracing::info!(
            "tick={} sampled={} applied={} scores={}",
            report.tick,
            report.sampled,
            report.applied,
            report.scores_refreshed
        );
        let status = runtime.status();
        println!(
            "[tick {:>3}] tasks={} avg_infer={:.2}ms uptime={}s",
            report.tick,
            status.active_tasks,
            status.avg_inference_latency_ms,
            status.uptime_seconds
        );

        if ticks != 0 {
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }

        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = interval.tick() => {}
        }
    }

    println!();
    println!(
        "Shutting down ValueOS scheduler... ({} ticks completed)",
        runtime.ticks_completed()
    );
    Ok(())
}

fn cmd_benchmark(scenario: &str) -> anyhow::Result<()> {
    println!("Running benchmark: {}", scenario);
    println!();

    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config)?;

    // 创建测试任务
    let tasks = vec![
        TaskContext {
            task_id: "critical-1".to_string(),
            task_type: "system".to_string(),
            pid: 1001,
            ppid: 1,
            command: "trading-engine".to_string(),
            cpu_usage: 0.8,
            memory_usage: 0.3,
            io_wait: 0.05,
            runtime: 300.0,
            user_id: None,
            features: HashMap::new(),
        },
        TaskContext {
            task_id: "high-1".to_string(),
            task_type: "interactive".to_string(),
            pid: 1002,
            ppid: 1,
            command: "api-server".to_string(),
            cpu_usage: 0.5,
            memory_usage: 0.4,
            io_wait: 0.1,
            runtime: 120.0,
            user_id: Some(1000),
            features: HashMap::new(),
        },
        TaskContext {
            task_id: "low-1".to_string(),
            task_type: "background".to_string(),
            pid: 1003,
            ppid: 1,
            command: "log-collector".to_string(),
            cpu_usage: 0.1,
            memory_usage: 0.1,
            io_wait: 0.8,
            runtime: 600.0,
            user_id: Some(1000),
            features: HashMap::new(),
        },
    ];

    println!(
        "{:<15} {:<15} {:<10} {:<10} {:<15}",
        "Task", "Type", "Value", "Density", "Priority"
    );
    println!("{}", "-".repeat(70));

    for task in &tasks {
        let decision = scheduler.schedule(task);
        println!(
            "{:<15} {:<15} {:<10.2} {:<10.4} {:<15?}",
            task.task_id,
            task.task_type,
            decision.value_vector.get("value").unwrap_or(0.0),
            decision.density,
            decision.priority
        );
    }

    println!();
    let status = scheduler.status();
    println!("Benchmark Results:");
    println!("  Active tasks: {}", status.active_tasks);
    println!(
        "  Avg inference time: {:.2}ms",
        status.avg_inference_latency_ms
    );
    println!("  Tasks by priority: {:?}", status.tasks_by_priority);

    Ok(())
}

fn cmd_version() -> anyhow::Result<()> {
    println!("valueos {}", env!("CARGO_PKG_VERSION"));
    println!("Value-aware scheduling framework for Linux");
    println!("License: Apache-2.0");
    Ok(())
}
