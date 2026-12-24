// SPDX-License-Identifier: CC0-1.0

//! Every subnet a load balancer is placed in belongs to ONE VPC — the load balancer's — read
//! END TO END over the wire with Amazon EC2, which holds the subnets, mounted beside this
//! service.
//!
//! RULE: a load balancer's network interfaces live in the subnets it is placed in and a network
//! interface belongs to exactly one VPC, so a placement that names a subnet of another VPC is a
//! configuration no load balancer can hold: `CreateLoadBalancer` refuses it with the modelled
//! `InvalidConfigurationRequest` (HTTP 400) and creates nothing, and `SetSubnets` refuses it and
//! the load balancer keeps the subnets it had.
//!
//! The table varies what the rule generalises over: how many subnets the request names, which of
//! them is the foreign one and in which position, whether the placement is spelled as `Subnets`
//! or as `SubnetMappings`, the load balancer family (so a one-subnet placement is covered too),
//! and whether the call is the create or the replacement. Every mixed row names one subnet per
//! Availability Zone, so VPC membership is the only rule it breaks.
//!
//! Which VPC a subnet is in is EC2's to say, so every subnet below is one EC2 minted and
//! reports. The rule tabled directly over what EC2 reports, and the wire path with no EC2
//! mounted, are `all/subnet_vpc_membership.rs`; this suite is the end-to-end half, which needs
//! both services on one engine and nothing else, so it runs on the two-service emulator this
//! crate's own test binary builds (`target_security_group_health_check::emulator_with_ec2`)
//! rather than on the whole assembled router, whose one test target links every service crate of
//! the workspace.
//!
//! The wire harness (`action`, `call`, `p`) comes from `provisioning_loop`, the EC2 front door
//! (`ec2_ok`, `reported`) from `target_security_group_health_check` and the zone-block reader
//! from `mapped_address_in_subnet_range_over_ec2`; nothing here restates them.

use smithy_server_runtime::MultiServiceRouter;

use crate::mapped_address_in_subnet_range_over_ec2::every_text;
use crate::provisioning_loop::{action, call, p, Reply};
use crate::relayed_ec2_security_group_fault::message;
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// The awsQuery code of `InvalidConfigurationRequestException`, which the model binds to
/// HTTP 400 (`smithy_query(query="operation",operation="SetSubnets")`).
const INVALID_CONFIGURATION_REQUEST: &str = "InvalidConfigurationRequest";

/// How a row spells the placement it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// `Subnets.member.N`.
    Subnets,
    /// `SubnetMappings.member.N.SubnetId` — the other list the operation takes.
    Mappings,
}

/// The parameters one placement is spelled as, beside `LoadBalancerArn` or `Name`.
fn placement(spelling: Spelling, subnets: &[String]) -> Vec<(String, String)> {
    subnets
        .iter()
        .enumerate()
        .map(|(index, subnet)| {
            let position = index + 1;
            let key = match spelling {
                Spelling::Subnets => format!("Subnets.member.{position}"),
                Spelling::Mappings => format!("SubnetMappings.member.{position}.SubnetId"),
            };
            (key, subnet.clone())
        })
        .collect()
}

/// One row of the replacement table.
struct Row {
    case: &'static str,
    /// Which load balancer the row replaces the subnets of: an index into the ARNs the suite
    /// created (0 — the Application Load Balancer, 1 — the Network Load Balancer).
    load_balancer: usize,
    spelling: Spelling,
    /// The subnets the request names, as `(own, index)` pairs resolved below: `true` means a
    /// subnet of the load balancer's own VPC.
    named: &'static [(bool, usize)],
    /// Whether the placement is accepted.
    accepted: bool,
}

