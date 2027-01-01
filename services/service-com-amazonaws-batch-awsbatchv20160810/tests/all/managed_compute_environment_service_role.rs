// SPDX-License-Identifier: CC0-1.0

//! The `serviceRole` a created compute environment is associated with, end to end over the
//! wire.
//!
//! Every case drives real HTTP (restJson1) requests through the router the emulator mounts
//! and reads the result back through `DescribeComputeEnvironments`, so what is asserted is
//! what a client sees.
//!
//! The rule under test, over a SET of inputs: the role the create NAMES is the one the
//! environment keeps, and a create that names none leaves a `MANAGED` environment associated
//! with this account's Batch service-linked role — the substitution
//! `CreateComputeEnvironmentRequest$serviceRole` documents ("if your account already created
//! the Batch service-linked role, that role is used by default for your compute environment
//! unless you specify a different role here... This automatic service-linked role creation
//! only applies to MANAGED compute environments") — while an environment of any other type has
//! no such fallback and must name the role itself, so a create that names none for one is
//! REFUSED and stores nothing ("For UNMANAGED compute environments, you must explicitly
//! specify a serviceRole").
//!
//! The rows differ along the type of the environment, its compute type (every modelled
//! `CRType`), the orchestration it uses, and whether the request carries a role and in which
//! form, because none of those is what the rule turns on: only the environment's type is.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::C_R_TYPE_VALUES;
use service_com_amazonaws_batch_awsbatchv20160810::state;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_state;

use crate::job_lifecycle::Batch;

/// The ARN of this account's Batch service-linked role, written out here rather than read
/// from the crate under test, so the test pins the STRING a client reads.
///
/// Its fixed parts are the `aws` partition, the `iam` service of the role itself (IAM is
/// global, so the ARN carries no Region), the reserved service-linked-role path
/// `/aws-service-role/<service principal>/` under this service's own principal, and the role
/// name AWS Batch publishes, `AWSServiceRoleForBatch`. The only part that comes from state is
/// the account, which is this emulator's own.
fn service_linked_role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/aws-service-role/batch.amazonaws.com/AWSServiceRoleForBatch",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The sentence AWS Batch refuses a create that leaves out the service role its type makes
/// required with, written out here rather than read from the crate under test, so the test pins
/// the STRING a client reads: the member AWS names in the refusal, then `is required.`
const SERVICE_ROLE_REQUIRED: &str = "ServiceRole is required.";

/// An IAM role ARN of the account, for the rows that name a role of their own.
fn role_arn(path_and_name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{path_and_name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The compute resources a `MANAGED` environment is created with here: the two required
/// members of `ComputeResource` (`type`, `maxvCpus`) plus the network the Fargate types take.
fn managed_compute_resources(compute_type: &str) -> Value {
    json!({
        "type": compute_type,
        "maxvCpus": 4,
        "subnets": ["subnet-1111"],
        "securityGroupIds": ["sg-1111"],
    })
}

/// Create the compute environment `name` from `members` (everything but the name).
async fn create_environment(batch: &Batch, name: &str, members: &Value) {
    let mut request = members.clone();
    request["computeEnvironmentName"] = json!(name);
    batch.ok("/v1/createcomputeenvironment", request).await;
}

/// The one `ComputeEnvironmentDetail` for `reference`.
async fn describe(batch: &Batch, reference: &str) -> Value {
    let body = batch
        .ok(
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [reference]}),
        )
        .await;
    let environments = body["computeEnvironments"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        environments.len(),
        1,
        "case describe {reference}: expected exactly one ComputeEnvironmentDetail, got {body}"
    );
    environments[0].clone()
}

/// One row: an environment created from `create`, whose described `serviceRole` must be
/// `expected`.
struct Row {
    case: String,
    create: Value,
    expected: String,
}

