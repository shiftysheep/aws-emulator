// SPDX-License-Identifier: CC0-1.0

//! The retries CodeBuild makes ON ITS OWN after a build of a project with an auto-retry
//! limit fails, driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE: `autoRetryLimit` is "the maximum number of additional automatic retries after a
//! failed build … CodeBuild will call the RetryBuild API to automatically retry your build",
//! so a build that settles on `FAILED` under such a limit is retried by the service itself,
//! with no further call, until the chain's `autoRetryNumber` reaches that limit. Every
//! attempt of the chain is a build of the same project, and the attempts are LINKED:
//! "`nextAutoRetry`: the build ARN of the auto-retried build triggered by the current
//! build", "`previousAutoRetry`: the build ARN of the build that triggered the current
//! auto-retry build … null for the initial build", and "the initial build will have an
//! auto-retry number of 0". A build that did not fail is retried none, and a build whose
//! project states no limit carries no `autoRetryConfig` at all.
//!
//! The rows span what the rule generalises over: the LIMIT (none, zero, one, two), where it
//! came from (the project, or `StartBuild`'s own override) and what the build came to (its
//! commands failed, they succeeded, or the build was stopped before they could).

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    buildspec_taking, call, create_project, emulator, expected_arn, merged, read_until_complete,
    start_build, CONDITION_DEADLINE, LOOK_AGAIN_AFTER,
};

/// A buildspec whose build phase fails, which is what puts a build in the one status
/// CodeBuild retries on its own.
const FAILING_BUILDSPEC: &str = "version: 0.2\nphases:\n  build:\n    commands:\n      - exit 3\n";

/// A buildspec whose build phase succeeds, so a build of it is never owed a retry.
const PASSING_BUILDSPEC: &str = "version: 0.2\nphases:\n  build:\n    commands:\n      - echo ok\n";

