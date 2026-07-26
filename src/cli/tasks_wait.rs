use crate::core::model::runtime_task::{RuntimeTaskPhase, RuntimeTaskSnapshot};

/// wait 循环对当前 task 的判定结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitDecision {
    /// 继续轮询。
    Continue,
    /// 启动时即无任务：空闲视为成功。
    SuccessIdle,
    /// 任务已完成（Completed）或以成功清槽结束。
    Success { task: Option<RuntimeTaskSnapshot> },
    /// 任务失败。
    Failed { message: String },
    /// 指定 task_id 与当前活动任务不一致。
    MismatchedTask { expected: String, actual: String },
}

/// 根据当前快照与期望 task_id 决定 wait 下一步。
///
/// 默认策略：首轮 current=None → SuccessIdle（scan 已结束/无任务，避免 Agent 卡死）。
/// 若曾观察到匹配任务后变为 None → 视为成功结束清槽。
///
/// # 参数
/// - `current`：本次拉取到的任务
/// - `expected_task_id`：可选期望任务 ID
/// - `saw_matching_task`：是否已经见过匹配的活动任务
///
/// # 返回值
/// - `WaitDecision`：继续 / 成功 / 失败
pub fn decide_wait_outcome(
    current: Option<&RuntimeTaskSnapshot>,
    expected_task_id: Option<&str>,
    saw_matching_task: bool,
) -> WaitDecision {
    match current {
        None => {
            if saw_matching_task {
                WaitDecision::Success { task: None }
            } else {
                // 默认：空闲即成功（避免 wait 在无任务时死等）
                WaitDecision::SuccessIdle
            }
        }
        Some(task) => {
            if let Some(expected) = expected_task_id
                && task.task_id != expected
            {
                return WaitDecision::MismatchedTask {
                    expected: expected.to_string(),
                    actual: task.task_id.clone(),
                };
            }
            match task.phase {
                RuntimeTaskPhase::Completed => WaitDecision::Success {
                    task: Some(task.clone()),
                },
                RuntimeTaskPhase::Failed => WaitDecision::Failed {
                    message: task
                        .last_error
                        .clone()
                        .unwrap_or_else(|| "runtime_task_failed".to_string()),
                },
                RuntimeTaskPhase::Discovering
                | RuntimeTaskPhase::Prewarming
                | RuntimeTaskPhase::Indexing => WaitDecision::Continue,
            }
        }
    }
}

/// 判断快照是否算「匹配」期望任务（用于更新 saw_matching_task）。
///
/// # 参数
/// - `current`：当前任务
/// - `expected_task_id`：可选期望 ID；None 时任意活动任务都算匹配
///
/// # 返回值
/// - `bool`：是否匹配
pub fn is_matching_task(
    current: Option<&RuntimeTaskSnapshot>,
    expected_task_id: Option<&str>,
) -> bool {
    match (current, expected_task_id) {
        (Some(task), Some(expected)) => task.task_id == expected,
        (Some(_), None) => true,
        (None, _) => false,
    }
}

#[cfg(test)]
mod tests;
