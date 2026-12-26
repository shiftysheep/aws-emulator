// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a REFUSED subnet-mapping change leaves behind, in this service
//! and in the service that owns the firewall endpoints.
//!
//! RULE under test: **a subnet-mapping change this service refuses performs nothing at all** —
//! it answers its own client error at once, and the firewall's `SubnetMappings`, its
//! `UpdateToken` and the firewall endpoint each attachment carries are exactly what they were,
//! as is the set of endpoints Amazon EC2 holds in the firewall's VPC. So a refusal neither
//! takes the filtering a firewall provides away nor leaves an endpoint behind: the mapping
//! change the client goes on to make is served, and once the firewall is deleted nothing of
//! its holds the subnets or the VPC any more.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets and
//! the firewall endpoints are ITS resources: the endpoints compared here are the ones EC2
//! minted and reports, and whether a subnet or a VPC is still held is EC2's own
//! `DeleteSubnet` / `DeleteVpc` answer.
//!
//! The test is a table: each row is one refusal in the class the rule covers — which rule
//! refuses the call (the at-least-one-mapping invariant over two request shapes, a subnet named
//! twice, a stale optimistic lock, a request naming no subnet, and a change-protection setting
//! on each of the two mapping operations), which operation is refused, how many mappings the
//! firewall carries at the time, and the address ranges and ids themselves, each row owning its
//! own VPC. Every assertion names its row and the actual value.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, string_at, vpc_with_subnets, Harness};

/// The fixed text of the refusal that keeps a firewall's last subnet mapping, with the
/// request's own `SubnetIds` filling the parameter brackets.
fn last_mapping_message(named: &[String]) -> String {
    format!(
        "availability zone subnet(s) cannot be removed as firewall must have at least one \
         subnet mapping, parameter: [{named}]",
        named = named.join(", "),
    )
}

/// The fixed text a change-protection setting refuses the call it blocks with, naming the call.
fn change_protected_message(operation: &str) -> String {
    format!("Cannot {operation} because SubnetChangeProtection is on")
}

/// An `UpdateToken` of the modelled form
/// (`smithy_query(query="shape",shape="UpdateToken")`: `^([0-9a-f]{8})-([0-9a-f]{4}-){3}([0-9a-f]{12})$`)
/// that no firewall this emulator minted carries, so a request sending it is a request made
/// against a state the firewall is not in.
const FOREIGN_TOKEN: &str = "00000000-0000-0000-0000-000000000000";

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

/// The firewall endpoint each attachment of a `DescribeFirewall` response reports, paired with
/// the subnet it sits in.
///
/// The attachment's STATUS is deliberately left out: the move from being provisioned to being
/// in service is one the clock owes, so it can land between two reads without any call having
/// changed the firewall.
fn attachment_endpoints(described: &Value) -> BTreeSet<(String, String)> {
    described["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected FirewallStatus.SyncStates in {described:?}"))
        .values()
        .map(|sync_state| {
            (
                string_at(sync_state, &["Attachment", "SubnetId"]).to_string(),
                string_at(sync_state, &["Attachment", "EndpointId"]).to_string(),
            )
        })
        .collect()
}

/// The VPC endpoint ids Amazon EC2 holds in `vpc_id`.
async fn endpoints_in_vpc(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_id: &str,
) -> BTreeSet<String> {
    let by_vpc = ::aws_sdk_ec2::types::Filter::builder()
        .name("vpc-id")
        .values(vpc_id.to_string())
        .build();
    let described = ec2
        .describe_vpc_endpoints()
        .filters(by_vpc)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the endpoints of {vpc_id}: {error:?}")
        });
    described
        .vpc_endpoints()
        .iter()
        .filter_map(|endpoint| endpoint.vpc_endpoint_id().map(str::to_string))
        .collect()
}

/// Everything a refused mapping change must leave exactly as it was, read from both services.
#[derive(Debug, PartialEq, Eq)]
struct Snapshot {
    /// The subnet ids the firewall reports as mapped, in the order it reports them.
    mapped: Vec<String>,
    /// The optimistic lock the firewall carries.
    token: String,
    /// The firewall endpoint each attachment carries, with the subnet it sits in.
    attachments: BTreeSet<(String, String)>,
    /// Every VPC endpoint Amazon EC2 holds in the firewall's VPC.
    held: BTreeSet<String>,
}

/// Read that snapshot.
async fn snapshot(
    harness: &Harness,
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    firewall_arn: &str,
    vpc_id: &str,
) -> Snapshot {
    let described = describe(harness, firewall_arn).await;
    Snapshot {
        mapped: mapped_subnets(&described),
        token: string_at(&described, &["UpdateToken"]).to_string(),
        attachments: attachment_endpoints(&described),
        held: endpoints_in_vpc(ec2, case, vpc_id).await,
    }
}