/// The ids of `project`'s builds, newest first, as `ListBuildsForProject` reports them.
async fn builds_of(router: &MultiServiceRouter, project: &str) -> Vec<String> {
    let (status, listed) = call(
        router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert_eq!(
        status, 200,
        "ListBuildsForProject({project:?}): expected 200, got {status} with {listed}"
    );
    listed["ids"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The ATTEMPT CHAIN of `project`, oldest first, once it holds `attempts` of them: the
/// builds the project lists, each read back through `BatchGetBuilds`.
///
/// The wait ends on the CONDITION — the project listing that many builds, every one of them
/// complete — and [`CONDITION_DEADLINE`] is only there so a chain that never grows fails the
/// test instead of hanging it.
async fn attempt_chain(
    router: &MultiServiceRouter,
    project: &str,
    attempts: usize,
    case: &str,
) -> Vec<Value> {
    let deadline = tokio::time::Instant::now() + CONDITION_DEADLINE;
    loop {
        let mut ids = builds_of(router, project).await;
        ids.reverse();
        let mut chain = Vec::with_capacity(ids.len());
        for id in &ids {
            let (status, read) = call(router, "BatchGetBuilds", json!({"ids": [id]})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: BatchGetBuilds({id:?}) expected 200, got {status} with {read}"
            );
            chain.push(read["builds"][0].clone());
        }
        let settled = chain.len() == attempts
            && chain
                .iter()
                .all(|build| build["buildComplete"] == json!(true));
        if settled {
            return chain;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: expected {attempts} settled attempt(s), got {chain:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One row of the auto-retry table.
struct Row {
    case: &'static str,
    /// The project this row builds under.
    project: &'static str,
    /// The buildspec its builds run.
    buildspec: &'static str,
    /// The `autoRetryLimit` the project is created with, if any.
    project_limit: Option<i32>,
    /// The `autoRetryLimitOverride` this row's `StartBuild` carries, if any.
    start_override: Option<i32>,
    /// How many builds the project holds once the chain has settled: the initial build and
    /// the retries CodeBuild made of it.
    attempts: usize,
    /// The limit every attempt of the chain reports — `None` for a row whose builds carry no
    /// `autoRetryConfig` at all.
    reported_limit: Option<i32>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a limit of one, the build fails",
            project: "auto-retry-one",
            buildspec: FAILING_BUILDSPEC,
            project_limit: Some(1),
            start_override: None,
            attempts: 2,
            reported_limit: Some(1),
        },
        Row {
            case: "a limit of two, the build fails",
            project: "auto-retry-two",
            buildspec: FAILING_BUILDSPEC,
            project_limit: Some(2),
            start_override: None,
            attempts: 3,
            reported_limit: Some(2),
        },
        Row {
            case: "the limit overridden at start, the build fails",
            project: "auto-retry-override",
            buildspec: FAILING_BUILDSPEC,
            project_limit: Some(2),
            start_override: Some(1),
            attempts: 2,
            reported_limit: Some(1),
        },
        Row {
            case: "a limit of zero allows no additional attempt",
            project: "auto-retry-zero",
            buildspec: FAILING_BUILDSPEC,
            project_limit: Some(0),
            start_override: None,
            attempts: 1,
            reported_limit: Some(0),
        },
        Row {
            case: "no limit at all",
            project: "auto-retry-none",
            buildspec: FAILING_BUILDSPEC,
            project_limit: None,
            start_override: None,
            attempts: 1,
            reported_limit: None,
        },
        Row {
            case: "a limit of one, the build succeeds",
            project: "auto-retry-passing",
            buildspec: PASSING_BUILDSPEC,
            project_limit: Some(1),
            start_override: None,
            attempts: 1,
            reported_limit: Some(1),
        },
        Row {
            // The limit is the caller's own number — the model puts no range on it — so the
            // retries this emulator performs for one chain stop at its own ceiling, which is
            // what a limit far above it is held to.
            case: "a limit far above the retries this emulator performs for one chain",
            project: "auto-retry-beyond",
            buildspec: FAILING_BUILDSPEC,
            project_limit: Some(state::MAX_AUTO_RETRIES * 1_000),
            start_override: None,
            attempts: usize::try_from(state::MAX_AUTO_RETRIES).unwrap_or_default() + 1,
            reported_limit: Some(state::MAX_AUTO_RETRIES * 1_000),
        },
    ]
}

/// RULE: a failed build of a project with an auto-retry limit is retried by CodeBuild
/// itself, once per attempt the limit still allows, and every attempt of the chain names its
/// neighbours.
#[tokio::test]
async fn a_failed_build_is_auto_retried_up_to_its_projects_limit() {
    for row in rows() {
        let router = emulator();
        let mut project_members = json!({
            "source": {"type": "NO_SOURCE", "buildspec": row.buildspec},
        });
        if let (Value::Object(members), Some(limit)) = (&mut project_members, row.project_limit) {
            members.insert("autoRetryLimit".to_string(), json!(limit));
        }
        create_project(&router, row.project, project_members).await;

        let mut request = json!({"projectName": row.project});
        if let (Value::Object(members), Some(limit)) = (&mut request, row.start_override) {
            members.insert("autoRetryLimitOverride".to_string(), json!(limit));
        }
        let started = start_build(&router, request).await;
        let initial_id = started["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: the build carries an id", row.case))
            .to_string();
        // "The initial build will have an auto-retry number of 0", from the start: the
        // chain's own numbering is on the record before anything has failed.
        assert_eq!(
            started["autoRetryConfig"],
            row.reported_limit.map_or(Value::Null, |limit| {
                json!({"autoRetryLimit": limit, "autoRetryNumber": 0})
            }),
            "case {:?}: unexpected autoRetryConfig on the initial build, got {started}",
            row.case
        );
        read_until_complete(&router, &initial_id).await;

        let chain = attempt_chain(&router, row.project, row.attempts, row.case).await;
        let arns: Vec<String> = chain
            .iter()
            .map(|build| build["arn"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            chain.len(),
            row.attempts,
            "case {:?}: expected {} attempt(s), got {arns:?}",
            row.case,
            row.attempts
        );
        assert_eq!(
            chain[0]["id"].as_str(),
            Some(initial_id.as_str()),
            "case {:?}: the chain begins with the build that was started, got {arns:?}",
            row.case
        );

        for (position, build) in chain.iter().enumerate() {
            let case = format!("{}, attempt {position}", row.case);
            // Every attempt is a build of the same project, with its own identity.
            assert_eq!(
                (build["projectName"].clone(), build["buildBatchArn"].clone()),
                (json!(row.project), Value::Null),
                "case {case:?}: an attempt is a build of the project, got {build}"
            );
            assert_eq!(
                build["arn"],
                json!(expected_arn(&format!(
                    "build/{}",
                    build["id"].as_str().unwrap_or_default()
                ))),
                "case {case:?}: an attempt carries its own ARN, got {build}"
            );
            let Some(limit) = row.reported_limit else {
                assert_eq!(
                    build["autoRetryConfig"],
                    Value::Null,
                    "case {case:?}: a build under no limit carries no autoRetryConfig, got {build}"
                );
                continue;
            };
            // The attempt's place in the chain: its number is its position, it points back
            // at the attempt before it and forward at the one its own failure triggered.
            let previous = position
                .checked_sub(1)
                .and_then(|before| arns.get(before))
                .map_or(Value::Null, |arn| json!(arn));
            let next = arns.get(position + 1).map_or(Value::Null, |arn| json!(arn));
            let mut expected = json!({
                "autoRetryLimit": limit,
                "autoRetryNumber": i32::try_from(position).unwrap_or_default(),
            });
            if let Value::Object(members) = &mut expected {
                if let Value::String(previous) = &previous {
                    members.insert("previousAutoRetry".to_string(), json!(previous));
                }
                if let Value::String(next) = &next {
                    members.insert("nextAutoRetry".to_string(), json!(next));
                }
            }
            assert_eq!(
                build["autoRetryConfig"], expected,
                "case {case:?}: expected the chain links {expected}, got {build}"
            );
        }
    }
}

/// RULE: the status CodeBuild retries on is a build that FAILED — a build that was STOPPED
/// before its commands could fail is not one the service restarts by itself, however much of
/// its project's limit is left.
#[tokio::test]
async fn a_stopped_build_is_not_auto_retried() {
    let router = emulator();
    create_project(
        &router,
        "auto-retry-stopped",
        merged(
            json!({"autoRetryLimit": 2}),
            json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec_taking(30)}}),
        ),
    )
    .await;
    let started = start_build(&router, json!({"projectName": "auto-retry-stopped"})).await;
    let id = started["id"].as_str().expect("a build id").to_string();
    let (status, stopped) = call(&router, "StopBuild", json!({"id": id.clone()})).await;
    assert_eq!(
        status, 200,
        "StopBuild: expected 200, got {status} with {stopped}"
    );
    assert_eq!(
        stopped["build"]["buildStatus"],
        json!("STOPPED"),
        "the build must have been stopped, got {stopped}"
    );

    // Read the stopped build again, so any retry the clock owed it would have been minted by
    // the pass that read it, and then ask the project what it holds.
    let read_back = read_until_complete(&router, &id).await;
    assert_eq!(
        read_back["autoRetryConfig"],
        json!({"autoRetryLimit": 2, "autoRetryNumber": 0}),
        "a stopped build names no retry, got {read_back}"
    );
    let listed = builds_of(&router, "auto-retry-stopped").await;
    assert_eq!(
        listed,
        vec![id],
        "a stopped build is the project's only build, got {listed:?}"
    );
}