/// Every row of the replacement table, in the order it is driven: each refusal is followed by an
/// accepted placement, so a refused call is shown to leave the operation working.
const ROWS: &[Row] = &[
    Row {
        case: "two subnets of the load balancer's own VPC",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(true, 0), (true, 1)],
        accepted: true,
    },
    Row {
        case: "one own subnet and one of another VPC",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(true, 0), (false, 0)],
        accepted: false,
    },
    Row {
        case: "the subnet of another VPC named first",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(false, 0), (true, 1)],
        accepted: false,
    },
    Row {
        case: "two subnets of another VPC",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(false, 0), (false, 1)],
        accepted: false,
    },
    Row {
        case: "another pair of the own VPC's subnets",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(true, 1), (true, 2)],
        accepted: true,
    },
    Row {
        case: "three subnets, the last of another VPC",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(true, 0), (true, 1), (false, 0)],
        accepted: false,
    },
    Row {
        case: "three subnets of the own VPC",
        load_balancer: 0,
        spelling: Spelling::Subnets,
        named: &[(true, 0), (true, 1), (true, 2)],
        accepted: true,
    },
    Row {
        case: "a mapping naming a subnet of another VPC",
        load_balancer: 0,
        spelling: Spelling::Mappings,
        named: &[(true, 0), (false, 0)],
        accepted: false,
    },
    Row {
        case: "mappings naming the own VPC's subnets",
        load_balancer: 0,
        spelling: Spelling::Mappings,
        named: &[(true, 0), (true, 1)],
        accepted: true,
    },
    Row {
        case: "one subnet of another VPC on a network load balancer",
        load_balancer: 1,
        spelling: Spelling::Subnets,
        named: &[(false, 0)],
        accepted: false,
    },
    Row {
        case: "one subnet of the own VPC on a network load balancer",
        load_balancer: 1,
        spelling: Spelling::Subnets,
        named: &[(true, 2)],
        accepted: true,
    },
];

/// Create one VPC with a subnet per zone named, and answer `(vpc id, subnet ids)`.
async fn vpc_with_subnets(
    router: &MultiServiceRouter,
    cidr_prefix: &str,
    zones: &[&str],
) -> (String, Vec<String>) {
    let created = ec2_ok(
        router,
        "setup",
        "CreateVpc",
        &[p("CidrBlock", &format!("{cidr_prefix}.0.0/16"))],
    )
    .await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets = Vec::new();
    for (index, zone) in zones.iter().enumerate() {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", &format!("{cidr_prefix}.{}.0/24", index + 1)),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    (vpc, subnets)
}

/// The subnet ids `DescribeLoadBalancers` reports for the load balancer `arn` names.
async fn placed_subnets(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, 200,
        "the load balancer must be readable back, got {} with {}",
        read.status, read.body
    );
    let mut subnets = every_text(&read.body, "SubnetId");
    subnets.sort();
    subnets
}

/// One request carrying `params` beside its action.
async fn driven(router: &MultiServiceRouter, name: &str, params: &[(String, String)]) -> Reply {
    let mut form = action(name);
    form.extend(params.iter().cloned());
    call(router, &form).await
}