#[tokio::test]
async fn a_managed_environment_created_without_a_role_runs_as_the_batch_service_linked_role() {
    let substituted = service_linked_role_arn();
    let mut rows = Vec::new();

    // Every modelled compute type, MANAGED and carrying no `serviceRole`: the substitution
    // turns on the environment's TYPE, so none of them escapes it.
    for compute_type in C_R_TYPE_VALUES {
        rows.push(Row {
            case: format!("MANAGED over {compute_type} compute resources, no serviceRole"),
            create: json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources(compute_type),
            }),
            expected: substituted.clone(),
        });
    }
    // The same for a MANAGED environment orchestrated with Amazon EKS rather than Amazon ECS,
    // and for one created DISABLED: neither is what the rule turns on.
    rows.push(Row {
        case: "MANAGED, orchestrated with Amazon EKS, no serviceRole".to_string(),
        create: json!({
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": managed_compute_resources("EC2"),
            "eksConfiguration": {
                "eksClusterArn": format!(
                    "arn:aws:eks:us-east-1:{}:cluster/batch",
                    engine::EMULATOR_ACCOUNT_ID
                ),
                "kubernetesNamespace": "batch-jobs",
            },
        }),
        expected: substituted.clone(),
    });
    rows.push(Row {
        case: "MANAGED and DISABLED, no serviceRole".to_string(),
        create: json!({
            "type": "MANAGED",
            "state": "DISABLED",
            "computeResources": managed_compute_resources("FARGATE"),
        }),
        expected: substituted.clone(),
    });
    // A `serviceRole` that is BLANK names no role, so the substitution covers that create
    // exactly as it covers one carrying no member at all.
    rows.push(Row {
        case: "MANAGED, a serviceRole naming no role".to_string(),
        create: json!({
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": managed_compute_resources("EC2"),
            "serviceRole": "   ",
        }),
        expected: substituted.clone(),
    });
    // A role the request NAMES is the one the environment keeps, whichever form it takes and
    // whichever type the environment is: "that role is used by default for your compute
    // environment unless you specify a different role here".
    for named in [
        role_arn("AWSBatchServiceRole"),
        role_arn("service-role/AWSBatchServiceRole"),
        role_arn("team/nested/BatchRole"),
    ] {
        rows.push(Row {
            case: format!("MANAGED, serviceRole {named}"),
            create: json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("EC2"),
                "serviceRole": named,
            }),
            expected: named.clone(),
        });
        rows.push(Row {
            case: format!("UNMANAGED, serviceRole {named}"),
            create: json!({"type": "UNMANAGED", "state": "ENABLED", "serviceRole": named}),
            expected: named,
        });
    }

    for (index, row) in rows.iter().enumerate() {
        // One emulator per row: what a row asserts is this environment's own state.
        let batch = Batch::new();
        let name = format!("ce-service-role-{index}");
        let case = row.case.as_str();
        create_environment(&batch, &name, &row.create).await;

        let detail = describe(&batch, &name).await;
        let actual = detail.get("serviceRole").cloned();
        assert_eq!(
            actual.as_ref().and_then(Value::as_str),
            Some(row.expected.as_str()),
            "case {case}: expected serviceRole {}, got {actual:?} in {detail}",
            row.expected
        );

        // The role is settled at the create, so a second read reports the same one: nothing
        // about it is decided by a read.
        let again = describe(&batch, &name).await;
        assert_eq!(
            again.get("serviceRole"),
            detail.get("serviceRole"),
            "case {case}: two reads must report the same serviceRole, got {again}"
        );
    }
}

