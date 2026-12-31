// SPDX-License-Identifier: CC0-1.0

//! The COMPUTE a Lambda capacity provider manages, end to end over HTTP, with Amazon EC2 — the
//! service that owns instances, volumes and network interfaces — mounted beside Lambda on the
//! same engine.
//!
//! RULE 1: a capacity provider "manages compute resources for Lambda Event Functions", so
//! creating one LAUNCHES a managed Amazon EC2 instance in the subnet its `VpcConfig` names, of a
//! type its `InstanceRequirements` admit, and the tags its `PropagateTags` propagates land on
//! that instance, on the Amazon EBS volumes the launch creates and on its network interfaces —
//! which is what `PropagateTags$Mode` `Explicit` means ("propagate the tags specified in
//! `ExplicitTags` to managed resources"). A provider whose mode is `None`, or that configures no
//! propagation at all, propagates nothing.
//!
//! RULE 2: both members of `CapacityProviderVpcConfig` name resources of another service, so
//! every id is resolved against Amazon EC2 before anything is persisted: a create naming a subnet
//! the account does not have is refused `InvalidParameterValueException` (HTTP 400) with nothing
//! stored and no instance launched.
//!
//! RULE 3: those machines ARE the provider's capacity, so deleting the provider releases them —
//! `DescribeInstances` reports them `terminated` when the delete answers, rather than running for
//! a provider the account no longer holds, and they occupy the caller's subnet no longer (the
//! teardown that follows is `tests/all/capacity_provider_network_teardown.rs`).
//!
//! Every VPC and subnet below is minted by Amazon EC2 ITSELF through its own
//! `CreateVpc`/`CreateSubnet`/`CreateSecurityGroup`, and every instance, volume and interface is
//! read back through that service's own describes, so no id here is one this suite made up.
//!
//! Sources: `smithy_query(query="closure", operation="CreateCapacityProvider")` for every member
//! a row sends and the errors asserted, and
//! `smithy_query(query="shape", shape="InstanceRequirements,PropagateTags,\
//! CapacityProviderVpcConfig")` for the members' own documentation quoted above.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{json_call, Answer, ACCOUNT, REGION};
use crate::vpc_attachment_interfaces::{emulator, network, Emulator, Network};

/// Where the capacity-provider operations are bound
/// (`smithy_query(query="operation", operation="CreateCapacityProvider")`:
/// `POST /2025-11-30/capacity-providers`).
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN, satisfying the model's own pattern. No IAM
/// is mounted here, so nothing is known about the role and the create is not refused for it
/// (`crate::state::capacity_provider::operator_role_is_unassumable` states that reading).
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The modelled 400 a create whose VPC configuration cannot be resolved earns.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The service principal the instances a capacity provider launches name as their operator
/// (`crate::state::capacity_provider::instances::MANAGED_INSTANCE_OPERATOR_PRINCIPAL`).
const OPERATOR_PRINCIPAL: &str =
    service_com_amazonaws_lambda_awsgirapiservice::state::capacity_provider::instances::MANAGED_INSTANCE_OPERATOR_PRINCIPAL;

/// The sentence Lambda refuses a placement naming the subnet `subnet_id` with: its own relay of
/// EC2's answer about that id (`crate::state::vpc_references::relayed_ec2_refusal` states the
/// wording, and EC2's `InvalidSubnetID.NotFound` the sentence inside it).
fn subnets_invalid_message(subnet_id: &str) -> String {
    format!(
        "Error occurred while DescribeSubnets. EC2 Error Code: InvalidSubnetID.NotFound. EC2 \
         Error Message: The subnet ID '{subnet_id}' does not exist"
    )
}

/// `CreateCapacityProvider` with the body `body`.
async fn create_provider(router: &MultiServiceRouter, body: &Value) -> Answer {
    json_call(router, "POST", CAPACITY_PROVIDERS_URI, body).await
}

/// `GetCapacityProvider` on the provider `reference` names.
async fn get_provider(router: &MultiServiceRouter, reference: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{CAPACITY_PROVIDERS_URI}/{reference}"),
        &Value::Null,
    )
    .await
}