#[tokio::test]
async fn a_placement_spanning_two_vpcs_is_refused() {
    let router = emulator_with_ec2();

    // The two VPCs every row runs against, created through EC2 itself so every id below is one
    // EC2 minted.
    let (own_vpc, own_subnets) =
        vpc_with_subnets(&router, "10.104", &["us-west-2a", "us-west-2b", "us-west-2c"]).await;
    // The other VPC's subnets are in the zones NO subnet of the load balancer's own VPC is
    // named from below, so every mixed row still names one subnet per Availability Zone.
    let (other_vpc, other_subnets) =
        vpc_with_subnets(&router, "10.105", &["us-west-2c", "us-west-2b"]).await;
    assert_ne!(
        own_vpc, other_vpc,
        "the two VPCs must be distinct, got {own_vpc} and {other_vpc}"
    );
    // The refusal names the VPC the load balancer is in, taken from this service's own state
    // rather than from the request.
    let refusal = format!("All subnets must belong to the same VPC: '{own_vpc}'");

    // A create whose subnets span two VPCs places nothing.
    // (case, the subnets the create names, whether it is accepted)
    let create_rows: Vec<(&str, Vec<String>, bool)> = vec![
        (
            "a create in two subnets of one VPC",
            vec![own_subnets[0].clone(), own_subnets[1].clone()],
            true,
        ),
        (
            "a create mixing two VPCs",
            vec![own_subnets[0].clone(), other_subnets[0].clone()],
            false,
        ),
        (
            "a create mixing two VPCs, the foreign subnet first",
            vec![other_subnets[0].clone(), own_subnets[1].clone()],
            false,
        ),
    ];
    for (index, (case, subnets, accepted)) in create_rows.iter().enumerate() {
        let name = format!("vpc-membership-{index}");
        let mut params = vec![p("Name", &name), p("Scheme", "internal")];
        params.extend(placement(Spelling::Subnets, subnets));
        let answer = driven(&router, "CreateLoadBalancer", &params).await;
        if *accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the create to be accepted, got {} with {}",
                answer.status, answer.body
            );
            continue;
        }
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, INVALID_CONFIGURATION_REQUEST),
            "case {case:?}: expected 400 {INVALID_CONFIGURATION_REQUEST}, got {}",
            answer.body
        );
        // A refused create stores nothing: the name is still free.
        let read = driven(
            &router,
            "DescribeLoadBalancers",
            &[p("Names.member.1", &name)],
        )
        .await;
        assert_eq!(
            (read.status, read.error_code().as_str()),
            (400, "LoadBalancerNotFound"),
            "case {case:?}: a refused create must store no load balancer, got {}",
            read.body
        );
    }

    // Nor does a replacement move a load balancer into another VPC.
    let described = driven(
        &router,
        "DescribeLoadBalancers",
        &[p("Names.member.1", "vpc-membership-0")],
    )
    .await;
    let application = described
        .text("LoadBalancerArn")
        .expect("the created application load balancer reports its ARN");
    let mut network_params = vec![
        p("Name", "vpc-membership-nlb"),
        p("Type", "network"),
        p("Scheme", "internal"),
    ];
    network_params.extend(placement(
        Spelling::Subnets,
        std::slice::from_ref(&own_subnets[0]),
    ));
    let created = driven(&router, "CreateLoadBalancer", &network_params).await;
    assert_eq!(
        created.status, 200,
        "setup: the network load balancer must be created, got {} with {}",
        created.status, created.body
    );
    let network = created
        .text("LoadBalancerArn")
        .expect("the created network load balancer reports its ARN");
    let arns = [application, network];

    for row in ROWS {
        let named: Vec<String> = row
            .named
            .iter()
            .map(|(own, index)| {
                if *own {
                    own_subnets[*index].clone()
                } else {
                    other_subnets[*index].clone()
                }
            })
            .collect();
        let arn = &arns[row.load_balancer];
        let before = placed_subnets(&router, arn).await;
        let mut params = vec![p("LoadBalancerArn", arn)];
        params.extend(placement(row.spelling, &named));
        let answer = driven(&router, "SetSubnets", &params).await;
        let mut expected = named.clone();
        expected.sort();
        if row.accepted {
            assert_eq!(
                answer.status,
                200,
                "case {:?}: expected the replacement to be accepted, got {} with {}",
                row.case,
                answer.status,
                answer.body
            );
        } else {
            assert_eq!(
                (
                    answer.status,
                    answer.error_code(),
                    message(&answer)
                ),
                (
                    400,
                    INVALID_CONFIGURATION_REQUEST.to_string(),
                    refusal.clone()
                ),
                "case {:?}: expected 400 {INVALID_CONFIGURATION_REQUEST} {refusal:?}, got {}",
                row.case,
                answer.body
            );
            // A refused replacement leaves the load balancer where it was.
            expected = before.clone();
        }
        let after = placed_subnets(&router, arn).await;
        assert_eq!(
            after, expected,
            "case {:?}: expected the load balancer to be placed in {expected:?}, got {after:?}",
            row.case
        );
    }
}
