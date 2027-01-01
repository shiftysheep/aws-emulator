// SPDX-License-Identifier: CC0-1.0

//! What a started build COMES TO, read the way a client that waits for one reads it, with
//! every service its run reaches mounted beside CodeBuild.
//!
//! RULE under test: **a build is a terminal-state resource. `StartBuild` mints it in flight —
//! `currentPhase` `QUEUED`, `buildStatus` `IN_PROGRESS`, `buildComplete` false, which is what a
//! read taken before the transition the clock owes it falls due reports — and the build then
//! leaves that phase on the service's OWN clock, walks the `BuildPhaseType` sequence and settles
//! on one of `StatusType`'s terminal values with `buildComplete` true, `endTime` set and
//! `currentPhase` `COMPLETED`: `SUCCEEDED` where every command exited zero, `FAILED` where one
//! did not, with the phase whose command did not exit zero carrying that command's own
//! diagnostic. The artifact objects its `artifacts` section declared are at the destination the
//! build was given — under the `path` the request named, whatever form that path takes.**
//!
//! What this adds over its siblings: `build_runs_without_a_reader.rs` pins that the run happens
//! with nothing reading the build, but on a router carrying CodeBuild alone and by reading the
//! service's own store; `artifact_upload_authorization.rs` and
//! `project_arn_policy_variable_grant.rs` pin WHICH documents decide an artifact write, with a
//! client that polls. Here the two meet: with IAM, CloudWatch Logs and Amazon S3 answering beside
//! CodeBuild — the assembly the run really calls into — a build settles and its object lands
//! BOTH for a client that polls from the instant it started the build and for one that makes no
//! CodeBuild call at all until the object is already in the bucket, which is the only way to see
//! that the run belongs to the build rather than to the request that read it.
//!
//! The rows differ along what the rule generalises over: what the build's own commands come to,
//! the form of the `path` its output is sent under (a plain prefix, the project's own ARN), and
//! whether any client is polling the build while it runs.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, emulator, keys_held};
use super::build_log_delivery::{codebuild, project_body, role_stating, LOG_ACTIONS};
use super::project_build_lifecycle::{
    assert_in_flight, phase_pairs, read_until_complete, BUILD_PHASE_SEQUENCE, COMPLETED_PHASE,
    LOOK_AGAIN_AFTER, SETTLE_DEADLINE,
};

/// The file every build of this suite writes and declares as its one artifact.
const PRODUCED_FILE: &str = "result.txt";

/// What that file holds, so an object at the destination can be told from an empty one.
const PRODUCED_CONTENTS: &str = "produced";

/// The `name` every destination carries — "the name of the output artifact object".
const OUTPUT_NAME: &str = "bundle";

/// The `StatusType` a build whose every command exited zero settles on
/// (`smithy_query(query="shape",shape="StatusType")`: SUCCEEDED, FAILED, FAULT, TIMED_OUT,
/// IN_PROGRESS, STOPPED).
const SUCCEEDED: &str = "SUCCEEDED";

/// See [`SUCCEEDED`]: what a build one of whose commands did not exit zero settles on.
const FAILED: &str = "FAILED";

/// The `BuildPhaseType` a build waits for capacity in, which `StartBuild` mints it in — read
/// off the sequence the crate's suites share ([`BUILD_PHASE_SEQUENCE`]) rather than spelled
/// again here.
const QUEUED_PHASE: &str = BUILD_PHASE_SEQUENCE[1];

/// See [`QUEUED_PHASE`]: the phase a buildspec's `build` section runs under, which is the one
/// that carries the outcome of the commands it declares.
const BUILD_PHASE: &str = BUILD_PHASE_SEQUENCE[6];

/// The command every row's build runs first: it writes the one file the row's `artifacts`
/// section declares, with the contents that tell the object at the destination from an empty one.
fn writes_the_file() -> String {
    format!("echo {PRODUCED_CONTENTS} > {PRODUCED_FILE}")
}

