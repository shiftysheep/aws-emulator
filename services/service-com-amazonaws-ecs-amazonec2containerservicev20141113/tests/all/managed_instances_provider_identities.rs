// SPDX-License-Identifier: CC0-1.0

//! The two IDENTITIES a Managed Instances capacity provider has to name, driven end to end
//! over the shared wire harness in [`crate::ecs_wire`].
//!
//! THE RULE UNDER TEST: a Managed Instances provider is the capacity Amazon ECS launches and
//! manages Amazon EC2 instances as, so the configuration has to name both identities that
//! capacity needs — the infrastructure role Amazon ECS manages the instances AS
//! (`CreateManagedInstancesProviderConfiguration$infrastructureRoleArn`, "the Amazon Resource
//! Name (ARN) of the infrastructure role that Amazon ECS uses to manage instances on your
//! behalf") and the instance profile it APPLIES to each instance
//! (`InstanceLaunchTemplate$ec2InstanceProfileArn`, "the Amazon Resource Name (ARN) of the
//! instance profile that Amazon ECS applies to Amazon ECS Managed Instances") — and a member
//! that names NOTHING states one no more than a member the request leaves out does. Each is
//! refused with the error class and the fixed sentence Amazon ECS publishes for it, which are
//! the SERVICE's own semantic refusals rather than the clause the framework's shape walk would
//! render from the member alone: the profile as `ClientException`, the infrastructure role as
//! `InvalidParameterException` (both HTTP 400, `smithy_query(query="operation",
//! operation="CreateCapacityProvider")`). No provider is created by any of them.
//!
//! The rows span what the rule generalises over: WHICH identity is unstated (the
//! configuration's own role, the launch template's profile), HOW it is unstated (the member
//! left out, an empty string, a value spelling nothing but whitespace) and WHERE it sits (the
//! configuration itself, the template nested inside it). The configuration every row starts
//! from is the shared valid one ([`crate::capacity_providers::managed_instances`]), so a row
//! differs from an accepted create in exactly the member it is about.

use serde_json::{json, Value};

use crate::capacity_providers::managed_instances;
use crate::ecs_wire::{create_cluster, list, ok, refusal, service};

/// The cluster every provider below is scoped to: "Managed instances capacity providers are
/// cluster-scoped", so each create names one.
const CLUSTER: &str = "miidentities";

/// The error class Amazon ECS answers a request it will not serve at all with.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The error class it answers one bad parameter with.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The sentence a configuration whose launch template states no instance profile earns —
/// fixed text carrying nothing of the request.
const PROFILE_REQUIRED: &str = "Managed Instances capacity provider must specify an instance \
                                profile.";

/// The sentence a configuration stating no infrastructure role earns — fixed text naming the
/// member in its own spelling and carrying nothing of the request.
const ROLE_REQUIRED: &str = "Empty infrastructureRoleArn. Please provide valid input for \
                             Managed Instances Provider";

/// One row: how the configuration leaves an identity unstated, and the refusal that earns.
struct Row {
    case: &'static str,
    provider_name: &'static str,
    /// The configuration the create sends, built from the valid one.
    configuration: fn() -> Value,
    /// The error class and the sentence the refusal carries.
    answered: (&'static str, &'static str),
}

/// The valid configuration with its launch template's `ec2InstanceProfileArn` replaced by
/// `stated`, or removed when the row states nothing at all.
fn with_profile(stated: Option<&str>) -> Value {
    let mut configuration = managed_instances();
    match stated {
        Some(value) => configuration["instanceLaunchTemplate"]["ec2InstanceProfileArn"] = json!(value),
        None => {
            configuration["instanceLaunchTemplate"]
                .as_object_mut()
                .expect("the launch template is an object")
                .remove("ec2InstanceProfileArn");
        }
    }
    configuration
}

/// The same for the configuration's own `infrastructureRoleArn`.
fn with_role(stated: Option<&str>) -> Value {
    let mut configuration = managed_instances();
    match stated {
        Some(value) => configuration["infrastructureRoleArn"] = json!(value),
        None => {
            configuration
                .as_object_mut()
                .expect("the configuration is an object")
                .remove("infrastructureRoleArn");
        }
    }
    configuration
}