/// `DeleteCapacityProvider` on the provider `reference` names.
async fn delete_provider(router: &MultiServiceRouter, reference: &str) -> Answer {
    json_call(
        router,
        "DELETE",
        &format!("{CAPACITY_PROVIDERS_URI}/{reference}"),
        &Value::Null,
    )
    .await
}

/// The `message` of a wire error, under either casing the JSON envelope uses.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// The body of a request creating a provider of `name` in `network`, carrying `requirements` and
/// `propagate_tags` as the row states them.
fn create_body(
    name: &str,
    network: &Network,
    subnets: usize,
    requirements: Option<Value>,
    propagate_tags: Option<Value>,
) -> Value {
    let mut body = json!({
        "CapacityProviderName": name,
        "VpcConfig": {
            "SubnetIds": network.subnet_ids[..subnets].to_vec(),
            "SecurityGroupIds": [network.group_id.clone()],
        },
        "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
    });
    if let Some(requirements) = requirements {
        body["InstanceRequirements"] = requirements;
    }
    if let Some(propagate_tags) = propagate_tags {
        body["PropagateTags"] = propagate_tags;
    }
    body
}

/// Every instance Amazon EC2 holds in the subnet `subnet_id`, read through its own
/// `DescribeInstances`.
///
/// `pub(crate)` because the suite over tearing that network down
/// (`tests/all/capacity_provider_network_teardown.rs`) asks the same question of the same
/// service, rather than keeping a second copy of this read.
pub(crate) async fn instances_in(
    ec2: &aws_sdk_ec2::Client,
    case: &str,
    subnet_id: &str,
) -> Vec<aws_sdk_ec2::types::Instance> {
    let described = ec2
        .describe_instances()
        .filters(
            aws_sdk_ec2::types::Filter::builder()
                .name("subnet-id")
                .values(subnet_id)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's instances: {error:?}")
        });
    described
        .reservations()
        .iter()
        .flat_map(|reservation| reservation.instances())
        .cloned()
        .collect()
}

/// The tags of one EC2 resource, as a key-ordered map.
fn tags_of(tags: &[aws_sdk_ec2::types::Tag]) -> BTreeMap<String, String> {
    tags.iter()
        .filter_map(|tag| Some((tag.key()?.to_string(), tag.value()?.to_string())))
        .collect()
}

/// The tags of every Amazon EBS volume Amazon EC2 holds for the instance `instance_id`, one entry
/// per volume.
async fn volume_tags(
    ec2: &aws_sdk_ec2::Client,
    case: &str,
    instance_id: &str,
) -> Vec<BTreeMap<String, String>> {
    let described = ec2
        .describe_volumes()
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's volumes: {error:?}")
        });
    described
        .volumes()
        .iter()
        .filter(|volume| {
            volume
                .attachments()
                .iter()
                .any(|attachment| attachment.instance_id() == Some(instance_id))
        })
        .map(|volume| tags_of(volume.tags()))
        .collect()
}

/// The tags of every network interface Amazon EC2 holds for the instance `instance_id`.
async fn interface_tags(
    ec2: &aws_sdk_ec2::Client,
    case: &str,
    instance_id: &str,
) -> Vec<BTreeMap<String, String>> {
    let described = ec2
        .describe_network_interfaces()
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's interfaces: {error:?}")
        });
    described
        .network_interfaces()
        .iter()
        .filter(|interface| {
            interface
                .attachment()
                .and_then(|attachment| attachment.instance_id())
                == Some(instance_id)
        })
        .map(|interface| tags_of(interface.tag_set()))
        .collect()
}

/// One row of the launch table: its name, the instance requirements the create states, the tag
/// propagation it states, how many of the network's subnets it names, and the tags that must land
/// on the instance, its volumes and its interfaces.
type LaunchRow = (
    &'static str,
    Option<Value>,
    Option<Value>,
    usize,
    BTreeMap<String, String>,
);

