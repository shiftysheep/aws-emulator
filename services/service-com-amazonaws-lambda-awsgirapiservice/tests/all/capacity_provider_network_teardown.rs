// SPDX-License-Identifier: CC0-1.0

//! Tearing the NETWORK down after the capacity provider that was placed in it is gone, with
//! Amazon EC2 — the service that owns VPCs, subnets, security groups, instances and network
//! interfaces — mounted beside Lambda on the same engine.
//!
//! RULE: the compute a capacity provider manages is this service's, not the caller's: the caller
//! never launched those machines and never asked to terminate one, so deleting the provider
//! releases them AND every hold they had on the caller's own network within the call that
//! accepts the delete. From that answer on, a subnet, a security group or a VPC whose only
//! remaining occupant was that managed compute can be deleted — `DeleteSecurityGroup` answers
//! HTTP 200 `Return=true`, `DeleteSubnet` and `DeleteVpc` HTTP 200 — with no wait and no second
//! call. While the provider is still held, the same deletes are refused `DependencyViolation`
//! (HTTP 400): it is the release, and nothing else, that frees the network.
//!
//! The rows differ along what the rule generalises over: how many subnets the placement names,
//! how many security groups it names (down to none, where the VPC's own default group carries
//! the machine), and the lifecycle state the provider is in when the delete arrives (`Pending`
//! straight after the create, or `Active` once its activation is due).
//!
//! Every VPC, subnet and security group below is minted by Amazon EC2 ITSELF through its own
//! `CreateVpc`/`CreateSubnet`/`CreateSecurityGroup`, every instance and interface is read back
//! through that service's own describes, and every delete is driven through that service's own
//! API — so no id here is one this suite made up and no answer is read off this crate's state.
//!
//! Nothing here sleeps: the `Pending` -> `Active` transition the clock owes is reached by moving
//! the stored due instant into the past.
//!
//! Sources: `smithy_query(query="shape", shape="CapacityProviderVpcConfig")` for what the
//! placement members name, and Amazon EC2's own `DeleteSecurityGroup` ("if you attempt to delete
//! a security group that is associated with an instance or network interface … the operation
//! fails with DependencyViolation", output `Return`), `DeleteSubnet` ("you must terminate all
//! running instances in the subnet") and `DeleteVpc`.

use aws_sdk_ec2::error::ProvideErrorMetadata;
use aws_sdk_ec2::types::Filter;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_managed_compute::instances_in;
use crate::function_lifecycle::{json_call, make_activation_due, Answer};
use crate::vpc_attachment_interfaces::{emulator, network, Emulator};

/// Where the capacity-provider operations are bound
/// (`smithy_query(query="operation", operation="CreateCapacityProvider")`:
/// `POST /2025-11-30/capacity-providers`).
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN of this account, satisfying the model's own
/// pattern. No IAM is mounted here, so nothing is known about the role and the create is not
/// refused for it.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The `CapacityProviderState` values this suite names, from the model's own enum
/// (`Pending | Active | Failed | Deleting`).
const STATE_ACTIVE: &str = "Active";

/// The error code Amazon EC2 refuses a delete of a resource something still holds with.
const DEPENDENCY_VIOLATION: &str = "DependencyViolation";

/// The name every VPC's own default security group carries, which only `DeleteVpc` removes.
const DEFAULT_GROUP_NAME: &str = "default";

/// The instance states a machine that is GONE reports (`InstanceState$Name`), the terminal one of
/// the termination chain.
const TERMINATED: &str = "terminated";

/// `CreateCapacityProvider` with the body `body`.
async fn create_provider(router: &MultiServiceRouter, body: &Value) -> Answer {
    json_call(router, "POST", CAPACITY_PROVIDERS_URI, body).await
}

/// `GetCapacityProvider` on the provider `name` names.
async fn get_provider(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{CAPACITY_PROVIDERS_URI}/{name}"),
        &Value::Null,
    )
    .await
}

/// `DeleteCapacityProvider` on the provider `name` names.
async fn delete_provider(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "DELETE",
        &format!("{CAPACITY_PROVIDERS_URI}/{name}"),
        &Value::Null,
    )
    .await
}

/// The body of an answer, for an assertion message.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// The state Amazon EC2 reports for the instance `instance_id`, read through its own
/// `DescribeInstances` addressed at that id — the reading that still finds a machine whose
/// termination has completed, which no longer answers a `subnet-id` filtered enumeration.
async fn state_of(ec2: &aws_sdk_ec2::Client, case: &str, instance_id: &str) -> Option<String> {
    let described = ec2
        .describe_instances()
        .instance_ids(instance_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report {instance_id}: {error:?}")
        });
    described
        .reservations()
        .iter()
        .flat_map(|reservation| reservation.instances())
        .find(|instance| instance.instance_id() == Some(instance_id))
        .and_then(|instance| instance.state())
        .and_then(|state| state.name())
        .map(|name| name.as_str().to_string())
}

