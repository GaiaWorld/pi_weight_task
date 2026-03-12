//! 崩溃/高风险复现测试（子进程隔离版）
//!
//! 设计目标：
//! 1. 对已知“会导致进程崩溃”的路径进行稳定复现，并且不影响当前测试进程；
//! 2. 同一份测试代码同时支持“修复前（期望崩溃）”和“修复后（期望不崩溃）”验证；
//! 3. 对每个场景给出明确说明，便于后续回归与定点修复。
//!
//! 使用方式：
//! - 默认（修复后校验，期望子进程成功）：`cargo test --test crash_repros -- --nocapture`
//! - 兼容旧版本复现模式（期望子进程失败）：`PI_WEIGHT_TASK_EXPECT_CRASH=1 cargo test --test crash_repros -- --nocapture`
//!
//! 注意：
//! - 该文件中的“崩溃”既包括 panic，也包括 abort（例如 UB 检查触发）。
//! - 采用子进程执行场景代码，避免直接终止 test harness。

use pi_weight_task::{Deque, TaskPool, WeightType};
use std::env;
use std::num::NonZeroU32;
use std::process::{Command, ExitStatus};

const ENV_SCENARIO: &str = "PI_WEIGHT_TASK_CRASH_SCENARIO";
const ENV_EXPECT_CRASH: &str = "PI_WEIGHT_TASK_EXPECT_CRASH";

/// 统一子进程入口：
/// - 父进程通过环境变量指定场景；
/// - 子进程只执行单个场景并退出。
#[test]
fn child_entry() {
    let Ok(scenario) = env::var(ENV_SCENARIO) else {
        // 非子进程模式，直接返回，不影响正常测试。
        return;
    };

    match scenario.as_str() {
        // 已确认的“必然崩溃”链路之一：Wheel 默认构造 + 析构
        "drop_default_wheel" => {
            let wheel: pi_wheel::Wheel<u64, 128, 16, 1> = Default::default();
            drop(wheel);
        }
        // 已确认的“必然崩溃”链路之一：Timer 默认构造 + 析构（内部包含 Wheel）
        "drop_default_timer" => {
            let timer: pi_timer::Timer<u64, 128, 16, 1> = Default::default();
            drop(timer);
        }
        // 已确认的“必然崩溃”链路之一：TaskPool 默认构造 + 析构（内部包含 Timer/CancelTimer）
        "drop_default_task_pool" => {
            let pool: TaskPool<u64, (), 128, 16, 1> = Default::default();
            drop(pool);
        }
        // 高风险链路：通过 get_deque_mut 修改队列但遗漏 repair_deque_state。
        // 修复后该场景不应崩溃，且 remove_deque 应该可安全返回。
        "remove_deque_without_repair" => {
            let mut pool: TaskPool<u64, (), 128, 16, 1> = Default::default();
            let key = pool.push_deque(Deque::new(
                WeightType::Unit(NonZeroU32::new(1).unwrap()),
                (),
            ));
            {
                let deque = pool.get_deque_mut(key).expect("deque must exist");
                deque.deque.push_back(7);
                // 故意不调用 repair_deque_state。
            }
            assert!(pool.remove_deque(key), "remove_deque should succeed");
        }
        _ => panic!("unknown scenario: {scenario}"),
    }
}

/// 已确认崩溃：Wheel 默认析构路径
#[test]
fn repro_drop_default_wheel() {
    assert_scenario("drop_default_wheel");
}

/// 已确认崩溃：Timer 默认析构路径
#[test]
fn repro_drop_default_timer() {
    assert_scenario("drop_default_timer");
}

/// 已确认崩溃：TaskPool 默认析构路径
#[test]
fn repro_drop_default_task_pool() {
    assert_scenario("drop_default_task_pool");
}

/// 高风险崩溃：遗漏 repair 后 remove_deque
#[test]
fn repro_remove_deque_without_repair() {
    assert_scenario("remove_deque_without_repair");
}

fn assert_scenario(scenario: &str) {
    let status = spawn_child(scenario);
    let expect_crash = env_flag(ENV_EXPECT_CRASH);

    if expect_crash {
        assert!(
            !status.success(),
            "场景 `{scenario}` 在复现模式下未触发失败，status={status:?}"
        );
    } else {
        assert!(
            status.success(),
            "场景 `{scenario}` 在修复后模式下仍失败，status={status:?}"
        );
    }
}

fn spawn_child(scenario: &str) -> ExitStatus {
    let exe = env::current_exe().expect("current_exe must be available");
    Command::new(exe)
        .arg("--exact")
        .arg("child_entry")
        .arg("--nocapture")
        .env(ENV_SCENARIO, scenario)
        .status()
        .expect("spawn child test process failed")
}

fn env_flag(key: &str) -> bool {
    matches!(
        env::var(key).ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}