/// The rows, differing along what the rule generalises over: the architecture in force, how the
/// allowed instance types are named (not at all, exactly, or by the documented family wildcard),
/// whether a type is excluded, how many subnets the placement names, and which propagation mode
/// the provider carries.
fn launch_rows() -> Vec<LaunchRow> {
    let tags = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    };
    vec![
        (
            "no instance requirements and no propagation at all",
            None,
            None,
            1,
            BTreeMap::new(),
        ),
        (
            "the explicit mode naming one tag",
            Some(json!({ "Architectures": ["x86_64"] })),
            Some(json!({ "Mode": "Explicit", "ExplicitTags": { "team": "payments" } })),
            1,
            tags(&[("team", "payments")]),
        ),
        (
            "an allowed instance type named exactly, with two tags propagated",
            Some(json!({
                "Architectures": ["x86_64"],
                "AllowedInstanceTypes": ["m6i.large"],
            })),
            Some(json!({
                "Mode": "Explicit",
                "ExplicitTags": { "team": "payments", "stage": "prod" },
            })),
            1,
            tags(&[("stage", "prod"), ("team", "payments")]),
        ),
        (
            "an allowed instance family by wildcard on the other architecture",
            Some(json!({
                "Architectures": ["arm64"],
                "AllowedInstanceTypes": ["c7g.*"],
            })),
            Some(json!({ "Mode": "Explicit", "ExplicitTags": { "fleet": "graviton" } })),
            2,
            tags(&[("fleet", "graviton")]),
        ),
        (
            "an allowed family with its first size excluded",
            Some(json!({
                "Architectures": ["x86_64"],
                "AllowedInstanceTypes": ["m6i.*"],
                "ExcludedInstanceTypes": ["m6i.large"],
            })),
            Some(json!({ "Mode": "Explicit", "ExplicitTags": { "fleet": "general" } })),
            1,
            tags(&[("fleet", "general")]),
        ),
        (
            "the mode that disables propagation, with tags named",
            Some(json!({ "Architectures": ["x86_64"] })),
            Some(json!({ "Mode": "None", "ExplicitTags": { "team": "payments" } })),
            3,
            BTreeMap::new(),
        ),
    ]
}

/// RULE 1: creating a provider launches a managed instance in its own subnet, and the tags it
/// propagates land on that instance, on the volumes the launch creates and on its interfaces.
#[tokio::test]
async fn a_capacity_provider_launches_a_managed_instance_carrying_its_propagated_tags() {
    let Emulator { router, ec2, .. } = emulator();
    for (index, (case, requirements, propagate_tags, subnets, expected)) in
        launch_rows().into_iter().enumerate()
    {
        let prefix = u8::try_from(index + 20).expect("the row count fits a CIDR octet");
        let net = network(&ec2, case, prefix, 3).await;
        let name = format!("compute-{index}");
        let created = create_provider(
            &router,
            &create_body(&name, &net, subnets, requirements.clone(), propagate_tags),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: expected HTTP 202 from CreateCapacityProvider, got {} ({})",
            created.status,
            String::from_utf8_lossy(&created.body)
        );

        // The provider's compute is in the FIRST subnet it named, and it is exactly one machine:
        // the baseline a provider stands up.
        let launched = instances_in(&ec2, case, &net.subnet_ids[0]).await;
        assert_eq!(
            launched.len(),
            1,
            "case {case:?}: expected one managed instance in {}, got {launched:?}",
            net.subnet_ids[0]
        );
        let instance = &launched[0];
        let instance_id = instance
            .instance_id()
            .unwrap_or_else(|| panic!("case {case:?}: EC2 reports an id for the instance"))
            .to_string();

        // It is a machine Lambda manages, which is what `OperatorResponse` reports, and it is of
        // a type the requirements admit.
        let operator = instance
            .operator()
            .unwrap_or_else(|| panic!("case {case:?}: a managed instance names its operator"));
        assert_eq!(
            (operator.managed(), operator.principal()),
            (Some(true), Some(OPERATOR_PRINCIPAL)),
            "case {case:?}: expected the instance to be managed by {OPERATOR_PRINCIPAL}, got \
             {operator:?}"
        );
        let instance_type = instance
            .instance_type()
            .map(|instance_type| instance_type.as_str().to_string())
            .unwrap_or_else(|| panic!("case {case:?}: EC2 reports the instance's type"));
        if let Some(allowed) = requirements
            .as_ref()
            .and_then(|requirements| requirements.get("AllowedInstanceTypes"))
            .and_then(Value::as_array)
        {
            let family = instance_type
                .split('.')
                .next()
                .expect("an instance type names a family");
            assert!(
                allowed.iter().any(|entry| {
                    let entry = entry.as_str().unwrap_or_default();
                    entry == instance_type || entry == format!("{family}.*")
                }),
                "case {case:?}: expected a type the allowed set {allowed:?} names, got \
                 {instance_type}"
            );
        }
        if let Some(excluded) = requirements
            .as_ref()
            .and_then(|requirements| requirements.get("ExcludedInstanceTypes"))
            .and_then(Value::as_array)
        {
            assert!(
                !excluded
                    .iter()
                    .any(|entry| entry.as_str() == Some(instance_type.as_str())),
                "case {case:?}: expected a type the excluded set {excluded:?} does not name, got \
                 {instance_type}"
            );
        }

        // And the three resources the launch created carry exactly the tags the provider
        // propagates — the instance, its volumes and its interfaces.
        assert_eq!(
            tags_of(instance.tags()),
            expected,
            "case {case:?}: expected the instance to carry {expected:?}"
        );
        let volumes = volume_tags(&ec2, case, &instance_id).await;
        assert!(
            !volumes.is_empty(),
            "case {case:?}: expected the launch to create at least one volume for {instance_id}"
        );
        for (at, carried) in volumes.iter().enumerate() {
            assert_eq!(
                carried, &expected,
                "case {case:?}: expected volume {at} of {instance_id} to carry {expected:?}"
            );
        }
        let interfaces = interface_tags(&ec2, case, &instance_id).await;
        assert!(
            !interfaces.is_empty(),
            "case {case:?}: expected the launch to create an interface for {instance_id}"
        );
        for (at, carried) in interfaces.iter().enumerate() {
            assert_eq!(
                carried, &expected,
                "case {case:?}: expected interface {at} of {instance_id} to carry {expected:?}"
            );
        }
    }
}

