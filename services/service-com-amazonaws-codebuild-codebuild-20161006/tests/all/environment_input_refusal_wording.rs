// SPDX-License-Identifier: CC0-1.0

//! How CodeBuild words a request whose build ENVIRONMENT it cannot read, driven over the wire
//! the router serves: `POST /` with `X-Amz-Target: CodeBuild_20161006.<Operation>` on
//! awsJson1_1.
//!
//! Two rules are under test, each about a refusal whose only distinguishing payload is its
//! error class and its words:
//!
//! * a NESTED configuration structure of an input — the build environment, the source, the
//!   output artifacts — given no value for a member the model marks `@required` is refused
//!   `400 InvalidInputException` naming that member and the structure it belongs to (the
//!   artifacts destination the other way round: the destination first, then the member), and
//!   nothing is created or started. A request gives such a member no value either by LEAVING IT
//!   OUT or by carrying it with a value that names nothing — the empty string — and both are
//!   answered with that one sentence;
//! * an environment variable whose `type` is outside `EnvironmentVariableType`
//!   (`smithy_query(query="shape", shape="EnvironmentVariableType")`) is refused `400
//!   InvalidInputException` naming the kind of value CodeBuild could not read and quoting the
//!   rejected type exactly as the request wrote it — wherever such a variable arrives, on the
//!   project's own environment and on a start's override of it alike.
//!
//! A request refused for either reason leaves nothing behind: the project it would have created
//! is not there, and the build it would have started was not started.
//!
//! Each table spans the class the rule is about — several structures, several members, several
//! operations and several spellings of a type outside the enum — and its controls show what the
//! rule does NOT reword: a TOP-LEVEL member a request omits keeps the shared constraint
//! envelope.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::ENVIRONMENT_VARIABLE_TYPE_VALUES;
use service_com_amazonaws_codebuild_codebuild_20161006::state::ENVIRONMENT_VARIABLE_NAME_REQUIRED_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    call, create_project, create_project_body, emulator, error_type, listed_ids,
};

/// How the shared constraint envelope — the wording the rules below do NOT replace — opens.
const ENVELOPE_PREFIX: &str = "1 validation error detected";

/// The `message` an error body carries — the member every error shape this service's own model
/// declares states its sentence in.
fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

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
    message(&answer)
}

/// The environment a project is created with, as the members below leave it: every member the
/// request has to carry but `without`.
///
/// `computeType` is not one of them: CodeBuild SERVES an environment that names no compute and
/// resolves it to the compute an on-demand environment runs on, which is the project's own
/// suite to pin (`super::project_environment_compute_default`).
fn environment_without(without: &str) -> Value {
    let mut environment = json!({
        "type": "LINUX_CONTAINER",
        "image": "aws/codebuild/standard:7.0",
        "computeType": "BUILD_GENERAL1_SMALL",
    });
    if let Value::Object(members) = &mut environment {
        members.remove(without);
    }
    environment
}

