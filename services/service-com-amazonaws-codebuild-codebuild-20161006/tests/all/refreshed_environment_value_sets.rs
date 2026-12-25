// SPDX-License-Identifier: CC0-1.0

//! The ENUMERATED value sets of a project's build environment, and the shapes the
//! environment and a build record's artifacts are reported through.
//!
//! RULE: the values an enumerated member of a build environment admits are the values the
//! MODEL declares for it — every one of them is stored on the project and reported back
//! unchanged, and a value the model does not declare is refused with the clause that lists
//! the declared set — so a refreshed snapshot that widens a set widens what this service
//! takes, with no value list written out anywhere in the crate.
//!
//! The sets are taken from the generated value lists
//! (`ops::types::ENVIRONMENT_TYPE_VALUES`, `ops::types::COMPUTE_TYPE_VALUES`, rendered from
//! `smithy_query(query="shape", shape="EnvironmentType")` and `shape="ComputeType"`), so
//! every value the snapshot declares is a row here and none can be missed.
//!
//! The last test pins the DECLARATION the wire is rendered from: the environment and the
//! build artifacts are declared once each, from the overlay model beside the snapshot
//! (`smithy-model/LOCAL-ADDITIONS.md`), and reached through the generated `types` module —
//! so the shape a handler answers with is the one carrying the members AWS reports and the
//! snapshot omits, whichever modules a model refresh re-renders.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::{
    BUILD_ARTIFACTS_SCHEMA, COMPUTE_TYPE_VALUES, ENVIRONMENT_TYPE_VALUES,
    PROJECT_ENVIRONMENT_SCHEMA,
};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{call, create_project, emulator, error_type};

/// What CodeBuild answers a request that asked for a compute `ComputeType` does not declare:
/// one fixed sentence naming the kind of value it could not read, quoting neither the rejected
/// value, the member it arrived on nor the set the type admits (`service::refusal`).
const INVALID_COMPUTE_TYPE_MESSAGE: &str = "Invalid compute type provided";

/// A build environment that asks for `environment_type` on `compute_type`, with the image
/// and the compute configuration a project of this service is created with otherwise.
///
/// `computeConfiguration` is carried for the two compute types AWS documents as described
/// by attributes rather than named by the compute type itself
/// (`state::COMPUTE_TYPES_NEEDING_CONFIGURATION`), so one table can span every declared
/// value — and so is the FLEET those two run on, because a machine described by attributes
/// is reserved capacity, which only a fleet holds (`state::project_environment_violation`).
/// `fleet_arn` is the fleet such an environment is attached to.
fn environment(environment_type: &str, compute_type: &str, fleet_arn: Option<&str>) -> Value {
    let mut environment = json!({
        "type": environment_type,
        "image": "aws/codebuild/standard:7.0",
        "computeType": compute_type,
    });
    if ["ATTRIBUTE_BASED_COMPUTE", "CUSTOM_INSTANCE_TYPE"].contains(&compute_type) {
        if let Value::Object(members) = &mut environment {
            members.insert(
                "computeConfiguration".to_string(),
                json!({"vCpu": 2, "memory": 4, "disk": 64, "machineType": "GENERAL"}),
            );
            if let Some(fleet_arn) = fleet_arn {
                members.insert("fleet".to_string(), json!({"fleetArn": fleet_arn}));
            }
        }
    }
    environment
}

