//! 具身智能任务打分：任务类别、机器人模式与价值维度（U/I/E/F）。
//!
//! 设计文档：`valueos-openharmony/docs/embodied-ai-architecture.md` §2–§4。
//! 打分公式属于 core 铁律范畴——adapter 只做映射，不重新打分。
//!
//! 与通用三维度（value/importance/emotion）的关系：具身模式下改用
//! urgency / importance / experience / freshness 四维加权，安全类任务
//! 走执行门槛通道、不参与价值竞争（[`Gate`]）。

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::types::{Priority, TaskContext, ValueVector};
use crate::value::ValueAssessor;

/// 任务类别（架构草案 §2.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TaskClass {
    /// C0 安全监控（急停、力矩限制、碰撞检测）
    Safety,
    /// C1 运动控制（关节伺服、力控、姿态稳定）
    Control,
    /// C2 感知（SLAM、触觉、听觉前端）
    Perception,
    /// C2 规划决策（运动/抓取/任务规划）
    Planning,
    /// C3 人机交互（语音合成、表情、对话）
    Interaction,
    /// C3 系统/后台（日志、遥测、OTA）
    System,
}

impl TaskClass {
    /// `TaskContext::task_type` 中的标签。
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskClass::Safety => "safety",
            TaskClass::Control => "control",
            TaskClass::Perception => "perception",
            TaskClass::Planning => "planning",
            TaskClass::Interaction => "interaction",
            TaskClass::System => "system",
        }
    }

    /// 从 `TaskContext::task_type` 解析；未知标签按后台任务处理。
    pub fn from_task_type(label: &str) -> Self {
        match label {
            "safety" => TaskClass::Safety,
            "control" => TaskClass::Control,
            "perception" => TaskClass::Perception,
            "planning" => TaskClass::Planning,
            "interaction" => TaskClass::Interaction,
            _ => TaskClass::System,
        }
    }
}

/// 机器人运行模式（架构草案 §2.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RobotMode {
    /// 急停/碰撞/倾覆：只保安全与刹车控制
    Emergency,
    /// 移动/导航
    Locomotion,
    /// 操作/抓取
    Manipulation,
    /// 对话/待机
    Interaction,
    /// 充电/维护
    Charging,
}

/// 模式相关的价值维度权重（Σw = 1，架构草案 §3.3）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimensionWeights {
    pub urgency: f64,
    pub importance: f64,
    pub experience: f64,
    pub freshness: f64,
}

impl DimensionWeights {
    /// 聚合公式使用的维度名 → 权重。
    pub fn to_map(&self) -> HashMap<String, f64> {
        let mut map = HashMap::new();
        map.insert("urgency".to_string(), self.urgency);
        map.insert("importance".to_string(), self.importance);
        map.insert("experience".to_string(), self.experience);
        map.insert("freshness".to_string(), self.freshness);
        map
    }
}

