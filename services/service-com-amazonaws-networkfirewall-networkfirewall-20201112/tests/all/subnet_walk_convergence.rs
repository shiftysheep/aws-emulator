// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CONVERGENCE of the subnet-mapping walk a client takes a firewall
//! through: every state such a client waits on has to be reached, and every call in the walk has
//! to be answered from this service's own records straight away.
//!
//! RULE under test: **a firewall's state always settles on a terminal value, and a refused
//! change settles nothing of its own** — a firewall whose endpoints are being provisioned
//! reaches `READY` with every attachment `READY` and stays there; a change this service refuses
//! (one that would leave the firewall with no subnet mapping, or one a change-protection setting
//! blocks) is answered at once with its own error and leaves the firewall's status, its mappings
//! and its endpoints as they were; and the teardown that follows runs to completion with no
//! state left behind, so a client polling for a status, for a resource to stop resolving, or for
//! a dependency to be released is never left looping.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets and
//! the firewall endpoints are ITS resources: whether the dependency a firewall endpoint puts on
//! a subnet has been released is EC2's own `DeleteSubnet`/`DeleteVpc` answer, and the zones the
//! subnets are placed in are the ones EC2 publishes.
//!
//! The rows span what the rule generalises over: WHICH refusal interrupts the walk (the
//! last-mapping rule, and a change-protection setting), and with it which error class answers it
//! and which call is refused — each row owning its own VPC, subnets and address ranges.
//!
//! The waits below are poll loops on the CONDITION with a generous deadline, never a fixed
//! sleep: what they pin is that the condition holds, not how fast the host is.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, string_at, Harness};

/// How long a condition of this walk is given before it counts as never reached. Far beyond the
/// span any of these transitions takes; it bounds a hang, it is not a budget.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a condition that has not held yet.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The terminal status a firewall whose endpoints have finished provisioning carries
/// (`smithy_query(query="shape",shape="FirewallStatusValue")`: `PROVISIONING | DELETING |
/// READY`).
const FIREWALL_READY: &str = "READY";

/// The fixed text of the refusal that keeps a firewall's last subnet mapping, with the request's
/// own `SubnetIds` filling the parameter brackets.
fn last_mapping_message(named: &[String]) -> String {
    format!(
        "availability zone subnet(s) cannot be removed as firewall must have at least one \
         subnet mapping, parameter: [{named}]",
        named = named.join(", "),
    )
}

/// The fixed text of the refusal a change-protection setting answers the call it blocks with.
fn change_protected_message(operation: &str, member: &str) -> String {
    format!("Cannot {operation} because {member} is on")
}