/// Which rule refuses a row's mapping change.
#[derive(Clone, Copy, Debug)]
enum Refused {
    /// `DisassociateSubnets` naming every mapping the firewall has, which would leave it with
    /// none.
    LastMapping,
    /// `DisassociateSubnets` naming one subnet twice.
    RepeatedSubnet,
    /// `DisassociateSubnets` carrying an `UpdateToken` the firewall does not carry.
    StaleToken,
    /// `DisassociateSubnets` naming no subnet at all.
    NoSubnetNamed,
    /// `DisassociateSubnets` on a firewall protected against subnet changes.
    ProtectedDisassociate,
    /// `AssociateSubnets` on a firewall protected against subnet changes.
    ProtectedAssociate,
}

/// The refused call a row makes: the operation, the request, and the error class and message it
/// must be answered with.
///
/// `mapped` is what the firewall carries at that point and `subnet_ids` the subnets of the
/// row's VPC; `token` is the lock the firewall currently reports, sent with every request so
/// what answers it is the row's own rule and not the optimistic lock — except on the row that
/// is about that lock.
fn refused_call(
    refused: Refused,
    firewall_arn: &str,
    subnet_ids: &[String],
    mapped: &[String],
    token: &str,
) -> (&'static str, Value, &'static str, String) {
    match refused {
        Refused::LastMapping => {
            // Named in the reverse of the order the firewall reports them, because the refusal
            // names the REQUEST's own entries in the request's order.
            let named: Vec<String> = mapped.iter().rev().cloned().collect();
            (
                "DisassociateSubnets",
                json!({
                    "FirewallArn": firewall_arn,
                    "SubnetIds": named,
                    "UpdateToken": token,
                }),
                "InvalidRequestException",
                last_mapping_message(&named),
            )
        }
        Refused::RepeatedSubnet => (
            "DisassociateSubnets",
            json!({
                "FirewallArn": firewall_arn,
                "SubnetIds": [subnet_ids[0], subnet_ids[0]],
                "UpdateToken": token,
            }),
            "InvalidRequestException",
            format!(
                "Subnet is specified more than once, parameter: [{subnet_id}]",
                subnet_id = subnet_ids[0],
            ),
        ),
        Refused::StaleToken => (
            "DisassociateSubnets",
            json!({
                "FirewallArn": firewall_arn,
                "SubnetIds": [subnet_ids[0]],
                "UpdateToken": FOREIGN_TOKEN,
            }),
            "InvalidTokenException",
            "Update token isn't valid.".to_string(),
        ),
        Refused::NoSubnetNamed => (
            "DisassociateSubnets",
            json!({
                "FirewallArn": firewall_arn,
                "SubnetIds": [],
                "UpdateToken": token,
            }),
            "InvalidRequestException",
            "Specify at least one subnet.".to_string(),
        ),
        Refused::ProtectedDisassociate => (
            "DisassociateSubnets",
            json!({
                "FirewallArn": firewall_arn,
                "SubnetIds": [subnet_ids[0]],
                "UpdateToken": token,
            }),
            "InvalidOperationException",
            change_protected_message("DisassociateSubnets"),
        ),
        Refused::ProtectedAssociate => (
            "AssociateSubnets",
            json!({
                "FirewallArn": firewall_arn,
                "SubnetMappings": [{ "SubnetId": subnet_ids[1] }],
                "UpdateToken": token,
            }),
            "InvalidOperationException",
            change_protected_message("AssociateSubnets"),
        ),
    }
}

/// One row of the table.
struct Case {
    label: &'static str,
    vpc_cidr: &'static str,
    /// Two subnets, each in an Availability Zone of its own.
    subnet_cidrs: &'static [&'static str],
    /// How many of them the firewall carries when the refused call is made.
    mapped: usize,
    /// Whether the firewall is protected against subnet changes at that point.
    protected: bool,
    refused: Refused,
}