impl RobotMode {
    /// 从标签解析（CLI/配置用）：`emergency|locomotion|manipulation|interaction|charging`。
    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "emergency" => Some(RobotMode::Emergency),
            "locomotion" => Some(RobotMode::Locomotion),
            "manipulation" => Some(RobotMode::Manipulation),
            "interaction" => Some(RobotMode::Interaction),
            "charging" => Some(RobotMode::Charging),
            _ => None,
        }
    }

    /// 模式权重表（架构草案 §3.3）。
    pub fn weights(&self) -> DimensionWeights {
        match self {
            RobotMode::Emergency => DimensionWeights {
                urgency: 0.80,
                importance: 0.20,
                experience: 0.00,
                freshness: 0.00,
            },
            RobotMode::Locomotion => DimensionWeights {
                urgency: 0.45,
                importance: 0.35,
                experience: 0.10,
                freshness: 0.10,
            },
            RobotMode::Manipulation => DimensionWeights {
                urgency: 0.35,
                importance: 0.45,
                experience: 0.10,
                freshness: 0.10,
            },
            RobotMode::Interaction => DimensionWeights {
                urgency: 0.20,
                importance: 0.25,
                experience: 0.45,
                freshness: 0.10,
            },
            RobotMode::Charging => DimensionWeights {
                urgency: 0.15,
                importance: 0.25,
                experience: 0.10,
                freshness: 0.50,
            },
        }
    }

    /// 模式下激活的任务类别（`mode_mask`，架构草案 §2.3）。
    pub fn active_classes(&self) -> &'static [TaskClass] {
        use TaskClass::*;
        match self {
            RobotMode::Emergency => &[Safety, Control],
            RobotMode::Locomotion => &[Safety, Control, Perception, Planning, Interaction],
            RobotMode::Manipulation => &[Safety, Control, Perception, Planning, Interaction],
            RobotMode::Interaction => &[Safety, Control, Perception, Interaction],
            RobotMode::Charging => &[Safety, Control, System],
        }
    }

    /// 该类别任务在此模式下是否保持激活。
    pub fn includes(&self, class: TaskClass) -> bool {
        self.active_classes().contains(&class)
    }
}

/// 执行通道（架构草案 §4）：门槛任务不进价值竞争。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// C0/S0–S1：钉在最高执行级
    Pinned,
    /// C1：SCHED_DEADLINE / LiteOS-M 固定优先级
    RtBudget,
    /// 其余：按价值密度竞争
    Value,
}

/// 门槛判定：`task_class == C0` 或 `criticality ≤ S1` 走 Pinned；C1 走 RtBudget。
pub fn gate_for(class: TaskClass, criticality: Option<f64>) -> Gate {
    if class == TaskClass::Safety || matches!(criticality, Some(c) if c <= 1.0) {
        Gate::Pinned
    } else if class == TaskClass::Control {
        Gate::RtBudget
    } else {
        Gate::Value
    }
}

/// 打分元数据（架构草案 §2.2），经 [`EmbodiedMeta::to_features`] 进入
/// `TaskContext::features`，契约字段保持不变。
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct EmbodiedMeta {
    /// 最坏执行时间（微秒）
    pub wcet_us: f64,
    /// 距截止期的松弛（微秒）
    pub slack_us: f64,
    /// 距上次结果产出的年龄（毫秒）
    pub age_ms: f64,
    /// 结果保鲜半衰期（毫秒）；None 表示不衰减
    pub freshness_half_life_ms: Option<f64>,
    /// 目标归因权重 [0,1]；None 走类别回退
    pub goal_weight: Option<f64>,
    /// 交互体验权重 [0,1]；None 走类别回退
    pub experience_weight: Option<f64>,
    /// 失效后果分级：0 = S0 … 3 = S3
    pub criticality: Option<f64>,
    /// 能耗压力 [0,1]（进 R）
    pub energy: f64,
    /// 热压力 [0,1]（进 R）
    pub thermal: f64,
}

/// [`EmbodiedMeta`] 在 `TaskContext::features` 中的键名。
pub mod feature_keys {
    pub const WCET_US: &str = "wcet_us";
    pub const SLACK_US: &str = "slack_us";
    pub const AGE_MS: &str = "age_ms";
    pub const FRESHNESS_HALF_LIFE_MS: &str = "freshness_half_life_ms";
    pub const GOAL_WEIGHT: &str = "goal_weight";
    pub const EXPERIENCE_WEIGHT: &str = "experience_weight";
    pub const CRITICALITY: &str = "criticality";
    pub const ENERGY: &str = "energy";
    pub const THERMAL: &str = "thermal";
}