/// RULE 2: every subnet a create names is resolved against Amazon EC2 first, so one the account
/// does not have is refused with nothing stored and no machine launched.
#[tokio::test]
async fn a_create_naming_a_subnet_the_account_does_not_have_is_refused() {
    let case = "the network behind the refusal table";
    let Emulator { router, ec2, .. } = emulator();
    let net = network(&ec2, case, 40, 2).await;

    // A subnet of the account that is then DELETED through EC2's own API: the id was real and
    // names nothing now, which is the state a client reaches by tearing a subnet down.
    let deleted = net.subnet_ids[1].clone();
    ec2.delete_subnet()
        .subnet_id(&deleted)
        .send()
        .await
        .unwrap_or_else(|error| panic!("setup: EC2 must delete the spare subnet: {error:?}"));

    // (case, the subnets the create names, the offending id the refusal names) — each inside
    // `SubnetId`'s own printed form, so every row reaches the handler rather than the request
    // boundary, and the offending id is the FIRST one of the list the account does not have,
    // which is the one an EC2 describe refuses on.
    let rows: Vec<(&str, Vec<String>, String)> = vec![
        (
            "a subnet the account deleted",
            vec![deleted.clone()],
            deleted.clone(),
        ),
        (
            "a long-form id the account never held",
            vec!["subnet-00000000000000001".to_string()],
            "subnet-00000000000000001".to_string(),
        ),
        (
            "a short-form id the account never held",
            vec!["subnet-10000000".to_string()],
            "subnet-10000000".to_string(),
        ),
        (
            "a live subnet beside a deleted one",
            vec![net.subnet_ids[0].clone(), deleted.clone()],
            deleted.clone(),
        ),
        (
            "a deleted subnet beside a live one",
            vec![deleted.clone(), net.subnet_ids[0].clone()],
            deleted.clone(),
        ),
        (
            "two ids the account holds neither of: the first one is the one EC2 refuses on",
            vec![
                "subnet-00000000000000002".to_string(),
                "subnet-00000000000000003".to_string(),
            ],
            "subnet-00000000000000002".to_string(),
        ),
    ];
    for (index, (case, subnet_ids, offending)) in rows.into_iter().enumerate() {
        let name = format!("refused-{index}");
        let answered = create_provider(
            &router,
            &json!({
                "CapacityProviderName": name,
                "VpcConfig": {
                    "SubnetIds": subnet_ids,
                    "SecurityGroupIds": [net.group_id.clone()],
                },
                "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
            }),
        )
        .await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (400, INVALID_PARAMETER.to_string()),
            "case {case:?}: expected HTTP 400 {INVALID_PARAMETER}, got {} ({})",
            answered.status,
            message(&answered)
        );
        // And the sentence is Lambda's relay of EC2's own answer about the offending id: fixed
        // text around the read Lambda made, the code EC2 answered and EC2's own sentence.
        assert_eq!(
            message(&answered),
            subnets_invalid_message(&offending),
            "case {case:?}: expected the relayed refusal naming {offending}"
        );
        // Nothing was persisted: the provider does not exist, and the live subnet holds no
        // machine the refused create left behind.
        let read = get_provider(&router, &name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: expected the refused provider not to exist, got {} ({})",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let launched = instances_in(&ec2, case, &net.subnet_ids[0]).await;
        assert!(
            launched.is_empty(),
            "case {case:?}: expected a refused create to launch nothing, got {launched:?}"
        );
    }

    // The control: the same create in the subnet the account still holds is served, and the
    // machine is there.
    let served = create_provider(
        &router,
        &create_body("served", &net, 1, None, None),
    )
    .await;
    assert_eq!(
        served.status,
        202,
        "case \"a live subnet\": expected HTTP 202, got {} ({})",
        served.status,
        message(&served)
    );
    assert_eq!(
        instances_in(&ec2, "a live subnet", &net.subnet_ids[0])
            .await
            .len(),
        1,
        "case \"a live subnet\": expected the served create to launch one machine"
    );
}

