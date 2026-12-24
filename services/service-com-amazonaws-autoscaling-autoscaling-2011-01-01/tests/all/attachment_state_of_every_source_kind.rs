// SPDX-License-Identifier: CC0-1.0

//! The STATE an Auto Scaling group reports an attachment in, for every kind of traffic source
//! and through every read that reports it.
//!
//! The rule under test: an attachment every instance of the group is registered with — which a
//! group holding NO instance is, vacuously — is reported `Added` while it waits for the
//! Elastic Load Balancing health check that would put it in service ("`Added` - all Auto
//! Scaling instances are registered with the load balancer"), and `InService` only once a
//! registration of one of the group's instances has passed such a check ("`InService` - at
//! least one Auto Scaling instance passed an `ELB` health check") or the attachment is the one
//! the group's own create made ("note that the load balancer enters this state immediately if
//! you attach it in the `CreateAutoScalingGroup` API call",
//! `smithy_query(query="doc",shape="LoadBalancerState",member="State")`, and the same two
//! sentences on `LoadBalancerTargetGroupState$State` and `TrafficSourceState$State`). So an
//! `Attach*` call's attachment of a group with nothing behind it stands in `Added`, whatever
//! KIND of traffic source it names and whichever read a client asks for it through.
//!
//! The table below spans what the rule generalises over: the kind of source (an Elastic Load
//! Balancing v2 target group, a Classic Load Balancer, a VPC Lattice target group — the
//! catalog of `TrafficSourceIdentifier$Type`), the member it was named under
//! (`TargetGroupARNs`, `LoadBalancerNames`, `TrafficSources`), whether the group's own create
//! made the attachment or a later `AttachLoadBalancerTargetGroups`, `AttachLoadBalancers` or
//! `AttachTrafficSources` did, the group's `HealthCheckType`, and whether the service that
//! owns the named resource keeps registrations this emulator can read for it at all.
//!
//! Every row reads the attachment back through EVERY read that reports it —
//! `DescribeLoadBalancers`, `DescribeLoadBalancerTargetGroups` and `DescribeTrafficSources` —
//! and requires them to agree: one association is in one state, so a client polling the modern
//! traffic-source read and one polling the per-kind read cannot be told different things. The
//! three services (Auto Scaling, Amazon EC2 and Elastic Load Balancing v2) plus Elastic Load
//! Balancing (Classic) are mounted on ONE engine, so the resources a row names are the ones
//! their owning services hold.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_classic_load_balancer, create_target_group, emulator_with_classic_elb,
    list_members, p, query, seed_subnets, tag_value, vpc_of, SeededSubnet, REGION,
};

/// The launch template every group here launches from, seeded by the shared harness.
const LAUNCH_TEMPLATE: &str = "lt-1";

/// The `LoadBalancerState$State` / `LoadBalancerTargetGroupState$State` /
/// `TrafficSourceState$State` values this suite asserts, from the model's own catalog for the
/// member (`smithy_query(query="doc",shape="TrafficSourceState",member="State")`).
const STATE_ADDED: &str = "Added";
const STATE_IN_SERVICE: &str = "InService";

/// The three `TrafficSourceIdentifier$Type` values an association can be held under, from the
/// model's own catalog for the member
/// (`smithy_query(query="doc",shape="TrafficSourceIdentifier",member="Type")`).
const TYPE_ELB: &str = "elb";
const TYPE_ELBV2: &str = "elbv2";
const TYPE_VPC_LATTICE: &str = "vpc-lattice";

/// The `TargetTypeEnum` value of a target group whose targets are Amazon EC2 instances
/// (`TargetGroup$TargetType`: "`instance` - Targets are specified by instance ID").
const TARGET_TYPE_INSTANCE: &str = "instance";

/// The port the target groups of this suite listen on.
const TARGET_GROUP_PORT: i32 = 80;

/// The `HealthCheckType` values this suite creates groups with, from the catalog the service
/// states for the member (`autoscaling::state::HEALTH_CHECK_TYPES`): `EC2` is the default and
/// `ELB` is what makes the group's health checks Elastic Load Balancing's own.
const HEALTH_CHECK_EC2: &str = "EC2";
const HEALTH_CHECK_ELB: &str = "ELB";

/// What a row's association NAMES, and therefore which member it is written in and which
/// service holds the resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Association {
    /// An Elastic Load Balancing v2 target group, named under `TargetGroupARNs` or attached by
    /// `AttachLoadBalancerTargetGroups`.
    TargetGroup,
    /// A Classic Load Balancer's name, named under `LoadBalancerNames` or attached by
    /// `AttachLoadBalancers`.
    ClassicLoadBalancer,
    /// A traffic source of this `TrafficSourceIdentifier$Type`, named under `TrafficSources` or
    /// attached by `AttachTrafficSources`.
    TrafficSource(&'static str),
}

