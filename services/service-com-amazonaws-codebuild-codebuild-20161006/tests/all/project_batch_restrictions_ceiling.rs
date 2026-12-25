// SPDX-License-Identifier: CC0-1.0

//! Cover for the fan-out ceiling a build project's batch configuration states, driven over
//! the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1, through the harness the
//! project -> build suite owns (`crate::project_build_lifecycle`).
//!
//! RULE under test: `BatchRestrictions$maximumBuildsAllowed` ("the maximum number of builds
//! allowed") bounds how many builds a batch of a project may fan out into, and a
//! configuration that restricts nothing is still held to a ceiling — so a project configured
//! with batch build options reports its `buildBatchConfig.restrictions` with that ceiling
//! stated, whichever call stored the configuration and whichever reader reports it, exactly
//! as the sibling member `timeoutInMins` states the deadline a batch runs to. A
//! configuration that names a ceiling keeps it, and the other members of the restriction
//! block — the compute types and the fleets a batch may use — stay as stated: they restrict
//! nothing unless the caller named them.
//!
//! A project carrying NO batch build options at all is configured for no batch builds, so it
//! states no restriction either.

use serde_json::{json, Value};

use crate::project_build_lifecycle::{
    call, create_project, emulator, stored_build_batch, stored_project,
};

/// The ceiling CodeBuild holds a batch build to when its configuration names none — pinned
/// here rather than read from the implementation, so a change of the number fails this
/// suite.
const DEFAULT_MAXIMUM_BUILDS_ALLOWED: i64 = 100;

/// RULE: every projection of a project's batch build options states the fan-out ceiling —
/// the configured one where the configuration names one, and the service's otherwise.
#[tokio::test]
async fn a_projects_batch_configuration_states_the_fan_out_ceiling() {
    // (case, the `buildBatchConfig` the project is configured with, the `restrictions` every
    // projection of it must state)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a configuration that restricts nothing",
            json!({"timeoutInMins": 60}),
            json!({"maximumBuildsAllowed": DEFAULT_MAXIMUM_BUILDS_ALLOWED}),
        ),
        (
            "a configuration whose restriction block is empty",
            json!({"timeoutInMins": 60, "restrictions": {}}),
            json!({"maximumBuildsAllowed": DEFAULT_MAXIMUM_BUILDS_ALLOWED}),
        ),
        (
            // The other members of the block restrict nothing unless they were named, so
            // naming only the compute types still leaves the ceiling to the service.
            "a configuration restricting only the compute types",
            json!({
                "timeoutInMins": 60,
                "restrictions": {"computeTypesAllowed": ["BUILD_GENERAL1_SMALL"]},
            }),
            json!({
                "maximumBuildsAllowed": DEFAULT_MAXIMUM_BUILDS_ALLOWED,
                "computeTypesAllowed": ["BUILD_GENERAL1_SMALL"],
            }),
        ),
        (
            "a configuration naming its own ceiling",
            json!({"timeoutInMins": 30, "restrictions": {"maximumBuildsAllowed": 4}}),
            json!({"maximumBuildsAllowed": 4}),
        ),
        (
            // One build is a ceiling a caller may really ask for, and zero is the floor the
            // unconstrained `WrapperInt` admits: neither is replaced by the service's own.
            "a configuration naming a ceiling of one",
            json!({"timeoutInMins": 30, "restrictions": {"maximumBuildsAllowed": 1}}),
            json!({"maximumBuildsAllowed": 1}),
        ),
        (
            "a configuration naming a ceiling of zero",
            json!({"timeoutInMins": 30, "restrictions": {"maximumBuildsAllowed": 0}}),
            json!({"maximumBuildsAllowed": 0}),
        ),
        (
            "a configuration naming every member of the block",
            json!({
                "timeoutInMins": 2160,
                "restrictions": {
                    "maximumBuildsAllowed": 12,
                    "computeTypesAllowed": ["BUILD_GENERAL1_MEDIUM"],
                    "fleetsAllowed": ["fleet-one"],
                },
            }),
            json!({
                "maximumBuildsAllowed": 12,
                "computeTypesAllowed": ["BUILD_GENERAL1_MEDIUM"],
                "fleetsAllowed": ["fleet-one"],
            }),
        ),
    ];

    for (index, (case, configured, expected)) in rows.into_iter().enumerate() {
        // A fresh emulator per row: a row's state must not depend on the one before.
        let router = emulator();
        let name = format!("batch-ceiling-{index:02}");

        // 1. The call that STORES the configuration.
        let created = create_project(
            &router,
            &name,
            json!({"buildBatchConfig": configured.clone()}),
        )
        .await;
        assert_eq!(
            created["buildBatchConfig"]["restrictions"], expected,
            "case {case:?} / CreateProject: expected the restrictions {expected}, got {created}"
        );

        // 2. The reader, which reports the stored record.
        let read = stored_project(&router, &name).await;
        assert_eq!(
            read["buildBatchConfig"]["restrictions"], expected,
            "case {case:?} / BatchGetProjects: expected the restrictions {expected}, got {read}"
        );

        // 3. The call that REPLACES the configuration, whose answer is the post-update project.
        let (status, updated) = call(
            &router,
            "UpdateProject",
            json!({"name": name.clone(), "buildBatchConfig": configured.clone()}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} / UpdateProject: expected 200, got {status} with {updated}"
        );
        assert_eq!(
            updated["project"]["buildBatchConfig"]["restrictions"], expected,
            "case {case:?} / UpdateProject: expected the restrictions {expected}, got {updated}"
        );

        // 4. The batch a start mints under it reports the configuration it RUNS WITH, which
        //    is the project's own resolved the same way.
        let (status, started) = call(
            &router,
            "StartBuildBatch",
            json!({"projectName": name.clone()}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} / StartBuildBatch: expected 200, got {status} with {started}"
        );
        let id = started["buildBatch"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a started batch carries an id, got {started}"))
            .to_string();
        let batch = stored_build_batch(&router, &id).await;
        assert_eq!(
            batch["buildBatchConfig"]["restrictions"], expected,
            "case {case:?} / BatchGetBuildBatches: expected the restrictions {expected}, got \
             {batch}"
        );
    }
}

/// RULE: a project configured with no batch build options at all states no restriction
/// either — there is no batch configuration for a ceiling to belong to.
#[tokio::test]
async fn a_project_with_no_batch_options_states_no_restriction() {
    let router = emulator();
    let created = create_project(&router, "unbatched", json!({})).await;
    assert_eq!(
        created["buildBatchConfig"],
        Value::Null,
        "a project configured with no batch build options carries none, got {created}"
    );
    let read = stored_project(&router, "unbatched").await;
    assert_eq!(
        read["buildBatchConfig"],
        Value::Null,
        "the reader must report the stored record, got {read}"
    );
}
