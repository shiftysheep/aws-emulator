// SPDX-License-Identifier: CC0-1.0

//! What a client reads back about a build the INSTANT it minted one, driven over the wire the
//! router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE under test: a build is reported RUNNING before it is reported finished. Every build
//! CodeBuild mints walks `SUBMITTED`, `QUEUED` and `PROVISIONING` before the first command of
//! its buildspec runs, so the operation that minted it answers it `IN_PROGRESS`, and the
//! `ListBuildsForProject` a client finds its project's builds through reports it while it runs.
//! What a build's own `BatchGetBuilds` then answers is what the CLOCK owes that build by the
//! time the read is served: the span its environment is provisioned in is waited out by the
//! READER and not by the caller (`crate::state::build_provisioning`), so a build whose commands
//! state time is still `IN_PROGRESS` on that read — walking the phases it has reached, with no
//! `endTime` — while one whose commands state none reports the outcome they came to. A client
//! that ACTS on the build it just minted still reaches a build that is running: a `StopBuild`
//! in that window settles the build `STOPPED` rather than keeping an outcome it had already
//! reached, because a call that WRITES never waits.
//!
//! The rows span what the rule generalises over: the operation that minted the build
//! (`StartBuild`, `RetryBuild` of a build that settled on its own, `RetryBuild` of a build a
//! caller stopped) and what the minted build's own commands state and come to (no command
//! declared at all, a command that states no time, a command that states no time and fails, a
//! command that states minutes).
//!
//! `RetryBuild` is covered here beside `StartBuild` because it mints a build of its own:
//! `retry_build.rs` owns what a retry CARRIES over from the build it restarts, and this suite
//! owns when what the retry minted may be read.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::buildspec;
use super::fleet_capacity_queueing::age_queue_wait;
use super::project_build_lifecycle::{
    assert_in_flight, buildspec_taking, call, create_project, emulator, emulator_on, listed_ids,
    read_until_complete, start_build, COMPLETED_PHASE,
};

/// The `StatusType` values this suite asserts
/// (`smithy_query(query="shape",shape="StatusType")`: SUCCEEDED, FAILED, FAULT, TIMED_OUT,
/// IN_PROGRESS, STOPPED).
const SUCCEEDED: &str = "SUCCEEDED";

/// See [`SUCCEEDED`].
const FAILED: &str = "FAILED";

/// See [`SUCCEEDED`].
const STOPPED: &str = "STOPPED";

/// Which operation minted the build a row reads back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Minted {
    /// `StartBuild` on the project.
    Started,
    /// `RetryBuild` of a build that reached its own outcome.
    RetriedAfterItSettled,
    /// `RetryBuild` of a build a caller stopped.
    RetriedAfterItWasStopped,
}

