// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW MUCH work one read of a firewall does in the service that owns its
//! endpoints, and for the convergence that work has to deliver.
//!
//! RULE under test: **a read converges the firewall it reports, and only that one** — a
//! `DescribeFirewall` drives the firewall endpoint of each of THAT firewall's attachments into
//! its subnet in Amazon EC2 and asks EC2 nothing about any other firewall, so the peer work one
//! call does is bounded by the Availability Zones that one firewall spans however many
//! firewalls the account holds; and because every firewall's own read drives its own pass, none
//! is left unsettled.
//!
//! Why it matters: each ask of another service of this emulator is awaited under a bound before
//! it counts as unanswered, so a read whose ask count grows with the store is a read that can
//! outlive any client's patience once one of those asks does not come back — the caller then
//! cannot tell a slow answer from one that is never coming, and every later call on the
//! resource queues behind it.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets and
//! the endpoint network interfaces a firewall endpoint stands up are ITS resources: what EC2
//! holds in a subnet is the observable record of the asks a read made, and every id asserted on
//! is the id EC2 minted.
//!
//! The waits below are poll loops on the CONDITION with a generous deadline, never a fixed
//! sleep: what they pin is that the condition holds, not how fast the host is.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::harness::{string_at, Harness};

/// How long a condition of this walk is given before it counts as never reached. Far beyond the
/// span any of these transitions takes; it bounds a hang, it is not a budget.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a condition that has not held yet.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The terminal status a firewall whose endpoints have finished provisioning carries
/// (`smithy_query(query="shape",shape="FirewallStatusValue")`: `PROVISIONING | DELETING |
/// READY`), which `Attachment$Status` also reports once "the endpoint is available to handle
/// network traffic".
const READY: &str = "READY";

/// One VPC with one subnet in the Region's first Availability Zone, created through Amazon
/// EC2's own API; both ids are the ones EC2 minted.
async fn create_network(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_cidr: &str,
    subnet_cidr: &str,
) -> (String, String) {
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
    let created = ec2
        .create_subnet()
        .vpc_id(&vpc_id)
        .cidr_block(subnet_cidr)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must create the subnet {subnet_cidr}: {error:?}")
        });
    let subnet_id = created
        .subnet()
        .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must report the subnet it minted"))
        .to_string();
    (vpc_id, subnet_id)
}

/// The network interfaces Amazon EC2 holds in `subnet_id`, which is where the endpoint a
/// firewall has instantiated in that subnet shows up.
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

/// Whether a `DescribeFirewall` response reports the firewall AND every attachment it carries in
/// their terminal, in-service state.
fn reports_ready(described: &Value) -> bool {
    let status_ready = described["FirewallStatus"]["Status"].as_str() == Some(READY);
    let attachments = described["FirewallStatus"]["SyncStates"]
        .as_object()
        .map(|sync_states| {
            sync_states
                .values()
                .all(|sync_state| sync_state["Attachment"]["Status"].as_str() == Some(READY))
        })
        .unwrap_or(false);
    status_ready && attachments
}