/// The environment the project `name` is stored with, read back through `BatchGetProjects`.
async fn stored_environment(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, read) = call(router, "BatchGetProjects", json!({"names": [name]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from BatchGetProjects, got {status} with {read}"
    );
    read["projects"][0]["environment"].clone()
}

/// RULE: every value the model declares for `ProjectEnvironment$type` is admitted, stored
/// and reported back unchanged — the create's own answer and a later read agree on it.
///
/// One row per value the snapshot declares, taken from the generated list rather than
/// written out, so a value the model gains is covered the moment it is declared.
#[tokio::test]
async fn every_declared_environment_type_is_stored_and_reported() {
    let router = emulator();
    for (index, declared) in ENVIRONMENT_TYPE_VALUES.iter().enumerate() {
        let case = format!("environment type {declared:?}");
        let name = format!("env-type-{index}");
        let created = create_project(
            &router,
            &name,
            json!({"environment": environment(declared, "BUILD_GENERAL1_SMALL", None)}),
        )
        .await;
        assert_eq!(
            created["environment"]["type"],
            json!(declared),
            "case {case:?}: CreateProject must answer with the environment type it was \
             given, got {}",
            created["environment"]
        );
        let stored = stored_environment(&router, &case, &name).await;
        assert_eq!(
            stored["type"],
            json!(declared),
            "case {case:?}: the stored project must report the environment type it was \
             created with, got {stored}"
        );
    }
}

/// RULE: the same for `ProjectEnvironment$computeType` — every compute the model declares is
/// admitted, stored and reported back unchanged, whichever environment asks for it.
#[tokio::test]
async fn every_declared_compute_type_is_stored_and_reported() {
    let router = emulator();
    // The reserved capacity the attribute-driven compute types run on: a fleet of this
    // account, named by the ARN its own create minted.
    let fleet = super::fleet_lifecycle::create_fleet(&router, "declared-compute-fleet", json!({}))
        .await;
    let fleet_arn = fleet["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateFleet must mint an ARN, got {fleet}"))
        .to_string();
    for (index, declared) in COMPUTE_TYPE_VALUES.iter().enumerate() {
        let case = format!("compute type {declared:?}");
        let name = format!("compute-type-{index}");
        let created = create_project(
            &router,
            &name,
            json!({"environment": environment("LINUX_CONTAINER", declared, Some(&fleet_arn))}),
        )
        .await;
        assert_eq!(
            created["environment"]["computeType"],
            json!(declared),
            "case {case:?}: CreateProject must answer with the compute it was given, got {}",
            created["environment"]
        );
        let stored = stored_environment(&router, &case, &name).await;
        assert_eq!(
            stored["computeType"],
            json!(declared),
            "case {case:?}: the stored project must report the compute it was created \
             with, got {stored}"
        );
    }
}

/// The values the enum clause of `stated` lists, in the order it lists them.
///
/// The ORDER a value set is stated in is derived from the values themselves
/// (`service::refusal`), so what a row here is about is WHICH values are listed.
fn listed_set<'a>(stated: &'a str, prefix: &str) -> Vec<&'a str> {
    stated
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(']'))
        .map(|set| set.split(", ").collect())
        .unwrap_or_default()
}