impl EmbodiedMeta {
    /// 展开为 `TaskContext::features` 条目。
    pub fn to_features(&self) -> HashMap<String, f64> {
        let mut f = HashMap::new();
        f.insert(feature_keys::WCET_US.to_string(), self.wcet_us);
        f.insert(feature_keys::SLACK_US.to_string(), self.slack_us);
        f.insert(feature_keys::AGE_MS.to_string(), self.age_ms);
        f.insert(feature_keys::ENERGY.to_string(), self.energy);
        f.insert(feature_keys::THERMAL.to_string(), self.thermal);
        if let Some(v) = self.freshness_half_life_ms {
            f.insert(feature_keys::FRESHNESS_HALF_LIFE_MS.to_string(), v);
        }
        if let Some(v) = self.goal_weight {
            f.insert(feature_keys::GOAL_WEIGHT.to_string(), v);
        }
        if let Some(v) = self.experience_weight {
            f.insert(feature_keys::EXPERIENCE_WEIGHT.to_string(), v);
        }
        if let Some(v) = self.criticality {
            f.insert(feature_keys::CRITICALITY.to_string(), v);
        }
        f
    }

    /// 从 `TaskContext::features` 还原；缺省字段按 [`Default`] 处理。
    pub fn from_task(task: &TaskContext) -> Self {
        let get = |k: &str| task.features.get(k).copied();
        Self {
            wcet_us: get(feature_keys::WCET_US).unwrap_or(0.0),
            slack_us: get(feature_keys::SLACK_US).unwrap_or(0.0),
            age_ms: get(feature_keys::AGE_MS).unwrap_or(0.0),
            freshness_half_life_ms: get(feature_keys::FRESHNESS_HALF_LIFE_MS),
            goal_weight: get(feature_keys::GOAL_WEIGHT),
            experience_weight: get(feature_keys::EXPERIENCE_WEIGHT),
            criticality: get(feature_keys::CRITICALITY),
            energy: get(feature_keys::ENERGY).unwrap_or(0.0),
            thermal: get(feature_keys::THERMAL).unwrap_or(0.0),
        }
    }
}

/// 具身任务打分器：U / I / E / F 四维（架构草案 §3.1）。
pub struct EmbodiedAssessor;

impl Default for EmbodiedAssessor {
    fn default() -> Self {
        Self::new()
    }
}

impl EmbodiedAssessor {
    pub fn new() -> Self {
        Self
    }

    /// 时效紧迫度 `U = clamp(1 − slack / (k·WCET))`，k = 2；缺 WCET 时取 0.5。
    pub fn urgency(meta: &EmbodiedMeta) -> f64 {
        if meta.wcet_us > 0.0 {
            (1.0 - meta.slack_us / (2.0 * meta.wcet_us)).clamp(0.0, 1.0)
        } else {
            0.5
        }
    }

    /// 目标重要性：目标归因优先，否则按类别回退。
    pub fn importance(meta: &EmbodiedMeta, class: TaskClass) -> f64 {
        meta.goal_weight.unwrap_or(match class {
            TaskClass::Safety => 1.0,
            TaskClass::Control => 0.9,
            TaskClass::Planning => 0.8,
            TaskClass::Perception => 0.7,
            TaskClass::Interaction => 0.4,
            TaskClass::System => 0.2,
        })
    }

    /// 交互体验：交互管理器权重优先，否则按类别回退。
    pub fn experience(meta: &EmbodiedMeta, class: TaskClass) -> f64 {
        meta.experience_weight.unwrap_or(match class {
            TaskClass::Interaction => 0.9,
            TaskClass::Control | TaskClass::Safety => 0.2,
            TaskClass::Planning => 0.15,
            TaskClass::Perception => 0.1,
            TaskClass::System => 0.05,
        })
    }

    /// 数据新鲜度 `F = 2^(−age / half_life)`；无保鲜期时不过期（1.0）。
    pub fn freshness(meta: &EmbodiedMeta) -> f64 {
        match meta.freshness_half_life_ms {
            Some(hl) if hl > 0.0 => (2f64).powf(-meta.age_ms / hl).clamp(0.0, 1.0),
            _ => 1.0,
        }
    }
}