/// A buildspec whose `build` phase runs `commands` and whose `artifacts` section declares the
/// one file those commands write.
fn buildspec(commands: &[String]) -> String {
    let listed = commands
        .iter()
        .map(|command| format!("      - {command}\n"))
        .collect::<String>();
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n{listed}artifacts:\n  files:\n    - \
         {PRODUCED_FILE}\n"
    )
}

/// One row: what the build's commands come to, how its destination `path` is written, and
/// whether a client polls the build while it runs.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// The commands the row's buildspec declares, the first of which writes the artifact file.
    commands: Vec<String>,
    /// Whether the destination `path` is the project's own ARN rather than a plain prefix.
    path_is_the_project_arn: bool,
    /// Whether a client polls `BatchGetBuilds` while the build runs, rather than making no
    /// CodeBuild call until the object has landed.
    polls_while_it_runs: bool,
    /// The `StatusType` the build must settle on.
    status: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "every command exits zero, under a plain prefix, with a client polling",
            commands: vec![writes_the_file()],
            path_is_the_project_arn: false,
            polls_while_it_runs: true,
            status: SUCCEEDED,
        },
        Row {
            case: "every command exits zero, under the project's own ARN, with a client polling",
            commands: vec![writes_the_file()],
            path_is_the_project_arn: true,
            polls_while_it_runs: true,
            status: SUCCEEDED,
        },
        Row {
            // The run is the BUILD's, not the reading request's: nothing calls CodeBuild until
            // the object its commands produced is already in the bucket.
            case: "every command exits zero, and no client reads the build while it runs",
            commands: vec![writes_the_file()],
            path_is_the_project_arn: true,
            polls_while_it_runs: false,
            status: SUCCEEDED,
        },
        Row {
            case: "a command that does not exit zero, with a client polling",
            commands: vec![writes_the_file(), "cat /no/such/file".to_string()],
            path_is_the_project_arn: false,
            polls_while_it_runs: true,
            status: FAILED,
        },
    ]
}