/// The network interfaces Amazon EC2 holds in the subnet `subnet_id`, read through its own
/// `DescribeNetworkInterfaces`.
async fn interfaces_in(ec2: &aws_sdk_ec2::Client, case: &str, subnet_id: &str) -> Vec<String> {
    let described = ec2
        .describe_network_interfaces()
        .filters(
            Filter::builder()
                .name("subnet-id")
                .values(subnet_id)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's interfaces: {error:?}")
        });
    described
        .network_interfaces()
        .iter()
        .map(|interface| {
            interface
                .network_interface_id()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The non-default security groups Amazon EC2 holds in the VPC `vpc_id`: the ones a caller has to
/// take away itself, the default group being the one `DeleteVpc` removes with the VPC.
async fn deletable_groups_of(ec2: &aws_sdk_ec2::Client, case: &str, vpc_id: &str) -> Vec<String> {
    let described = ec2
        .describe_security_groups()
        .filters(Filter::builder().name("vpc-id").values(vpc_id).build())
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's security groups: {error:?}")
        });
    described
        .security_groups()
        .iter()
        .filter(|group| group.group_name() != Some(DEFAULT_GROUP_NAME))
        .map(|group| group.group_id().unwrap_or_default().to_string())
        .collect()
}

/// Whether the VPC `vpc_id` is one the account still holds, read through `DescribeVpcs`.
async fn vpc_is_held(ec2: &aws_sdk_ec2::Client, vpc_id: &str) -> bool {
    ec2.describe_vpcs()
        .filters(Filter::builder().name("vpc-id").values(vpc_id).build())
        .send()
        .await
        .map(|described| !described.vpcs().is_empty())
        .unwrap_or(false)
}

/// One extra security group of `vpc_id`, created through EC2's own `CreateSecurityGroup`.
async fn extra_group(ec2: &aws_sdk_ec2::Client, case: &str, vpc_id: &str, name: &str) -> String {
    ec2.create_security_group()
        .vpc_id(vpc_id)
        .group_name(name)
        .description("a second group named by the placement")
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create {name}: {error:?}"))
        .group_id()
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must report the group"))
        .to_string()
}

/// One row: a provider placed in `subnets` subnets and `groups` caller-created security groups,
/// deleted while `Pending` or once it has reached `Active`.
struct Row {
    case: &'static str,
    /// The subnets the network holds, every one of them named by the placement.
    subnets: usize,
    /// The caller-created security groups the placement names — `0` leaves the machine on the
    /// VPC's own default group.
    groups: usize,
    /// Bring the activation forward before the delete, so the row deletes an `Active` provider.
    activate: bool,
    /// The second octet of the row's own CIDR, so no row can see another's network.
    prefix: u8,
}

/// The rows. Each differs in how wide the placement is, how many of the caller's groups it holds,
/// or the state the provider is in when the delete arrives.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one subnet and one group, deleted while Pending",
            subnets: 1,
            groups: 1,
            activate: false,
            prefix: 81,
        },
        Row {
            case: "one subnet and one group, deleted once Active",
            subnets: 1,
            groups: 1,
            activate: true,
            prefix: 82,
        },
        Row {
            case: "three subnets and one group, deleted while Pending",
            subnets: 3,
            groups: 1,
            activate: false,
            prefix: 83,
        },
        Row {
            case: "two subnets and two groups, deleted once Active",
            subnets: 2,
            groups: 2,
            activate: true,
            prefix: 84,
        },
        Row {
            case: "a placement naming no group at all, deleted once Active",
            subnets: 1,
            groups: 0,
            activate: true,
            prefix: 85,
        },
    ]
}

