// SPDX-License-Identifier: CC0-1.0

//! The compute a build environment runs on when the request that configured it named none.
//!
//! RULE under test: a request that configures a build environment is SERVED whether or not
//! it states `computeType` — an environment that states none is stored with the compute
//! CodeBuild resolves for it ([`DEFAULT_COMPUTE_TYPE`]), and one that states a value the
//! type declares is stored with exactly that value. Only ABSENCE resolves: a stated value
//! outside the declared set is still refused with 400 `InvalidInputException`, worded as
//! CodeBuild words a compute it cannot read.
//!
//! The rule holds wherever a request carries a whole `ProjectEnvironment` — `CreateProject`
//! and `UpdateProject`, the two operations whose input declares one — and the compute the
//! project resolved is the compute a build of it reports, because a build runs the
//! environment the project stored.
//!
//! Driven over the wire the router serves (`POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1), through the harness
//! `project_build_lifecycle.rs` keeps. The rows differ along what the rule generalises
//! over: whether the environment states a compute at all, which environment type asks for
//! it, which other members the environment carries beside it, and — for the refusals — the
//! form a value outside the declared set takes.
//!
//! The DECLARATION this behaviour comes from is pinned by `local_model_additions.rs`, and
//! the whole declared value set by `refreshed_environment_value_sets.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::COMPUTE_TYPE_VALUES;

use crate::project_build_lifecycle::{
    call, create_project, create_project_body, emulator, error_type, read_build, start_build,
    stored_project,
};

/// The compute CodeBuild resolves for an on-demand build environment that names none: the
/// smallest on-demand machine `ComputeType` declares, which is what a project created
/// without a `computeType` is reported with and what a build of it runs on.
const DEFAULT_COMPUTE_TYPE: &str = "BUILD_GENERAL1_SMALL";

/// The member a request carries the compute under, as the model names it.
const COMPUTE_MEMBER: &str = "computeType";

/// What CodeBuild answers a request that asked for a compute `ComputeType` does not declare:
/// one fixed sentence naming the kind of value it could not read, quoting neither the rejected
/// value, the member it arrived on nor the set the type admits (`service::refusal`).
const INVALID_COMPUTE_TYPE_MESSAGE: &str = "Invalid compute type provided";

/// A build environment of `environment_type`, carrying `compute` when one is stated and
/// `extra`'s members merged in — so one table can span an environment that states a compute
/// and one that states none.
fn environment(environment_type: &str, compute: Option<&str>, extra: Value) -> Value {
    let mut environment = json!({
        "type": environment_type,
        "image": "aws/codebuild/standard:7.0",
    });
    if let Value::Object(members) = &mut environment {
        if let Some(compute) = compute {
            members.insert(COMPUTE_MEMBER.to_string(), json!(compute));
        }
        if let Value::Object(more) = extra {
            members.extend(more);
        }
    }
    environment
}

/// The compute `project` reports, as the wire states it.
fn reported_compute(project: &Value) -> &Value {
    &project["environment"][COMPUTE_MEMBER]
}

