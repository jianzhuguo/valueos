use std::collections::HashMap;
use valueos_core::types::TaskContext;
use valueos_scheduler::{SchedulerConfig, ValueOSScheduler};

/// 模拟eBPF采集的任务事件
struct MockTaskEvent {
    pid: u32,
    task_type: &'static str,
    command: &'static str,
    cpu: f64,
    mem: f64,
    io: f64,
}

fn mock_ebpf_events() -> Vec<MockTaskEvent> {
    vec![
        // 高价值：交易引擎，高CPU低IO
        MockTaskEvent {
            pid: 1001,
            task_type: "system",
            command: "trading-engine",
            cpu: 0.85,
            mem: 0.3,
            io: 0.05,
        },
        // 高价值：API服务器
        MockTaskEvent {
            pid: 1002,
            task_type: "interactive",
            command: "api-server",
            cpu: 0.5,
            mem: 0.4,
            io: 0.1,
        },
        // 中等价值：用户任务
        MockTaskEvent {
            pid: 1003,
            task_type: "user",
            command: "python-train",
            cpu: 0.6,
            mem: 0.5,
            io: 0.15,
        },
        // 低价值：日志收集，低CPU高IO
        MockTaskEvent {
            pid: 1004,
            task_type: "background",
            command: "log-collector",
            cpu: 0.1,
            mem: 0.1,
            io: 0.8,
        },
        // 低价值：后台同步
        MockTaskEvent {
            pid: 1005,
            task_type: "background",
            command: "backup-sync",
            cpu: 0.05,
            mem: 0.05,
            io: 0.9,
        },
    ]
}

fn event_to_task(e: &MockTaskEvent) -> TaskContext {
    TaskContext {
        task_id: e.pid.to_string(),
        task_type: e.task_type.to_string(),
        pid: e.pid,
        ppid: 1,
        command: e.command.to_string(),
        cpu_usage: e.cpu,
        memory_usage: e.mem,
        io_wait: e.io,
        runtime: 120.0,
        user_id: Some(1000),
        features: HashMap::new(),
    }
}

#[test]
fn test_end_to_end_rule_engine() {
    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config).unwrap();

    let events = mock_ebpf_events();
    let decisions: Vec<_> = events
        .iter()
        .map(|e| {
            let task = event_to_task(e);
            scheduler.schedule(&task)
        })
        .collect();

    // 交易引擎应该获得高优先级 (High 或更好)
    let trading = &decisions[0];
    assert!(
        trading.priority <= valueos_core::types::Priority::High,
        "trading-engine should be High or better, got {:?}",
        trading.priority
    );

    // API服务器应该也是高优先级
    let api = &decisions[1];
    assert!(
        api.priority <= valueos_core::types::Priority::High,
        "api-server should be High or better, got {:?}",
        api.priority
    );

    // 背景任务的优先级应该低于系统任务
    let log = &decisions[3];
    assert!(
        log.priority > trading.priority,
        "log-collector should have lower priority than trading-engine: {:?} vs {:?}",
        log.priority,
        trading.priority
    );

    // 密度排序：系统 > 用户 > 背景
    assert!(
        decisions[0].density > decisions[3].density,
        "trading density {} should > log density {}",
        decisions[0].density,
        decisions[3].density
    );

    // 所有价值评分应该在 [0, 1] 范围内
    for (i, d) in decisions.iter().enumerate() {
        let v = d.value_vector.get("value").unwrap();
        let imp = d.value_vector.get("importance").unwrap();
        let emo = d.value_vector.get("emotion").unwrap();
        assert!(
            (0.0..=1.0).contains(&v),
            "task {} value out of range: {}",
            i,
            v
        );
        assert!(
            (0.0..=1.0).contains(&imp),
            "task {} importance out of range: {}",
            i,
            imp
        );
        assert!(
            (0.0..=1.0).contains(&emo),
            "task {} emotion out of range: {}",
            i,
            emo
        );
    }

    // 价值密度应该 > 0
    for d in &decisions {
        assert!(d.density > 0.0, "density should be positive");
    }

    // 高价值任务的时间片应该 >= 低价值任务的时间片
    assert!(
        trading.time_slice_ms.unwrap() >= log.time_slice_ms.unwrap(),
        "high priority tasks should get longer time slices"
    );

    // 打印结果便于调试
    for (e, d) in events.iter().zip(decisions.iter()) {
        println!(
            "{:20} {:<12} value={:.3} density={:.4} priority={:?} slice={}ms",
            e.command,
            e.task_type,
            d.value_vector.get("value").unwrap_or(0.0),
            d.density,
            d.priority,
            d.time_slice_ms.unwrap_or(0)
        );
    }
}