/// RULE: deleting the provider releases its compute and, with it, every hold that compute had on
/// the caller's network — so the whole network it was placed in is deletable as the delete
/// answers, while the same deletes are refused for as long as the provider is held.
#[tokio::test]
async fn deleting_a_provider_frees_the_network_it_was_placed_in() {
    for row in rows() {
        let case = row.case;
        let Emulator {
            router,
            ec2,
            engine,
        } = emulator();
        let net = network(&ec2, case, row.prefix, row.subnets).await;

        // The groups the placement names: the one the network came with, plus however many more
        // this row asks for — each minted by EC2 itself.
        let mut named_groups: Vec<String> = Vec::new();
        if row.groups > 0 {
            named_groups.push(net.group_id.clone());
        }
        for index in 1..row.groups {
            named_groups.push(
                extra_group(
                    &ec2,
                    case,
                    &net.vpc_id,
                    &format!("placement-{}-{index}", row.prefix),
                )
                .await,
            );
        }

        let name = format!("torn-down-{}", row.prefix);
        let created = create_provider(
            &router,
            &json!({
                "CapacityProviderName": name,
                "VpcConfig": {
                    "SubnetIds": net.subnet_ids.clone(),
                    "SecurityGroupIds": named_groups.clone(),
                },
                "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
            }),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: expected HTTP 202 from CreateCapacityProvider, got {} ({})",
            created.status,
            text(&created)
        );

        // The state the provider is IN when the delete arrives is one dimension of the table.
        if row.activate {
            make_activation_due(&engine);
            let active = get_provider(&router, &name).await;
            assert_eq!(
                (
                    active.status,
                    active.json()["CapacityProvider"]["State"]
                        .as_str()
                        .map(str::to_string)
                ),
                (200, Some(STATE_ACTIVE.to_string())),
                "case {case:?}: the provider must settle to {STATE_ACTIVE}, got {} ({})",
                active.status,
                text(&active)
            );
        }

        // The provider is holding one machine, in the first subnet it named, and that machine is
        // not on its way out.
        let held = instances_in(&ec2, case, &net.subnet_ids[0]).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected one managed instance in {}, got {held:?}",
            net.subnet_ids[0]
        );
        let held_id = held[0]
            .instance_id()
            .unwrap_or_else(|| panic!("case {case:?}: EC2 reports an id for the machine"))
            .to_string();
        let held_state = held[0]
            .state()
            .and_then(|state| state.name())
            .map(|name| name.as_str().to_string());
        assert_ne!(
            held_state.as_deref(),
            Some(TERMINATED),
            "case {case:?}: expected the provider's machine to be live, got {held_state:?}"
        );

        // The CONTROL: while the provider holds that network, every delete of it is refused — so
        // the 200s below come from the release and from nothing else.
        let refused = ec2
            .delete_subnet()
            .subnet_id(&net.subnet_ids[0])
            .send()
            .await;
        assert_eq!(
            refused.as_ref().err().map(ProvideErrorMetadata::code),
            Some(Some(DEPENDENCY_VIOLATION)),
            "case {case:?}: DeleteSubnet must be refused {DEPENDENCY_VIOLATION} while the \
             provider holds the subnet, got {refused:?}"
        );
        if let Some(group_id) = named_groups.first() {
            let refused = ec2.delete_security_group().group_id(group_id).send().await;
            assert_eq!(
                refused.as_ref().err().map(ProvideErrorMetadata::code),
                Some(Some(DEPENDENCY_VIOLATION)),
                "case {case:?}: DeleteSecurityGroup must be refused {DEPENDENCY_VIOLATION} \
                 while the provider holds {group_id}, got {refused:?}"
            );
        }

        // The delete of the provider, and with it the release of its compute.
        let deleted = delete_provider(&router, &name).await;
        assert_eq!(
            deleted.status,
            202,
            "case {case:?}: expected HTTP 202 from DeleteCapacityProvider, got {} ({})",
            deleted.status,
            text(&deleted)
        );

        // The machine is gone — reported `terminated` by EC2's own describe, which is also why
        // it answers that subnet's enumeration no longer — and the interface the launch created
        // with it holds its subnet no longer.
        assert_eq!(
            state_of(&ec2, case, &held_id).await,
            Some(TERMINATED.to_string()),
            "case {case:?}: expected the released machine {held_id} to be {TERMINATED}"
        );
        let released = instances_in(&ec2, case, &net.subnet_ids[0]).await;
        assert!(
            released.is_empty(),
            "case {case:?}: expected the released machine to occupy {} no longer, got \
             {released:?}",
            net.subnet_ids[0]
        );
        let remaining = interfaces_in(&ec2, case, &net.subnet_ids[0]).await;
        assert!(
            remaining.is_empty(),
            "case {case:?}: expected no interface left in {}, got {remaining:?}",
            net.subnet_ids[0]
        );

        // And the whole network the caller built is deletable, in one pass, with no wait: every
        // security group it created, then every subnet, then the VPC.
        for group_id in deletable_groups_of(&ec2, case, &net.vpc_id).await {
            let answered = ec2
                .delete_security_group()
                .group_id(&group_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: DeleteSecurityGroup of {group_id} must succeed once \
                            nothing holds it, got {error:?}")
                });
            assert_eq!(
                (answered.r#return(), answered.group_id()),
                (Some(true), Some(group_id.as_str())),
                "case {case:?}: expected Return=true for {group_id}, got {answered:?}"
            );
        }
        for subnet_id in &net.subnet_ids {
            ec2.delete_subnet()
                .subnet_id(subnet_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: DeleteSubnet of {subnet_id} must succeed once nothing \
                         holds it, got {error:?}"
                    )
                });
        }
        ec2.delete_vpc()
            .vpc_id(&net.vpc_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: DeleteVpc of {} must succeed once nothing holds it, got \
                     {error:?}",
                    net.vpc_id
                )
            });
        assert!(
            !vpc_is_held(&ec2, &net.vpc_id).await,
            "case {case:?}: expected the account to hold no VPC {} after its delete",
            net.vpc_id
        );
    }
}