/// RULE: a `CreateProject` whose environment states no compute is served, and the project it
/// creates carries the resolved compute; one that states a declared value carries exactly
/// that value. The create's own answer and a later read agree on it.
#[tokio::test]
async fn a_created_environment_that_names_no_compute_carries_the_resolved_one() {
    let router = emulator();
    assert!(
        COMPUTE_TYPE_VALUES.contains(&DEFAULT_COMPUTE_TYPE),
        "the resolved compute must be a value the model declares, got {DEFAULT_COMPUTE_TYPE:?} \
         against {COMPUTE_TYPE_VALUES:?}"
    );

    // (case, environment type, the compute stated if any, the environment's other members,
    //  the compute owed)
    let rows: Vec<(&str, &str, Option<&str>, Value, &str)> = vec![
        (
            "no compute at all, on a Linux container",
            "LINUX_CONTAINER",
            None,
            json!({}),
            DEFAULT_COMPUTE_TYPE,
        ),
        (
            "no compute, on an ARM container running privileged",
            "ARM_CONTAINER",
            None,
            json!({"privilegedMode": true}),
            DEFAULT_COMPUTE_TYPE,
        ),
        (
            "no compute, on a Windows container carrying variables",
            "WINDOWS_SERVER_2022_CONTAINER",
            None,
            json!({"environmentVariables": [{"name": "STAGE", "value": "test"}]}),
            DEFAULT_COMPUTE_TYPE,
        ),
        (
            "the resolved compute stated explicitly",
            "LINUX_CONTAINER",
            Some(DEFAULT_COMPUTE_TYPE),
            json!({}),
            DEFAULT_COMPUTE_TYPE,
        ),
        (
            "a larger compute stated",
            "LINUX_CONTAINER",
            Some("BUILD_GENERAL1_MEDIUM"),
            json!({}),
            "BUILD_GENERAL1_MEDIUM",
        ),
        (
            "the largest general compute stated",
            "LINUX_CONTAINER",
            Some("BUILD_GENERAL1_2XLARGE"),
            json!({}),
            "BUILD_GENERAL1_2XLARGE",
        ),
        (
            "a Lambda compute stated, on the environment type that takes it",
            "LINUX_LAMBDA_CONTAINER",
            Some("BUILD_LAMBDA_1GB"),
            json!({}),
            "BUILD_LAMBDA_1GB",
        ),
    ];

    for (index, (case, environment_type, stated, extra, owed)) in rows.into_iter().enumerate() {
        let name = format!("resolved-compute-{index}");
        let created = create_project(
            &router,
            &name,
            json!({"environment": environment(environment_type, stated, extra)}),
        )
        .await;
        assert_eq!(
            reported_compute(&created),
            &json!(owed),
            "case {case:?}: CreateProject must answer with the compute the project runs on, \
             expected {owed:?}, got {}",
            created["environment"]
        );
        let stored = stored_project(&router, &name).await;
        assert_eq!(
            reported_compute(&stored),
            &json!(owed),
            "case {case:?}: the stored project must report the same compute, expected \
             {owed:?}, got {}",
            stored["environment"]
        );
    }
}