/// RULE: see the module docs — a Managed Instances provider that states neither identity is
/// refused with Amazon ECS's own class and sentence for the one it left unstated, and creates
/// no provider.
#[tokio::test]
async fn a_provider_that_states_no_identity_is_refused_and_creates_nothing() {
    let rows = [
        Row {
            case: "a launch template that leaves the instance profile out",
            provider_name: "minoprofile",
            configuration: || with_profile(None),
            answered: (CLIENT_EXCEPTION, PROFILE_REQUIRED),
        },
        Row {
            case: "an instance profile present but empty",
            provider_name: "miemptyprofile",
            configuration: || with_profile(Some("")),
            answered: (CLIENT_EXCEPTION, PROFILE_REQUIRED),
        },
        Row {
            case: "an instance profile spelling nothing but whitespace",
            provider_name: "miblankprofile",
            configuration: || with_profile(Some("   ")),
            answered: (CLIENT_EXCEPTION, PROFILE_REQUIRED),
        },
        Row {
            case: "a configuration that leaves the infrastructure role out",
            provider_name: "minorole",
            configuration: || with_role(None),
            answered: (INVALID_PARAMETER_EXCEPTION, ROLE_REQUIRED),
        },
        Row {
            case: "an infrastructure role present but empty",
            provider_name: "miemptyrole",
            configuration: || with_role(Some("")),
            answered: (INVALID_PARAMETER_EXCEPTION, ROLE_REQUIRED),
        },
        Row {
            case: "an infrastructure role spelling nothing but whitespace",
            provider_name: "miblankrole",
            configuration: || with_role(Some("  \t ")),
            answered: (INVALID_PARAMETER_EXCEPTION, ROLE_REQUIRED),
        },
    ];

    let router = service();
    create_cluster(&router, CLUSTER, "setup").await;

    for row in rows {
        let (code, message) = refusal(
            &router,
            "CreateCapacityProvider",
            json!({
                "name": row.provider_name,
                "cluster": CLUSTER,
                "managedInstancesProvider": (row.configuration)(),
            }),
            row.case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            row.answered,
            "case {:?}: expected Amazon ECS's own class and sentence, got {code:?} with \
             {message:?}",
            row.case
        );

        // Nothing was created: the name the refused create asked for describes no provider,
        // and the read reports that name as one failure instead.
        let described = ok(
            &router,
            "DescribeCapacityProviders",
            json!({ "capacityProviders": [row.provider_name] }),
            row.case,
        )
        .await;
        assert!(
            list(&described, "capacityProviders", row.case).is_empty(),
            "case {:?}: a refused create must leave no provider, got {described}",
            row.case
        );
        assert_eq!(
            list(&described, "failures", row.case).len(),
            1,
            "case {:?}: expected the name reported as one failure, got {described}",
            row.case
        );
    }

    // The control: the SAME configuration with both identities stated is served, and the
    // provider it creates reports them back — so the rows above were refused for the member
    // each is about and not for the shape of the request they all share.
    let case = "both identities stated";
    let created = ok(
        &router,
        "CreateCapacityProvider",
        json!({
            "name": "miidentified",
            "cluster": CLUSTER,
            "managedInstancesProvider": managed_instances(),
        }),
        case,
    )
    .await;
    let stated = managed_instances();
    assert_eq!(
        created["capacityProvider"]["managedInstancesProvider"]["infrastructureRoleArn"],
        stated["infrastructureRoleArn"],
        "case {case:?}: expected the provider to carry the infrastructure role it was created \
         with, got {created}"
    );
    assert_eq!(
        created["capacityProvider"]["managedInstancesProvider"]["instanceLaunchTemplate"]
            ["ec2InstanceProfileArn"],
        stated["instanceLaunchTemplate"]["ec2InstanceProfileArn"],
        "case {case:?}: expected the provider to carry the instance profile it was created \
         with, got {created}"
    );
}
