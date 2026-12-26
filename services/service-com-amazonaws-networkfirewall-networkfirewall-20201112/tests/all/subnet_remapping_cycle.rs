// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a subnet mapping that is taken away and put back again — the one
//! direction of the subnet-mapping walk the sibling suites do not drive.
//!
//! RULE under test: **a firewall's subnet mappings and the Amazon EC2 firewall endpoints
//! behind them move together through every change a client makes, in both directions and
//! however often** — "this request creates an Network Firewall firewall endpoint in each of
//! the subnets" (`AssociateSubnets`) and "this removes the firewall endpoints from the
//! subnets" (`DisassociateSubnets`), so removing a mapping deletes exactly that mapping's
//! endpoint, naming the subnet again instantiates a FRESH endpoint that EC2 holds and the
//! attachment reports, and a removal that would leave the firewall with no mapping at all is
//! refused with HTTP 400 `InvalidRequestException` and changes nothing. Each of those calls
//! is answered from this service's own records straight away, so a client can make the next
//! one as soon as the previous one answered and never polls for a mapping change to land.
//!
//! The sibling suites pin the refusal's own dimensions (`last_mapping_refusal_scope`,
//! `subnet_mapping_minimum`) and the single forward walk (`last_subnet_scenario`,
//! `subnet_walk_convergence`). What these rows add is the REPEAT: the same subnet released
//! and re-acquired, which drives the endpoint create / delete / create cycle in EC2 rather
//! than one create and one delete.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets
//! and the firewall endpoints are ITS resources: every id asserted on is the id EC2 minted,
//! and whether a released subnet is free again is EC2's own `DeleteSubnet`/`DeleteVpc`
//! answer.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{availability_zones, error_code, error_message, string_at, Harness};

/// The fixed sentence the at-least-one-mapping refusal carries, ahead of the subnets the
/// request asked to remove.
const LAST_MAPPING_STEM: &str = "availability zone subnet(s) cannot be removed as firewall must \
                                 have at least one subnet mapping";

/// The refusal text for a request naming `named`, whose only variable part is the bracketed
/// list — the request's own `SubnetIds`, in the order it gave them.
fn last_mapping_message(named: &[String]) -> String {
    format!("{LAST_MAPPING_STEM}, parameter: [{}]", named.join(", "))
}