/// The build `id`, read back through `BatchGetBuilds` — the independent read a client makes
/// about a build it holds the id of.
async fn read_build(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(router, "BatchGetBuilds", json!({"ids": [id]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: BatchGetBuilds {id:?} expected 200, got {status} with {body}"
    );
    assert!(
        body["buildsNotFound"]
            .as_array()
            .is_none_or(|not_found| not_found.is_empty()),
        "case {case:?}: BatchGetBuilds must report the build it was asked for, got {body}"
    );
    body["builds"][0].clone()
}

/// The build ids `ListBuildsForProject` reports for `project`.
async fn listed_builds(router: &MultiServiceRouter, case: &str, project: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListBuildsForProject {project:?} expected 200, got {status} with {body}"
    );
    listed_ids(&body)
}

/// Retry `id`, asserting the retry was served, and hand back the build it minted.
async fn retry_build(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(router, "RetryBuild", json!({"id": id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: RetryBuild {id:?} expected 200, got {status} with {body}"
    );
    body["build"].clone()
}

/// Stop `id`, asserting the stop was served, and hand back the build it reports.
async fn stop_build(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = call(router, "StopBuild", json!({"id": id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StopBuild {id:?} expected 200, got {status} with {body}"
    );
    body["build"].clone()
}

/// The id a `Build` record reports.
fn id_of(case: &str, what: &str, build: &Value) -> String {
    build["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {what} must report a build id, got {build}"))
        .to_string()
}

/// What minting a build the way one row asks for answered.
struct Mint {
    /// The record the minting operation itself answered.
    minted: Value,
    /// The id of the build the retry restarted, and the outcome that build reported before
    /// the retry — `None` for a row whose build was started rather than retried.
    retried: Option<(String, String)>,
}

/// Mint a build of `project` the way `minted` says.
///
/// A row that retries starts a build first and waits for it to END — the CONDITION, never a
/// span — so the build the retry mints cannot be confused with the one it restarts.
async fn mint(
    router: &MultiServiceRouter,
    case: &str,
    project: &str,
    minted: Minted,
    outcome: &str,
) -> Mint {
    let first = start_build(router, json!({"projectName": project})).await;
    if minted == Minted::Started {
        return Mint {
            minted: first,
            retried: None,
        };
    }
    let first_id = id_of(case, "StartBuild", &first);
    let before = if minted == Minted::RetriedAfterItWasStopped {
        stop_build(router, case, &first_id).await;
        STOPPED
    } else {
        outcome
    };
    let settled = read_until_complete(router, &first_id).await;
    assert_eq!(
        settled["buildStatus"],
        json!(before),
        "case {case:?}: the build to retry must have reached {before}, got {settled}"
    );
    Mint {
        minted: retry_build(router, case, &first_id).await,
        retried: Some((first_id, before.to_string())),
    }
}

/// One row of the table: how the build was minted, and what the project's buildspec declares
/// for it to run.
struct Row {
    /// The case, named in every assertion.
    case: String,
    /// Which operation minted the build the row reads back.
    minted: Minted,
    /// The buildspec the row's project carries.
    buildspec: String,
    /// Whether that buildspec's commands state TIME they take: such a build is still running
    /// on the read that follows its bring-up, and one that states none has reached its
    /// outcome by then.
    states_time: bool,
    /// What the minted build comes to rest in once the clock owes it.
    outcome: &'static str,
}

/// Every pairing of the two things the rule generalises over.
fn rows() -> Vec<Row> {
    let specs: [(&str, String, bool, &'static str); 4] = [
        (
            "a buildspec declaring no command at all",
            "version: 0.2".to_string(),
            false,
            SUCCEEDED,
        ),
        (
            "a command that states no time",
            buildspec(&["echo minted"]),
            false,
            SUCCEEDED,
        ),
        (
            "a command that states no time and fails",
            buildspec(&["cat /no/such/file"]),
            false,
            FAILED,
        ),
        (
            "a command that states two minutes",
            buildspec_taking(120),
            true,
            SUCCEEDED,
        ),
    ];
    let mints: [(&str, Minted); 3] = [
        ("StartBuild", Minted::Started),
        (
            "RetryBuild of a build that settled",
            Minted::RetriedAfterItSettled,
        ),
        (
            "RetryBuild of a build that was stopped",
            Minted::RetriedAfterItWasStopped,
        ),
    ];
    let mut rows = Vec::new();
    for (mint_name, minted) in mints {
        for (spec_name, spec, states_time, outcome) in &specs {
            rows.push(Row {
                case: format!("{mint_name} / {spec_name}"),
                minted,
                buildspec: spec.clone(),
                states_time: *states_time,
                outcome,
            });
        }
    }
    rows
}

/// RULE: the build a minting operation answers `IN_PROGRESS` is reported by the read that
/// follows as the clock owes it — still running while its own commands state time, and in the
/// outcome they came to once they state none.
#[tokio::test]
async fn a_minted_build_is_read_back_in_flight_before_it_reaches_its_outcome() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case.as_str();
        let project = format!("in-flight-proj-{index}");
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": row.buildspec}}),
        )
        .await;

        let minted = mint(&router, case, &project, row.minted, row.outcome).await;
        assert_in_flight(case, "the operation that minted the build", &minted.minted);
        let id = id_of(case, "the minting operation", &minted.minted);
        if let Some((previous, _)) = minted.retried.as_ref() {
            assert_ne!(
                &id, previous,
                "case {case:?}: a retry mints a build of its own, got the retried id back"
            );
        }

        // The independent read a client makes about the build it was just handed, issued
        // with nothing in between: the span its environment is provisioned in is waited out
        // by the reader, so what comes back is what the clock owes the build by then — the
        // build still running the time its own commands state, or the outcome they reached.
        let read = read_build(&router, case, &id).await;
        if row.states_time {
            assert_in_flight(case, "the first independent BatchGetBuilds", &read);
        } else {
            assert_eq!(
                (
                    read["buildStatus"].as_str(),
                    read["buildComplete"].as_bool(),
                    read["currentPhase"].as_str(),
                ),
                (Some(row.outcome), Some(true), Some(COMPLETED_PHASE)),
                "case {case:?}: the first independent BatchGetBuilds of a build whose commands \
                 state no time reports what they came to, got {read}"
            );
        }
        // And the list a client finds its project's builds through reports it.
        let listed = listed_builds(&router, case, &project).await;
        assert!(
            listed.contains(&id),
            "case {case:?}: the project must list the build it is running, got {listed:?}"
        );

        // Once the clock owes the transition, the build reports what its own commands came
        // to — waited for as the CONDITION, never a span.
        let settled = read_until_complete(&router, &id).await;
        assert_eq!(
            (
                settled["buildStatus"].as_str(),
                settled["buildComplete"].as_bool(),
                settled["currentPhase"].as_str(),
            ),
            (Some(row.outcome), Some(true), Some(COMPLETED_PHASE)),
            "case {case:?}: expected the build to come to rest {}, got {settled}",
            row.outcome
        );
        assert!(
            settled["endTime"].as_f64().unwrap_or_default()
                >= settled["startTime"].as_f64().unwrap_or_default(),
            "case {case:?}: a build that ended reports an endTime at or after its startTime, \
             got {settled}"
        );

        // The build a retry restarted keeps the outcome it had reported.
        if let Some((previous, before)) = minted.retried.as_ref() {
            let retried = read_build(&router, case, previous).await;
            assert_eq!(
                retried["buildStatus"],
                json!(before),
                "case {case:?}: the retried build keeps {before}, got {retried}"
            );
        }
    }
}

/// RULE: a build a caller stops in the window between minting it and the clock owing its
/// transition is STOPPED — the stop reaches a build that is running, rather than keeping an
/// outcome the build had already reached.
#[tokio::test]
async fn a_build_stopped_straight_after_it_was_minted_settles_stopped() {
    let router = emulator();
    let mints = [
        ("StartBuild", Minted::Started),
        (
            "RetryBuild of a build that settled",
            Minted::RetriedAfterItSettled,
        ),
    ];

    for (index, (case, minted)) in mints.iter().enumerate() {
        let project = format!("stop-in-flight-proj-{index}");
        // A buildspec whose only command states NO time: on the clock this service runs a
        // build's spans on it is the shortest-lived build there is, and even that build is
        // still running when the stop arrives.
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&["echo stop me"])}}),
        )
        .await;

        let built = mint(&router, case, &project, *minted, SUCCEEDED).await;
        let id = id_of(case, "the minting operation", &built.minted);
        let stopped = stop_build(&router, case, &id).await;
        assert_eq!(
            stopped["buildStatus"],
            json!(STOPPED),
            "case {case:?}: a stop of a build that is still running reports it {STOPPED}, got \
             {stopped}"
        );

        let settled = read_until_complete(&router, &id).await;
        assert_eq!(
            (
                settled["buildStatus"].as_str(),
                settled["buildComplete"].as_bool(),
            ),
            (Some(STOPPED), Some(true)),
            "case {case:?}: the stopped build stays {STOPPED} on every later read, got \
             {settled}"
        );
    }
}