/// `DescribeFirewall` by ARN, which must be served.
async fn describe(harness: &Harness, firewall_arn: &str) -> Value {
    harness
        .ok("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
        .await
}

/// The subnet ids a `DescribeFirewall` response reports as the firewall's mappings.
fn mapped_subnets(described: &Value) -> Vec<String> {
    described["Firewall"]["SubnetMappings"]
        .as_array()
        .unwrap_or_else(|| panic!("expected Firewall.SubnetMappings in {described:?}"))
        .iter()
        .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
        .collect()
}

/// Whether a `DescribeFirewall` response reports the firewall AND every one of its attachments in
/// their terminal, in-service state — the condition a client that waits for a firewall to be
/// usable waits on.
fn reports_ready(described: &Value) -> bool {
    let status_ready = described["FirewallStatus"]["Status"].as_str() == Some(FIREWALL_READY);
    let attachments = described["FirewallStatus"]["SyncStates"]
        .as_object()
        .map(|sync_states| {
            sync_states.values().all(|sync_state| {
                sync_state["Attachment"]["Status"].as_str() == Some(FIREWALL_READY)
            })
        })
        .unwrap_or(false);
    status_ready && attachments
}

/// Poll `DescribeFirewall` until it reports the firewall ready, and answer that response.
///
/// A firewall whose endpoints are provisioning is reported in its non-terminal status, so this
/// is the loop a client runs; what it pins is that the terminal status IS reached.
async fn ready_firewall(harness: &Harness, case: &str, firewall_arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = describe(harness, firewall_arn).await;
        if reports_ready(&described) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the firewall never reported itself ready, last read {described:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The Availability Zones Amazon EC2 publishes for this Region as AVAILABLE, the way a client
/// that places one subnet per zone asks for them.
async fn available_zones(ec2: &::aws_sdk_ec2::Client, case: &str) -> Vec<String> {
    let by_state = ::aws_sdk_ec2::types::Filter::builder()
        .name("state")
        .values("available")
        .build();
    let described = ec2
        .describe_availability_zones()
        .filters(by_state)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must publish its zones: {error:?}"));
    described
        .availability_zones()
        .iter()
        .filter_map(::aws_sdk_ec2::types::AvailabilityZone::zone_name)
        .map(str::to_string)
        .collect()
}

/// A VPC with one subnet per entry of `subnet_cidrs`, each in an Availability Zone of its own,
/// created through Amazon EC2's own API — and not answered until EC2 reports the VPC in its
/// terminal `available` state, the condition a client waits on before it places anything in it.
async fn available_network(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_cidr: &str,
    subnet_cidrs: &[&str],
) -> (String, Vec<String>) {
    let created = ec2
        .create_vpc()
        .cidr_block(vpc_cidr)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create {vpc_cidr}: {error:?}"));
    let vpc_id = created
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report the VPC it minted"))
        .to_string();

    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ec2
            .describe_vpcs()
            .vpc_ids(&vpc_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must report {vpc_id}: {error:?}")
            });
        let state = described
            .vpcs()
            .first()
            .and_then(::aws_sdk_ec2::types::Vpc::state)
            .cloned();
        if state == Some(::aws_sdk_ec2::types::VpcState::Available) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {vpc_id} never reached its terminal state, last read {state:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }

    let zones = available_zones(ec2, case).await;
    assert!(
        subnet_cidrs.len() <= zones.len(),
        "case {case:?}: expected at most one subnet per Availability Zone, {count} subnets \
         against the zones {zones:?}",
        count = subnet_cidrs.len()
    );
    let mut subnet_ids = Vec::with_capacity(subnet_cidrs.len());
    for (cidr, zone) in subnet_cidrs.iter().zip(&zones) {
        let created = ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(*cidr)
            .availability_zone(zone)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must create the subnet {cidr}: {error:?}")
            });
        subnet_ids.push(
            created
                .subnet()
                .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: CreateSubnet must report the subnet it minted")
                })
                .to_string(),
        );
    }
    (vpc_id, subnet_ids)
}

/// Which refusal interrupts a row's walk.
#[derive(Clone, Copy, Debug)]
enum Refusal {
    /// `DisassociateSubnets` naming every mapping the firewall has.
    LastMapping,
    /// `AssociateSubnets` on a firewall protected against subnet changes.
    SubnetChangeProtected,
}

