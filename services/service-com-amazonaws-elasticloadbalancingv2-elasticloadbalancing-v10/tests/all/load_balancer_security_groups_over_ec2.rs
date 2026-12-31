// SPDX-License-Identifier: CC0-1.0

//! The security groups a load balancer CARRIES, read against the account's own VPCs — the
//! relocated form of the suite that drove this over the assembled router, now driven on the two
//! services this crate's own test target mounts.
//!
//! RULE under test: **a load balancer of a family whose load balancers are always governed by a
//! security group carries one from the moment it exists, so a create that names no
//! `SecurityGroups` is placed in the DEFAULT security group of the VPC its subnets are in — the
//! group Amazon EC2 created with that VPC — while a create that names groups carries exactly
//! those, and a family that may carry none reports no `SecurityGroups` member at all.** The
//! member is an optional list, so an absent one and an empty one are different answers to whether
//! this load balancer has security groups.
//!
//! Which group is a VPC's default one is Amazon EC2's to say, so every row runs against VPCs
//! created through EC2 itself and compares what `DescribeLoadBalancers` reports against what EC2
//! answers for `group-name=default` in that VPC — never a value this suite made up. That is why
//! the suite needs both services: with no EC2 to ask, nothing is known about the VPC's groups and
//! none is attached. This crate's own test target mounts them on one engine
//! (`target_security_group_health_check::emulator_with_ec2`), which is where the rows live now.
//!
//! The rows span what the rule generalises over: the FAMILY (an Application Load Balancer must
//! have a group; a Network Load Balancer may have none; a Gateway Load Balancer carries none at
//! all), the SCHEME (internet-facing, internal, and the family that carries no scheme at all —
//! "you can't specify a scheme for a Gateway Load Balancer"), and whether the request NAMED a
//! group of its own. Every row runs in TWO VPCs, each with its own default group, so no single
//! constant could satisfy both. A last leg REPLACES the groups of a load balancer that took its
//! VPC's default one, because the default is what a create fills rather than a group the service
//! keeps adding.

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// One VPC of the account, with the two subnets a load balancer is placed across and the ids EC2
/// reports for its groups.
struct Vpc {
    subnets: Vec<String>,
    /// The id EC2 answers for `group-name=default` in this VPC.
    default_group: String,
    /// A group of this VPC a request can name instead.
    named_group: String,
}

/// Create one VPC with two subnets and a group of its own, and read the id EC2 gives its default
/// security group.
///
/// The VPC is given an internet gateway, which an internet-facing load balancer of the rows below
/// needs.
async fn seed_vpc(router: &MultiServiceRouter, label: &str, prefix: &str) -> Vpc {
    let created = ec2_ok(
        router,
        "setup",
        "CreateVpc",
        &[p("CidrBlock", &format!("{prefix}.0.0/16"))],
    )
    .await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets = Vec::new();
    for (index, zone) in ["us-west-2a", "us-west-2b"].into_iter().enumerate() {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", &format!("{prefix}.{}.0/24", index + 1)),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    // What EC2 itself calls the default group of this VPC — never a value this suite made up, and
    // read through EC2's own filters.
    let described = ec2_ok(
        router,
        "setup",
        "DescribeSecurityGroups",
        &[
            p("Filter.1.Name", "vpc-id"),
            p("Filter.1.Value.1", &vpc),
            p("Filter.2.Name", "group-name"),
            p("Filter.2.Value.1", "default"),
        ],
    )
    .await;
    let default_group = reported("setup", &described, "groupId");
    let gateway = ec2_ok(router, "setup", "CreateInternetGateway", &[]).await;
    let gateway = reported("setup", &gateway, "internetGatewayId");
    ec2_ok(
        router,
        "setup",
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("GroupName", &format!("elbv2-groups-{label}")),
            p("GroupDescription", "a group a request names"),
            p("VpcId", &vpc),
        ],
    )
    .await;
    let named_group = reported("setup", &created, "groupId");
    Vpc {
        subnets,
        default_group,
        named_group,
    }
}

/// The `SecurityGroups` a body reports, in the order it reports them — `None` when it carries no
/// such member at all, which is the answer for a load balancer that has none.
///
/// An absent member and an empty list are different answers, so the element's own presence is
/// what decides, rather than the number of members under it.
fn reported_groups(body: &str) -> Option<Vec<String>> {
    if !body.contains("<SecurityGroups") {
        return None;
    }
    Some(members(body, "SecurityGroups"))
}

/// The `SecurityGroups` a later READ of the load balancer `arn` names reports.
async fn read_back(router: &MultiServiceRouter, case: &str, arn: &str) -> Option<Vec<String>> {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from the read, got {} body {}",
        reply.status, reply.body
    );
    reported_groups(&reply.body)
}

/// Which groups a row expects, resolved once both VPCs exist.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The default security group of the VPC the load balancer is placed in.
    VpcDefault,
    /// The groups the request named, in that order.
    AsNamed,
    /// No `SecurityGroups` member at all, which is what a load balancer with no security group
    /// reports.
    None,
}

