//! A running daemon starts no work unless a command asks, and has no way to start an Agent.
use crate::support::Board;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The removed loop ran its first pass as the daemon started, so this is ample to see it act.
const OLD_LOOP_WOULD_HAVE_ACTED: Duration = Duration::from_secs(3);

impl Board {
    fn open_task(&self, body: &str) -> String {
        self.task(body)
    }

    /// What a client can see of a Record's state: its fields and its Update Log.
    fn observed(&self, record: &str) -> (Value, Value) {
        (
            self.json(&["record", "show", record]),
            self.json(&["record", "updates", record]),
        )
    }

    /// Calls a method with one empty object and returns the error code it fails with.
    fn rpc_error_code(&self, method: &str) -> i32 {
        let error = self.rpc(method, json!({}));
        let jsonrpsee::core::client::Error::Call(error) = error else {
            panic!("{method}: {error}");
        };
        error.code()
    }
}

#[test]
fn a_restarted_daemon_with_eligible_records_starts_nothing() {
    let mut daemon = Board::new();
    let first = daemon.open_task("First");
    let second = daemon.open_task("Second");
    let eligible = [first, second];
    let ready = daemon.json(&["ready"]);
    for record in &eligible {
        assert!(
            ready.to_string().contains(&format!("\"id\":{record}")),
            "{ready}"
        );
    }
    let mut before = Vec::new();
    for record in &eligible {
        before.push(daemon.observed(record));
    }
    daemon.world.stop();
    daemon.world.start();
    let deadline = Instant::now() + OLD_LOOP_WOULD_HAVE_ACTED;
    while Instant::now() < deadline {
        for (record, before) in eligible.iter().zip(&before) {
            assert_eq!(&daemon.observed(record), before);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    daemon.stop();
}

#[test]
fn dispatch_profiles_and_unstick_are_gone_from_the_cli_and_the_rpc() {
    let daemon = Board::new();

    for (command, unrecognized) in [
        (&["dispatcher", "dispatch", "1"][..], "dispatcher"),
        (&["dispatcher", "status"][..], "dispatcher"),
        (
            &["dispatcher", "task-check-acceptance", "1"][..],
            "dispatcher",
        ),
        (&["dispatcher", "task-reopen", "1"][..], "dispatcher"),
        (&["dispatcher", "reconcile"][..], "dispatcher"),
        (
            &["agent-profile", "preview", "profile.md"][..],
            "agent-profile",
        ),
        // Changed by "How do the CLI and RPC open and show custom types?" (issue 08): the whole
        // `task` group is gone.
        (&["task", "unstick", "1"][..], "task"),
    ] {
        let output = daemon.forge(command);
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains(&format!("unrecognized subcommand '{unrecognized}'")),
            "{command:?}: {output:?}"
        );
    }

    for method in [
        "agentDispatch_configGet",
        "agentDispatch_configSet",
        "agentDispatch_configUnset",
        "agentDispatch_profile",
        "agentDispatch_status",
        "agentDispatch_taskCheckAcceptance",
        "agentDispatch_dispatchRecord",
        "agentDispatch_assignmentAcknowledge",
        "agentDispatch_taskStart",
        "agentDispatch_assignmentTaskStart",
        "agentDispatch_assignmentInstructions",
        "agentDispatch_assignmentBootstrapFailure",
        "agentDispatch_taskReopen",
        "agentDispatch_resume",
        "agentDispatch_resetRemediation",
        "agentDispatch_assignmentInfo",
        "agentDispatch_assignmentRetire",
        "agentDispatch_assignmentResolveUnknown",
        "agentDispatch_unstickPlan",
        "agentDispatch_unstick",
        "agentDispatch_reconcile",
        "agent_profile_preview",
        "agent_profile_register",
        "record_recoverRetainedWork",
    ] {
        assert_eq!(
            daemon.rpc_error_code(method),
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    daemon.stop();
}

#[test]
fn worktree_methods_are_gone_from_the_rpc() {
    let daemon = Board::new();
    for method in [
        "worktree_setupHookSet",
        "worktree_setupHookShow",
        "worktree_create",
        "worktree_recover",
        "worktree_info",
        "worktree_list",
        "worktree_remove",
        "worktree_doctor",
    ] {
        assert_eq!(
            daemon.rpc_error_code(method),
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    daemon.stop();
}

#[test]
fn agent_assignment_commands_are_gone_from_the_cli_and_the_rpc() {
    let daemon = Board::new();

    for command in [
        &["assignment", "bootstrap"][..],
        &["assignment", "context"][..],
        &["assignment", "record"][..],
        &["assignment", "start"][..],
        &["assignment", "done", "--resolution", "done"][..],
        &["assignment", "comment", "note"][..],
        &["assignment", "comments"][..],
        &["assignment", "history"][..],
        &["assignment", "stack"][..],
        &["assignment", "check", "list"][..],
        &["assignment", "finding", "list"][..],
        &["assignment", "outcome"][..],
        &["assignment", "request-review"][..],
    ] {
        let output = daemon.forge(command);
        assert_eq!(output.status.code(), Some(2), "{command:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("unrecognized subcommand 'assignment'"),
            "{command:?}: {output:?}"
        );
    }

    for method in [
        "assignment_stack",
        "assignment_outcomeSubmit",
        "assignment_reviewRequest",
        "assignment_findingList",
        "assignment_findingShow",
        "assignment_findingRaise",
        "assignment_findingMutate",
        "assignment_checkList",
        "assignment_checkShow",
        "assignment_checkAssess",
        "assignment_checkInvalidate",
        "assignment_bootstrap",
        "assignment_context",
        "assignment_record",
        "assignment_comments",
        "assignment_history",
        "assignment_comment",
        "assignment_start",
        "assignment_done",
    ] {
        assert_eq!(
            daemon.rpc_error_code(method),
            jsonrpsee::types::error::METHOD_NOT_FOUND_CODE,
            "{method}"
        );
    }
    daemon.stop();
}