/// RULE: an environment the service-linked role substitution does not cover must name the
/// role it assumes, so a create that names none for one is refused and records nothing.
///
/// The rows span what the rule generalises over: the TYPE of the environment (the one thing
/// the rule turns on, with the MANAGED rows as the controls that must still be created),
/// whether the request carries no `serviceRole` member at all or one that names no role
/// (empty, blank), the state the environment is created in, and whether it reserves vCPUs or
/// declares compute resources — none of which the requirement depends on.
#[tokio::test]
async fn an_environment_outside_the_substitution_must_name_its_own_role() {
    // (case, the create's members, whether the create is accepted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "UNMANAGED, no serviceRole member at all",
            json!({"type": "UNMANAGED", "state": "ENABLED"}),
            false,
        ),
        (
            "UNMANAGED, no serviceRole and no state either",
            json!({"type": "UNMANAGED"}),
            false,
        ),
        (
            "UNMANAGED and DISABLED, no serviceRole",
            json!({"type": "UNMANAGED", "state": "DISABLED"}),
            false,
        ),
        (
            "UNMANAGED reserving vCPUs, no serviceRole",
            json!({"type": "UNMANAGED", "state": "ENABLED", "unmanagedvCpus": 4}),
            false,
        ),
        (
            "UNMANAGED over EC2 compute resources, no serviceRole",
            json!({
                "type": "UNMANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("EC2"),
            }),
            false,
        ),
        (
            "UNMANAGED, serviceRole naming no role",
            json!({"type": "UNMANAGED", "state": "ENABLED", "serviceRole": ""}),
            false,
        ),
        (
            "UNMANAGED, serviceRole of blanks",
            json!({"type": "UNMANAGED", "state": "ENABLED", "serviceRole": "   "}),
            false,
        ),
        (
            "UNMANAGED, serviceRole named",
            json!({
                "type": "UNMANAGED",
                "state": "ENABLED",
                "serviceRole": role_arn("AWSBatchServiceRole"),
            }),
            true,
        ),
        (
            "MANAGED, no serviceRole: the substitution covers it",
            json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("EC2"),
            }),
            true,
        ),
        (
            "MANAGED, a serviceRole naming no role: the substitution covers it",
            json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("EC2"),
                "serviceRole": "   ",
            }),
            true,
        ),
        (
            "MANAGED and DISABLED, no serviceRole",
            json!({
                "type": "MANAGED",
                "state": "DISABLED",
                "computeResources": managed_compute_resources("FARGATE"),
            }),
            true,
        ),
    ];

    for (index, (case, members, accepted)) in rows.iter().enumerate() {
        // One emulator per row: what a row asserts is this environment's own state.
        let batch = Batch::new();
        let name = format!("ce-role-required-{index}");
        let mut request = members.clone();
        request["computeEnvironmentName"] = json!(name);
        let (status, body) = batch.call("/v1/createcomputeenvironment", request).await;

        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be accepted, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused with 400, got {status} with {body}"
        );
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // The whole message a client reads, envelope and sentence: Batch's frontend wraps this
        // refusal, and the sentence inside it is AWS's, not one worded per request.
        let request_id = state::enveloped_request_id(message).unwrap_or_default();
        assert_eq!(
            message,
            format!(
                "Error executing request, Exception : {SERVICE_ROLE_REQUIRED}, \
                 RequestId: {request_id}"
            ),
            "case {case:?}: expected the refusal to state {SERVICE_ROLE_REQUIRED:?} inside Batch's \
             envelope, got {message:?}"
        );

        // A refused create records nothing: the environment is not there to be read.
        let listed = batch
            .ok("/v1/describecomputeenvironments", json!({}))
            .await;
        let held = listed["computeEnvironments"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !held
                .iter()
                .any(|environment| environment["computeEnvironmentName"].as_str()
                    == Some(name.as_str())),
            "case {case:?}: a refused create must store nothing, got {listed}"
        );
    }
}

#[tokio::test]
async fn the_substituted_role_is_the_published_batch_service_linked_role() {
    // The role the substitution names is a service-linked role of this service: the one AWS
    // Batch publishes, `AWSServiceRoleForBatch`, filed under the reserved path IAM gives a
    // service-linked role of the `batch.amazonaws.com` principal. Source: the role name this
    // service's own model names in `UpdateComputeEnvironment` ("the AWSServiceRoleForBatch
    // service-linked role"), and the path IAM documents for a service-linked role.
    let batch = Batch::new();
    create_environment(
        &batch,
        "ce-published-role",
        &json!({
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": managed_compute_resources("FARGATE"),
        }),
    )
    .await;

    let detail = describe(&batch, "ce-published-role").await;
    let role = detail
        .get("serviceRole")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        role.ends_with("/AWSServiceRoleForBatch"),
        "case the published role name: expected the ARN to end in /AWSServiceRoleForBatch, \
         got {role:?} in {detail}"
    );
    assert!(
        role.contains(":role/aws-service-role/batch.amazonaws.com/"),
        "case the service-linked role path: expected the reserved path under this service's \
         principal, got {role:?} in {detail}"
    );
    assert_eq!(
        role,
        service_linked_role_arn(),
        "case the whole ARN: expected {}, got {role:?}",
        service_linked_role_arn()
    );
    // IAM is global, so the role's ARN carries no Region — unlike the environment's own.
    let environment_arn = detail
        .get("computeEnvironmentArn")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(
        environment_arn.contains(":us-east-1:"),
        "case the environment's own ARN: expected the signed Region, got {environment_arn:?}"
    );
    assert!(
        !role.contains(":us-east-1:"),
        "case the role's ARN: IAM is global, so it carries no Region, got {role:?}"
    );
}

#[tokio::test]
async fn an_update_replaces_the_substituted_role_and_keeps_it_otherwise() {
    let batch = Batch::new();
    create_environment(
        &batch,
        "ce-updated-role",
        &json!({
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": managed_compute_resources("FARGATE"),
        }),
    )
    .await;

    // An update that names other members leaves the substituted role in place.
    batch
        .ok(
            "/v1/updatecomputeenvironment",
            json!({"computeEnvironment": "ce-updated-role", "state": "DISABLED"}),
        )
        .await;
    let kept = describe(&batch, "ce-updated-role").await;
    assert_eq!(
        kept.get("serviceRole").and_then(Value::as_str),
        Some(service_linked_role_arn().as_str()),
        "case an update naming other members: expected the substituted role to stay, got {kept}"
    );

    // An update that names a role replaces it: the caller's role is the one Batch assumes
    // from then on.
    let named = role_arn("AWSBatchServiceRole");
    batch
        .ok(
            "/v1/updatecomputeenvironment",
            json!({"computeEnvironment": "ce-updated-role", "serviceRole": named}),
        )
        .await;
    let replaced = describe(&batch, "ce-updated-role").await;
    assert_eq!(
        replaced.get("serviceRole").and_then(Value::as_str),
        Some(named.as_str()),
        "case an update naming a role: expected {named}, got {replaced}"
    );
}

