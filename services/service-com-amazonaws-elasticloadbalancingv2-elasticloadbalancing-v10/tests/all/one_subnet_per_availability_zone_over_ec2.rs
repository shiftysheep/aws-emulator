// SPDX-License-Identifier: CC0-1.0

//! A load balancer is attached to ONE subnet per Availability Zone, read END TO END over the
//! wire with Amazon EC2 — which holds the subnets and says which zone each is in — mounted
//! beside this service.
//!
//! RULE: a load balancer has one node per zone, so a placement naming two subnets of one zone is
//! a configuration no load balancer can hold: `CreateLoadBalancer` refuses it with the modelled
//! `InvalidConfigurationRequest` (HTTP 400) and creates nothing, and `SetSubnets` refuses it and
//! the load balancer keeps the subnets it had — and every zone a read reports is a zone of its
//! own.
//!
//! The table varies what the rule generalises over: how many subnets the request names, which of
//! them share a zone and in which position, and whether the placement is spelled as `Subnets` or
//! as `SubnetMappings`. Every row names subnets of ONE VPC, so the zone rule is the only one it
//! breaks.
//!
//! Which zone a subnet is in is EC2's to say, so every subnet below is one EC2 minted and
//! reports. This suite needs both services on one engine and nothing else, so it runs on the
//! two-service emulator this crate's own test binary builds
//! (`target_security_group_health_check::emulator_with_ec2`) rather than on the whole assembled
//! router, whose one test target links every service crate of the workspace.
//!
//! The wire harness (`action`, `call`, `p`) comes from `provisioning_loop`, the EC2 front door
//! (`ec2_ok`, `reported`) from `target_security_group_health_check`, the zone-block reader from
//! `mapped_address_in_subnet_range_over_ec2` and the unescaper from
//! `relayed_ec2_security_group_fault`; nothing here restates them.

use smithy_server_runtime::MultiServiceRouter;

use crate::mapped_address_in_subnet_range_over_ec2::every_text;
use crate::provisioning_loop::{action, call, p, Reply};
use crate::relayed_ec2_security_group_fault::message;
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// The awsQuery code of `InvalidConfigurationRequestException`, which the model binds to
/// HTTP 400 (`smithy_query(query="operation",operation="SetSubnets")`).
const INVALID_CONFIGURATION_REQUEST: &str = "InvalidConfigurationRequest";

/// The refusal Elastic Load Balancing words a placement naming two subnets of one zone with.
const ONE_SUBNET_PER_ZONE: &str =
    "A load balancer cannot be attached to multiple subnets in the same Availability Zone";

/// The VPC every row runs in, and the zones its subnets are created in: one subnet each in
/// three zones and a SECOND subnet in the first of them, so any placement naming both the first
/// and the last names two subnets of one zone.
const VPC_CIDR: &str = "10.107.0.0/16";
const ZONES: [&str; 4] = ["us-west-2a", "us-west-2b", "us-west-2c", "us-west-2a"];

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

/// One row of the replacement table: the case, which subnets the request names — as indices into
/// the suite's own subnets, one per zone plus a second one in the first zone — and whether the
/// placement is accepted.
struct Row {
    case: &'static str,
    named: &'static [usize],
    spelling: Spelling,
    accepted: bool,
}

/// Index 0, 1 and 2 are one subnet each in zones a, b and c; index 3 is a SECOND subnet in zone
/// a, so any row naming both 0 and 3 names two subnets of one zone.
const ROWS: &[Row] = &[
    Row {
        case: "two subnets in two zones",
        named: &[0, 1],
        spelling: Spelling::Subnets,
        accepted: true,
    },
    Row {
        case: "two subnets in one zone",
        named: &[0, 3],
        spelling: Spelling::Subnets,
        accepted: false,
    },
    Row {
        case: "the mirror: the second subnet of that zone named first",
        named: &[3, 0],
        spelling: Spelling::Subnets,
        accepted: false,
    },
    Row {
        case: "three subnets in three zones",
        named: &[0, 1, 2],
        spelling: Spelling::Subnets,
        accepted: true,
    },
    Row {
        case: "three subnets, two of them in one zone",
        named: &[0, 1, 3],
        spelling: Spelling::Subnets,
        accepted: false,
    },
    Row {
        case: "mappings naming two subnets of one zone",
        named: &[0, 3],
        spelling: Spelling::Mappings,
        accepted: false,
    },
    Row {
        case: "mappings naming one subnet per zone",
        named: &[1, 2],
        spelling: Spelling::Mappings,
        accepted: true,
    },
];

