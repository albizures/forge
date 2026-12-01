//! `forge dispatcher resume` through the delivered CLI and the daemon's RPC: it clears a Dispatch
//! Hold and renews counters, and refuses operator text Forge can no longer deliver to an Agent.
use forge_app::{
    AgentDispatchRepository, RecordRepository,
    checks::Verdict,
    nudges::{NudgeIntent, NudgeSettlement, NudgeState},
    outcomes::{OutcomeDisposition, OutcomeInput},
};
use forge_server::{Daemon, router};
use jsonrpsee::{
    core::{ClientError, client::ClientT, params::ObjectParams},
    http_client::HttpClientBuilder,
};
use std::process::{Command, Output};

#[path = "../../store/tests/support/implementation_fixture.rs"]
mod fixture;

const CODE: &str = "resume-explanation-unsupported";

#[derive(Debug, PartialEq)]
struct Observed {
    hold: Option<String>,
    interruptions: Vec<u32>,
    nudges: NudgeState,
}

/// A held Task with one interrupted review attempt and an open, once-nudged Assignment.
struct World {
    f: fixture::Fixture,
    assignment: String,
    url: String,
    server: tokio::task::JoinHandle<()>,
}
impl World {
    async fn new() -> Self {
        let f = fixture::Fixture::new();
        let app = f.app();
        let implementation = f.launch(&app);
        f.session(&app, &implementation).request_review().unwrap();
        let interrupted = f.launch(&app);
        let attempt = f
            .store
            .assignment_check_attempt(&interrupted)
            .unwrap()
            .unwrap();
        f.session(&app, &interrupted)
            .submit_outcome(&OutcomeInput {
                attempt_id: attempt.id,
                generation: attempt.generation,
                evidence: attempt.evidence,
                verdict: Verdict::Fail,
                actor: "ignored".into(),
                message: "Interrupted".into(),
                disposition: OutcomeDisposition::Interrupted,
                findings: vec![],
                verifications: vec![],
            })
            .unwrap();
        let assignment = f.launch(&app);
        assert_ne!(assignment, interrupted);
        let nudge = NudgeIntent {
            sequence: 1,
            completion_seq: 1,
            consecutive_no_commit: 1,
            head: "a".repeat(40),
        };
        assert!(f.store.begin_assignment_nudge(&assignment, &nudge).unwrap());
        f.store
            .settle_assignment_nudge(&assignment, 1, NudgeSettlement::Confirmed)
            .unwrap();
        f.store.hold_dispatch(f.task, "Investigate").unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/rpc", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, router(Daemon::new(app)))
                .await
                .unwrap();
        });
        let world = Self {
            f,
            assignment,
            url,
            server,
        };
        let before = world.observe();
        assert_eq!(before.hold.as_deref(), Some("Investigate"));
        assert_eq!(before.interruptions, [1]);
        assert_eq!(
            (before.nudges.total, before.nudges.consecutive_no_commit),
            (1, 1)
        );
        world
    }

    fn observe(&self) -> Observed {
        let work = self.f.store.record_work_state(self.f.task).unwrap();
        Observed {
            hold: self
                .f
                .store
                .dispatch_hold(self.f.task)
                .unwrap()
                .map(|hold| hold.reason),
            interruptions: work
                .progress
                .interrupted_checks
                .iter()
                .map(|check| check.interruptions)
                .collect(),
            nudges: self
                .f
                .store
                .assignment_nudge_state(&self.assignment)
                .unwrap(),
        }
    }

    fn assert_resumed(&self) {
        let after = self.observe();
        assert_eq!(after.hold, None);
        assert_eq!(after.interruptions, [0]);
        assert_eq!(
            (after.nudges.total, after.nudges.consecutive_no_commit),
            (0, 0)
        );
        assert_eq!(after.nudges.pending_explanation, None);
    }

    async fn rpc(&self, explanation: Option<&str>) -> Result<(), ClientError> {
        let mut params = ObjectParams::new();
        params
            .insert(
                "request",
                serde_json::json!({"id": self.f.task, "explanation": explanation}),
            )
            .unwrap();
        HttpClientBuilder::default()
            .build(&self.url)
            .unwrap()
            .request("agentDispatch_resume", params)
            .await
    }

    async fn cli(&self, explanation: &[&str]) -> Output {
        let mut args = vec!["dispatcher".to_owned(), "resume".into()];
        args.push(self.f.task.to_string());
        args.extend(["--server-url".into(), self.url.clone()]);
        args.extend(explanation.iter().map(ToString::to_string));
        tokio::task::spawn_blocking(move || {
            Command::new(env!("CARGO_BIN_EXE_forge"))
                .args(args)
                .output()
                .unwrap()
        })
        .await
        .unwrap()
    }
}
impl Drop for World {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rpc_refuses_an_explanation_and_changes_nothing() {
    let w = World::new().await;
    let before = w.observe();
    let ClientError::Call(error) = w.rpc(Some("Use the staging key.")).await.unwrap_err() else {
        panic!("expected a daemon refusal");
    };
    assert_eq!(error.data().unwrap().get(), format!("\"{CODE}\""));
    assert!(
        error
            .message()
            .contains("no longer delivers text to Agents"),
        "{error}"
    );
    assert!(error.message().contains("plain `resume` clears"), "{error}");
    assert_eq!(w.observe(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_refuses_an_explanation_and_changes_nothing() {
    let w = World::new().await;
    let before = w.observe();
    let output = w.cli(&["--explanation", "Use the staging key."]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(CODE), "{stderr}");
    assert!(
        stderr.contains("no longer delivers text to Agents"),
        "{stderr}"
    );
    assert!(stderr.contains("plain `resume` clears"), "{stderr}");
    assert_eq!(w.observe(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plain_and_blank_resume_clear_the_hold_and_reset_counters_through_rpc_and_cli() {
    for explanation in [None, Some(" \n ")] {
        let w = World::new().await;
        w.rpc(explanation).await.unwrap();
        w.assert_resumed();
    }
    for explanation in [&[][..], &["--explanation", " \n "]] {
        let w = World::new().await;
        let output = w.cli(explanation).await;
        assert!(output.status.success(), "{output:?}");
        w.assert_resumed();
    }
}

#[test]
fn help_does_not_offer_to_nudge_or_deliver_text() {
    for args in [
        &["dispatcher", "resume", "--help"][..],
        &["dispatcher", "--help"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_forge"))
            .args(args)
            .output()
            .unwrap();
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(help.contains("Clear a Dispatch Hold"), "{help}");
        for offer in ["nudge the", "next Nudge", "delivered to"] {
            assert!(!help.contains(offer), "{help}");
        }
    }
}
