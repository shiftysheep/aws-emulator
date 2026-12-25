// SPDX-License-Identifier: CC0-1.0

//! How CodeBuild words a request whose per-run OVERRIDES it cannot read, driven over the wire
//! the router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on
//! awsJson1_1.
//!
//! Four rules, each about a refusal whose only distinguishing payload is its error class and
//! its words — every one of them `400 InvalidInputException`, with nothing started:
//!
//! * the access a configuration block grants the bucket's owner, outside `BucketOwnerAccess`
//!   (`smithy_query(query="shape", shape="BucketOwnerAccess")`), is refused with a sentence
//!   naming the BLOCK the value arrived in — the artifacts destination or the S3 logs
//!   configuration — and the values the member takes, and nothing of the request;
//! * a cache configured with a type outside `CacheType` is refused with CodeBuild's one cache
//!   sentence, wherever the cache arrives;
//! * the compute a build runs on, outside `ComputeType`, is refused with CodeBuild's one
//!   compute sentence wherever a request asks for one — the override a start carries for one
//!   run, and the environment a project is stored with;
//! * the wait a BATCH build gives each of its builds is held to the window CodeBuild enforces
//!   for it, and a value outside it is refused with that envelope — the member, the value the
//!   request sent and the bound it broke.
//!
//! Each table spans the class its rule is about: several blocks, several spellings of a value
//! outside an enumerated type, both operations that start a run, and both bounds of the window.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::CACHE_TYPE_VALUES;
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    batch_enabled, call, create_project, create_project_body, emulator, error_type, listed_ids,
};

/// The project every start below overrides a setting of.
const PROJECT: &str = "override-wording-proj";

/// Call `operation`, assert it was refused with HTTP 400 `InvalidInputException`, and hand back
/// the sentence it stated.
async fn invalid_input(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    answer["message"].as_str().unwrap_or_default().to_string()
}

/// An emulator holding one batch-enabled project, which every start below names.
async fn emulator_with_project() -> MultiServiceRouter {
    let router = emulator();
    create_project(&router, PROJECT, batch_enabled()).await;
    router
}

/// A `StartBuild`/`StartBuildBatch` request for that project with `overrides` merged in.
fn start_of(overrides: Value) -> Value {
    let mut body = json!({"projectName": PROJECT});
    if let (Value::Object(target), Value::Object(members)) = (&mut body, overrides) {
        target.extend(members);
    }
    body
}

/// Assert no start left a run behind on the project every row names.
async fn nothing_was_started(router: &MultiServiceRouter, case: &str) {
    let listed = call(
        router,
        "ListBuildsForProject",
        json!({"projectName": PROJECT}),
    )
    .await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "case {case:?}: a refused start must start no build, got {}",
        listed.1
    );
}

