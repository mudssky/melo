use crate::cli::tasks_wait::{WaitDecision, decide_wait_outcome, is_matching_task};
use crate::core::model::runtime_task::{RuntimeTaskKind, RuntimeTaskPhase, RuntimeTaskSnapshot};

fn sample_task(phase: RuntimeTaskPhase, task_id: &str) -> RuntimeTaskSnapshot {
    RuntimeTaskSnapshot {
        task_id: task_id.to_string(),
        kind: RuntimeTaskKind::LibraryScan,
        phase,
        source_label: "D:/Music".to_string(),
        discovered_count: 1,
        indexed_count: 0,
        queued_count: 0,
        current_item_name: None,
        last_error: None,
    }
}

#[test]
fn idle_without_prior_task_is_success() {
    assert_eq!(
        decide_wait_outcome(None, None, false),
        WaitDecision::SuccessIdle
    );
}

#[test]
fn none_after_seeing_task_is_success_clear() {
    assert_eq!(
        decide_wait_outcome(None, None, true),
        WaitDecision::Success { task: None }
    );
}

#[test]
fn completed_phase_is_success() {
    let task = sample_task(RuntimeTaskPhase::Completed, "t1");
    assert_eq!(
        decide_wait_outcome(Some(&task), None, true),
        WaitDecision::Success {
            task: Some(task.clone())
        }
    );
}

#[test]
fn failed_phase_is_failed() {
    let mut task = sample_task(RuntimeTaskPhase::Failed, "t1");
    task.last_error = Some("boom".to_string());
    assert_eq!(
        decide_wait_outcome(Some(&task), None, true),
        WaitDecision::Failed {
            message: "boom".to_string()
        }
    );
}

#[test]
fn active_phases_continue() {
    for phase in [
        RuntimeTaskPhase::Discovering,
        RuntimeTaskPhase::Prewarming,
        RuntimeTaskPhase::Indexing,
    ] {
        let task = sample_task(phase, "t1");
        assert_eq!(
            decide_wait_outcome(Some(&task), None, true),
            WaitDecision::Continue
        );
    }
}

#[test]
fn mismatched_task_id_fails() {
    let task = sample_task(RuntimeTaskPhase::Indexing, "other");
    assert_eq!(
        decide_wait_outcome(Some(&task), Some("wanted"), false),
        WaitDecision::MismatchedTask {
            expected: "wanted".to_string(),
            actual: "other".to_string()
        }
    );
}

#[test]
fn matching_helpers() {
    let task = sample_task(RuntimeTaskPhase::Indexing, "t1");
    assert!(is_matching_task(Some(&task), None));
    assert!(is_matching_task(Some(&task), Some("t1")));
    assert!(!is_matching_task(Some(&task), Some("x")));
    assert!(!is_matching_task(None, None));
}