/// One row: the case, the family and scheme the load balancer is created with (`None` where the
/// family carries no scheme), whether the request names the VPC's own group, and what it must
/// then report.
struct Row {
    case: &'static str,
    lb_type: &'static str,
    scheme: Option<&'static str>,
    names_group: bool,
    expected: Expected,
}

/// The rows, in creation order.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer naming no group",
        lb_type: "application",
        scheme: Some("internet-facing"),
        names_group: false,
        expected: Expected::VpcDefault,
    },
    Row {
        case: "an internal application load balancer naming no group",
        lb_type: "application",
        scheme: Some("internal"),
        names_group: false,
        expected: Expected::VpcDefault,
    },
    Row {
        case: "an application load balancer naming a group of its own VPC",
        lb_type: "application",
        scheme: Some("internet-facing"),
        names_group: true,
        expected: Expected::AsNamed,
    },
    Row {
        case: "a network load balancer naming no group",
        lb_type: "network",
        scheme: Some("internet-facing"),
        names_group: false,
        expected: Expected::None,
    },
    Row {
        case: "a network load balancer naming a group of its own VPC",
        lb_type: "network",
        scheme: Some("internal"),
        names_group: true,
        expected: Expected::AsNamed,
    },
    Row {
        case: "a gateway load balancer naming no group",
        lb_type: "gateway",
        scheme: None,
        names_group: false,
        expected: Expected::None,
    },
];

/// RULE: a load balancer carries the groups its create named, and otherwise the default security
/// group of the VPC its subnets are in — or none at all, for a family that carries none.
#[tokio::test]
async fn a_load_balancer_carries_the_groups_it_was_created_with_or_its_vpcs_default() {
    let router = emulator_with_ec2();
    // TWO VPCs, each with its own default group: a load balancer reports the default group of the
    // VPC IT is in, so one constant could not satisfy both.
    let first = seed_vpc(&router, "first", "10.70").await;
    let second = seed_vpc(&router, "second", "10.71").await;
    assert_ne!(
        first.default_group, second.default_group,
        "setup: each VPC has its own default security group, got {:?} twice",
        first.default_group
    );

    for (index, vpc) in [&first, &second].into_iter().enumerate() {
        for (row_index, row) in ROWS.iter().enumerate() {
            let name = format!("lb-groups-{index}-{row_index}");
            let mut form = action("CreateLoadBalancer");
            form.push(p("Name", &name));
            form.push(p("Type", row.lb_type));
            form.push(p("Subnets.member.1", &vpc.subnets[0]));
            form.push(p("Subnets.member.2", &vpc.subnets[1]));
            if let Some(scheme) = row.scheme {
                form.push(p("Scheme", scheme));
            }
            if row.names_group {
                form.push(p("SecurityGroups.member.1", &vpc.named_group));
            }
            let created = call(&router, &form).await;
            assert_eq!(
                created.status, 200,
                "case {:?} in VPC {index}: expected the create to be served, got {} body {}",
                row.case, created.status, created.body
            );
            let arn = created
                .text("LoadBalancerArn")
                .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn", row.case));

            let wanted: Option<Vec<String>> = match row.expected {
                Expected::VpcDefault => Some(vec![vpc.default_group.clone()]),
                Expected::AsNamed => Some(vec![vpc.named_group.clone()]),
                Expected::None => None,
            };
            let case = format!("{} in VPC {index}", row.case);
            assert_eq!(
                read_back(&router, &case, &arn).await,
                wanted,
                "case {case:?}: expected the load balancer to report {wanted:?}"
            );
            // The create answered what the read reports: one load balancer, one group list — or
            // no such member on either, for a load balancer with no security group.
            let answered = reported_groups(&created.body);
            assert_eq!(
                answered, wanted,
                "case {case:?}: the create must answer the groups a later read reports, got \
                 {answered:?}"
            );
        }
    }

    // A caller that REPLACES the groups of a load balancer that took its VPC's default one gets
    // exactly what it named: the default is what a create fills, not a group the service keeps
    // adding.
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "lb-groups-replaced"));
    form.push(p("Subnets.member.1", &first.subnets[0]));
    form.push(p("Subnets.member.2", &first.subnets[1]));
    let created = call(&router, &form).await;
    assert_eq!(
        created.status, 200,
        "setup: the load balancer to reconfigure must be created, got {} body {}",
        created.status, created.body
    );
    let arn = created
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("setup: no LoadBalancerArn in {}", created.body));
    assert_eq!(
        read_back(&router, "before the replacement", &arn).await,
        Some(vec![first.default_group.clone()]),
        "case \"before the replacement\": it took its VPC's default group"
    );
    let mut form = action("SetSecurityGroups");
    form.push(p("LoadBalancerArn", &arn));
    form.push(p("SecurityGroups.member.1", &first.named_group));
    let replaced = call(&router, &form).await;
    assert_eq!(
        replaced.status, 200,
        "case \"the replacement\": expected 200, got {} body {}",
        replaced.status, replaced.body
    );
    assert_eq!(
        read_back(&router, "after the replacement", &arn).await,
        Some(vec![first.named_group.clone()]),
        "case \"after the replacement\": a read reports the groups the caller set"
    );
}