/// RULE: a value the model does NOT declare for one of those members is refused with 400
/// `InvalidInputException`. The environment TYPE is refused through the shared constraint
/// envelope, naming the position, quoting the value as the request wrote it and listing the
/// set the member admits — which is the set the model declares, so the listing can neither
/// omit a value the service takes nor offer one it refuses. The COMPUTE is refused through
/// the one sentence CodeBuild states for a compute it cannot read
/// ([`INVALID_COMPUTE_TYPE_MESSAGE`]), which quotes nothing of the request at all.
///
/// The rows span both members, crossed with the forms an undeclared value takes: a token of
/// the right shape, a declared value in the wrong case, a declared value with a trailing
/// space, a prefix of one and the empty string.
#[tokio::test]
async fn a_value_outside_the_declared_set_is_refused_listing_that_set() {
    let router = emulator();

    // (the member's position, the rejected value, the set the clause must list — `None` where
    // CodeBuild states its own sentence rather than the envelope)
    let mut rows: Vec<(&str, String, Option<&[&str]>)> = Vec::new();
    for rejected in ["BOGUS", "arm_lambda_microvm", "ARM_LAMBDA_MICROVM ", "ARM", ""] {
        rows.push((
            "environment.type",
            rejected.to_string(),
            Some(ENVIRONMENT_TYPE_VALUES),
        ));
    }
    for rejected in [
        "BOGUS",
        "build_microvm_base_512mb",
        "BUILD_MICROVM_BASE_512MB ",
        "BUILD_MICROVM_BASE_512",
        "",
    ] {
        rows.push(("environment.computeType", rejected.to_string(), None));
    }

    for (position, rejected, declared) in rows {
        let case = format!("{position} {rejected:?}");
        let asked = if position == "environment.type" {
            environment(&rejected, "BUILD_GENERAL1_SMALL", None)
        } else {
            environment("LINUX_CONTAINER", &rejected, None)
        };
        let (status, answer) = call(
            &router,
            "CreateProject",
            super::project_build_lifecycle::create_project_body(
                "undeclared-environment-value",
                json!({"environment": asked}),
            ),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {answer}"
        );
        assert_eq!(
            error_type(&answer),
            "InvalidInputException",
            "case {case:?}: expected InvalidInputException, got {answer}"
        );
        let stated = answer["message"].as_str().unwrap_or_default().to_string();
        let Some(declared) = declared else {
            assert_eq!(
                stated, INVALID_COMPUTE_TYPE_MESSAGE,
                "case {case:?}: expected {INVALID_COMPUTE_TYPE_MESSAGE:?}, got {stated:?}"
            );
            continue;
        };
        let prefix = format!(
            "1 validation error detected: Value '{rejected}' at '{position}' failed to \
             satisfy constraint: Member must satisfy enum value set: ["
        );
        let mut listed = listed_set(&stated, &prefix);
        assert!(
            !listed.is_empty(),
            "case {case:?}: expected the enum clause {prefix:?}…], got {stated:?}"
        );
        listed.sort_unstable();
        let mut expected: Vec<&str> = declared.to_vec();
        expected.sort_unstable();
        assert_eq!(
            listed, expected,
            "case {case:?}: the clause must list the set the model declares, got {stated:?}"
        );
    }

    // Nothing was stored for any of them.
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["undeclared-environment-value"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects after the refusals: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["projectsNotFound"],
        json!(["undeclared-environment-value"]),
        "a refused create must store no project, got {read}"
    );
}

/// The names of the members `shape` declares.
fn member_names(shape: &'static aws_smithy_schema::Schema) -> Vec<&'static str> {
    shape
        .members()
        .iter()
        .filter_map(|member| member.member_name())
        .collect()
}

/// RULE: a shape this service answers with is declared exactly once, and what the generated
/// `types` module resolves for it is that one declaration — so the members AWS reports and
/// the published snapshot does not declare are on the shape every handler renders, rather
/// than on a second copy of it.
///
/// The rows are the two shapes the overlay model adds members to
/// (`smithy-model/LOCAL-ADDITIONS.md`): the build environment, and the artifacts of a build
/// record. Each must carry every member the snapshot declares for it
/// (`smithy_query(query="shape", shape="ProjectEnvironment")`, `shape="BuildArtifacts"`)
/// plus the ones the overlay adds.
#[test]
fn the_locally_declared_shapes_are_what_the_types_module_resolves() {
    // (the shape, the members the snapshot declares, the members the overlay adds)
    for (shape, modelled, added) in [
        (
            PROJECT_ENVIRONMENT_SCHEMA,
            &[
                "type",
                "image",
                "computeType",
                "computeConfiguration",
                "fleet",
                "environmentVariables",
                "privilegedMode",
                "certificate",
                "registryCredential",
                "imagePullCredentialsType",
                "dockerServer",
                "hostKernel",
            ][..],
            &["customEntrypoint"][..],
        ),
        (
            BUILD_ARTIFACTS_SCHEMA,
            &[
                "location",
                "sha256sum",
                "md5sum",
                "overrideArtifactName",
                "encryptionDisabled",
                "artifactIdentifier",
                "bucketOwnerAccess",
            ][..],
            &["type", "name", "path", "namespaceType", "packaging"][..],
        ),
    ] {
        let case = shape.shape_id().shape_name().to_string();
        let declared = member_names(shape);
        for member in modelled.iter().chain(added) {
            assert!(
                declared.contains(member),
                "case {case:?}: the shape the types module resolves must declare {member:?}, \
                 it declares {declared:?}"
            );
        }
        assert_eq!(
            declared.len(),
            modelled.len() + added.len(),
            "case {case:?}: the shape must declare the snapshot's members and the added ones \
             and nothing else, it declares {declared:?}"
        );
    }
}
