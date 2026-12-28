// SPDX-License-Identifier: CC0-1.0

//! Where a build project's CACHE is held, driven over the wire the router serves: `POST /`
//! with `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! One rule: a cache held in the account's object store is addressed by the bucket its
//! `location` names — "`S3`: This is the S3 bucket name/prefix"
//! (`smithy_query(query="shape",shape="ProjectCache")`) — so a request that configures such a
//! cache without naming a bucket is refused with `400 InvalidInputException` and nothing is
//! stored or started, wherever the cache arrives: the cache a project is created or updated
//! with, and the one a start or a batch start overrides it with. For the other two cache types
//! the model documents the member as ignored ("`NO_CACHE` or `LOCAL`: This value is ignored"),
//! so a cache of those types naming no location is accepted and reported as declared.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::CACHE_LOCATION_REQUIRED_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    batch_enabled, call, create_project, create_project_body, emulator, error_type, listed_ids,
    merged, stored_project,
};

/// The project the overrides below are started against — created with a cache that DOES name
/// its bucket, so only the override under test is ever at fault.
const PROJECT: &str = "cache-location-proj";

/// An emulator holding one batch-enabled project with a resolvable cache.
async fn emulator_with_project() -> MultiServiceRouter {
    let router = emulator();
    create_project(
        &router,
        PROJECT,
        merged(
            batch_enabled(),
            json!({"cache": {"type": "S3", "location": "cache-bucket/caches"}}),
        ),
    )
    .await;
    router
}

/// A `StartBuild`/`StartBuildBatch` request for that project with `overrides` merged in.
fn start_of(overrides: Value) -> Value {
    merged(json!({"projectName": PROJECT}), overrides)
}

/// The build and batch ids the project holds, so a row can assert a refused start left none.
async fn started_runs(router: &MultiServiceRouter) -> (Vec<String>, Vec<String>) {
    let builds = call(
        router,
        "ListBuildsForProject",
        json!({"projectName": PROJECT}),
    )
    .await;
    let batches = call(
        router,
        "ListBuildBatchesForProject",
        json!({"projectName": PROJECT}),
    )
    .await;
    (listed_ids(&builds.1), listed_ids(&batches.1))
}

/// RULE: a cache held in the account's object store has to name the bucket it is held in, so a
/// request configuring one whose `location` names none is refused with `400
/// InvalidInputException` and CodeBuild's cache-location sentence, and leaves no project and no
/// run behind — wherever that cache arrives.
///
/// The rows differ along what the rule generalises over: the FORM the location takes (the
/// member left out, the empty string, whitespace alone, a prefix with no bucket before it) and
/// WHERE the cache arrives (a project's own cache, an update of it, a start's override, a batch
/// start's override).
#[tokio::test]
async fn an_object_store_cache_naming_no_bucket_is_refused_wherever_it_arrives() {
    let router = emulator_with_project().await;

    // The location forms that name no bucket at all, each as the `location` member a row
    // builds its cache from (`None` leaves the member out).
    let forms: [(&str, Option<&str>); 4] = [
        ("no location member at all", None),
        ("the empty string", Some("")),
        ("whitespace alone", Some("   ")),
        ("a prefix with no bucket before it", Some("/caches")),
    ];
    // The project a refused CREATE must not leave behind.
    let minted = "cache-location-refused";

    for (form, location) in forms {
        let mut cache = json!({"type": "S3"});
        if let (Value::Object(members), Some(location)) = (&mut cache, location) {
            members.insert("location".to_string(), json!(location));
        }
        // (case, operation, the request)
        let rows: [(&str, &str, Value); 4] = [
            (
                "a project's own cache",
                "CreateProject",
                create_project_body(minted, json!({"cache": cache.clone()})),
            ),
            (
                "an update of a project's cache",
                "UpdateProject",
                json!({"name": PROJECT, "cache": cache.clone()}),
            ),
            (
                "a start's override",
                "StartBuild",
                start_of(json!({"cacheOverride": cache.clone()})),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                start_of(json!({"cacheOverride": cache.clone()})),
            ),
        ];
        for (where_it_arrived, operation, body) in rows {
            let case = format!("{form} on {where_it_arrived}");
            let (status, answer) = call(&router, operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
            );
            assert_eq!(
                error_type(&answer),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
            );
            let stated = answer["message"].as_str().unwrap_or_default();
            assert_eq!(
                stated, CACHE_LOCATION_REQUIRED_MESSAGE,
                "case {case:?}: expected CodeBuild's cache-location sentence, got {stated:?}"
            );
        }

        // Nothing was minted, nothing was started, and the project's own cache is the one it
        // was created with: a refused request changes nothing.
        let (status, read) = call(&router, "BatchGetProjects", json!({"names": [minted]})).await;
        assert_eq!(
            status, 200,
            "case {form:?}: expected 200 from BatchGetProjects, got {status} with {read}"
        );
        assert_eq!(
            (read["projects"].clone(), read["projectsNotFound"].clone()),
            (json!([]), json!([minted])),
            "case {form:?}: a refused create must leave no project, got {read}"
        );
        let (builds, batches) = started_runs(&router).await;
        assert!(
            builds.is_empty() && batches.is_empty(),
            "case {form:?}: a refused start must start nothing, got {builds:?} and {batches:?}"
        );
        let held = stored_project(&router, PROJECT).await;
        assert_eq!(
            held["cache"],
            json!({"type": "S3", "location": "cache-bucket/caches"}),
            "case {form:?}: a refused update must leave the project's cache as it was"
        );
    }
}

