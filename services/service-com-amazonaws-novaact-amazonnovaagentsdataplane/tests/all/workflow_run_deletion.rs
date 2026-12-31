// SPDX-License-Identifier: CC0-1.0

//! `DeleteWorkflowRun`: terminating and cleaning up one workflow run, without disturbing
//! the definition it belongs to.
//!
//! The rules under test, each asserted over a TABLE of runs rather than one recorded
//! request:
//!
//! 1. The delete of a held run answers HTTP 202 with status `DELETING`, and `DELETING` is
//!    not a terminal status, so the removal it starts is a transition the clock owes: every
//!    read before the removal falls due reports `DELETING`, and after it the run resolves
//!    to `ResourceNotFoundException` — the same refusal a run id nothing minted answers.
//! 2. Completing the removal releases the sessions and acts stored under the run, so the
//!    store shrinks again rather than only ever growing.
//! 3. The run's definition is untouched: it still resolves, and its other runs still do.
//! 4. A run no create minted, and a definition no create minted, are refused 404 and
//!    nothing is deleted for them.
//!
//! The rows vary what the rules generalise over: how much is stored under the run (none, a
//! session, a session carrying acts), the run's status when the delete arrives (still under
//! way, and finished), and whether the definition holds another run that must survive.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::workflow_lifecycle::{text, Emulator};
use crate::workflow_run_status_update::move_to;

/// The region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// How long a case waits for a removal the clock owes before giving up. Generous beside the
/// span the service records (`DELETION_COMPLETION_DELAY`), because what is asserted is that
/// the removal happens, never how fast this host gets there.
const REMOVAL_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// A well-formed `UuidString` no create of this suite ever minted
/// (`smithy_query(query="shape",shape="UuidString")`).
const ABSENT_UUID: &str = "00000000-0000-4000-8000-000000000000";

/// The `GetWorkflowRun` / `DeleteWorkflowRun` path: both identifiers are `@httpLabel`s
/// (`smithy_query(query="operation",operation="DeleteWorkflowRun")`).
fn run_path(definition_name: &str, run_id: &str) -> String {
    format!("/workflow-definitions/{definition_name}/workflow-runs/{run_id}")
}

/// What this emulator gives the resource at `resource_path` in `REGION`, spelled out here
/// rather than taken from the crate's own helper so the case pins the WIRE form.
fn expected_arn(resource_path: &str) -> String {
    format!(
        "arn:aws:nova-act:{REGION}:{}:{resource_path}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One `DeleteWorkflowRun` call.
async fn delete_run(emulator: &Emulator, definition_name: &str, run_id: &str) -> (u16, Value) {
    emulator
        .call("DELETE", &run_path(definition_name, run_id), None)
        .await
}

/// One `GetWorkflowRun` call.
async fn read_run(emulator: &Emulator, definition_name: &str, run_id: &str) -> (u16, Value) {
    emulator
        .call("GET", &run_path(definition_name, run_id), None)
        .await
}

/// What one row of the table stores under its run before the delete.
#[derive(Clone, Copy, Debug)]
struct Stored {
    sessions: usize,
    acts_per_session: usize,
}

/// One row: a run, what is stored under it, and the status it holds when the delete arrives.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    definition: &'static str,
    stored: Stored,
    /// A terminal status to move the run to before deleting it, where the row is about a
    /// run that has already finished.
    finished_as: Option<&'static str>,
}

/// Create `row`'s definition and run, with everything the row stores under it, and answer
/// the run's id.
async fn arrange(emulator: &Emulator, row: &Row) -> String {
    let case = row.case;
    let (status, body) = emulator.create_definition(row.definition).await;
    assert_eq!(
        status, 201,
        "case {case:?}: the definition must be created, got {status} {body}"
    );
    let (status, body) = emulator.create_run(row.definition).await;
    assert_eq!(
        status, 201,
        "case {case:?}: the run must be created, got {status} {body}"
    );
    let run_id = text(&body, "workflowRunId");

    for session in 0..row.stored.sessions {
        let (status, body) = emulator.create_session(row.definition, &run_id).await;
        assert_eq!(
            status, 201,
            "case {case:?}: session {session} must be created, got {status} {body}"
        );
        let session_id = text(&body, "sessionId");
        for act in 0..row.stored.acts_per_session {
            let (status, body) = emulator
                .create_act(
                    row.definition,
                    &run_id,
                    &session_id,
                    &format!("task {session}-{act}"),
                )
                .await;
            assert_eq!(
                status, 201,
                "case {case:?}: act {session}-{act} must be created, got {status} {body}"
            );
        }
    }

    if let Some(terminal) = row.finished_as {
        let (status, body) = move_to(emulator, row.definition, &run_id, terminal).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the run must reach {terminal}, got {status} {body}"
        );
    }

    run_id
}

