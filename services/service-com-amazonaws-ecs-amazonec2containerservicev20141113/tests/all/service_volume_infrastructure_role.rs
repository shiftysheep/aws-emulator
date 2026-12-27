// SPDX-License-Identifier: CC0-1.0

//! The INFRASTRUCTURE ROLE a service-managed Amazon EBS volume configuration names, driven end
//! to end over the real wire path (an `awsJson1_1` request through the multi-service router
//! into the mounted service), so what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: `ServiceManagedEBSVolumeConfiguration$roleArn` is "the ARN of the IAM
//! role that Amazon ECS assumes to create and manage the Amazon EBS volume" — Amazon ECS has to
//! ACT AS that role to create one volume per task of the service, so the reference is resolved
//! against the account's own IAM records while the call that configures it is answered. A role
//! the account holds no record of names nothing Amazon ECS could create the volume as: the call
//! is refused HTTP 400 `InvalidParameterException` naming that role, and the service is left
//! exactly as it was — rather than accepted and failed later, at a volume attachment no caller
//! is there to be told about. A role the account DOES hold is accepted and the configuration is
//! stored.
//!
//! The rows span what the rule generalises over: the call that configures the volume (the
//! create and the update, the two operations that carry a `ServiceVolumeConfiguration`), and
//! whether the role the configuration names is one this account's IAM holds. The role is made
//! the way a client makes it, through IAM's own API against the same shared engine.
//!
//! The refusal's WORDING is a requirement of its own: Amazon ECS states both the role it could
//! not act as and the remedy — the trust relationship that role needs with Amazon ECS — so the
//! second test here asserts the whole sentence, over both calls and over the forms a role ARN
//! takes, since the ARN is the only part of it the request supplies.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, iam, list, ok, refusal, string, ACCOUNT, SIGNED_REGION};
use crate::mutating_request_authorization::emulator;

/// The cluster the service below lives in.
const CLUSTER: &str = "ebsrole";

/// The service every row configures.
const SERVICE: &str = "ebsrolesvc";

/// The task-definition family it runs, declaring the volume the launch configures.
const FAMILY: &str = "ebsroleapp";

/// The volume the revision declares `configuredAtLaunch` and the configuration names.
const VOLUME: &str = "data";

/// The role this account HOLDS, which Amazon ECS can act as.
const HELD_ROLE: &str = "ecsEbsInfrastructureRole";

/// A role this account holds no record of at all.
const UNHELD_ROLE: &str = "ecsEbsAbsentRole";

/// The error class a bad parameter earns.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The service principal Amazon ECS manages a resource of the account as, which the
/// infrastructure role's trust policy admits.
const ECS_PRINCIPAL: &str = "ecs.amazonaws.com";

/// The ARN of an IAM role of this account, as that service mints one.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// The ARN of a service of [`CLUSTER`], as this service mints one.
fn service_arn() -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:service/{CLUSTER}/{SERVICE}")
}

/// The `volumeConfigurations` a call carries, naming `role` as the role Amazon ECS creates and
/// manages the volume as.
fn volume_configurations(role: &str) -> serde_json::Value {
    json!([{
        "name": VOLUME,
        "managedEBSVolume": { "roleArn": role, "sizeInGiB": 10 },
    }])
}

/// The fixed text Amazon ECS opens the refusal of an infrastructure role it cannot act as
/// with — established for this refusal class — up to and including the quote the role it names
/// is opened with.
const UNABLE_TO_ASSUME_HEAD: &str =
    "ECS was unable to assume the configured ECS Infrastructure Role '";

/// The WHOLE sentence Amazon ECS words that refusal with, about the role the request named: the
/// fixed text it opens with, that role quoted inside it, and the remedy clause it closes with —
/// the trust relationship the role that was passed has to have with Amazon ECS, which is the
/// one thing the caller can act on. RECORDED wording; the role's ARN is its only variable part.
fn unable_to_assume_sentence(role_arn: &str) -> String {
    format!(
        "{UNABLE_TO_ASSUME_HEAD}{role_arn}'. Please verify that the role being passed has the \
         proper trust relationship with Amazon ECS."
    )
}