/// RULE: a refused subnet-mapping change performs nothing — in this service's records and in
/// the firewall endpoints Amazon EC2 holds alike — and the walk goes on from exactly where it
/// was: the next mapping change is served, and the firewall's delete leaves the subnets and the
/// VPC free.
#[tokio::test]
async fn a_refused_mapping_change_takes_nothing_away_in_either_service() {
    let cases = [
        Case {
            label: "the only mapping, named by itself",
            vpc_cidr: "10.97.0.0/16",
            subnet_cidrs: &["10.97.1.0/24", "10.97.2.0/24"],
            mapped: 1,
            protected: false,
            refused: Refused::LastMapping,
        },
        Case {
            label: "both mappings, named in reverse",
            vpc_cidr: "10.98.0.0/16",
            subnet_cidrs: &["10.98.1.0/24", "10.98.2.0/24"],
            mapped: 2,
            protected: false,
            refused: Refused::LastMapping,
        },
        Case {
            label: "one subnet named twice",
            vpc_cidr: "10.99.0.0/16",
            subnet_cidrs: &["10.99.1.0/24", "10.99.2.0/24"],
            mapped: 2,
            protected: false,
            refused: Refused::RepeatedSubnet,
        },
        Case {
            label: "a token the firewall does not carry",
            vpc_cidr: "10.100.0.0/16",
            subnet_cidrs: &["10.100.1.0/24", "10.100.2.0/24"],
            mapped: 2,
            protected: false,
            refused: Refused::StaleToken,
        },
        Case {
            label: "no subnet named at all",
            vpc_cidr: "10.101.0.0/16",
            subnet_cidrs: &["10.101.1.0/24", "10.101.2.0/24"],
            mapped: 1,
            protected: false,
            refused: Refused::NoSubnetNamed,
        },
        Case {
            label: "subnet change protection blocks the removal",
            vpc_cidr: "10.102.0.0/16",
            subnet_cidrs: &["10.102.1.0/24", "10.102.2.0/24"],
            mapped: 2,
            protected: true,
            refused: Refused::ProtectedDisassociate,
        },
        Case {
            label: "subnet change protection blocks the addition",
            vpc_cidr: "10.103.0.0/16",
            subnet_cidrs: &["10.103.1.0/24", "10.103.2.0/24"],
            mapped: 1,
            protected: true,
            refused: Refused::ProtectedAssociate,
        },
    ];

    for case in cases {
        let label = case.label;
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let (vpc_id, subnet_ids) =
            vpc_with_subnets(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;

        let policy_arn = harness.shared_policy("inert-refusal-policy").await;
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": "inert-refusal-fw",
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
        if case.mapped > 1 {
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
        if case.protected {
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

        let before = snapshot(&harness, &ec2, label, &firewall_arn, &vpc_id).await;
        assert_eq!(
            before.mapped.len(),
            case.mapped,
            "case {label:?}: the firewall must carry {count} mapping(s) before the refused \
             call, it reports {mapped:?}",
            count = case.mapped,
            mapped = before.mapped
        );
        assert_eq!(
            before.held.len(),
            case.mapped,
            "case {label:?}: Amazon EC2 must hold one firewall endpoint per mapping, it holds \
             {held:?}",
            held = before.held
        );

        let (target, request, code, message) = refused_call(
            case.refused,
            &firewall_arn,
            &subnet_ids,
            &before.mapped,
            &before.token,
        );
        let (status, body) = harness.call(target, &request).await;
        assert_eq!(
            status, 400,
            "case {label:?}: {target} must be refused with HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {label:?}: {target} must be refused {code}, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            message,
            "case {label:?}: {target} carries the wrong refusal text"
        );

        // The refusal performed nothing: both services hold what they held.
        let after = snapshot(&harness, &ec2, label, &firewall_arn, &vpc_id).await;
        assert_eq!(
            after, before,
            "case {label:?}: the refused {target} must leave both services as they were, got \
             {after:?}"
        );

        // And the walk goes on from there: the change the client makes next is served, and the
        // endpoint of the mapping it removes is gone from Amazon EC2.
        if case.protected {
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
        if case.mapped == 1 {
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
        let both = describe(&harness, &firewall_arn).await;
        let endpoint_of_first = attachment_endpoints(&both)
            .into_iter()
            .find(|(subnet_id, _)| subnet_id == &subnet_ids[0])
            .map(|(_, endpoint_id)| endpoint_id)
            .unwrap_or_else(|| {
                panic!("case {label:?}: expected an attachment in {subnet:?}", subnet = subnet_ids[0])
            });
        let disassociated = harness
            .ok(
                "DisassociateSubnets",
                &json!({
                    "FirewallArn": firewall_arn,
                    "SubnetIds": [subnet_ids[0]],
                    "UpdateToken": string_at(&both, &["UpdateToken"]),
                }),
            )
            .await;
        let left: Vec<String> = disassociated["SubnetMappings"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {label:?}: expected SubnetMappings in {disassociated:?}")
            })
            .iter()
            .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
            .collect();
        assert_eq!(
            left,
            subnet_ids[1..].to_vec(),
            "case {label:?}: the served removal must leave the other subnet mapped"
        );
        let held = endpoints_in_vpc(&ec2, label, &vpc_id).await;
        assert!(
            !held.contains(&endpoint_of_first),
            "case {label:?}: the endpoint {endpoint_of_first} of the removed mapping must be \
             gone from Amazon EC2, it holds {held:?}"
        );

        // Nothing the refusal touched is left holding the network: with the firewall deleted,
        // Amazon EC2 holds no endpoint of it and the subnets and the VPC are the caller's to
        // delete.
        harness
            .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        let held = endpoints_in_vpc(&ec2, label, &vpc_id).await;
        assert!(
            held.is_empty(),
            "case {label:?}: the deleted firewall must take every endpoint of {vpc_id} with it, \
             Amazon EC2 holds {held:?}"
        );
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