/// RULE 3: the machines a provider holds go with it, so deleting the provider releases them, and
/// the release is complete when the delete answers.
#[tokio::test]
async fn deleting_a_provider_releases_the_machines_it_held() {
    let case = "a provider holding one machine";
    let Emulator { router, ec2, .. } = emulator();
    let net = network(&ec2, case, 60, 1).await;
    let created = create_provider(
        &router,
        &create_body("released", &net, 1, None, None),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "case {case:?}: expected HTTP 202, got {} ({})",
        created.status,
        message(&created)
    );
    let arn = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:released");
    assert_eq!(
        created
            .json()
            .get("CapacityProvider")
            .and_then(|provider| provider.get("CapacityProviderArn"))
            .and_then(Value::as_str),
        Some(arn.as_str()),
        "case {case:?}: expected the provider's own ARN, got {}",
        String::from_utf8_lossy(&created.body)
    );
    let held = instances_in(&ec2, case, &net.subnet_ids[0]).await;
    assert_eq!(
        held.len(),
        1,
        "case {case:?}: expected one machine before the delete, got {held:?}"
    );
    let held_id = held[0]
        .instance_id()
        .unwrap_or_else(|| panic!("case {case:?}: EC2 reports an id for the machine"))
        .to_string();

    let deleted = delete_provider(&router, "released").await;
    assert_eq!(
        deleted.status,
        202,
        "case {case:?}: expected HTTP 202 from DeleteCapacityProvider, got {} ({})",
        deleted.status,
        message(&deleted)
    );
    // The release is carried through by the delete, so the machine is `terminated` when the
    // call answers: it is still reported, addressed by its own id, and it occupies the subnet it
    // was launched in no longer — "the ID of the subnet" a terminated instance reports being
    // none, which is what keeps it out of a `subnet-id` filtered enumeration.
    let described = ec2
        .describe_instances()
        .instance_ids(&held_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the released machine: {error:?}")
        });
    let states: Vec<String> = described
        .reservations()
        .iter()
        .flat_map(|reservation| reservation.instances())
        .filter(|instance| instance.instance_id() == Some(held_id.as_str()))
        .filter_map(|instance| {
            instance
                .state()
                .and_then(|state| state.name())
                .map(|name| name.as_str().to_string())
        })
        .collect();
    assert_eq!(
        states,
        vec!["terminated".to_string()],
        "case {case:?}: expected the released machine {held_id} to be terminated, got {states:?}"
    );
    let occupying = instances_in(&ec2, case, &net.subnet_ids[0]).await;
    assert!(
        occupying.is_empty(),
        "case {case:?}: expected the released machine to occupy {} no longer, got {occupying:?}",
        net.subnet_ids[0]
    );
}