/// RULE: a `bucketOwnerAccess` outside the enumerated set is refused with a sentence naming the
/// configuration BLOCK it arrived in and the values that member takes, and nothing of the
/// request — so the artifacts destination and the S3 logs configuration are each named by
/// themselves, wherever either is set or overridden.
///
/// The rows differ along what the rule generalises over: WHICH block carries the member (the
/// artifacts destination, the S3 logs configuration), whether it is the project's own or a
/// start's override of it, which operation carries it, and the FORM the rejected value takes (a
/// token of the right shape, a value of the set in the wrong case, the empty string).
#[tokio::test]
async fn a_bucket_owner_access_outside_the_enum_names_the_block_it_arrived_in() {
    let router = emulator_with_project().await;

    /// The sentence CodeBuild states for the block `block`.
    fn sentence(block: &str) -> String {
        format!("Invalid {block}: BucketOwnerAccess must be NONE, READ_ONLY, or FULL")
    }

    /// An artifacts destination granting `access`.
    fn artifacts(access: &str) -> Value {
        json!({"type": "S3", "location": "owner-access-bucket", "bucketOwnerAccess": access})
    }

    /// A logs configuration whose S3 logs grant `access`.
    fn logs(access: &str) -> Value {
        json!({"s3Logs": {
            "status": "ENABLED",
            "location": "owner-access-bucket/logs",
            "bucketOwnerAccess": access,
        }})
    }

    for rejected in ["WRITE", "full", "READ", ""] {
        // (case, operation, the request, the block the sentence must name)
        let rows: [(&str, &str, Value, &str); 5] = [
            (
                "the S3 logs a start overrides",
                "StartBuild",
                start_of(json!({"logsConfigOverride": logs(rejected)})),
                "logsConfig",
            ),
            (
                "the S3 logs a batch start overrides",
                "StartBuildBatch",
                start_of(json!({"logsConfigOverride": logs(rejected)})),
                "logsConfig",
            ),
            (
                "the S3 logs a project is created with",
                "CreateProject",
                create_project_body("owner-access-block", json!({"logsConfig": logs(rejected)})),
                "logsConfig",
            ),
            (
                "the destination a start overrides",
                "StartBuild",
                start_of(json!({"artifactsOverride": artifacts(rejected)})),
                "artifacts",
            ),
            (
                "the destination a project is created with",
                "CreateProject",
                create_project_body("owner-access-block", json!({"artifacts": artifacts(rejected)})),
                "artifacts",
            ),
        ];
        for (where_it_arrived, operation, body, block) in rows {
            let case = format!("{rejected:?} on {where_it_arrived}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated,
                sentence(block),
                "case {case:?}: expected the sentence naming {block:?}, got {stated:?}"
            );
            for leaked in ["constraint", "s3Logs", "Override"] {
                assert!(
                    !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }
    }

    nothing_was_started(&router, "a refused bucket-owner access").await;
    let read = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["owner-access-block"]}),
    )
    .await;
    assert_eq!(
        read.1["projectsNotFound"],
        json!(["owner-access-block"]),
        "a refused create must leave no project, got {}",
        read.1
    );
}