/// The trust document the role this account HOLDS carries, admitting the principal Amazon ECS
/// manages a resource of the account as.
fn ecs_trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ECS_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// What every row of this suite configures a volume on: the cluster, the infrastructure role
/// this account's IAM HOLDS, and the revision declaring the volume a configuration names
/// ("To configure a volume at launch time, use this task definition revision and specify a
/// `volumeConfigurations` object when calling the `CreateService`, `UpdateService` ... APIs" —
/// `Volume$configuredAtLaunch`).
async fn cluster_role_and_revision(router: &MultiServiceRouter, case: &str) {
    create_cluster(router, CLUSTER, case).await;
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", HELD_ROLE.to_string()),
            ("AssumeRolePolicyDocument", ecs_trust_policy()),
        ],
        case,
    )
    .await;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "volumes": [{ "name": VOLUME, "configuredAtLaunch": true }],
            "containerDefinitions": [{
                "name": "web",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
                "mountPoints": [{ "sourceVolume": VOLUME, "containerPath": "/data" }],
            }],
        }),
        case,
    )
    .await;
}

/// Assert that `message` is the refusal Amazon ECS words for an infrastructure role it cannot
/// act as, about the role the REQUEST named: its established fixed text, and the role's own ARN
/// quoted inside it. The sentence's wording beyond that is not asserted here — this pins what
/// the refusal is ABOUT, which is what a client branches on.
fn names_the_unassumable_role(message: &str, role: &str, case: &str) {
    assert!(
        message.starts_with(UNABLE_TO_ASSUME_HEAD),
        "case {case:?}: expected the refusal to open with {UNABLE_TO_ASSUME_HEAD:?}, got \
         {message:?}"
    );
    assert!(
        message.contains(&format!("'{role}'")),
        "case {case:?}: expected the refusal to name the role the configuration asked for \
         ({role}), got {message:?}"
    );
}

/// The `volumeConfigurations` the PRIMARY deployment of a reported service carries — where a
/// service reports the configuration its current rollout runs with.
fn deployed_configurations(service: &serde_json::Value) -> &serde_json::Value {
    &service["deployments"][0]["volumeConfigurations"]
}

/// RULE: see the module docs — a call configuring a service-managed Amazon EBS volume with a
/// role the account does not hold is refused and changes nothing, and the same call naming a
/// role it does hold is served.
#[tokio::test]
async fn a_volume_configuration_resolves_its_role_against_the_accounts_own_records() {
    let case = "the account's own records";
    let router = emulator();
    cluster_role_and_revision(&router, case).await;

    // The CREATE: a role the account holds no record of names nothing Amazon ECS could create
    // the volume as, so the service is not created at all.
    let case = "a create naming a role IAM does not hold";
    let (code, message) = refusal(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "volumeConfigurations": volume_configurations(&role_arn(UNHELD_ROLE)),
        }),
        case,
    )
    .await;
    assert_eq!(
        code, INVALID_PARAMETER_EXCEPTION,
        "case {case:?}: expected the modelled class of a bad parameter, got {code:?} with \
         {message:?}"
    );
    names_the_unassumable_role(&message, &role_arn(UNHELD_ROLE), case);
    let listed = ok(&router, "ListServices", json!({ "cluster": CLUSTER }), case).await;
    assert!(
        list(&listed, "serviceArns", case).is_empty(),
        "case {case:?}: a refused create must leave no service, got {listed}"
    );

    // The same create naming a role the account HOLDS is served, and the stored service carries
    // the configuration it was created with.
    let case = "a create naming a role IAM holds";
    let created = ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "volumeConfigurations": volume_configurations(&role_arn(HELD_ROLE)),
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&created["service"], "serviceArn", case),
        service_arn(),
        "case {case:?}: expected the service the create named, got {created}"
    );
    assert_eq!(
        deployed_configurations(&created["service"]),
        &volume_configurations(&role_arn(HELD_ROLE)),
        "case {case:?}: expected the stored configuration to carry the role it was created \
         with, got {created}"
    );

    // The UPDATE is held to the same rule, and a refused update leaves the service exactly as
    // it was: the configuration it already carries is the one a read reports back.
    let case = "an update naming a role IAM does not hold";
    let (code, message) = refusal(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "volumeConfigurations": volume_configurations(&role_arn(UNHELD_ROLE)),
        }),
        case,
    )
    .await;
    assert_eq!(
        code, INVALID_PARAMETER_EXCEPTION,
        "case {case:?}: expected the modelled class of a bad parameter, got {code:?} with \
         {message:?}"
    );
    names_the_unassumable_role(&message, &role_arn(UNHELD_ROLE), case);
    let described = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [SERVICE] }),
        case,
    )
    .await;
    let services = list(&described, "services", case);
    assert_eq!(
        services.first().map(deployed_configurations),
        Some(&volume_configurations(&role_arn(HELD_ROLE))),
        "case {case:?}: a refused update must leave the configuration as it was, got {described}"
    );

    // And an update naming a role the account holds is served.
    let case = "an update naming a role IAM holds";
    let updated = ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "volumeConfigurations": volume_configurations(&role_arn(HELD_ROLE)),
        }),
        case,
    )
    .await;
    assert_eq!(
        deployed_configurations(&updated["service"]),
        &volume_configurations(&role_arn(HELD_ROLE)),
        "case {case:?}: expected the updated service to carry the configuration, got {updated}"
    );
}