/// RULE: a nested configuration structure given no value for a member the model requires is
/// refused naming that member and the structure it belongs to, and nothing is created.
///
/// The rows differ along what the rule generalises over: WHICH structure the member belongs to
/// (the build environment, the input source, the output artifacts), which of that structure's
/// required members is missing, how the request omits it (left out, or sent as `null`), and
/// which operation carries the structure.
#[tokio::test]
async fn a_required_member_of_a_nested_structure_is_refused_naming_it() {
    let router = emulator();

    // (case, operation, the members the request carries, the sentence expected)
    let rows: [(&str, &str, Value, &str); 6] = [
        (
            "the environment's type left out",
            "CreateProject",
            json!({"environment": environment_without("type")}),
            "Type is required for environment",
        ),
        (
            "the cache's type left out",
            "CreateProject",
            json!({"cache": {}}),
            "Type is required for cache",
        ),
        (
            "the environment's image left out",
            "CreateProject",
            json!({"environment": environment_without("image")}),
            "Image is required for environment",
        ),
        (
            "the source's type left out",
            "CreateProject",
            json!({"source": {"buildspec": "version: 0.2"}}),
            "Type is required for source",
        ),
        (
            // The ARTIFACTS destination is the structure CodeBuild words the other way round:
            // the destination first, then the member.
            "the artifacts' type left out",
            "CreateProject",
            json!({"artifacts": {}}),
            "Artifacts type is required",
        ),
        // The same rule on the other operation that writes a project's configuration: the
        // sentence is keyed to the member the model gives the structure, not to the operation.
        (
            "the environment's type left out of an update",
            "UpdateProject",
            json!({"environment": environment_without("type")}),
            "Type is required for environment",
        ),
    ];

    for (case, operation, members, expected) in rows {
        let project = "codebuild-required-member-project";
        let stated = invalid_input(
            &router,
            case,
            operation,
            create_project_body(project, members),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
        );
        // Nothing was created for a request refused for what it asked for.
        let read = call(&router, "BatchGetProjects", json!({"names": [project]})).await;
        assert_eq!(
            read.1["projectsNotFound"],
            json!([project]),
            "case {case:?}: the project must not exist, got {}",
            read.1
        );
    }

    // The control: a TOP-LEVEL member a request omits belongs to no nested structure, so it
    // keeps the shared constraint envelope.
    for (case, omitted) in [
        ("the environment itself left out", "environment"),
        ("the artifacts themselves left out", "artifacts"),
        ("the source itself left out", "source"),
    ] {
        let mut body = create_project_body("codebuild-required-top-level", json!({}));
        if let Value::Object(members) = &mut body {
            members.remove(omitted);
        }
        let stated = invalid_input(&router, case, "CreateProject", body).await;
        assert!(
            stated.starts_with(ENVELOPE_PREFIX),
            "case {case:?}: expected the shared constraint envelope, got {stated:?}"
        );
    }
}