/// RULE: every state this walk waits on is reached and every call in it is answered at once — a
/// refused subnet-mapping change leaves the firewall ready and its mappings intact, the accepted
/// change settles back to ready, and the teardown releases everything the firewall held.
#[tokio::test]
async fn the_subnet_mapping_walk_settles_at_every_step() {
    struct Case {
        label: &'static str,
        vpc_cidr: &'static str,
        /// The firewall is created on the FIRST subnet; the second is the one an accepted
        /// `AssociateSubnets` adds.
        subnet_cidrs: &'static [&'static str],
        refusal: Refusal,
    }
    let cases = [
        Case {
            label: "the last mapping cannot be removed",
            vpc_cidr: "10.92.0.0/16",
            subnet_cidrs: &["10.92.1.0/24", "10.92.2.0/24"],
            refusal: Refusal::LastMapping,
        },
        Case {
            label: "subnet change protection blocks the association",
            vpc_cidr: "10.93.0.0/16",
            subnet_cidrs: &["10.93.1.0/24", "10.93.2.0/24"],
            refusal: Refusal::SubnetChangeProtected,
        },
    ];

    for case in cases {
        let label = case.label;
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let (vpc_id, subnet_ids) =
            available_network(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;

        let policy_arn = harness.shared_policy("settling-walk-policy").await;
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": "settling-walk-fw",
                    "FirewallPolicyArn": policy_arn,
                    "VpcId": vpc_id,
                    "SubnetMappings": [{ "SubnetId": subnet_ids[0] }],
                    "DeleteProtection": false,
                    "SubnetChangeProtection": false,
                    "FirewallPolicyChangeProtection": false,
                }),
            )
            .await;
        let firewall_arn = string_at(&created, &["Firewall", "FirewallArn"]).to_string();

        // The firewall its endpoints are being provisioned for reaches its terminal status.
        let ready = ready_firewall(&harness, label, &firewall_arn).await;
        assert_eq!(
            mapped_subnets(&ready),
            subnet_ids[..1].to_vec(),
            "case {label:?}: the firewall must carry the mapping it was created with"
        );

        // The row's refused call, with the `UpdateToken` the firewall currently reports, so what
        // answers it is the rule under test and not the optimistic lock.
        if matches!(case.refusal, Refusal::SubnetChangeProtected) {
            harness
                .ok(
                    "UpdateSubnetChangeProtection",
                    &json!({
                        "FirewallArn": firewall_arn,
                        "SubnetChangeProtection": true,
                    }),
                )
                .await;
        }
        let token = string_at(&describe(&harness, &firewall_arn).await, &["UpdateToken"])
            .to_string();
        let (target, request, expected_code, expected_message) = match case.refusal {
            Refusal::LastMapping => (
                "DisassociateSubnets",
                json!({
                    "FirewallArn": firewall_arn,
                    "SubnetIds": [subnet_ids[0]],
                    "UpdateToken": token,
                }),
                "InvalidRequestException",
                last_mapping_message(&subnet_ids[..1]),
            ),
            Refusal::SubnetChangeProtected => (
                "AssociateSubnets",
                json!({
                    "FirewallArn": firewall_arn,
                    "SubnetMappings": [{ "SubnetId": subnet_ids[1] }],
                    "UpdateToken": token,
                }),
                "InvalidOperationException",
                change_protected_message("AssociateSubnets", "SubnetChangeProtection"),
            ),
        };
        let (status, body) = harness.call(target, &request).await;
        assert_eq!(
            status, 400,
            "case {label:?}: {target} must be refused with HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {label:?}: {target} must be refused {expected_code}, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "case {label:?}: {target} carries the wrong refusal text"
        );

        // The refusal settled nothing: the firewall is still ready and still carries exactly the
        // mapping it had, with no second read needed to get there.
        let after = describe(&harness, &firewall_arn).await;
        assert!(
            reports_ready(&after),
            "case {label:?}: the refused call must leave the firewall ready, got {after:?}"
        );
        assert_eq!(
            mapped_subnets(&after),
            subnet_ids[..1].to_vec(),
            "case {label:?}: the refused call must leave the mappings as they were"
        );

        // The change the walk goes on to make IS served, and settles back to ready.
        if matches!(case.refusal, Refusal::SubnetChangeProtected) {
            harness
                .ok(
                    "UpdateSubnetChangeProtection",
                    &json!({
                        "FirewallArn": firewall_arn,
                        "SubnetChangeProtection": false,
                    }),
                )
                .await;
        }
        harness
            .ok(
                "AssociateSubnets",
                &json!({
                    "FirewallArn": firewall_arn,
                    "SubnetMappings": [{ "SubnetId": subnet_ids[1] }],
                }),
            )
            .await;
        let both = ready_firewall(&harness, label, &firewall_arn).await;
        assert_eq!(
            mapped_subnets(&both),
            subnet_ids.clone(),
            "case {label:?}: both subnets must be mapped once the association is served"
        );

        // With a second mapping behind it, removing the first is served and leaves the firewall
        // ready on the remainder.
        let token = string_at(&both, &["UpdateToken"]).to_string();
        harness
            .ok(
                "DisassociateSubnets",
                &json!({
                    "FirewallArn": firewall_arn,
                    "SubnetIds": [subnet_ids[0]],
                    "UpdateToken": token,
                }),
            )
            .await;
        let remaining = ready_firewall(&harness, label, &firewall_arn).await;
        assert_eq!(
            mapped_subnets(&remaining),
            subnet_ids[1..].to_vec(),
            "case {label:?}: only the subnet that was added must remain mapped"
        );

        // The teardown runs to completion: the firewall stops resolving on the FIRST read after
        // its delete, its policy is free at once, and Amazon EC2 holds nothing of the firewall's
        // against the subnets or the VPC.
        harness
            .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        let (status, body) = harness
            .call("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "case {label:?}: a deleted firewall must stop resolving at once, got {status} with \
             {body:?}"
        );
        harness
            .ok(
                "DeleteFirewallPolicy",
                &json!({ "FirewallPolicyArn": policy_arn }),
            )
            .await;
        for subnet_id in &subnet_ids {
            ec2.delete_subnet()
                .subnet_id(subnet_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {label:?}: nothing must hold {subnet_id} once the firewall is \
                         gone: {error:?}"
                    )
                });
        }
        ec2.delete_vpc()
            .vpc_id(&vpc_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: nothing must hold {vpc_id} any more: {error:?}")
            });
    }
}