/// Look again at `bucket` until it holds `key` — through Amazon S3's own listing, which is no
/// call to CodeBuild at all, so the run that wrote the object was driven by nothing a client did.
async fn wait_for_object(router: &MultiServiceRouter, case: &str, bucket: &str, key: &str) {
    let deadline = tokio::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let held = keys_held(case, router, bucket).await;
        if held.iter().any(|held| held == key) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the build's own run must put {key} in {bucket}, which holds {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// RULE: a started build leaves `QUEUED`, settles on the terminal status its own commands came
/// to, and leaves its declared artifact at the destination it was given — whether or not a client
/// was reading it while it ran.
#[tokio::test]
async fn a_started_build_reaches_its_outcome_and_leaves_its_artifact() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // A bucket and a project of its own per row: what a row proves must not depend on the
        // row before it.
        let bucket = format!("codebuild-settles-{index}");
        create_bucket(case, &router, &bucket).await;
        // The role each build RUNS AS: it may deliver the build's output and write under the
        // bucket, so nothing in these rows is decided by a withheld permission.
        let role = role_stating(
            &router,
            &format!("codebuild-settles-role-{index}"),
            json!([
                {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
                {
                    "Effect": "Allow",
                    "Action": "s3:PutObject",
                    "Resource": format!("arn:aws:s3:::{bucket}/*"),
                },
            ]),
        )
        .await;

        let project = format!("codebuild-settles-proj-{index}");
        let created = codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(
                &project,
                &role,
                &buildspec(&row.commands),
                // The configuration the recorded CodeBuild client uses: output to no
                // destination of the project's own, and its log delivery off, so the build's
                // only call is the one its output write performs.
                json!({
                    "logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}},
                    "timeoutInMinutes": 5,
                }),
            ),
        )
        .await;
        let project_arn = created["project"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the project reports its ARN, got {created}"))
            .to_string();

        let path = if row.path_is_the_project_arn {
            project_arn.clone()
        } else {
            format!("prefix-{index}")
        };
        let started = codebuild(
            &router,
            case,
            "StartBuild",
            &json!({
                "projectName": project,
                "artifactsOverride": {
                    "type": "S3",
                    "location": bucket,
                    "path": path,
                    "name": OUTPUT_NAME,
                    "packaging": "NONE",
                    "namespaceType": "NONE",
                },
            }),
        )
        .await;
        let minted = started["build"].clone();
        // What the start itself reports: the build is IN FLIGHT. The transition out of the
        // queue is one the clock owes it, so no record of a build that has just been minted
        // states an outcome, and the phase it is in is the one it waits for capacity in.
        assert_in_flight(case, "the start", &minted);
        assert_eq!(
            minted["currentPhase"],
            json!(QUEUED_PHASE),
            "case {case:?}: a build that has just been started waits in {QUEUED_PHASE}, got \
             {minted}"
        );
        let id = minted["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start mints a build id, got {minted}"))
            .to_string();

        let key = format!("{path}/{OUTPUT_NAME}/{PRODUCED_FILE}");
        if !row.polls_while_it_runs {
            // Nothing asks CodeBuild anything until the object the build's own commands
            // produced is in the bucket: the run is the build's, performed on the service's own
            // clock rather than inside a request that read it.
            wait_for_object(&router, case, &bucket, &key).await;
        }
        let settled = read_until_complete(&router, &id).await;

        // THE RULE: the build left its queued phase and came to rest in what its own commands
        // came to, with the terminal phase marker and an instant it ended at.
        assert_eq!(
            (
                settled["buildStatus"].as_str(),
                settled["currentPhase"].as_str(),
                settled["buildComplete"].as_bool(),
            ),
            (Some(row.status), Some(COMPLETED_PHASE), Some(true)),
            "case {case:?}: expected the build to settle {} at {COMPLETED_PHASE}, got {settled}",
            row.status
        );
        assert!(
            settled["endTime"].is_number(),
            "case {case:?}: a build that settled reports when it ended, got {settled}"
        );
        // And it WALKED the phases: every phase it reports is one `BuildPhaseType` declares,
        // they come in the order the model orders them, the queued phase it was minted in is
        // among the ones it has left behind, and the terminal marker is last.
        let phases: Vec<String> = phase_pairs(&settled)
            .into_iter()
            .map(|(phase_type, _)| phase_type)
            .collect();
        let mut sequence = BUILD_PHASE_SEQUENCE.iter();
        assert!(
            phases
                .iter()
                .all(|reached| sequence.any(|declared| declared == reached)),
            "case {case:?}: expected the phases in the order {BUILD_PHASE_SEQUENCE:?} declares, \
             got {phases:?}"
        );
        assert!(
            phases.iter().any(|reached| reached == QUEUED_PHASE)
                && phases.last().map(String::as_str) == Some(COMPLETED_PHASE),
            "case {case:?}: expected the walk to pass {QUEUED_PHASE} and end at \
             {COMPLETED_PHASE}, got {phases:?}"
        );

        // And what its output write really left in the object store, read through Amazon S3's
        // own listing rather than off the build record.
        let held = keys_held(case, &router, &bucket).await;
        if row.status == SUCCEEDED {
            assert_eq!(
                held,
                vec![key.clone()],
                "case {case:?}: expected the artifact at {key}, got {held:?} with {settled}"
            );
        } else {
            // The outcome is the build's OWN: the phase whose command did not exit zero is the
            // phase that carries the failure, with the command's exit as its context.
            let failed = settled["phases"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|phase| phase["phaseStatus"] == json!(FAILED))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a failed build names the phase that failed, got {settled}")
                });
            assert_eq!(
                failed["phaseType"],
                json!(BUILD_PHASE),
                "case {case:?}: the phase whose command failed is the one that failed, got {failed}"
            );
        }
    }
}