#[test]
fn test_end_to_end_with_ml_model() {
    let model_path = "../../tools/model-training/models/community-3d-v1.onnx";
    if !std::path::Path::new(model_path).exists() {
        eprintln!("Skipping ML integration test: model not found");
        return;
    }

    let config = SchedulerConfig {
        model_path: Some(model_path.to_string()),
        use_rule_engine: false,
        use_ml_model: true,
        resource_weights: None,
    };
    let scheduler = ValueOSScheduler::new(config).unwrap();

    let events = mock_ebpf_events();
    let mut results = Vec::new();

    for e in &events {
        let task = event_to_task(e);
        let decision = scheduler.schedule(&task);
        results.push((e.command, decision));
    }

    // 验证推理延迟 < 2ms
    let status = scheduler.status();
    assert!(
        status.avg_inference_latency_ms < 2.0,
        "avg inference latency {}ms exceeds 2ms target",
        status.avg_inference_latency_ms
    );

    // 验证所有评分有效
    for (name, d) in &results {
        let v = d.value_vector.get("value").unwrap();
        assert!((0.0..=1.0).contains(&v), "{}: invalid value {}", name, v);
    }

    for (name, d) in &results {
        println!(
            "{:20} value={:.3} importance={:.3} emotion={:.3} density={:.4} priority={:?}",
            name,
            d.value_vector.get("value").unwrap_or(0.0),
            d.value_vector.get("importance").unwrap_or(0.0),
            d.value_vector.get("emotion").unwrap_or(0.0),
            d.density,
            d.priority
        );
    }
}

#[test]
fn test_scheduler_status_tracking() {
    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config).unwrap();

    // 初始状态
    let status = scheduler.status();
    assert_eq!(status.active_tasks, 0);

    // 调度几个任务
    for e in mock_ebpf_events() {
        let task = event_to_task(&e);
        scheduler.schedule(&task);
    }

    // 验证统计
    let status = scheduler.status();
    assert_eq!(status.active_tasks, 5);
    assert!(status.avg_inference_latency_ms >= 0.0);
    assert!(!status.tasks_by_priority.is_empty());
}

#[test]
fn test_value_density_ordering() {
    let config = SchedulerConfig::default();
    let scheduler = ValueOSScheduler::new(config).unwrap();

    // 高价值低资源的任务
    let high = TaskContext {
        task_id: "high".to_string(),
        task_type: "system".to_string(),
        pid: 1,
        ppid: 1,
        command: "critical-task".to_string(),
        cpu_usage: 0.9,
        memory_usage: 0.1,
        io_wait: 0.05,
        runtime: 60.0,
        user_id: None,
        features: HashMap::new(),
    };

    // 低价值高资源的任务
    let low = TaskContext {
        task_id: "low".to_string(),
        task_type: "background".to_string(),
        pid: 2,
        ppid: 1,
        command: "background-task".to_string(),
        cpu_usage: 0.1,
        memory_usage: 0.1,
        io_wait: 0.9,
        runtime: 3600.0,
        user_id: Some(1000),
        features: HashMap::new(),
    };

    let d_high = scheduler.schedule(&high);
    let d_low = scheduler.schedule(&low);

    assert!(
        d_high.density > d_low.density,
        "high-value task should have higher density: {} vs {}",
        d_high.density,
        d_low.density
    );
    assert!(
        d_high.priority < d_low.priority,
        "high-value task should have higher priority: {:?} vs {:?}",
        d_high.priority,
        d_low.priority
    );
}