/// RULE: the role a create falls back to is an IAM resource that a service-linked role's own
/// service has to ESTABLISH — "if the Batch service-linked role doesn't exist in your account,
/// and no role is specified here, the service attempts to create the Batch service-linked role
/// in your account" (`CreateComputeEnvironmentRequest$serviceRole`) — so a create that falls
/// back leaves IAM holding the role the environment reports, under the reserved path of this
/// service's principal, while a create that names a role of the caller's provisions nothing.
///
/// The rows differ along what the rule turns on: whether the create falls back (no `serviceRole`
/// member, a blank one) or names a role (a MANAGED and an UNMANAGED environment), and along the
/// compute type behind the fallback.
#[tokio::test]
async fn a_create_that_falls_back_provisions_the_service_linked_role_in_iam() {
    let named = role_arn("AWSBatchServiceRole");
    // (case, the create's members, whether the create provisions the role in IAM)
    let rows: Vec<(String, Value, bool)> = vec![
        (
            "MANAGED over FARGATE, no serviceRole".to_string(),
            json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("FARGATE"),
            }),
            true,
        ),
        (
            "MANAGED over EC2, a serviceRole naming no role".to_string(),
            json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("EC2"),
                "serviceRole": "   ",
            }),
            true,
        ),
        (
            format!("MANAGED over FARGATE, serviceRole {named}"),
            json!({
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": managed_compute_resources("FARGATE"),
                "serviceRole": named,
            }),
            false,
        ),
        (
            format!("UNMANAGED, serviceRole {named}"),
            json!({"type": "UNMANAGED", "state": "ENABLED", "serviceRole": named}),
            false,
        ),
    ];

    for (index, (case, create, provisions)) in rows.iter().enumerate() {
        // One emulator per row: whether IAM holds the role is this create's own doing.
        let batch = Batch::new();
        let role_key = iam_state::name_key("AWSServiceRoleForBatch");

        // Nothing has provisioned it yet, so IAM holds no role under that name: a
        // service-linked role exists in an account only once its service created it there.
        assert!(
            !batch.iam_store().lock().roles.contains_key(&role_key),
            "case {case:?}: expected IAM to hold no Batch service-linked role before the create"
        );

        let name = format!("ce-provisioned-role-{index}");
        create_environment(&batch, &name, create).await;

        let held = batch.iam_store().lock().roles.get(&role_key).cloned();
        assert_eq!(
            held.is_some(),
            *provisions,
            "case {case:?}: expected IAM to hold the role == {provisions}, got {held:?}"
        );
        let Some(role) = held else {
            continue;
        };
        assert_eq!(
            role.arn,
            service_linked_role_arn(),
            "case {case:?}: expected IAM to hold the role at the ARN the environment reports, \
             got {:?}",
            role.arn
        );
        assert_eq!(
            role.path, "/aws-service-role/batch.amazonaws.com/",
            "case {case:?}: expected the reserved service-linked role path, got {:?}",
            role.path
        );
        let detail = describe(&batch, &name).await;
        assert_eq!(
            detail.get("serviceRole").and_then(Value::as_str),
            Some(role.arn.as_str()),
            "case {case:?}: expected the environment to report the role IAM holds, got {detail}"
        );
        // The trust policy is the role's link to this service: it names the principal the
        // role is linked to.
        let trust = role.assume_role_policy_document.clone().unwrap_or_default();
        assert!(
            trust.contains("batch.amazonaws.com"),
            "case {case:?}: expected the trust policy to name this service's principal, got \
             {trust:?}"
        );

        // A second create falls back to the SAME role: the service attempts to create it, it
        // does not replace one, so the record stays as it was.
        if *provisions {
            let again = format!("{name}-again");
            create_environment(&batch, &again, create).await;
            let second = batch.iam_store().lock().roles.get(&role_key).cloned();
            assert_eq!(
                second.map(|held| held.role_id),
                Some(role.role_id.clone()),
                "case {case:?}: expected the second create to leave the provisioned role as it \
                 was"
            );
        }
    }
}