impl ValueAssessor for EmbodiedAssessor {
    fn assess(&self, task: &TaskContext) -> ValueVector {
        let class = TaskClass::from_task_type(&task.task_type);
        let meta = EmbodiedMeta::from_task(task);

        ValueVector::new()
            .with_dimension("urgency", Self::urgency(&meta))
            .with_dimension("importance", Self::importance(&meta, class))
            .with_dimension("experience", Self::experience(&meta, class))
            .with_dimension("freshness", Self::freshness(&meta))
            .with_confidence(0.9)
            .with_timestamp(chrono::Utc::now().timestamp() as f64)
    }

    fn name(&self) -> &str {
        "embodied"
    }
}

/// 门槛任务直接给定的优先级（Pinned 通道）。
pub fn pinned_priority() -> Priority {
    Priority::Critical
}

/// 一个调度窗口的执行结果观测（反馈闭环输入，草案 §2.4）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaskOutcome {
    /// 本窗口是否错过截止期
    pub deadline_missed: bool,
    /// 实测执行时间（微秒）
    pub exec_us: f64,
}

/// §3.5：连续 2 个窗口 deadline miss 触发一次 U 上浮。
const MISS_WINDOWS: u32 = 2;
/// §3.5：U ← min(1, U + 0.2)
const URGENCY_BOOST_STEP: f64 = 0.2;
const URGENCY_BOOST_CAP: f64 = 1.0;
/// §3.5：实测执行时间 > 1.5×WCET 视为超用
const WCET_OVERUSE_FACTOR: f64 = 1.5;
/// §3.5：R ← R × 1.2
const RESOURCE_PENALTY_STEP: f64 = 1.2;
const RESOURCE_PENALTY_CAP: f64 = 2.0;
/// 干净窗口按半衰式回收修正（草案未定回收速度，P0 取 1/2 衰减）。
const RECOVERY_DECAY: f64 = 0.5;

#[derive(Debug, Clone, Copy)]
struct TaskState {
    consecutive_misses: u32,
    urgency_boost: f64,
    resource_penalty: f64,
}

impl Default for TaskState {
    fn default() -> Self {
        Self {
            consecutive_misses: 0,
            urgency_boost: 0.0,
            resource_penalty: 1.0,
        }
    }
}

/// 反馈修正器：把执行观测转成价值修正，形成闭环（草案 §2.4、§3.5）。
///
/// - deadline 连续 miss → 紧迫度 U 上浮，让任务在下个窗口更快拿到资源；
/// - 实测持续超 WCET → 资源消耗 R 乘惩罚，密度自然下降；
/// - 干净窗口 → 两项修正按半衰式回收，避免一次性扰动永久留痕。
#[derive(Debug, Default)]
pub struct FeedbackTracker {
    states: HashMap<String, TaskState>,
}