/// Poll `DescribeFirewall` by ARN until it reports the firewall ready, and answer that response.
async fn ready_firewall(harness: &Harness, case: &str, firewall_arn: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = harness
            .ok("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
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

/// Create a firewall named `name` on the one subnet of its own VPC, and answer its ARN.
async fn create_firewall(
    harness: &Harness,
    policy_arn: &str,
    name: &str,
    vpc_id: &str,
    subnet_id: &str,
) -> String {
    let created = harness
        .ok(
            "CreateFirewall",
            &json!({
                "FirewallName": name,
                "FirewallPolicyArn": policy_arn,
                "VpcId": vpc_id,
                "SubnetMappings": [{ "SubnetId": subnet_id }],
                "DeleteProtection": false,
                "SubnetChangeProtection": false,
                "FirewallPolicyChangeProtection": false,
            }),
        )
        .await;
    string_at(&created, &["Firewall", "FirewallArn"]).to_string()
}

/// RULE: a read converges the firewall it reports and no other — the firewall `DescribeFirewall`
/// names reaches `READY` with its endpoint actually in its subnet in Amazon EC2, while EC2 holds
/// nothing in any other firewall's subnet, because that read asked EC2 nothing about them; each
/// of those firewalls then settles on its own read, so the convergence is complete and the work
/// one call does stays bounded by one firewall's attachments.
///
/// The table spans what the rule generalises over: HOW MANY other firewalls the account holds
/// while the subject is read (one, two, three — each with its own VPC, subnet and address
/// ranges), and WHERE the subject sits in that store (first created, and last).
#[tokio::test]
async fn a_read_settles_the_firewall_it_reports_and_asks_nothing_about_the_others() {
    struct Case {
        label: &'static str,
        /// The `/16` second octet each firewall's own VPC takes, the subject's first.
        octets: &'static [u8],
        /// Whether the subject is created AFTER the others rather than before them.
        subject_last: bool,
    }
    let cases = [
        Case {
            label: "one other firewall, subject created first",
            octets: &[100, 101],
            subject_last: false,
        },
        Case {
            label: "two other firewalls, subject created last",
            octets: &[102, 103, 104],
            subject_last: true,
        },
        Case {
            label: "three other firewalls, subject created first",
            octets: &[105, 106, 107, 108],
            subject_last: false,
        },
    ];

    for case in cases {
        let label = case.label;
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let policy_arn = harness.shared_policy("read-scope-policy").await;

        // One firewall per entry, each on a subnet of its own VPC. The subject is the row's
        // first entry; `subject_last` decides whether it is also the last one created.
        let mut networks = Vec::with_capacity(case.octets.len());
        for octet in case.octets {
            networks.push(
                create_network(
                    &ec2,
                    label,
                    &format!("10.{octet}.0.0/16"),
                    &format!("10.{octet}.1.0/24"),
                )
                .await,
            );
        }
        let order: Vec<usize> = if case.subject_last {
            (1..case.octets.len()).chain(std::iter::once(0)).collect()
        } else {
            (0..case.octets.len()).collect()
        };
        let mut firewall_arns = vec![String::new(); case.octets.len()];
        for index in order {
            let (vpc_id, subnet_id) = &networks[index];
            firewall_arns[index] = create_firewall(
                &harness,
                &policy_arn,
                &format!("read-scope-fw-{index}"),
                vpc_id,
                subnet_id,
            )
            .await;
        }

        // The subject's own read drives its endpoint into its subnet and reports it in service.
        let ready = ready_firewall(&harness, label, &firewall_arns[0]).await;
        let subject_subnet = &networks[0].1;
        assert_eq!(
            interfaces_in_subnet(&ec2, label, subject_subnet).await.len(),
            1,
            "case {label:?}: the read must put the reported firewall's endpoint in \
             {subject_subnet}, firewall {ready:?}"
        );

        // And it asked Amazon EC2 nothing about the firewalls it does not report: their
        // provisioning is just as due by now, and EC2 holds nothing in any of their subnets.
        for (index, (_, subnet_id)) in networks.iter().enumerate().skip(1) {
            assert_eq!(
                interfaces_in_subnet(&ec2, label, subnet_id).await,
                Vec::<String>::new(),
                "case {label:?}: reading firewall 0 must ask Amazon EC2 nothing about firewall \
                 {index}, so {subnet_id} must still be empty"
            );
        }

        // Nothing is left unsettled by that: each of them converges on its own read, and then
        // holds its own subnet.
        for (index, (_, subnet_id)) in networks.iter().enumerate().skip(1) {
            let settled = ready_firewall(&harness, label, &firewall_arns[index]).await;
            assert_eq!(
                interfaces_in_subnet(&ec2, label, subnet_id).await.len(),
                1,
                "case {label:?}: firewall {index} must settle on its own read, got {settled:?}"
            );
        }
    }
}