/// One request carrying `params` beside its action.
async fn driven(router: &MultiServiceRouter, name: &str, params: &[(String, String)]) -> Reply {
    let mut form = action(name);
    form.extend(params.iter().cloned());
    call(router, &form).await
}

/// The text of every element named `tag` in what `DescribeLoadBalancers` reports for `arn`,
/// sorted so a row compares sets rather than the order of the zone blocks.
async fn reported_for(router: &MultiServiceRouter, arn: &str, tag: &str) -> Vec<String> {
    let read = driven(
        router,
        "DescribeLoadBalancers",
        &[p("LoadBalancerArns.member.1", arn)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "the load balancer must be readable back, got {} with {}",
        read.status, read.body
    );
    let mut found = every_text(&read.body, tag);
    found.sort();
    found
}

#[tokio::test]
async fn a_placement_naming_two_subnets_of_one_zone_is_refused() {
    let router = emulator_with_ec2();

    // One VPC, with one subnet in each of three zones and a SECOND subnet in the first of them —
    // created through EC2 itself, so every zone below is one EC2 reported.
    let created = ec2_ok(&router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets: Vec<String> = Vec::new();
    for (index, zone) in ZONES.iter().enumerate() {
        let created = ec2_ok(
            &router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", &format!("10.107.{}.0/24", index + 1)),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }

    // A create naming two subnets of one zone places nothing.
    // (case, the subnets the create names, whether it is accepted)
    let create_rows: Vec<(&str, Vec<String>, bool)> = vec![
        (
            "a create in two subnets of two zones",
            vec![subnets[0].clone(), subnets[1].clone()],
            true,
        ),
        (
            "a create in two subnets of one zone",
            vec![subnets[0].clone(), subnets[3].clone()],
            false,
        ),
        (
            "a create in three subnets, two of them in one zone",
            vec![subnets[3].clone(), subnets[1].clone(), subnets[0].clone()],
            false,
        ),
    ];
    for (index, (case, named, accepted)) in create_rows.iter().enumerate() {
        let name = format!("one-subnet-per-zone-{index}");
        let mut params = vec![p("Name", &name), p("Scheme", "internal")];
        params.extend(placement(Spelling::Subnets, named));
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
            (answer.status, answer.error_code(), message(&answer)),
            (
                400,
                INVALID_CONFIGURATION_REQUEST.to_string(),
                ONE_SUBNET_PER_ZONE.to_string()
            ),
            "case {case:?}: expected 400 {INVALID_CONFIGURATION_REQUEST} \
             {ONE_SUBNET_PER_ZONE:?}, got {}",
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

    // Nor does a replacement attach one to two subnets of one zone.
    let described = driven(
        &router,
        "DescribeLoadBalancers",
        &[p("Names.member.1", "one-subnet-per-zone-0")],
    )
    .await;
    let arn = described
        .text("LoadBalancerArn")
        .expect("the created load balancer reports its ARN");

    for row in ROWS {
        let named: Vec<String> = row
            .named
            .iter()
            .map(|index| subnets[*index].clone())
            .collect();
        let before = reported_for(&router, &arn, "SubnetId").await;
        let mut params = vec![p("LoadBalancerArn", &arn)];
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
                (answer.status, answer.error_code(), message(&answer)),
                (
                    400,
                    INVALID_CONFIGURATION_REQUEST.to_string(),
                    ONE_SUBNET_PER_ZONE.to_string()
                ),
                "case {:?}: expected 400 {INVALID_CONFIGURATION_REQUEST} \
                 {ONE_SUBNET_PER_ZONE:?}, got {}",
                row.case,
                answer.body
            );
            // A refused replacement leaves the load balancer where it was.
            expected = before.clone();
        }
        let after = reported_for(&router, &arn, "SubnetId").await;
        assert_eq!(
            after, expected,
            "case {:?}: expected the load balancer to be placed in {expected:?}, got {after:?}",
            row.case
        );
        // And every zone it reports is a zone of its own, whatever the row asked for.
        let zones = reported_for(&router, &arn, "ZoneName").await;
        let mut distinct = zones.clone();
        distinct.dedup();
        assert_eq!(
            zones, distinct,
            "case {:?}: expected one zone per subnet, got {zones:?}",
            row.case
        );
    }
}