/// RULE: the same holds for the environment an `UpdateProject` replaces — the member is
/// replaced whole, so an update that states no compute leaves the project running on the
/// resolved one rather than on the compute it held before.
#[tokio::test]
async fn an_updated_environment_that_names_no_compute_carries_the_resolved_one() {
    let router = emulator();
    let name = "resolved-compute-update";
    create_project(
        &router,
        name,
        json!({"environment": environment("LINUX_CONTAINER", Some("BUILD_GENERAL1_MEDIUM"), json!({}))}),
    )
    .await;

    // (case, the compute the update states if any, the compute owed afterwards)
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        (
            "an update stating no compute",
            None,
            DEFAULT_COMPUTE_TYPE,
        ),
        (
            "an update stating a larger one",
            Some("BUILD_GENERAL1_LARGE"),
            "BUILD_GENERAL1_LARGE",
        ),
        (
            "an update back to stating none",
            None,
            DEFAULT_COMPUTE_TYPE,
        ),
    ];

    for (case, stated, owed) in rows {
        let (status, body) = call(
            &router,
            "UpdateProject",
            json!({
                "name": name,
                "environment": environment("LINUX_CONTAINER", stated, json!({})),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateProject to answer 200, got {status} with {body}"
        );
        assert_eq!(
            reported_compute(&body["project"]),
            &json!(owed),
            "case {case:?}: UpdateProject must answer with the compute the project now runs \
             on, expected {owed:?}, got {}",
            body["project"]["environment"]
        );
        let stored = stored_project(&router, name).await;
        assert_eq!(
            reported_compute(&stored),
            &json!(owed),
            "case {case:?}: the stored project must report the same compute, expected \
             {owed:?}, got {}",
            stored["environment"]
        );
    }
}

/// RULE: a build runs the environment its project stored, so a build started on a project
/// whose environment named no compute reports the resolved one — at the start and in the
/// record read back afterwards.
#[tokio::test]
async fn a_build_of_such_a_project_runs_on_the_resolved_compute() {
    let router = emulator();
    let name = "resolved-compute-build";
    create_project(
        &router,
        name,
        json!({"environment": environment("LINUX_CONTAINER", None, json!({}))}),
    )
    .await;

    let started = start_build(&router, json!({"projectName": name})).await;
    assert_eq!(
        reported_compute(&started),
        &json!(DEFAULT_COMPUTE_TYPE),
        "StartBuild must report the compute the project resolved, got {}",
        started["environment"]
    );
    let id = started["id"].as_str().unwrap_or_default().to_string();
    let read = read_build(&router, &id).await;
    assert_eq!(
        reported_compute(&read),
        &json!(DEFAULT_COMPUTE_TYPE),
        "the build record must report the same compute, got {}",
        read["environment"]
    );
    // A build whose own request names a compute runs on THAT one: resolving an absent
    // member changes nothing about a stated override.
    let overridden = start_build(
        &router,
        json!({"projectName": name, "computeTypeOverride": "BUILD_GENERAL1_LARGE"}),
    )
    .await;
    assert_eq!(
        reported_compute(&overridden),
        &json!("BUILD_GENERAL1_LARGE"),
        "an overridden compute must be the one the build runs on, got {}",
        overridden["environment"]
    );
}

/// RULE: only an ABSENT compute resolves. A value the type does not declare is still refused
/// with 400 `InvalidInputException`, carrying the one sentence CodeBuild states for a compute
/// outside its type ([`INVALID_COMPUTE_TYPE_MESSAGE`]) — the same words wherever the
/// environment is carried, with nothing of the request quoted back.
///
/// The rows span the forms such a value takes — a token of the right shape naming no machine,
/// a declared value in the wrong case, one with a trailing space, and the empty string —
/// crossed with both operations that take an environment.
#[tokio::test]
async fn a_stated_compute_outside_the_declared_set_is_still_refused() {
    let router = emulator();
    create_project(&router, "refused-compute", json!({})).await;

    for rejected in [
        "BUILD_GENERAL1_TINY",
        "build_general1_small",
        "BUILD_GENERAL1_SMALL ",
        "",
    ] {
        assert!(
            !COMPUTE_TYPE_VALUES.contains(&rejected),
            "case {rejected:?}: the row must be a value the model does not declare"
        );
        let asked = environment("LINUX_CONTAINER", Some(rejected), json!({}));
        for operation in ["CreateProject", "UpdateProject"] {
            let case = format!("{operation} with {rejected:?}");
            let body = if operation == "CreateProject" {
                create_project_body("refused-compute-create", json!({"environment": asked.clone()}))
            } else {
                json!({"name": "refused-compute", "environment": asked.clone()})
            };
            let (status, answer) = call(&router, operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {answer}"
            );
            assert_eq!(
                error_type(&answer),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {answer}"
            );
            assert_eq!(
                answer["message"].as_str().unwrap_or_default(),
                INVALID_COMPUTE_TYPE_MESSAGE,
                "case {case:?}: expected {INVALID_COMPUTE_TYPE_MESSAGE:?}, got {answer}"
            );
        }
    }

    // Nothing was persisted by either refusal: the project that existed still runs on the
    // compute it was created with, and the one the refused create named was never made.
    let stored = stored_project(&router, "refused-compute").await;
    assert_eq!(
        reported_compute(&stored),
        &json!(DEFAULT_COMPUTE_TYPE),
        "the stored project must be untouched by a refused update, got {stored}"
    );
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["refused-compute-create"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from BatchGetProjects, got {status} with {read}"
    );
    assert_eq!(
        read["projectsNotFound"],
        json!(["refused-compute-create"]),
        "a refused create must have persisted no project, got {read}"
    );
}