/// RULE, the other half: a cache whose location NAMES a bucket is stored and reported as
/// declared, and so is a cache of a type whose location the model documents as ignored — which
/// is what makes the refusal above about the bucket rather than about caches.
///
/// The rows differ along what the rule generalises over: the cache TYPE and the form of a
/// location that does name a bucket (a bucket with a prefix, a bare bucket, one with a trailing
/// separator), plus the two types the location is ignored for, with and without one.
#[tokio::test]
async fn a_cache_that_names_its_bucket_is_stored_and_reported() {
    let router = emulator();

    // (case, the cache the project is created with, the cache it must report)
    let rows: [(&str, Value, Value); 6] = [
        (
            "a bucket and a prefix",
            json!({"type": "S3", "location": "cache-bucket/caches"}),
            json!({"type": "S3", "location": "cache-bucket/caches"}),
        ),
        (
            "the bucket alone",
            json!({"type": "S3", "location": "cache-bucket"}),
            json!({"type": "S3", "location": "cache-bucket"}),
        ),
        (
            "a bucket with a trailing separator",
            json!({"type": "S3", "location": "cache-bucket/"}),
            json!({"type": "S3", "location": "cache-bucket/"}),
        ),
        (
            "a cache held by the build host, with no location",
            json!({"type": "LOCAL", "modes": ["LOCAL_SOURCE_CACHE"]}),
            json!({"type": "LOCAL", "modes": ["LOCAL_SOURCE_CACHE"]}),
        ),
        (
            "a cache held by the build host, with a location that is ignored",
            json!({"type": "LOCAL", "location": "", "modes": ["LOCAL_DOCKER_LAYER_CACHE"]}),
            json!({"type": "LOCAL", "location": "", "modes": ["LOCAL_DOCKER_LAYER_CACHE"]}),
        ),
        (
            "no cache at all",
            json!({"type": "NO_CACHE"}),
            json!({"type": "NO_CACHE"}),
        ),
    ];

    for (index, (case, declared, reported)) in rows.into_iter().enumerate() {
        let name = format!("cache-held-{index}");
        let created = create_project(&router, &name, json!({"cache": declared.clone()})).await;
        assert_eq!(
            created["cache"], reported,
            "case {case:?}: expected the create to report {reported}, got {created}"
        );
        // Read back through the implemented reader: the cache is in the store, not just in
        // the answer the create gave.
        let held = stored_project(&router, &name).await;
        assert_eq!(
            held["cache"], reported,
            "case {case:?}: expected the stored project to report {reported}, got {held}"
        );

        // The same cache is accepted as an UPDATE of a project that had another one, so the
        // rule admits it wherever a cache arrives rather than only at create time.
        let (status, updated) = call(
            &router,
            "UpdateProject",
            json!({"name": name, "cache": declared}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateProject, got {status} with {updated}"
        );
        assert_eq!(
            updated["project"]["cache"], reported,
            "case {case:?}: expected the update to report {reported}, got {updated}"
        );
    }
}
