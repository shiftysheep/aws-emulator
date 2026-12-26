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

use serde_json::json;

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
    create_cluster(&router, CLUSTER, case).await;
    iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", HELD_ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": ECS_PRINCIPAL },
                        "Action": "sts:AssumeRole",
                    }],
                })
                .to_string(),
            ),
        ],
        case,
    )
    .await;
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            // "To configure a volume at launch time, use this task definition revision and
            // specify a `volumeConfigurations` object when calling the `CreateService`,
            // `UpdateService` ... APIs" (`Volume$configuredAtLaunch`).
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