/// RULE: a firewall endpoint is instantiated IN its subnet as the attachment's provisioning
/// completes — "the current status of the firewall endpoint instantiation in the subnet …
/// when this value is `READY`, the endpoint is available to handle network traffic.
/// Otherwise, this value reflects its state, for example `CREATING`"
/// (`smithy_query(query="doc",shape="Attachment",member="Status")`). So a subnet whose
/// attachment is still being provisioned carries no endpoint network interface of the
/// firewall's and is still the caller's to delete; once the attachment reports `READY` the
/// endpoint is in that subnet, in service, and holds it the way every service-placed interface
/// holds the subnet it sits in — until the mapping or the firewall goes away.
///
/// The rows span what the rule generalises over: WHICH call placed the attachment (the create,
/// an `AssociateSubnets`), how many mappings the firewall carries, and WHAT releases the
/// subnet again (a `DisassociateSubnets` of that mapping, the firewall's own delete).
#[tokio::test]
async fn a_firewall_endpoint_occupies_its_subnet_only_once_its_attachment_is_in_service() {
    /// What releases the subnet of a mapping the firewall has taken into service.
    #[derive(Clone, Copy, Debug)]
    enum Release {
        /// `DisassociateSubnets` of that mapping, the firewall keeping another.
        Disassociate,
        /// The firewall's own delete, which takes every endpoint with it.
        DeleteFirewall,
    }
    struct Case {
        label: &'static str,
        vpc_cidr: &'static str,
        subnet_cidrs: &'static [&'static str],
        /// Whether the subnet under test is one an `AssociateSubnets` added rather than the
        /// one the create placed.
        associated: bool,
        release: Release,
    }
    let cases = [
        Case {
            label: "the only mapping, released by the firewall's delete",
            vpc_cidr: "10.94.0.0/16",
            subnet_cidrs: &["10.94.1.0/24"],
            associated: false,
            release: Release::DeleteFirewall,
        },
        Case {
            label: "a mapping an association added, released by disassociating it",
            vpc_cidr: "10.95.0.0/16",
            subnet_cidrs: &["10.95.1.0/24", "10.95.2.0/24"],
            associated: true,
            release: Release::Disassociate,
        },
        Case {
            label: "the mapping the create placed, released by disassociating it",
            vpc_cidr: "10.96.0.0/16",
            subnet_cidrs: &["10.96.1.0/24", "10.96.2.0/24"],
            associated: false,
            release: Release::Disassociate,
        },
    ];

    for case in cases {
        let label = case.label;
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let (vpc_id, subnet_ids) =
            available_network(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;

        let policy_arn = harness.shared_policy("mapped-subnet-policy").await;
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": "mapped-subnet-fw",
                    "FirewallPolicyArn": policy_arn,
                    "VpcId": vpc_id,
                    "SubnetMappings": [{ "SubnetId": subnet_ids[0] }],
                }),
            )
            .await;
        let firewall_arn = string_at(&created, &["Firewall", "FirewallArn"]).to_string();
        // The attachment the create placed is reported in the state its endpoint is still
        // being instantiated in, so nothing of the firewall's is in the subnet yet.
        assert_eq!(
            attachment_statuses(&created),
            vec!["CREATING".to_string()],
            "case {label:?}: the create reports its attachment being provisioned, got {created:?}"
        );
        if subnet_ids.len() > 1 {
            harness
                .ok(
                    "AssociateSubnets",
                    &json!({
                        "FirewallArn": firewall_arn,
                        "SubnetMappings": [{ "SubnetId": subnet_ids[1] }],
                    }),
                )
                .await;
        }
        let occupied = &subnet_ids[usize::from(case.associated)];
        assert_eq!(
            interfaces_in_subnet(&ec2, label, occupied).await,
            Vec::<String>::new(),
            "case {label:?}: a subnet whose attachment is still being provisioned carries no \
             interface of the firewall's"
        );

        // Once the attachment is in service, its endpoint IS in the subnet: EC2 holds one
        // interface there and the caller's delete of that subnet is refused.
        let ready = ready_firewall(&harness, label, &firewall_arn).await;
        assert_eq!(
            interfaces_in_subnet(&ec2, label, occupied).await.len(),
            1,
            "case {label:?}: a READY attachment's endpoint must be in its subnet, firewall \
             {ready:?}"
        );
        let refused = ec2
            .delete_subnet()
            .subnet_id(occupied)
            .send()
            .await
            .err()
            .unwrap_or_else(|| {
                panic!(
                    "case {label:?}: deleting {occupied}, which the firewall's endpoint sits \
                     in, must be refused"
                )
            });
        assert_eq!(
            ::aws_sdk_ec2::error::ProvideErrorMetadata::code(&refused),
            Some("DependencyViolation"),
            "case {label:?}: expected DependencyViolation, got {refused:?}"
        );

        // And what the caller CAN take away releases it: the mapping, or the firewall.
        match case.release {
            Release::Disassociate => {
                harness
                    .ok(
                        "DisassociateSubnets",
                        &json!({
                            "FirewallArn": firewall_arn,
                            "SubnetIds": [occupied],
                        }),
                    )
                    .await;
            }
            Release::DeleteFirewall => {
                harness
                    .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
                    .await;
            }
        }
        assert_eq!(
            interfaces_in_subnet(&ec2, label, occupied).await,
            Vec::<String>::new(),
            "case {label:?}: the release must give the subnet's interface back"
        );
        ec2.delete_subnet()
            .subnet_id(occupied)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "case {label:?}: nothing must hold {occupied} once the mapping is gone: \
                     {error:?}"
                )
            });
    }
}

/// The `Attachment.Status` of every attachment a response reports, in the order the response
/// carries them.
fn attachment_statuses(answered: &Value) -> Vec<String> {
    answered["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected FirewallStatus.SyncStates in {answered:?}"))
        .values()
        .map(|sync_state| string_at(sync_state, &["Attachment", "Status"]).to_string())
        .collect()
}

/// The network interfaces Amazon EC2 holds in `subnet_id`, which is where an endpoint it has
/// instantiated for a firewall shows up.
async fn interfaces_in_subnet(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    subnet_id: &str,
) -> Vec<String> {
    let by_subnet = ::aws_sdk_ec2::types::Filter::builder()
        .name("subnet-id")
        .values(subnet_id.to_string())
        .build();
    let described = ec2
        .describe_network_interfaces()
        .filters(by_subnet)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the interfaces of {subnet_id}: {error:?}")
        });
    described
        .network_interfaces()
        .iter()
        .filter_map(::aws_sdk_ec2::types::NetworkInterface::network_interface_id)
        .map(str::to_string)
        .collect()
}