/// One VPC with one subnet per entry of `subnet_cidrs`, each in an Availability Zone of its
/// own, created through Amazon EC2's own API; every id is the one EC2 minted.
async fn create_network(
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

    let zones = availability_zones(ec2, case).await;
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

/// The VPC endpoint ids Amazon EC2 holds in `vpc_id`.
async fn endpoint_ids_in_vpc(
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

/// The firewall endpoint the attachment in `subnet_id` reports, or `None` where the firewall
/// carries no attachment in that subnet.
fn endpoint_in_subnet(described: &Value, subnet_id: &str) -> Option<String> {
    described["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected FirewallStatus.SyncStates in {described:?}"))
        .values()
        .find(|sync_state| sync_state["Attachment"]["SubnetId"] == json!(subnet_id))
        .map(|sync_state| string_at(sync_state, &["Attachment", "EndpointId"]).to_string())
}

/// RULE: every mapping change a client makes is served from the record at once and carries the
/// EC2 firewall endpoint with it — a removal deletes exactly that mapping's endpoint, naming
/// the subnet again instantiates a fresh one, and a removal that would empty the mapping set
/// is refused with `InvalidRequestException` and changes nothing — however many times the
/// cycle is repeated, after which the firewall's delete gives the whole network back.
///
/// The table spans what the rule generalises over: WHICH mapping is cycled (the one the create
/// placed, one an association added), HOW MANY mappings the firewall keeps while it is cycled
/// (one, two), HOW MANY times the same subnet is released and re-acquired (once, twice), and
/// the subnet ids and address ranges themselves, each row owning its own VPC.
#[tokio::test]
async fn a_released_subnet_mapping_can_be_acquired_again_and_its_endpoint_follows_it() {
    struct Case {
        label: &'static str,
        vpc_cidr: &'static str,
        /// The firewall is created on the FIRST subnet; the others are added by
        /// `AssociateSubnets`.
        subnet_cidrs: &'static [&'static str],
        /// The index in `subnet_cidrs` of the mapping that is released and re-acquired.
        cycled: usize,
        /// How often that mapping is released and re-acquired.
        rounds: usize,
    }
    let cases = [
        Case {
            label: "the created mapping, cycled twice, one mapping left behind",
            vpc_cidr: "10.97.0.0/16",
            subnet_cidrs: &["10.97.1.0/24", "10.97.2.0/24"],
            cycled: 0,
            rounds: 2,
        },
        Case {
            label: "an associated mapping, cycled once, two mappings left behind",
            vpc_cidr: "10.98.0.0/16",
            subnet_cidrs: &["10.98.1.0/24", "10.98.2.0/24", "10.98.3.0/24"],
            cycled: 2,
            rounds: 1,
        },
    ];

    for case in cases {
        let label = case.label;
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let (vpc_id, subnet_ids) =
            create_network(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;

        let policy_arn = harness.shared_policy("remapping-cycle-policy").await;
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": "remapping-cycle-fw",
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

        if subnet_ids.len() > 1 {
            let added: Vec<Value> = subnet_ids[1..]
                .iter()
                .map(|subnet_id| json!({ "SubnetId": subnet_id }))
                .collect();
            harness
                .ok(
                    "AssociateSubnets",
                    &json!({ "FirewallArn": firewall_arn, "SubnetMappings": added }),
                )
                .await;
        }

        let cycled = subnet_ids[case.cycled].clone();
        let mut seen_endpoints: BTreeSet<String> = BTreeSet::new();
        for round in 1..=case.rounds {
            // Whatever round this is, naming every mapping the firewall currently has is
            // refused and leaves the firewall exactly as it was.
            let before = describe(&harness, &firewall_arn).await;
            let all_mapped = mapped_subnets(&before);
            let token = string_at(&before, &["UpdateToken"]).to_string();
            let (status, body) = harness
                .call(
                    "DisassociateSubnets",
                    &json!({
                        "FirewallArn": firewall_arn,
                        "SubnetIds": all_mapped,
                        "UpdateToken": token,
                    }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {label:?} round {round}: removing every mapping {all_mapped:?} must be \
                 refused with HTTP 400, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidRequestException",
                "case {label:?} round {round}: expected InvalidRequestException, got {body:?}"
            );
            assert_eq!(
                error_message(&body),
                last_mapping_message(&all_mapped),
                "case {label:?} round {round}: unexpected refusal text"
            );
            assert_eq!(
                mapped_subnets(&describe(&harness, &firewall_arn).await),
                all_mapped,
                "case {label:?} round {round}: the refusal must leave the mappings as they were"
            );

            // Releasing the cycled mapping is served, and takes exactly its endpoint away.
            let released_endpoint = endpoint_in_subnet(&before, &cycled).unwrap_or_else(|| {
                panic!("case {label:?} round {round}: expected an attachment in {cycled}")
            });
            seen_endpoints.insert(released_endpoint.clone());
            let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
            assert!(
                held.contains(&released_endpoint),
                "case {label:?} round {round}: EC2 must hold {released_endpoint} for {cycled}, it \
                 holds {held:?}"
            );
            let token = string_at(&describe(&harness, &firewall_arn).await, &["UpdateToken"])
                .to_string();
            let served = harness
                .ok(
                    "DisassociateSubnets",
                    &json!({
                        "FirewallArn": firewall_arn,
                        "SubnetIds": [&cycled],
                        "UpdateToken": token,
                    }),
                )
                .await;
            let left: Vec<String> = served["SubnetMappings"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {label:?} round {round}: expected SubnetMappings in {served:?}")
                })
                .iter()
                .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
                .collect();
            let expected_left: Vec<String> = all_mapped
                .iter()
                .filter(|subnet_id| *subnet_id != &cycled)
                .cloned()
                .collect();
            assert_eq!(
                left, expected_left,
                "case {label:?} round {round}: expected the other mappings to remain"
            );
            assert_eq!(
                mapped_subnets(&describe(&harness, &firewall_arn).await),
                expected_left,
                "case {label:?} round {round}: DescribeFirewall must report what was left"
            );
            let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
            assert!(
                !held.contains(&released_endpoint),
                "case {label:?} round {round}: {released_endpoint} must be gone from EC2, it \
                 holds {held:?}"
            );

            // And naming the subnet again puts the mapping back with an endpoint of its own —
            // a FRESH one, the released endpoint having been deleted rather than handed back.
            let reacquired = harness
                .ok(
                    "AssociateSubnets",
                    &json!({
                        "FirewallArn": firewall_arn,
                        "SubnetMappings": [{ "SubnetId": &cycled }],
                    }),
                )
                .await;
            let remapped: Vec<String> = reacquired["SubnetMappings"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {label:?} round {round}: expected SubnetMappings in {reacquired:?}")
                })
                .iter()
                .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
                .collect();
            assert!(
                remapped.contains(&cycled),
                "case {label:?} round {round}: {cycled} must be mapped again, got {remapped:?}"
            );
            let after = describe(&harness, &firewall_arn).await;
            let new_endpoint = endpoint_in_subnet(&after, &cycled).unwrap_or_else(|| {
                panic!(
                    "case {label:?} round {round}: the re-acquired mapping must carry an \
                     attachment, got {after:?}"
                )
            });
            assert!(
                !seen_endpoints.contains(&new_endpoint),
                "case {label:?} round {round}: the re-acquired mapping must carry a fresh \
                 endpoint, got {new_endpoint} which was already used ({seen_endpoints:?})"
            );
            let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
            assert!(
                held.contains(&new_endpoint),
                "case {label:?} round {round}: EC2 must hold the fresh endpoint {new_endpoint}, \
                 it holds {held:?}"
            );
            seen_endpoints.insert(new_endpoint);
        }

        // The firewall's delete gives the whole network back: no endpoint of its own is left
        // in the VPC, and every subnet and the VPC itself can be deleted.
        harness
            .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert!(
            held.is_empty(),
            "case {label:?}: the deleted firewall must take every endpoint of {vpc_id} with it, \
             Amazon EC2 holds {held:?}"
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