/// Poll the run until its removal has been materialised, asserting the invariant that holds
/// while it has not: every read before then reports `DELETING`.
///
/// Waits for the CONDITION rather than for a span of time; the deadline is only what stops a
/// run that never goes away from hanging the suite.
async fn poll_until_removed(emulator: &Emulator, case: &str, definition: &str, run_id: &str) {
    let deadline = Instant::now() + REMOVAL_DEADLINE;
    loop {
        let (status, body) = read_run(emulator, definition, run_id).await;
        if status == 404 {
            assert_eq!(
                body["__type"], "ResourceNotFoundException",
                "case {case:?}: a removed run must answer the modelled not-found, got {body}"
            );
            assert_eq!(
                body["resourceId"],
                expected_arn(&format!(
                    "workflow-definition/{definition}/workflow-run/{run_id}"
                )),
                "case {case:?}: the refusal must name the run's own ARN, got {body}"
            );
            assert_eq!(
                body["resourceType"], "workflow-run",
                "case {case:?}: the refusal must name the resource type, got {body}"
            );
            return;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: a run on its way out answers its read, got {status} {body}"
        );
        assert_eq!(
            body["status"], "DELETING",
            "case {case:?}: a run on its way out reports DELETING, got {body}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run was still held after waiting for its removal"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The table every rule below is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a run with nothing stored under it",
            definition: "run-delete-bare",
            stored: Stored {
                sessions: 0,
                acts_per_session: 0,
            },
            finished_as: None,
        },
        Row {
            case: "a run holding one session",
            definition: "run-delete-session",
            stored: Stored {
                sessions: 1,
                acts_per_session: 0,
            },
            finished_as: None,
        },
        Row {
            case: "a run holding sessions that carry acts",
            definition: "run-delete-acts",
            stored: Stored {
                sessions: 2,
                acts_per_session: 2,
            },
            finished_as: None,
        },
        Row {
            case: "a run that had already finished",
            definition: "run-delete-finished",
            stored: Stored {
                sessions: 1,
                acts_per_session: 1,
            },
            finished_as: Some("SUCCEEDED"),
        },
    ]
}

/// RULE 1: the delete of a held run answers 202 `DELETING`, and the run reports `DELETING`
/// until the removal the clock owes is materialised, after which it is gone.
#[tokio::test]
async fn deleting_a_run_reports_deleting_and_then_takes_it_away() {
    let emulator = Emulator::new(REGION);

    for row in rows() {
        let case = row.case;
        let run_id = arrange(&emulator, &row).await;

        let (status, body) = delete_run(&emulator, row.definition, &run_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: the delete must answer 202, got {status} {body}"
        );
        assert_eq!(
            body["status"], "DELETING",
            "case {case:?}: the delete must report DELETING, got {body}"
        );

        // Repeating the delete is the same call: the run is already on its way out.
        let (status, body) = delete_run(&emulator, row.definition, &run_id).await;
        assert!(
            (status == 202 && body["status"] == "DELETING") || status == 404,
            "case {case:?}: repeating the delete answers 202 DELETING while the run is \
             held, or the not-found of a run already removed, got {status} {body}"
        );

        poll_until_removed(&emulator, case, row.definition, &run_id).await;
    }
}

/// RULE 2: completing the removal releases the sessions and acts stored under the run.
#[tokio::test]
async fn removing_a_run_releases_what_was_stored_under_it() {
    let emulator = Emulator::new(REGION);

    for row in rows() {
        let case = row.case;
        let run_id = arrange(&emulator, &row).await;

        let (held_runs, held_sessions, held_acts) = {
            let store = emulator.store();
            let store = store.lock();
            (
                store.stored_runs(),
                store.stored_sessions(),
                store.stored_acts(),
            )
        };
        let expected_sessions = row.stored.sessions;
        let expected_acts = row.stored.sessions * row.stored.acts_per_session;
        assert_eq!(
            (held_sessions, held_acts),
            (expected_sessions, expected_acts),
            "case {case:?}: the arrangement must store what the row says"
        );

        let (status, body) = delete_run(&emulator, row.definition, &run_id).await;
        assert_eq!(
            status, 202,
            "case {case:?}: the delete must answer 202, got {status} {body}"
        );
        poll_until_removed(&emulator, case, row.definition, &run_id).await;

        let store = emulator.store();
        let store = store.lock();
        assert_eq!(
            store.stored_runs(),
            held_runs - 1,
            "case {case:?}: the removed run must be released"
        );
        assert_eq!(
            store.stored_sessions(),
            0,
            "case {case:?}: every session under the removed run must be released"
        );
        assert_eq!(
            store.stored_acts(),
            0,
            "case {case:?}: every act under the removed run must be released"
        );
    }
}