/// RULE: a cache whose `type` is outside `CacheType` is refused with CodeBuild's one cache
/// sentence — the block and the kind of value it could not read, with nothing of the request —
/// wherever the cache arrives, and every type the model declares is accepted.
///
/// The rows differ along what the rule generalises over: the FORM the rejected value takes (a
/// declared value with its separator dropped, one in the wrong case, a token of the right shape,
/// the empty string) and WHERE the cache arrives (a start's override, a batch start's override,
/// a project's own cache).
#[tokio::test]
async fn a_cache_type_outside_the_enum_is_refused_in_codebuilds_own_words() {
    let router = emulator_with_project().await;

    for rejected in ["NOCACHE", "no_cache", "BOGUS", ""] {
        // (case, operation, the request)
        let rows: [(&str, &str, Value); 3] = [
            (
                "a start's override",
                "StartBuild",
                start_of(json!({"cacheOverride": {"type": rejected}})),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                start_of(json!({"cacheOverride": {"type": rejected}})),
            ),
            (
                "a project's own cache",
                "CreateProject",
                create_project_body("cache-type-refused", json!({"cache": {"type": rejected}})),
            ),
        ];
        for (where_it_arrived, operation, body) in rows {
            let case = format!("{rejected:?} on {where_it_arrived}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated, "Invalid cache: unknown cache type",
                "case {case:?}: expected CodeBuild's cache sentence, got {stated:?}"
            );
        }
    }

    // The control: every type the model declares is accepted on the same member, read from the
    // generated value list rather than written out here.
    for declared in CACHE_TYPE_VALUES {
        let case = format!("the declared cache type {declared:?}");
        let (status, answer) = call(
            &router,
            "StartBuild",
            start_of(json!({"cacheOverride": {"type": declared, "location": "cache-bucket/p"}})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a declared cache type must be accepted, got {status} with {answer}"
        );
    }
}

/// RULE: the compute a build runs on, outside `ComputeType`, is refused with CodeBuild's one
/// compute sentence — the kind of value it could not read, with nothing of the request — and
/// that holds wherever a request asks for a compute: the override a start carries for one run,
/// and the environment a project is created with.
///
/// The rows differ along what the rule generalises over: the FORM the rejected value takes (a
/// plausible but undeclared size, a declared value in the wrong case, one with a trailing space,
/// the empty string) and WHICH member carries it.
#[tokio::test]
async fn a_compute_type_override_outside_the_enum_is_refused_in_codebuilds_own_words() {
    let router = emulator_with_project().await;

    for rejected in [
        "BUILD_GENERAL1_TINY",
        "build_general1_small",
        "BUILD_GENERAL1_SMALL ",
        "",
    ] {
        for operation in ["StartBuild", "StartBuildBatch"] {
            let case = format!("{rejected:?} on {operation}");
            let stated = invalid_input(
                &router,
                &case,
                operation,
                start_of(json!({"computeTypeOverride": rejected})),
            )
            .await;
            assert_eq!(
                stated, "Invalid compute type provided",
                "case {case:?}: expected CodeBuild's compute sentence, got {stated:?}"
            );
            for leaked in ["constraint", "computeTypeOverride", rejected] {
                assert!(
                    leaked.is_empty() || !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }

        // The same value set under the member a PROJECT carries it on: one compute, one
        // sentence, whichever member asked for it.
        let case = format!("{rejected:?} on a project's own environment");
        let stated = invalid_input(
            &router,
            &case,
            "CreateProject",
            create_project_body(
                "compute-type-refused",
                json!({"environment": {
                    "type": "LINUX_CONTAINER",
                    "image": "aws/codebuild/standard:7.0",
                    "computeType": rejected,
                }}),
            ),
        )
        .await;
        assert_eq!(
            stated, "Invalid compute type provided",
            "case {case:?}: expected CodeBuild's compute sentence, got {stated:?}"
        );
    }

    nothing_was_started(&router, "a refused compute override").await;
}

/// RULE: the wait a BATCH build gives each of its builds is held to the window CodeBuild
/// enforces for it (`state::BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES` to
/// `state::BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES`), and a value outside it is refused with
/// the shared constraint envelope: the member the model names, the value the request sent and
/// the bound it broke — so a client reads back the bound this service actually enforces.
///
/// The rows differ along what the rule generalises over: WHICH bound was broken, how far past it
/// the value is (one minute, and far past — including the ceiling of the shape the member
/// targets), and the bounds themselves, which are accepted.
#[tokio::test]
async fn a_batch_build_timeout_override_outside_the_window_states_the_bound_it_broke() {
    let router = emulator_with_project().await;
    let floor = state::BATCH_BUILD_TIMEOUT_OVERRIDE_MIN_MINUTES;
    let ceiling = state::BATCH_BUILD_TIMEOUT_OVERRIDE_MAX_MINUTES;

    // (the wait the request asked for, the requirement the clause must state)
    let rows: [(i32, String); 6] = [
        (
            floor - 1,
            format!("Member must have value greater than or equal to {floor}"),
        ),
        (
            0,
            format!("Member must have value greater than or equal to {floor}"),
        ),
        (
            -1,
            format!("Member must have value greater than or equal to {floor}"),
        ),
        (
            ceiling + 1,
            format!("Member must have value less than or equal to {ceiling}"),
        ),
        (
            2160,
            format!("Member must have value less than or equal to {ceiling}"),
        ),
        (
            100_000,
            format!("Member must have value less than or equal to {ceiling}"),
        ),
    ];

    for (minutes, requirement) in rows {
        let case = format!("a {minutes}-minute build timeout override");
        let stated = invalid_input(
            &router,
            &case,
            "StartBuildBatch",
            start_of(json!({"buildTimeoutInMinutesOverride": minutes})),
        )
        .await;
        assert_eq!(
            stated,
            format!(
                "1 validation error detected: Value '{minutes}' at \
                 'buildTimeoutInMinutesOverride' failed to satisfy constraint: {requirement}"
            ),
            "case {case:?}: expected the constraint report over the enforced bound, got \
             {stated:?}"
        );
    }

    // Both bounds of the enforced window are accepted, and the batch runs with the wait it was
    // started with — read back through the batch the start minted.
    for minutes in [floor, ceiling] {
        let case = format!("a {minutes}-minute build timeout override");
        let (status, answer) = call(
            &router,
            "StartBuildBatch",
            start_of(json!({"buildTimeoutInMinutesOverride": minutes})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a wait inside the window must be accepted, got {status} with {answer}"
        );
        assert_eq!(
            answer["buildBatch"]["buildTimeoutInMinutes"],
            json!(minutes),
            "case {case:?}: the batch must run with the wait it was started with, got {answer}"
        );
    }
}