/// One row: the association, how the group came to hold it, the group's health-check type, and
/// the state every read of that association must then report.
struct Row {
    case: &'static str,
    source: Association,
    /// Whether the group's OWN create made the attachment, rather than a later `Attach*` call.
    in_the_create: bool,
    health_check_type: &'static str,
    expected: &'static str,
}

/// The table. Every group holds NO instance, which is where the question bites: no
/// registration of the group exists for an Elastic Load Balancing health check to have passed,
/// so the state turns only on whether the create made the attachment.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a target group named under TargetGroupARNs in the create",
            source: Association::TargetGroup,
            in_the_create: true,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_IN_SERVICE,
        },
        Row {
            case: "a target group attached by AttachLoadBalancerTargetGroups",
            source: Association::TargetGroup,
            in_the_create: false,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_ADDED,
        },
        Row {
            case: "a target group attached by AttachLoadBalancerTargetGroups, on ELB health \
                   checks",
            source: Association::TargetGroup,
            in_the_create: false,
            health_check_type: HEALTH_CHECK_ELB,
            expected: STATE_ADDED,
        },
        Row {
            case: "a target group named as an elbv2 traffic source in the create",
            source: Association::TrafficSource(TYPE_ELBV2),
            in_the_create: true,
            health_check_type: HEALTH_CHECK_ELB,
            expected: STATE_IN_SERVICE,
        },
        Row {
            case: "a target group attached by AttachTrafficSources",
            source: Association::TrafficSource(TYPE_ELBV2),
            in_the_create: false,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_ADDED,
        },
        Row {
            case: "a VPC Lattice target group named in the create",
            source: Association::TrafficSource(TYPE_VPC_LATTICE),
            in_the_create: true,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_IN_SERVICE,
        },
        Row {
            case: "a VPC Lattice target group attached by AttachTrafficSources",
            source: Association::TrafficSource(TYPE_VPC_LATTICE),
            in_the_create: false,
            health_check_type: HEALTH_CHECK_ELB,
            expected: STATE_ADDED,
        },
        Row {
            case: "a Classic Load Balancer named as an elb traffic source in the create",
            source: Association::TrafficSource(TYPE_ELB),
            in_the_create: true,
            health_check_type: HEALTH_CHECK_ELB,
            expected: STATE_IN_SERVICE,
        },
        Row {
            case: "a Classic Load Balancer attached by AttachTrafficSources",
            source: Association::TrafficSource(TYPE_ELB),
            in_the_create: false,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_ADDED,
        },
        Row {
            case: "a Classic Load Balancer named under LoadBalancerNames in the create",
            source: Association::ClassicLoadBalancer,
            in_the_create: true,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_IN_SERVICE,
        },
        Row {
            case: "a Classic Load Balancer attached by AttachLoadBalancers",
            source: Association::ClassicLoadBalancer,
            in_the_create: false,
            health_check_type: HEALTH_CHECK_EC2,
            expected: STATE_ADDED,
        },
        Row {
            case: "a Classic Load Balancer attached by AttachLoadBalancers, on ELB health checks",
            source: Association::ClassicLoadBalancer,
            in_the_create: false,
            health_check_type: HEALTH_CHECK_ELB,
            expected: STATE_ADDED,
        },
    ]
}

/// The ARN of a VPC Lattice target group in this account and Region — the form a `vpc-lattice`
/// source names ("VPC Lattice ARN:
/// `arn:aws:vpc-lattice:us-west-2:123456789012:targetgroup/tg-1234567890123456`",
/// `TrafficSourceIdentifier$Identifier`).
fn lattice_target_group(id: &str) -> String {
    engine::emulator_arn("vpc-lattice", REGION, &format!("targetgroup/{id}"))
}

/// Create the resource a row's association names, where the service that owns it has to HOLD
/// one, and answer the identifier the association is written as.
async fn seed_source(
    router: &MultiServiceRouter,
    row: usize,
    source: Association,
    zone: &str,
    vpc_id: &str,
) -> String {
    match source {
        Association::TargetGroup | Association::TrafficSource(TYPE_ELBV2) => {
            create_target_group(
                router,
                &format!("tg-state-{row}"),
                TARGET_GROUP_PORT,
                TARGET_TYPE_INSTANCE,
                vpc_id,
            )
            .await
        }
        Association::ClassicLoadBalancer | Association::TrafficSource(TYPE_ELB) => {
            let name = format!("clb-state-{row}");
            create_classic_load_balancer(router, REGION, zone, &name).await;
            name
        }
        // A VPC Lattice target group is no resource this emulator holds a store for, so the
        // association names one by ARN and nothing is seeded for it.
        Association::TrafficSource(_) => lattice_target_group(&format!("tg-0123456789abcdef{row}")),
    }
}

