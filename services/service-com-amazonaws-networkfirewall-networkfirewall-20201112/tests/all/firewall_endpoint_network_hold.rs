// SPDX-License-Identifier: CC0-1.0

//! What a deleted firewall takes out of Amazon EC2, and what that leaves the caller able to
//! delete.
//!
//! RULE under test: **a firewall's endpoints in Amazon EC2 are the endpoints EC2 holds for
//! that firewall's own endpoint service, and the firewall's delete takes every one of them** —
//! not only the ids this service recorded for its attachments. Every firewall endpoint of a
//! firewall is an endpoint to the one Gateway Load Balancer endpoint service that firewall is
//! reached through, so that service name is what identifies them in EC2; an endpoint EC2
//! created whose id never reached this service's record (the unanswered-ask case the
//! `firewall_endpoints` module docs state) is one nothing would ever name again. What that
//! buys is the end of the walk: once the firewall is gone, nothing of its is left holding the
//! VPC it filtered in or the subnets it was mapped to, so the caller's own `DeleteSubnet` and
//! `DeleteVpc` answer at once instead of refusing for as long as the record is wrong.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets
//! and the firewall endpoints are ITS resources: every id asserted on is the id EC2 minted,
//! and whether the network can still be torn down is EC2's own answer.
//!
//! The tests are tables: each row is one input in the class the rule covers, and every
//! assertion names its row and the actual value.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{availability_zones, string_at, Harness};

/// One VPC with one subnet per entry of `subnet_cidrs`, each in an Availability Zone of its
/// own, created through Amazon EC2's own API.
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

/// The firewall endpoint each attachment of a `DescribeFirewall` response reports, keyed by the
/// subnet it sits in.
fn attached_endpoints(described: &Value) -> Vec<(String, String)> {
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

/// The endpoint service a firewall is reached through, read off Amazon EC2's own record of the
/// endpoint the firewall's first attachment carries.
async fn endpoint_service_of(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    endpoint_id: &str,
) -> String {
    let described = ec2
        .describe_vpc_endpoints()
        .vpc_endpoint_ids(endpoint_id)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report {endpoint_id}: {error:?}")
        });
    described
        .vpc_endpoints()
        .first()
        .and_then(::aws_sdk_ec2::types::VpcEndpoint::service_name)
        .unwrap_or_else(|| panic!("case {case:?}: the endpoint must report its service"))
        .to_string()
}

/// RULE: what a deleted firewall takes out of Amazon EC2 is every endpoint EC2 holds for that
/// firewall's endpoint service — the ones its attachments named and the ones they did not — so
/// the VPC and the subnets it used are the caller's to delete once it is gone.
///
/// The table spans what the rule generalises over: how many endpoints EC2 holds for the
/// firewall that its record does NOT name (none — the ordinary walk — one, and two), and how
/// many subnets the firewall was mapped to when it was deleted (one, and two, the second added
/// by `AssociateSubnets` after the create, as a client adds one to a running firewall).
#[tokio::test]
async fn a_deleted_firewall_takes_every_endpoint_amazon_ec2_holds_for_it() {
    struct Case {
        label: &'static str,
        vpc_cidr: &'static str,
        /// The firewall is created on the FIRST subnet; any others are added by
        /// `AssociateSubnets`.
        subnet_cidrs: &'static [&'static str],
        /// How many endpoints to this firewall's service EC2 holds that the record never
        /// named — the state an endpoint create whose answer never came back leaves behind.
        unrecorded: usize,
    }
    let cases = [
        Case {
            label: "one mapping, nothing unrecorded",
            vpc_cidr: "10.94.0.0/16",
            subnet_cidrs: &["10.94.1.0/24"],
            unrecorded: 0,
        },
        Case {
            label: "two mappings, nothing unrecorded",
            vpc_cidr: "10.95.0.0/16",
            subnet_cidrs: &["10.95.1.0/24", "10.95.2.0/24"],
            unrecorded: 0,
        },
        Case {
            label: "one mapping, one unrecorded endpoint",
            vpc_cidr: "10.96.0.0/16",
            subnet_cidrs: &["10.96.8.0/24"],
            unrecorded: 1,
        },
        Case {
            label: "two mappings, two unrecorded endpoints",
            vpc_cidr: "10.97.0.0/16",
            subnet_cidrs: &["10.97.16.0/24", "10.97.17.0/24"],
            unrecorded: 2,
        },
    ];

    for case in cases {
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let label = case.label;
        let (vpc_id, subnet_ids) =
            create_network(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;
        let policy_arn = harness.shared_policy("endpoint-sweep-policy").await;
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": "endpoint-sweep-fw",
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

        // Every attachment carries an endpoint Amazon EC2 holds in the firewall's VPC.
        let described = harness
            .ok("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        let attached = attached_endpoints(&described);
        assert_eq!(
            attached.len(),
            subnet_ids.len(),
            "case {label:?}: expected an attachment per mapped subnet, got {attached:?}"
        );
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        for (subnet_id, endpoint_id) in &attached {
            assert!(
                held.contains(endpoint_id),
                "case {label:?}: Amazon EC2 must hold {endpoint_id}, the endpoint of \
                 {subnet_id}, it holds {held:?}"
            );
        }

        // The endpoints an unanswered create leaves behind: EC2 holds them for this firewall's
        // endpoint service and no attachment of the record names any of them.
        let service_name = endpoint_service_of(&ec2, label, &attached[0].1).await;
        for index in 0..case.unrecorded {
            ec2.create_vpc_endpoint()
                .vpc_id(&vpc_id)
                .service_name(&service_name)
                .vpc_endpoint_type(::aws_sdk_ec2::types::VpcEndpointType::GatewayLoadBalancer)
                // An Amazon EC2 `ClientToken` is at most 64 ASCII characters, so the token
                // names the service by its own id label rather than by the whole service name.
                .client_token(format!(
                    "{}-unrecorded-{index}",
                    service_name.split('.').next_back().unwrap_or(&service_name)
                ))
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {label:?}: EC2 must create the unrecorded endpoint: {error:?}")
                });
        }
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert_eq!(
            held.len(),
            attached.len() + case.unrecorded,
            "case {label:?}: expected the firewall's {mapped} endpoint(s) plus {extra} \
             unrecorded one(s), Amazon EC2 holds {held:?}",
            mapped = attached.len(),
            extra = case.unrecorded
        );

        // The firewall goes, and takes every one of them with it.
        harness
            .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert!(
            held.is_empty(),
            "case {label:?}: the deleted firewall must take every endpoint Amazon EC2 holds \
             for it, it still holds {held:?}"
        );

        // Which is what leaves the network the caller's to tear down, with no refusal to wait
        // out: the subnets first, then the VPC.
        for subnet_id in &subnet_ids {
            ec2.delete_subnet()
                .subnet_id(subnet_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {label:?}: nothing of the deleted firewall's may hold \
                         {subnet_id}: {error:?}"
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