impl FeedbackTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// 上报一个窗口的执行结果。
    pub fn record(&mut self, task_id: &str, wcet_us: f64, outcome: TaskOutcome) {
        let overused = wcet_us > 0.0 && outcome.exec_us > WCET_OVERUSE_FACTOR * wcet_us;

        let mut drop_state = false;
        {
            let state = self.states.entry(task_id.to_string()).or_default();

            if outcome.deadline_missed {
                state.consecutive_misses += 1;
                if state.consecutive_misses.is_multiple_of(MISS_WINDOWS) {
                    state.urgency_boost =
                        (state.urgency_boost + URGENCY_BOOST_STEP).min(URGENCY_BOOST_CAP);
                }
            } else {
                state.consecutive_misses = 0;
            }

            if overused {
                state.resource_penalty =
                    (state.resource_penalty * RESOURCE_PENALTY_STEP).min(RESOURCE_PENALTY_CAP);
            }

            if !outcome.deadline_missed && !overused {
                state.urgency_boost *= RECOVERY_DECAY;
                state.resource_penalty = 1.0 + (state.resource_penalty - 1.0) * RECOVERY_DECAY;
                drop_state =
                    state.urgency_boost < 0.01 && (state.resource_penalty - 1.0).abs() < 0.01;
            }
        }

        if drop_state {
            self.states.remove(task_id);
        }
    }

    /// 当前紧迫度上浮量。
    pub fn urgency_boost(&self, task_id: &str) -> f64 {
        self.states
            .get(task_id)
            .map(|s| s.urgency_boost)
            .unwrap_or(0.0)
    }

    /// 当前资源惩罚系数（1.0 = 无惩罚）。
    pub fn resource_penalty(&self, task_id: &str) -> f64 {
        self.states
            .get(task_id)
            .map(|s| s.resource_penalty)
            .unwrap_or(1.0)
    }

    /// 修正价值向量：`U' = min(1, U + boost)`。
    pub fn correct_vector(&self, mut vv: ValueVector, task_id: &str) -> ValueVector {
        if let Some(state) = self.states.get(task_id) {
            if state.urgency_boost > 0.0 {
                let u = vv.get("urgency").unwrap_or(0.0);
                vv.dimensions
                    .insert("urgency".to_string(), (u + state.urgency_boost).min(1.0));
            }
        }
        vv
    }

    /// 修正资源消耗：`R' = R × penalty`。
    pub fn correct_resource(&self, resource: f64, task_id: &str) -> f64 {
        resource * self.resource_penalty(task_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(label: &str, meta: &EmbodiedMeta) -> TaskContext {
        TaskContext {
            task_id: format!("t-{label}"),
            task_type: label.to_string(),
            pid: 1,
            ppid: 0,
            command: label.to_string(),
            cpu_usage: 0.3,
            memory_usage: 0.2,
            io_wait: 0.1,
            runtime: 1.0,
            user_id: None,
            features: meta.to_features(),
        }
    }

    #[test]
    fn mode_labels_round_trip() {
        for label in [
            "emergency",
            "locomotion",
            "manipulation",
            "interaction",
            "charging",
        ] {
            assert!(RobotMode::from_label(label).is_some(), "{label}");
        }
        assert_eq!(RobotMode::from_label("nope"), None);
    }

    #[test]
    fn class_labels_round_trip() {
        for c in [
            TaskClass::Safety,
            TaskClass::Control,
            TaskClass::Perception,
            TaskClass::Planning,
            TaskClass::Interaction,
            TaskClass::System,
        ] {
            assert_eq!(TaskClass::from_task_type(c.as_str()), c);
        }
        assert_eq!(TaskClass::from_task_type("user"), TaskClass::System);
    }

    #[test]
    fn mode_weights_sum_to_one() {
        for mode in [
            RobotMode::Emergency,
            RobotMode::Locomotion,
            RobotMode::Manipulation,
            RobotMode::Interaction,
            RobotMode::Charging,
        ] {
            let w = mode.weights();
            let sum = w.urgency + w.importance + w.experience + w.freshness;
            assert!((sum - 1.0).abs() < 1e-9, "{mode:?} weights sum {sum}");
        }
    }

    #[test]
    fn emergency_mask_keeps_only_safety_and_control() {
        assert!(RobotMode::Emergency.includes(TaskClass::Safety));
        assert!(RobotMode::Emergency.includes(TaskClass::Control));
        assert!(!RobotMode::Emergency.includes(TaskClass::Perception));
        assert!(!RobotMode::Emergency.includes(TaskClass::System));
    }

    #[test]
    fn gate_classification() {
        assert_eq!(gate_for(TaskClass::Safety, None), Gate::Pinned);
        assert_eq!(gate_for(TaskClass::Planning, Some(0.5)), Gate::Pinned);
        assert_eq!(gate_for(TaskClass::Control, None), Gate::RtBudget);
        assert_eq!(gate_for(TaskClass::Planning, Some(2.0)), Gate::Value);
        assert_eq!(gate_for(TaskClass::System, None), Gate::Value);
    }

    #[test]
    fn urgency_from_slack_and_wcet() {
        let meta = EmbodiedMeta {
            wcet_us: 100.0,
            slack_us: 10.0,
            ..Default::default()
        };
        assert!((EmbodiedAssessor::urgency(&meta) - 0.95).abs() < 1e-9);

        // 巨大松弛钳到 0；缺失 WCET 退化为 0.5
        let huge = EmbodiedMeta {
            wcet_us: 100.0,
            slack_us: 10_000.0,
            ..Default::default()
        };
        assert_eq!(EmbodiedAssessor::urgency(&huge), 0.0);
        assert_eq!(EmbodiedAssessor::urgency(&EmbodiedMeta::default()), 0.5);
    }

    #[test]
    fn freshness_decays_exponentially() {
        let meta = EmbodiedMeta {
            age_ms: 100.0,
            freshness_half_life_ms: Some(100.0),
            ..Default::default()
        };
        assert!((EmbodiedAssessor::freshness(&meta) - 0.5).abs() < 1e-9);

        let none = EmbodiedMeta::default();
        assert_eq!(EmbodiedAssessor::freshness(&none), 1.0);
    }

    #[test]
    fn importance_and_experience_prefer_goal_attribution() {
        let meta = EmbodiedMeta {
            goal_weight: Some(0.42),
            experience_weight: Some(0.13),
            ..Default::default()
        };
        assert_eq!(EmbodiedAssessor::importance(&meta, TaskClass::System), 0.42);
        assert_eq!(EmbodiedAssessor::experience(&meta, TaskClass::System), 0.13);

        let fallback = EmbodiedMeta::default();
        assert_eq!(
            EmbodiedAssessor::importance(&fallback, TaskClass::Planning),
            0.8
        );
        assert_eq!(
            EmbodiedAssessor::experience(&fallback, TaskClass::Interaction),
            0.9
        );
    }

    #[test]
    fn meta_features_round_trip() {
        let meta = EmbodiedMeta {
            wcet_us: 100.0,
            slack_us: 80.0,
            age_ms: 5.0,
            freshness_half_life_ms: Some(10.0),
            goal_weight: Some(0.95),
            experience_weight: Some(0.15),
            criticality: Some(2.0),
            energy: 0.3,
            thermal: 0.25,
        };
        let ctx = task("planning", &meta);
        assert_eq!(EmbodiedMeta::from_task(&ctx), meta);
        assert_eq!(
            TaskClass::from_task_type(&ctx.task_type),
            TaskClass::Planning
        );
    }

    /// 算例（架构草案 §3.4）：manipulation 模式下抓取规划 > SLAM > 语音 > 遥测，
    /// 切到 interaction 后语音登顶。
    #[test]
    fn worked_example_reranks_across_modes() {
        let assessor = EmbodiedAssessor::new();
        let density = crate::density::DensityCalculator::new()
            .with_weights(crate::density::ResourceWeights::embodied());
        let decider = crate::priority::PriorityScheduler::new();

        let meta =
            |wcet: f64, slack: f64, age: f64, hl: f64, goal: f64, exp: f64, en: f64, th: f64| {
                EmbodiedMeta {
                    wcet_us: wcet,
                    slack_us: slack,
                    age_ms: age,
                    freshness_half_life_ms: Some(hl),
                    goal_weight: Some(goal),
                    experience_weight: Some(exp),
                    criticality: None,
                    energy: en,
                    thermal: th,
                }
            };

        // (class, id, cpu, mem, io, meta)
        let cases: Vec<(TaskClass, &str, f64, f64, f64, EmbodiedMeta)> = vec![
            (
                TaskClass::Planning,
                "grasp-planner",
                0.60,
                0.20,
                0.10,
                meta(100.0, 80.0, 5.0, 10.0, 0.95, 0.15, 0.30, 0.25),
            ),
            (
                TaskClass::Perception,
                "slam-frontend",
                0.55,
                0.35,
                0.30,
                meta(100.0, 100.0, 10.0, 33.0, 0.70, 0.10, 0.35, 0.30),
            ),
            (
                TaskClass::Interaction,
                "voice-assistant",
                0.30,
                0.15,
                0.10,
                meta(100.0, 130.0, 100.0, 100.0, 0.30, 0.90, 0.15, 0.10),
            ),
            (
                TaskClass::System,
                "telemetry-uploader",
                0.10,
                0.10,
                0.50,
                meta(100.0, 900.0, 1000.0, 10000.0, 0.05, 0.02, 0.20, 0.10),
            ),
        ];

        let decide = |mode: RobotMode,
                      cls: TaskClass,
                      id: &str,
                      cpu: f64,
                      mem: f64,
                      io: f64,
                      m: &EmbodiedMeta| {
            let mut t = task(cls.as_str(), m);
            t.task_id = id.to_string();
            t.cpu_usage = cpu;
            t.memory_usage = mem;
            t.io_wait = io;
            let vv = assessor.assess(&t);
            let d = density.calculate(&vv, &t, &mode.weights().to_map());
            let decision = decider.decide(&t, vv, d);
            (d, decision.priority)
        };

        let manip = RobotMode::Manipulation;
        let mut rows: Vec<(String, f64, Priority)> = cases
            .iter()
            .map(|(cls, id, cpu, mem, io, m)| {
                let (d, p) = decide(manip, *cls, id, *cpu, *mem, *io, m);
                (id.to_string(), d, p)
            })
            .collect();
        rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());

        assert_eq!(rows[0].0, "grasp-planner");
        assert!(rows[0].1 >= 0.8, "grasp should be Critical: {}", rows[0].1);
        assert_eq!(rows[1].0, "slam-frontend");
        assert!(
            rows[1].1 >= 0.6 && rows[1].1 < 0.8,
            "slam High: {}",
            rows[1].1
        );
        assert_eq!(rows[2].0, "voice-assistant");
        assert!(
            rows[2].1 >= 0.4 && rows[2].1 < 0.6,
            "voice Medium: {}",
            rows[2].1
        );
        assert_eq!(rows[3].0, "telemetry-uploader");
        assert!(rows[3].1 < 0.2, "telemetry Background: {}", rows[3].1);

        // interaction 模式：语音升到最高，抓取/SLAM 退居其后
        let inter = RobotMode::Interaction;
        let voice = decide(
            inter,
            TaskClass::Interaction,
            "voice-assistant",
            0.30,
            0.15,
            0.10,
            &cases[2].5,
        );
        let grasp = decide(
            inter,
            TaskClass::Planning,
            "grasp-planner",
            0.60,
            0.20,
            0.10,
            &cases[0].5,
        );
        assert!(voice.0 > grasp.0, "voice {} vs grasp {}", voice.0, grasp.0);
        assert!(
            voice.0 >= 0.8,
            "voice Critical under interaction: {}",
            voice.0
        );
        assert_eq!(voice.1, Priority::Critical);
    }

    fn miss() -> TaskOutcome {
        TaskOutcome {
            deadline_missed: true,
            exec_us: 50.0,
        }
    }

    fn clean() -> TaskOutcome {
        TaskOutcome {
            deadline_missed: false,
            exec_us: 50.0,
        }
    }

    #[test]
    fn feedback_boosts_urgency_after_missed_windows() {
        let mut fb = FeedbackTracker::new();
        // 第 1 个 miss 窗口：未触发
        fb.record("t", 100.0, miss());
        assert_eq!(fb.urgency_boost("t"), 0.0);
        // 连续第 2 个：+0.2
        fb.record("t", 100.0, miss());
        assert!((fb.urgency_boost("t") - 0.2).abs() < 1e-9);
        // 再连续 2 个：+0.4
        fb.record("t", 100.0, miss());
        fb.record("t", 100.0, miss());
        assert!((fb.urgency_boost("t") - 0.4).abs() < 1e-9);
        // 干净窗口：半衰回收
        fb.record("t", 100.0, clean());
        assert!((fb.urgency_boost("t") - 0.2).abs() < 1e-9);
    }

    #[test]
    fn feedback_penalizes_sustained_wcet_overuse() {
        let mut fb = FeedbackTracker::new();
        // exec > 1.5×WCET：R ×1.2
        fb.record(
            "t",
            100.0,
            TaskOutcome {
                deadline_missed: false,
                exec_us: 160.0,
            },
        );
        assert!((fb.resource_penalty("t") - 1.2).abs() < 1e-9);
        // 持续超用累积，封顶 2.0
        for _ in 0..10 {
            fb.record(
                "t",
                100.0,
                TaskOutcome {
                    deadline_missed: false,
                    exec_us: 160.0,
                },
            );
        }
        assert!((fb.resource_penalty("t") - 2.0).abs() < 1e-9);
        // 干净窗口回收向 1.0
        fb.record("t", 100.0, clean());
        assert!((fb.resource_penalty("t") - 1.5).abs() < 1e-9);
    }

    #[test]
    fn feedback_miss_streak_resets_on_clean_window() {
        let mut fb = FeedbackTracker::new();
        fb.record("t", 100.0, miss());
        fb.record("t", 100.0, clean());
        fb.record("t", 100.0, miss());
        assert_eq!(fb.urgency_boost("t"), 0.0, "streak broke, no boost yet");
    }

    #[test]
    fn feedback_corrects_vector_and_resource() {
        let mut fb = FeedbackTracker::new();
        fb.record("t", 100.0, miss());
        fb.record("t", 100.0, miss());

        let vv = ValueVector::new().with_dimension("urgency", 0.9);
        let corrected = fb.correct_vector(vv, "t");
        assert_eq!(corrected.get("urgency"), Some(1.0), "U caps at 1.0");

        assert!(
            (fb.correct_resource(0.5, "t") - 0.5).abs() < 1e-9,
            "no R penalty for misses"
        );
        assert_eq!(fb.correct_resource(0.5, "absent"), 0.5);
    }

    #[test]
    fn feedback_moves_density_in_the_right_direction() {
        let assessor = EmbodiedAssessor::new();
        let density = crate::density::DensityCalculator::new()
            .with_weights(crate::density::ResourceWeights::embodied());
        let weights = RobotMode::Manipulation.weights().to_map();
        let meta = EmbodiedMeta {
            wcet_us: 100.0,
            slack_us: 100.0,
            age_ms: 10.0,
            freshness_half_life_ms: Some(33.0),
            goal_weight: Some(0.7),
            experience_weight: Some(0.1),
            criticality: None,
            energy: 0.35,
            thermal: 0.30,
        };
        let task = task("perception", &meta);

        let base_vv = assessor.assess(&task);
        let base = density.calculate(&base_vv, &task, &weights);

        // deadline 连续 miss → U 上浮 → 密度上升
        let mut miss_fb = FeedbackTracker::new();
        miss_fb.record("t-perception", 100.0, miss());
        miss_fb.record("t-perception", 100.0, miss());
        let vv = miss_fb.correct_vector(assessor.assess(&task), "t-perception");
        let r = miss_fb.correct_resource(density.resource_consumption(&task), "t-perception");
        let boosted = density.density_of(vv.composite_score(&weights), r);
        assert!(boosted > base, "miss boost raises D: {boosted} vs {base}");

        // 持续超 WCET → R 惩罚 → 密度下降
        let mut overuse_fb = FeedbackTracker::new();
        for _ in 0..3 {
            overuse_fb.record(
                "t-perception",
                100.0,
                TaskOutcome {
                    deadline_missed: false,
                    exec_us: 200.0,
                },
            );
        }
        let vv = overuse_fb.correct_vector(assessor.assess(&task), "t-perception");
        let r = overuse_fb.correct_resource(density.resource_consumption(&task), "t-perception");
        let penalized = density.density_of(vv.composite_score(&weights), r);
        assert!(
            penalized < base,
            "overuse penalty lowers D: {penalized} vs {base}"
        );
    }
}