/// RULE 3: the delete takes away the run it names and nothing else — its definition and the
/// definition's other runs are left exactly as their own creates wrote them.
#[tokio::test]
async fn deleting_a_run_leaves_its_definition_and_siblings_alone() {
    let emulator = Emulator::new(REGION);
    let definition = "run-delete-siblings";

    let (status, body) = emulator.create_definition(definition).await;
    assert_eq!(status, 201, "the definition must be created, got {status} {body}");
    let (status, body) = emulator.create_run(definition).await;
    assert_eq!(status, 201, "the doomed run must be created, got {status} {body}");
    let doomed = text(&body, "workflowRunId");
    let (status, body) = emulator.create_run(definition).await;
    assert_eq!(status, 201, "the surviving run must be created, got {status} {body}");
    let surviving = text(&body, "workflowRunId");

    let (status, body) = delete_run(&emulator, definition, &doomed).await;
    assert_eq!(
        status, 202,
        "the delete must answer 202, got {status} {body}"
    );
    poll_until_removed(&emulator, "a sibling run is deleted", definition, &doomed).await;

    let (status, body) = emulator
        .call("GET", &format!("/workflow-definitions/{definition}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: the definition must still resolve, got {status} {body}",
        "a sibling run is deleted"
    );
    assert_eq!(
        body["status"], "ACTIVE",
        "case {:?}: the definition must still be ACTIVE, got {body}",
        "a sibling run is deleted"
    );

    let (status, body) = read_run(&emulator, definition, &surviving).await;
    assert_eq!(
        status, 200,
        "case {:?}: the other run must still resolve, got {status} {body}",
        "a sibling run is deleted"
    );
    assert_eq!(
        body["status"], "RUNNING",
        "case {:?}: the other run must be untouched, got {body}",
        "a sibling run is deleted"
    );

    // And a listing of the definition's runs reports only the one that survived.
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/workflow-definitions/{definition}/workflow-runs"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        status, 200,
        "the listing must answer, got {status} {body}"
    );
    let listed: Vec<String> = body["workflowRunSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("workflowRunSummaries must be a list in {body}"))
        .iter()
        .map(|summary| text(summary, "workflowRunId"))
        .collect();
    assert_eq!(
        listed,
        vec![surviving],
        "the listing must report only the run that survived, got {body}"
    );
}

/// RULE 4: a run no create minted, and a definition no create minted, are refused 404 by
/// their own ARN, and nothing is deleted for them.
#[tokio::test]
async fn deleting_what_no_create_minted_is_refused() {
    let emulator = Emulator::new(REGION);
    let definition = "run-delete-missing";

    let (status, body) = emulator.create_definition(definition).await;
    assert_eq!(status, 201, "the definition must be created, got {status} {body}");
    let (status, body) = emulator.create_run(definition).await;
    assert_eq!(status, 201, "the run must be created, got {status} {body}");
    let held = text(&body, "workflowRunId");

    // (case, the definition the request names, the run it names, the resource the refusal
    //  must identify, and its type)
    let rows = [
        (
            "a run id nothing minted, under a definition that is held",
            definition.to_string(),
            ABSENT_UUID.to_string(),
            format!("workflow-definition/{definition}/workflow-run/{ABSENT_UUID}"),
            "workflow-run",
        ),
        (
            "a definition nothing created",
            "run-delete-absent".to_string(),
            held.clone(),
            "workflow-definition/run-delete-absent".to_string(),
            "workflow-definition",
        ),
    ];

    for (case, named_definition, named_run, resource_path, resource_type) in rows {
        let (status, body) = delete_run(&emulator, &named_definition, &named_run).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} {body}"
        );
        assert_eq!(
            body["__type"], "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            body["resourceType"], resource_type,
            "case {case:?}: expected resourceType {resource_type:?}, got {body}"
        );
        assert_eq!(
            body["resourceId"],
            expected_arn(&resource_path),
            "case {case:?}: the refusal must identify the resource by its ARN, got {body}"
        );
    }

    // The refusals deleted nothing: the run that IS held is still there, untouched.
    let (status, body) = read_run(&emulator, definition, &held).await;
    assert_eq!(
        status, 200,
        "case {:?}: the held run must survive a refused delete, got {status} {body}",
        "a refused delete"
    );
    assert_eq!(
        body["status"], "RUNNING",
        "case {:?}: the held run must be untouched, got {body}",
        "a refused delete"
    );
}