/// RULE: the span a minted build is held for is the ONLY thing between the mint and the
/// build's own outcome, and the READER is what waits it out — so a build whose commands state
/// no time reports what it came to on the very first read, whether that read waited the
/// recorded span out or found it already past.
///
/// The second half is asserted against a clock this test positions rather than against
/// wall-clock timing: the service stores the instant a build became due, so moving a build's
/// stored instants back is the same thing as the span having elapsed ([`age_queue_wait`]).
#[tokio::test]
async fn once_the_held_span_has_elapsed_the_next_read_reports_the_builds_own_outcome() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let case = "a command that states no time";
    let project = "elapsed-span-proj";
    create_project(
        &router,
        project,
        json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec(&["echo minted"])}}),
    )
    .await;

    // The read a client takes straight after the mint, with no span of its own to spend: the
    // reader waits the remainder of the recorded bring-up out, so this answers the outcome.
    let minted = start_build(&router, json!({"projectName": project})).await;
    let id = id_of(case, "StartBuild", &minted);
    let waited = read_build(&router, case, &id).await;
    assert_eq!(
        (
            waited["buildStatus"].as_str(),
            waited["buildComplete"].as_bool(),
            waited["currentPhase"].as_str(),
        ),
        (Some(SUCCEEDED), Some(true), Some(COMPLETED_PHASE)),
        "case {case:?}: the first read reports the build's own outcome, got {waited}"
    );

    // The same build minted again with its span moved into the past: nothing else stands
    // between the mint and the outcome, so that read reports the identical record.
    let again = start_build(&router, json!({"projectName": project})).await;
    let aged_id = id_of(case, "the second StartBuild", &again);
    age_queue_wait(&engine, &aged_id, state::BUILD_SETTLE_MILLIS);
    let settled = read_build(&router, case, &aged_id).await;
    assert_eq!(
        (
            settled["buildStatus"].as_str(),
            settled["buildComplete"].as_bool(),
            settled["currentPhase"].as_str(),
        ),
        (Some(SUCCEEDED), Some(true), Some(COMPLETED_PHASE)),
        "case {case:?}: with the held span elapsed, the next read reports the build's own \
         outcome, got {settled}"
    );
}