/// The role ARNs the rows below configure the volume with, none of them a role this account's
/// IAM holds: one sentence has to come back for every one of them, differing only in the ARN it
/// quotes.
///
/// They span the forms an IAM role ARN takes — a bare role name, a role under a path
/// (`com.amazonaws.iam#pathType`, a `/`-delimited path the ARN carries before the name), a role
/// of ANOTHER account, a name at the longest IAM admits (`com.amazonaws.iam#roleNameType`,
/// length 1-64) and one using the punctuation that type's pattern admits
/// (`^[\w+=,.@-]+$`) — because the ARN is echoed, so a row that changes its shape or its length
/// is what would catch a message assembled from anything but the request's own value.
fn unheld_role_arns() -> Vec<(&'static str, String)> {
    vec![
        ("a bare role name", role_arn(UNHELD_ROLE)),
        (
            "a role under an IAM path",
            format!("arn:aws:iam::{ACCOUNT}:role/ecs/infrastructure/{UNHELD_ROLE}"),
        ),
        (
            "a role of another account",
            "arn:aws:iam::210987654321:role/ecsEbsAbsentRole".to_string(),
        ),
        (
            "a role name at the longest IAM admits",
            role_arn(&"e".repeat(64)),
        ),
        (
            "a role name using the punctuation IAM admits",
            role_arn("ecs+ebs=role,v1.0@infra-2"),
        ),
    ]
}

/// RULE: a call that configures a service-managed Amazon EBS volume with an infrastructure role
/// Amazon ECS cannot act as is refused `InvalidParameterException` carrying the WHOLE sentence
/// Amazon ECS words that refusal with — its fixed opening text, the role the request named
/// quoted inside it, and the remedy clause naming the trust relationship that role needs with
/// Amazon ECS — whichever call carried the configuration and whatever ARN it named.
///
/// The rows span the two operations that carry a `ServiceVolumeConfiguration` and the ARN forms
/// of [`unheld_role_arns`]; the sentence is asserted whole, since a client that displays or
/// matches the refusal loses the only part that states the cause when its second sentence is
/// dropped.
#[tokio::test]
async fn an_unassumable_infrastructure_role_is_refused_with_the_whole_sentence() {
    let case = "the refusal's wording";
    let router = emulator();
    cluster_role_and_revision(&router, case).await;
    // The service the update rows address, created with the role this account holds.
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "volumeConfigurations": volume_configurations(&role_arn(HELD_ROLE)),
        }),
        case,
    )
    .await;

    for (index, (form, role)) in unheld_role_arns().into_iter().enumerate() {
        for operation in ["CreateService", "UpdateService"] {
            let case = format!("{operation} with {form}");
            let request = if operation == "CreateService" {
                json!({
                    "cluster": CLUSTER,
                    "serviceName": format!("{SERVICE}{index}"),
                    "taskDefinition": FAMILY,
                    "desiredCount": 0,
                    "volumeConfigurations": volume_configurations(&role),
                })
            } else {
                json!({
                    "cluster": CLUSTER,
                    "service": SERVICE,
                    "volumeConfigurations": volume_configurations(&role),
                })
            };
            let (code, message) = refusal(&router, operation, request, &case).await;
            assert_eq!(
                code, INVALID_PARAMETER_EXCEPTION,
                "case {case:?}: expected the modelled class of a bad parameter, got {code:?} \
                 with {message:?}"
            );
            assert_eq!(
                message,
                unable_to_assume_sentence(&role),
                "case {case:?}: expected the whole refusal Amazon ECS words for a role it \
                 cannot act as, got {message:?}"
            );
        }
    }
}
