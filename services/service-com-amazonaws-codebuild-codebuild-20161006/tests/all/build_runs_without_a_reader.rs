// SPDX-License-Identifier: CC0-1.0

//! A build RUNS, whether or not anybody reads it.
//!
//! RULE under test: **a build is work the service performs on its own clock, not a status it
//! reports when asked. `StartBuild` "starts running a build", and once the build's environment
//! has been provisioned CodeBuild runs its buildspec, records what each phase came to and
//! settles the build on one of `StatusType`'s terminal values with `buildComplete` true and
//! `endTime` set — with no client reading it, and whatever its commands come to. What a read
//! adds is only the moment the record may be observed: a read taken straight after the start
//! still reports the build coming up, because the provisioning span has not run out yet.**
//!
//! Why it is a rule and not a preference: a client that starts a build and looks ONCE — a CI
//! step that reports after its own wait, a waiter whose first poll is also its last, a pipeline
//! stage that reads a build it started minutes ago — reads the outcome AWS's build came to. A
//! build that only advances inside the request that happens to read it is a build nothing ever
//! ran: the control plane would claim it is running while no run had ever been performed.
//!
//! The record is read HERE out of the service's own store rather than through
//! `BatchGetBuilds`, because the subject is exactly that NO read drove the run: a reporting
//! call is what the sibling suites (`build_outcome_on_one_read`, `settled_build_record`) drive,
//! and one made here would perform the very run this suite asserts happened without it.
//!
//! The rows span what the rule generalises over: what the build's own commands come to (every
//! command exiting zero, one of them failing, a buildspec declaring no command at all) and
//! whether any client read the build at all before it ran.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use service_com_amazonaws_codebuild_codebuild_20161006::state::{
    self, ComAmazonawsCodebuildCodebuild20161006State as CodeBuildState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::build_log_delivery::buildspec;
use super::project_build_lifecycle::{
    assert_in_flight, create_project, emulator_on, read_build, start_build, COMPLETED_PHASE,
};

/// How long a row gives the run it is waiting for. Generous on purpose: what is waited for is
/// the CONDITION (the stored record reporting the build complete), never an elapsed time, and
/// the deadline is only here so a build that never runs fails the test instead of hanging it.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a row waits before looking at the store again.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// One engine, and a router carrying only this service over it — so a row reads the record out
/// of the very store the handlers write, without making a request of its own.
fn emulator() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    (engine, router)
}

/// What the store holds for the build `id`: its `buildStatus`, whether it reports itself
/// complete, the phase it is in and whether it reports an end instant.
fn stored(
    engine: &Arc<engine::InMemoryEngine>,
    id: &str,
) -> Option<(String, bool, String, bool)> {
    let store: ::engine::ServiceState<CodeBuildState> =
        state::service_state(&**engine).expect("the engine carries this service's store");
    let guard = store.lock();
    let stored = guard.builds.get(id)?;
    Some((
        stored.build.build_status.clone().unwrap_or_default(),
        stored.build.build_complete,
        stored.build.current_phase.clone().unwrap_or_default(),
        stored.build.end_time.is_some(),
    ))
}

/// One row: the buildspec the project carries, the outcome its commands come to, and whether a
/// client reads the build once before it runs.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// The buildspec the row's project carries.
    buildspec: String,
    /// The `StatusType` the build settles on.
    outcome: &'static str,
    /// Whether a client takes ONE read straight after the start — which reports the build still
    /// coming up and drives no run, because the provisioning span has not run out.
    reads_once_early: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "every command exits zero, and nothing ever reads the build",
            buildspec: buildspec(&["echo nothing reads this build"]),
            outcome: "SUCCEEDED",
            reads_once_early: false,
        },
        Row {
            case: "a command that fails, and nothing ever reads the build",
            buildspec: buildspec(&["cat /no/such/file"]),
            outcome: "FAILED",
            reads_once_early: false,
        },
        Row {
            case: "a buildspec declaring no command at all",
            buildspec: "version: 0.2".to_string(),
            outcome: "SUCCEEDED",
            reads_once_early: false,
        },
        Row {
            case: "one read straight after the start, and none after it",
            buildspec: buildspec(&["echo read once"]),
            outcome: "SUCCEEDED",
            reads_once_early: true,
        },
    ]
}

/// RULE: a build runs and settles on the service's own clock, with no read driving it.
#[tokio::test]
async fn a_started_build_runs_and_settles_without_being_read() {
    let (engine, router) = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let project = format!("runs-unread-{index}");
        create_project(
            &router,
            &project,
            json!({"source": {"type": "NO_SOURCE", "buildspec": row.buildspec}}),
        )
        .await;
        let started = start_build(&router, json!({"projectName": project})).await;
        let id = started["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start must mint a build, got {started}"))
            .to_string();

        if row.reads_once_early {
            // The read a client takes straight after the start: the build's environment is
            // still being provisioned, so what comes back is a build in flight — and this read
            // performs no run, which is what the rest of the row then shows.
            let early = read_build(&router, &id).await;
            assert_in_flight(case, "the read straight after the start", &early);
        }

        // From here NOTHING calls this service: the record is read out of its own store until
        // the run the service owed the build has been performed and recorded.
        let giving_up_at = Instant::now() + CONDITION_DEADLINE;
        loop {
            let held = stored(&engine, &id)
                .unwrap_or_else(|| panic!("case {case:?}: the store holds the build {id}"));
            if held.1 {
                assert_eq!(
                    (held.0.as_str(), held.2.as_str(), held.3),
                    (row.outcome, COMPLETED_PHASE, true),
                    "case {case:?}: expected the build to settle {} at {COMPLETED_PHASE} with \
                     an endTime, got {held:?}",
                    row.outcome
                );
                break;
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: the build {id} must run with nothing reading it, last {held:?}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }
    }
}
