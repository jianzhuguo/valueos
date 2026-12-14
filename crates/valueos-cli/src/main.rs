use clap::{Parser, Subcommand};
use std::collections::HashMap;
use std::io::Read;
use valueos_core::density::{DensityCalculator, ResourceWeights};
use valueos_core::embodied::{
    gate_for, EmbodiedAssessor, EmbodiedMeta, FeedbackTracker, RobotMode, TaskClass, TaskOutcome,
};
use valueos_core::priority::PriorityScheduler;
use valueos_core::types::TaskContext;
use valueos_core::value::ValueAssessor;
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
    /// 具身打分（stdin 读 TaskContext JSON，stdout 输出 U/I/E/F 决策 JSON）
    ScoreEmbodied {
        /// 机器人模式: emergency|locomotion|manipulation|interaction|charging
        #[arg(long, default_value = "manipulation")]
        mode: String,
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
        Commands::ScoreEmbodied { mode } => cmd_score_embodied(&mode),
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

/// 具身打分 JSON 接口：TaskContext JSON 进 → U/I/E/F 决策 JSON 出。
///
/// 输入两种形态：裸 `TaskContext`，或信封
/// `{"task": TaskContext, "feedback": [{task_id, wcet_us, deadline_missed, exec_us}]}`。
/// feedback 是执行观测，经 `FeedbackTracker` 做 U/R 修正（草案 §2.4/§3.5）；
/// 打分与修正只在 core，调用方（如 RoboFrame 适配器）只做映射。
fn cmd_score_embodied(mode_label: &str) -> anyhow::Result<()> {
    let mode = RobotMode::from_label(mode_label).ok_or_else(|| {
        anyhow::anyhow!(
            "unknown mode '{mode_label}' (emergency|locomotion|manipulation|interaction|charging)"
        )
    })?;

    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input)?;
    let value: serde_json::Value = serde_json::from_str(&input)?;

    let (task, observations) = if value.get("task").is_some() {
        let task: TaskContext = serde_json::from_value(
            value
                .get("task")
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("missing task"))?,
        )?;
        let mut observations = Vec::new();
        for item in value
            .get("feedback")
            .and_then(|f| f.as_array())
            .into_iter()
            .flatten()
        {
            let outcome = TaskOutcome {
                deadline_missed: item
                    .get("deadline_missed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                exec_us: item.get("exec_us").and_then(|v| v.as_f64()).unwrap_or(0.0),
            };
            let task_id = item
                .get("task_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let wcet_us = item.get("wcet_us").and_then(|v| v.as_f64()).unwrap_or(0.0);
            observations.push((task_id, wcet_us, outcome));
        }
        (task, observations)
    } else {
        (serde_json::from_value(value)?, Vec::new())
    };

    let mut feedback = FeedbackTracker::new();
    for (task_id, wcet_us, outcome) in &observations {
        feedback.record(task_id, *wcet_us, *outcome);
    }

    let class = TaskClass::from_task_type(&task.task_type);
    let meta = EmbodiedMeta::from_task(&task);
    let assessor = EmbodiedAssessor::new();
    let density = DensityCalculator::new().with_weights(ResourceWeights::embodied());
    let decider = PriorityScheduler::new();
    let weights = mode.weights().to_map();

    let vv = feedback.correct_vector(assessor.assess(&task), &task.task_id);
    let v = vv.composite_score(&weights);
    let r = feedback.correct_resource(density.resource_consumption(&task), &task.task_id);
    let d = density.density_of(v, r);
    let decision = decider.decide(&task, vv, d);
    let gate = gate_for(class, meta.criticality);

    let out = serde_json::json!({
        "task_id": task.task_id,
        "task_class": class.as_str(),
        "mode": mode_label,
        "urgency": (EmbodiedAssessor::urgency(&meta) + feedback.urgency_boost(&task.task_id)).min(1.0),
        "importance": EmbodiedAssessor::importance(&meta, class),
        "experience": EmbodiedAssessor::experience(&meta, class),
        "freshness": EmbodiedAssessor::freshness(&meta),
        "urgency_boost": feedback.urgency_boost(&task.task_id),
        "resource_penalty": feedback.resource_penalty(&task.task_id),
        "v": v,
        "r": r,
        "d": d,
        "priority": format!("{:?}", decision.priority),
        "gate": format!("{:?}", gate),
    });
    println!("{}", serde_json::to_string(&out)?);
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