/// The `CreateAutoScalingGroup` members that name `identifier` as the row's association.
fn attachment_members(source: Association, identifier: &str) -> Vec<(String, String)> {
    match source {
        Association::TargetGroup => vec![p("TargetGroupARNs.member.1", identifier)],
        Association::ClassicLoadBalancer => vec![p("LoadBalancerNames.member.1", identifier)],
        Association::TrafficSource(kind) => vec![
            p("TrafficSources.member.1.Identifier", identifier),
            p("TrafficSources.member.1.Type", kind),
        ],
    }
}

/// Create one group with no capacity — so it owes no registration and launches nothing —
/// holding whatever the row's create names.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    subnets: &[SeededSubnet],
    health_check_type: &str,
    at_create: &[(String, String)],
) {
    let ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();
    let mut params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", LAUNCH_TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", "2"),
        p("DesiredCapacity", "0"),
        p("HealthCheckType", health_check_type),
        p("VPCZoneIdentifier", ids.join(",")),
    ];
    params.extend_from_slice(at_create);
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating {name:?} expected 200, got {status}: {body}"
    );
}

/// Attach the row's association to a group that was created without it, through the `Attach*`
/// call that writes the member the row names it under.
async fn attach(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source: Association,
    identifier: &str,
) {
    let (action, params) = match source {
        Association::TargetGroup => (
            "AttachLoadBalancerTargetGroups",
            vec![
                p("AutoScalingGroupName", name),
                p("TargetGroupARNs.member.1", identifier),
            ],
        ),
        Association::ClassicLoadBalancer => (
            "AttachLoadBalancers",
            vec![
                p("AutoScalingGroupName", name),
                p("LoadBalancerNames.member.1", identifier),
            ],
        ),
        Association::TrafficSource(kind) => (
            "AttachTrafficSources",
            vec![
                p("AutoScalingGroupName", name),
                p("TrafficSources.member.1.Identifier", identifier),
                p("TrafficSources.member.1.Type", kind),
            ],
        ),
    };
    let (status, body) = query(router, action, &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} naming {identifier:?} expected 200, got {status}: {body}"
    );
}

/// The state each read that reports `identifier` answers for it, named by the read it came
/// from. A read that does not report the association at all contributes nothing — the state of
/// an association is asserted only where a client can see it.
async fn reported_states(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    identifier: &str,
) -> Vec<(&'static str, String)> {
    let mut seen: Vec<(&'static str, String)> = Vec::new();
    for (action, list, id_member) in [
        ("DescribeLoadBalancers", "LoadBalancers", "LoadBalancerName"),
        (
            "DescribeLoadBalancerTargetGroups",
            "LoadBalancerTargetGroups",
            "LoadBalancerTargetGroupARN",
        ),
        ("DescribeTrafficSources", "TrafficSources", "Identifier"),
    ] {
        let (status, body) = query(router, action, &[("AutoScalingGroupName", group)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} for {group:?} expected 200, got {status}: {body}"
        );
        for member in list_members(&body, list) {
            if tag_value(member, id_member) == identifier {
                seen.push((action, tag_value(member, "State")));
            }
        }
    }
    seen
}

/// Every row: the state every read reports for the association is `Added` unless the group's
/// own create made it, whatever kind of traffic source it names and whichever read answers for
/// it — and a second read of the same group answers the same thing, because a read moves
/// nothing.
#[tokio::test]
async fn an_attachment_outside_the_create_waits_in_added_whatever_kind_it_is() {
    let (router, engine) = emulator_with_classic_elb();
    let subnets = seed_subnets(&engine, 1);
    let zone = subnets[0].zone.clone();
    let vpc_id = vpc_of(&router, &subnets[0]).await;

    for (index, row) in rows().into_iter().enumerate() {
        let name = format!("asg-source-state-{index}");
        let identifier = seed_source(&router, index, row.source, &zone, &vpc_id).await;
        let members = attachment_members(row.source, &identifier);
        let at_create: &[(String, String)] = if row.in_the_create { &members } else { &[] };
        create_group(
            &router,
            row.case,
            &name,
            &subnets,
            row.health_check_type,
            at_create,
        )
        .await;
        if !row.in_the_create {
            attach(&router, row.case, &name, row.source, &identifier).await;
        }

        let reported = reported_states(&router, row.case, &name, &identifier).await;
        assert!(
            !reported.is_empty(),
            "case {:?}: expected some read to report the attachment {identifier:?} of {name:?}, \
             got {reported:?}",
            row.case
        );
        for (action, state) in &reported {
            assert_eq!(
                state, row.expected,
                "case {:?}: expected {action} to report {identifier:?} as {:?}, got {state:?}",
                row.case, row.expected
            );
        }
        // A read changes nothing a later caller sees.
        let again = reported_states(&router, row.case, &name, &identifier).await;
        assert_eq!(
            again, reported,
            "case {:?}: a second read must answer {reported:?}, got {again:?}",
            row.case
        );
    }
}