/// RULE: a required member of a nested configuration structure that a request CARRIES with a
/// value naming nothing — the empty string — is given no value at all, so it is refused with the
/// very sentence that names the member and its structure, not with the shared constraint
/// envelope; and nothing is created.
///
/// The rows differ along what the rule generalises over: WHICH structure carries the member (the
/// build environment, the registry credentials a start overrides), which operation the structure
/// arrives on, and — as the controls — a member the model leaves OPTIONAL sent the same empty
/// string, and a value that is present rather than empty.
#[tokio::test]
async fn a_required_member_sent_empty_is_refused_as_the_member_it_needs() {
    let router = emulator();
    let project = "codebuild-empty-required-member-project";
    create_project(&router, project, json!({})).await;

    // (case, operation, the members the request carries, the sentence expected)
    let rows: [(&str, &str, Value, &str); 3] = [
        (
            "the environment's image sent empty",
            "CreateProject",
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "",
                "computeType": "BUILD_GENERAL1_SMALL",
            }}),
            "Image is required for environment",
        ),
        // The same member on the other operation that writes a project's configuration: the
        // sentence is keyed to the member the model gives the structure, not to the operation.
        (
            "the environment's image sent empty on an update",
            "UpdateProject",
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "",
                "computeType": "BUILD_GENERAL1_SMALL",
            }}),
            "Image is required for environment",
        ),
        // A different structure, reached through a different input member: the credentials a
        // start overrides the project's registry access with.
        (
            "a start's registry credential sent empty",
            "StartBuild",
            json!({
                "projectName": project,
                "registryCredentialOverride": {
                    "credential": "",
                    "credentialProvider": "SECRETS_MANAGER",
                },
            }),
            "Credential is required for registryCredentialOverride",
        ),
    ];

    for (case, operation, members, expected) in rows {
        let named = "codebuild-empty-required-member";
        let body = if operation == "StartBuild" {
            members
        } else {
            create_project_body(named, members)
        };
        let stated = invalid_input(&router, case, operation, body).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
        );
        // The sentence states the member CodeBuild needs; it names no Smithy member path and
        // quotes nothing of the request back.
        for leaked in [
            "constraint",
            "Value '",
            "environment.image",
            "registryCredentialOverride.credential",
        ] {
            assert!(
                !stated.contains(leaked),
                "case {case:?}: the sentence must not carry {leaked:?}, got {stated:?}"
            );
        }
        // Nothing was created for a request refused for what it asked for.
        let read = call(&router, "BatchGetProjects", json!({"names": [named]})).await;
        assert_eq!(
            read.1["projectsNotFound"],
            json!([named]),
            "case {case:?}: the project must not exist, got {}",
            read.1
        );
    }

    // The controls. A member the model leaves OPTIONAL is CARRIED by a request that sends it
    // empty rather than absent, so it keeps the shared constraint envelope.
    let stated = invalid_input(
        &router,
        "an optional nested member sent empty",
        "CreateProject",
        create_project_body(
            "codebuild-empty-optional-member",
            json!({"vpcConfig": {"vpcId": "", "subnets": [], "securityGroupIds": []}}),
        ),
    )
    .await;
    assert!(
        stated.starts_with(ENVELOPE_PREFIX),
        "an optional member sent empty must keep the shared constraint envelope, got {stated:?}"
    );

    // And a required member given a value is no refusal at all.
    let (status, answer) = call(
        &router,
        "CreateProject",
        create_project_body(
            "codebuild-empty-required-member-served",
            json!({"environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            }}),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "an image the request names must be accepted, got {status} with {answer}"
    );
}

/// RULE: an environment variable a request gives no name — the member left out, or carried with
/// a value naming nothing — is refused `400 InvalidInputException` naming the structure and the
/// member CodeBuild needs, wherever such a variable arrives; and nothing is created or started.
///
/// The rows differ along what the rule generalises over: HOW the request gave the name nothing
/// (left out, sent empty), WHICH element of the list it is missing from (the only one, a later
/// one), and WHERE the list arrived (a project's own environment, a start's override, a batch
/// start's override).
#[tokio::test]
async fn a_variable_given_no_name_is_refused_naming_the_member_it_needs() {
    let router = emulator();
    let project = "codebuild-variable-name-project";
    create_project(&router, project, json!({})).await;

    /// The sentence CodeBuild states for a variable carrying no name, as the service words it.
    const EXPECTED: &str = ENVIRONMENT_VARIABLE_NAME_REQUIRED_MESSAGE;

    // Every list a request may carry a nameless variable in.
    let lists: [(&str, Value); 3] = [
        ("the only variable, its name sent empty", json!([{"name": "", "value": "/p"}])),
        (
            "a later variable, its name sent empty",
            json!([{"name": "PICKED", "value": "/p"}, {"name": "", "value": "/q"}]),
        ),
        ("the only variable, its name left out", json!([{"value": "/p"}])),
    ];

    for (case, variables) in lists {
        // (where the list arrived, the operation, the request that carries it)
        let arrivals: [(&str, &str, Value); 3] = [
            (
                "a project's own environment",
                "CreateProject",
                create_project_body(
                    "codebuild-variable-name-refused",
                    json!({"environment": {
                        "type": "LINUX_CONTAINER",
                        "image": "aws/codebuild/standard:7.0",
                        "computeType": "BUILD_GENERAL1_SMALL",
                        "environmentVariables": variables,
                    }}),
                ),
            ),
            (
                "a start's override",
                "StartBuild",
                json!({"projectName": project, "environmentVariablesOverride": variables}),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                json!({"projectName": project, "environmentVariablesOverride": variables}),
            ),
        ];
        for (where_it_arrived, operation, body) in arrivals {
            let case = format!("{case} on {where_it_arrived}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated, EXPECTED,
                "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
            );
            // The sentence names the member CodeBuild needs; it reports neither the position in
            // the list the variable arrived at nor the Smithy member path.
            for leaked in ["constraint", "environmentVariables", "member"] {
                assert!(
                    !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing the refused requests asked for happened.
    let read = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["codebuild-variable-name-refused"]}),
    )
    .await;
    assert_eq!(
        read.1["projectsNotFound"],
        json!(["codebuild-variable-name-refused"]),
        "a refused create must leave no project, got {}",
        read.1
    );
    let listed = call(
        &router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );

    // The control: a variable that DOES name itself is accepted on the same member.
    let (status, answer) = call(
        &router,
        "StartBuild",
        json!({
            "projectName": project,
            "environmentVariablesOverride": [{"name": "PICKED", "value": "/p"}],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a named variable must be accepted, got {status} with {answer}"
    );
}

/// RULE: an environment variable whose type is outside `EnvironmentVariableType` is refused
/// naming the kind of value CodeBuild could not read and quoting the rejected type as the
/// request wrote it, wherever such a variable arrives — and nothing is created or started.
///
/// The rows differ along what the rule generalises over: the FORM the undeclared type takes (a
/// token of the right shape, a declared value in the wrong case, a declared value with its
/// separator dropped, one with a trailing space, a prefix of one), and WHERE the variable
/// arrives (a project's own environment, a start's override, a batch start's override).
#[tokio::test]
async fn an_environment_variable_type_outside_the_enum_is_refused_quoting_it() {
    let router = emulator();
    let project = "codebuild-variable-type-project";
    create_project(&router, project, json!({})).await;

    // Every spelling a request may carry that the model does not declare.
    let rejected = [
        "PARAMETERSTORE",
        "parameter_store",
        "SECRETSMANAGER",
        "PLAINTEXT ",
        "PLAIN",
    ];

    for kind in rejected {
        // (case, operation, the request that carries the variable)
        let forms: [(&str, &str, Value); 3] = [
            (
                "a project's own environment",
                "CreateProject",
                create_project_body(
                    "codebuild-variable-type-refused",
                    json!({"environment": {
                        "type": "LINUX_CONTAINER",
                        "image": "aws/codebuild/standard:7.0",
                        "computeType": "BUILD_GENERAL1_SMALL",
                        "environmentVariables": [{"name": "PICKED", "value": "/p", "type": kind}],
                    }}),
                ),
            ),
            (
                "a start's override",
                "StartBuild",
                json!({
                    "projectName": project,
                    "environmentVariablesOverride": [
                        {"name": "PICKED", "value": "/p", "type": kind},
                    ],
                }),
            ),
            (
                "a batch start's override",
                "StartBuildBatch",
                json!({
                    "projectName": project,
                    "environmentVariablesOverride": [
                        {"name": "PICKED", "value": "/p", "type": kind},
                    ],
                }),
            ),
        ];
        for (where_it_arrived, operation, body) in forms {
            let case = format!("{kind:?} on {where_it_arrived}");
            let stated = invalid_input(&router, &case, operation, body).await;
            assert_eq!(
                stated,
                format!("Invalid environment variable type provided: {kind}"),
                "case {case:?}: expected CodeBuild's own sentence quoting the type, got \
                 {stated:?}"
            );
            for leaked in ["constraint", "environmentVariables", "member"] {
                assert!(
                    !stated.contains(leaked),
                    "case {case:?}: the sentence must not name {leaked:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing the refused requests asked for happened: no project was created, and no build
    // was started for the project they named.
    let read = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["codebuild-variable-type-refused"]}),
    )
    .await;
    assert_eq!(
        read.1["projectsNotFound"],
        json!(["codebuild-variable-type-refused"]),
        "a refused create must leave no project, got {}",
        read.1
    );
    let listed = call(
        &router,
        "ListBuildsForProject",
        json!({"projectName": project}),
    )
    .await;
    assert!(
        listed_ids(&listed.1).is_empty(),
        "a refused start must start no build, got {}",
        listed.1
    );

    // The control: a type the model DOES declare is accepted on the same members.
    for declared in ENVIRONMENT_VARIABLE_TYPE_VALUES {
        let case = format!("the declared type {declared:?}");
        let (status, answer) = call(
            &router,
            "StartBuild",
            json!({
                "projectName": project,
                "environmentVariablesOverride": [
                    {"name": "PICKED", "value": "/p", "type": declared},
                ],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a declared type must be accepted, got {status} with {answer}"
        );
    }
}
