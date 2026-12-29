// SPDX-License-Identifier: CC0-1.0

//! WHEN a member of an Auto Scaling group is reported `InService`, and what decides it.
//!
//! The rule asserted here: **a member reaches `LifecycleState` `InService` on the LAUNCH Amazon
//! EC2 made for it, whatever the group's `HealthCheckType` names and whatever a load balancer
//! reports for the target that member occupies — a group is never held short of `InService`
//! waiting for a load balancer's verdict. That verdict decides the member's `HealthStatus`, and
//! only once the group's `HealthCheckGracePeriod` has elapsed: it is "the amount of time, in
//! seconds, that Amazon EC2 Auto Scaling waits before checking the health status of an EC2
//! instance that has come into service and marking it unhealthy due to a failed health check"
//! (`smithy_query(query="doc",shape="CreateAutoScalingGroupType",member="HealthCheckGracePeriod")`),
//! so the member has to be IN SERVICE before that window can even begin.**
//!
//! `LifecycleState` is the member's own position in the group's lifecycle
//! (`smithy_query(query="shape",shape="LifecycleState")`) and `HealthStatus` is "the last reported
//! health status of the instance" (`smithy_query(query="shape",shape="Instance")`): two separate
//! members, and the load balancer's verdict is folded into the second one alone.
//!
//! The rows differ along what the rule generalises over — the verdict the member's registration
//! reaches (`healthy` from a guest that serves the checked port, `unhealthy` from one that serves
//! nothing, `unused` from a registration no load balancer checks, and no verdict at all for a
//! group attached to nothing), the service the group's `HealthCheckType` names, the grace period
//! it is created with, and the capacity it holds. The recorded shape — an `ELB` health-checked
//! group whose attached target group turns healthy once its member answers — is the first row,
//! and the rows whose verdict is never `healthy` are what say the state is not gated on it.
//!
//! Three services on ONE engine, each driven over its own wire protocol: the member is the
//! group's, the instance behind it is Amazon EC2's, and the registration and its verdict are
//! Elastic Load Balancing v2's. Every wait polls for its CONDITION with generous room, and
//! nothing here asserts on elapsed time.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, ec2_instance_state, ec2_query, elbv2_query, emulator, list_members, p, query,
    seed_subnets, tag_value, vpc_of, SeededSubnet,
};

/// How long a wait keeps looking for the condition it waits on, and how often it looks. Far above
/// every span these services owe: the deadline is here so a failure is a failure rather than a
/// hang, never to time anything.
const POLL_BUDGET: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many times a row re-reads a member that must STAY in service, so the absence of a later
/// move is asserted over a run of reads rather than one.
const HELD_READS: usize = 10;

/// The AMI and instance type the launch templates below name; this suite asserts nothing about
/// either.
const AMI: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// The port every target group here receives its traffic on, and that the instances' own security
/// group admits the load balancer's checks on.
const TRAFFIC_PORT: &str = "80";

/// The `LifecycleState` of a member that is in service, and the `InstanceStateName` Amazon EC2
/// reports for an instance that runs — written out rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const IN_SERVICE: &str = "InService";
const EC2_RUNNING: &str = "running";

/// The `HealthStatus` a group reports a member it has not found out of service with
/// (`smithy_query(query="doc",shape="Instance",member="HealthStatus")`).
const MEMBER_HEALTHY: &str = "Healthy";

/// The two `HealthCheckType` values a group here is created with: "the two valid values are `EC2`
/// and `ELB`".
const CHECKED_BY_EC2: &str = "EC2";
const CHECKED_BY_ELB: &str = "ELB";

/// The `TargetHealthStateEnum` values the rows read
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const TARGET_HEALTHY: &str = "healthy";
const TARGET_UNHEALTHY: &str = "unhealthy";
const TARGET_UNUSED: &str = "unused";

/// The user data of a guest that installs the distribution's web server, starts its unit and
/// writes the document a health check's own default path asks for — the program whose commands
/// this emulator performs, so the machine is known to listen on the port the checks go to.
const PACKAGE_SERVER: &str = "#!/bin/bash\n\
     yum update -y\n\
     yum install -y httpd\n\
     systemctl start httpd\n\
     echo ok > /var/www/html/index.html\n";

/// What the row's group is attached to, which is what decides whether anything checks its
/// members' registrations at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attachment {
    /// No load balancer resource of any kind: the group holds no `TargetGroupARNs`.
    None,
    /// A target group the group is attached to, with no load balancer forwarding to it — so the
    /// registrations it holds are ones nothing checks.
    TargetGroup,
    /// A target group an internal load balancer's listener forwards to, so its registrations are
    /// ones that balancer runs its checks against.
    TargetGroupBehindBalancer,
}

/// One row: the estate the group is created on, how it is checked, and what the two services then
/// report for the member it launched.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// What every resource of this row is named after.
    slug: &'static str,
    /// The launch template's `UserData`, or `None` for a member given no program of its own.
    user_data: Option<&'static str>,
    /// The group's `HealthCheckType` and `HealthCheckGracePeriod`.
    health_check_type: &'static str,
    grace_period: &'static str,
    attachment: Attachment,
    /// The capacity the group is created with, every unit of which has to come into service.
    capacity: usize,
    /// The `TargetHealth$State` the member's registration reaches, or `None` for a group attached
    /// to nothing — there is no registration to read.
    target_state: Option<&'static str>,
}

/// ROW 1 — the recorded shape: an `ELB` health-checked group whose member answers the checks of
/// the load balancer in front of its target group.
#[tokio::test]
async fn an_elb_checked_member_is_in_service_before_its_target_turns_healthy() {
    drive(&Row {
        case: "an ELB health-checked group whose member serves the checked port",
        slug: "serves",
        user_data: Some(PACKAGE_SERVER),
        health_check_type: CHECKED_BY_ELB,
        grace_period: "0",
        attachment: Attachment::TargetGroupBehindBalancer,
        capacity: 1,
        target_state: Some(TARGET_HEALTHY),
    })
    .await;
}

/// ROW 2 — the member whose registration the load balancer CONDEMNS: inside the grace period the
/// group reports it in service and healthy all the same, two of them at once.
#[tokio::test]
async fn an_elb_checked_member_is_in_service_while_its_target_is_unhealthy() {
    drive(&Row {
        case: "an ELB health-checked group, inside its grace period, whose members answer nothing",
        slug: "unhealthy",
        user_data: None,
        health_check_type: CHECKED_BY_ELB,
        // Far longer than this row's reads, so the verdict below is in while the window that
        // "waits before ... marking it unhealthy due to a failed health check" still stands.
        grace_period: "3600",
        attachment: Attachment::TargetGroupBehindBalancer,
        capacity: 2,
        target_state: Some(TARGET_UNHEALTHY),
    })
    .await;
}

/// ROW 3 — the registration NO load balancer checks: no verdict is ever reached, and the member is
/// in service regardless.
#[tokio::test]
async fn a_member_registered_where_nothing_checks_it_is_in_service() {
    drive(&Row {
        case: "an ELB health-checked group whose target group no load balancer forwards to",
        slug: "unchecked",
        user_data: None,
        health_check_type: CHECKED_BY_ELB,
        grace_period: "0",
        attachment: Attachment::TargetGroup,
        capacity: 1,
        target_state: Some(TARGET_UNUSED),
    })
    .await;
}

/// ROW 4 — the group attached to nothing, checked by Amazon EC2 alone: the same state on the same
/// launch, with no load balancer anywhere in the estate.
#[tokio::test]
async fn a_member_of_an_unattached_group_is_in_service() {
    drive(&Row {
        case: "a group checked by Amazon EC2 alone, attached to nothing",
        slug: "bare",
        user_data: None,
        health_check_type: CHECKED_BY_EC2,
        grace_period: "0",
        attachment: Attachment::None,
        capacity: 1,
        target_state: None,
    })
    .await;
}

/// Drive one row end to end: build its estate, read the members the group's create launched, and
/// read the verdict their registrations reach afterwards.
async fn drive(row: &Row) {
    let case = row.case;
    let (router, engine) = emulator();
    let subnets = seed_subnets(&engine, 2);
    let vpc = vpc_of(&router, &subnets[0]).await;

    let instance_group =
        security_group(&router, case, &format!("ingate-inst-{}", row.slug), &vpc).await;
    let template = format!("lt-ingate-{}", row.slug);
    launch_template(&router, row, &template, &instance_group).await;

    let attached = match row.attachment {
        Attachment::None => None,
        Attachment::TargetGroup => {
            Some(target_group(&router, case, &format!("tg-ingate-{}", row.slug), &vpc).await)
        }
        Attachment::TargetGroupBehindBalancer => {
            let balancer_group =
                security_group(&router, case, &format!("ingate-lb-{}", row.slug), &vpc).await;
            authorize_everything(&router, case, &instance_group, &balancer_group).await;
            let arn = target_group(&router, case, &format!("tg-ingate-{}", row.slug), &vpc).await;
            forward_to(
                &router,
                case,
                &format!("lb-ingate-{}", row.slug),
                &subnets,
                &balancer_group,
                &arn,
            )
            .await;
            Some(arn)
        }
    };

    let name = format!("asg-ingate-{}", row.slug);
    create_group(&router, row, &name, &template, &subnets, attached.as_deref()).await;

    // THE STATE UNDER TEST: every unit of capacity the create asked for is a member the group
    // reports in service, reached without any verdict of a load balancer's having been read.
    let members = in_service(&router, case, &name, row.capacity).await;

    // And each of them is the instance Amazon EC2 launched for it, running where that service
    // holds it: the state the group reports is backed by the launch it was reported for.
    for instance_id in &members {
        let state = ec2_instance_state(&router, case, instance_id).await;
        assert_eq!(
            state, EC2_RUNNING,
            "case {case:?}: the member {instance_id} reported {IN_SERVICE} must be an instance \
             Amazon EC2 reports {EC2_RUNNING}, got {state:?}"
        );
    }

    // THEN the verdict the registrations reach — read after the state above, the order a client
    // reads them in: the group settles first and the load balancer converges afterwards.
    if let (Some(arn), Some(wanted)) = (attached.as_deref(), row.target_state) {
        for instance_id in &members {
            reaches(&router, case, arn, instance_id, wanted).await;
        }
    }

    // And that verdict moves no member out of service: whatever the load balancer reports, the
    // group holds every member in service over a run of reads.
    held_in_service(&router, case, &name, row.capacity).await;
}

/// Create one security group of `vpc` and answer its `GroupId`.
async fn security_group(router: &MultiServiceRouter, case: &str, name: &str, vpc: &str) -> String {
    let (status, body) = ec2_query(
        router,
        "CreateSecurityGroup",
        &[
            p("GroupName", name),
            p("GroupDescription", "a group of the in-service suite"),
            p("VpcId", vpc),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSecurityGroup({name:?}) expected 200, got {status}: {body}"
    );
    tag_value(&body, "groupId")
}

/// Admit every protocol and port into `group` from `source`, so no row's verdict is decided by
/// the firewall.
async fn authorize_everything(router: &MultiServiceRouter, case: &str, group: &str, source: &str) {
    let (status, body) = ec2_query(
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", group),
            // "-1" names every protocol, which a rule that admits a source outright carries.
            p("IpPermissions.1.IpProtocol", "-1"),
            p("IpPermissions.1.Groups.1.GroupId", source),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AuthorizeSecurityGroupIngress({group:?}) expected 200, got {status}: \
         {body}"
    );
}

/// Create this row's launch template, naming the security group governing its instances and the
/// program its guest runs.
async fn launch_template(router: &MultiServiceRouter, row: &Row, name: &str, group: &str) {
    let mut params = vec![
        p("LaunchTemplateName", name),
        p("LaunchTemplateData.ImageId", AMI),
        p("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        p("LaunchTemplateData.SecurityGroupId.1", group),
    ];
    if let Some(user_data) = row.user_data {
        params.push(p(
            "LaunchTemplateData.UserData",
            ::base64::Engine::encode(&::base64::engine::general_purpose::STANDARD, user_data),
        ));
    }
    let (status, body) = ec2_query(router, "CreateLaunchTemplate", &params).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateLaunchTemplate({name:?}) expected 200, got {status}: {body}",
        row.case
    );
}

/// Create this row's `instance` target group and answer its ARN.
async fn target_group(router: &MultiServiceRouter, case: &str, name: &str, vpc: &str) -> String {
    let (status, body) = elbv2_query(
        router,
        "CreateTargetGroup",
        &[
            p("Name", name),
            p("Protocol", "HTTP"),
            p("Port", TRAFFIC_PORT),
            p("VpcId", vpc),
            p("TargetType", "instance"),
            // The fewest consecutive checks either threshold admits ("the range is 2-10"),
            // because what a row asserts is WHICH verdict is reached.
            p("HealthyThresholdCount", "2"),
            p("UnhealthyThresholdCount", "2"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateTargetGroup({name:?}) expected 200, got {status}: {body}"
    );
    tag_value(&body, "TargetGroupArn")
}

/// Put an internal load balancer in front of `target_group`, which is what makes its
/// registrations ones a load balancer checks at all.
async fn forward_to(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    subnets: &[SeededSubnet],
    group: &str,
    target_group: &str,
) {
    let mut params = vec![
        p("Name", name),
        // INTERNAL, because the VPC these subnets are in has no internet gateway attached.
        p("Scheme", "internal"),
        p("SecurityGroups.member.1", group),
    ];
    for (index, subnet) in subnets.iter().enumerate() {
        params.push(p(
            format!("Subnets.member.{}", index + 1).as_str(),
            subnet.id.clone(),
        ));
    }
    let (status, body) = elbv2_query(router, "CreateLoadBalancer", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLoadBalancer({name:?}) expected 200, got {status}: {body}"
    );
    let load_balancer = tag_value(&body, "LoadBalancerArn");
    let (status, body) = elbv2_query(
        router,
        "CreateListener",
        &[
            p("LoadBalancerArn", load_balancer.as_str()),
            p("Protocol", "HTTP"),
            p("Port", TRAFFIC_PORT),
            p("DefaultActions.member.1.Type", "forward"),
            p("DefaultActions.member.1.TargetGroupArn", target_group),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateListener for {name:?} expected 200, got {status}: {body}"
    );
}

/// Create this row's group over the capacity it is created with.
async fn create_group(
    router: &MultiServiceRouter,
    row: &Row,
    name: &str,
    template: &str,
    subnets: &[SeededSubnet],
    target_group: Option<&str>,
) {
    let ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();
    let mut params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", template),
        p("MinSize", row.capacity.to_string()),
        p("MaxSize", (row.capacity + 1).to_string()),
        p("DesiredCapacity", row.capacity.to_string()),
        p("VPCZoneIdentifier", ids.join(",")),
        p("HealthCheckType", row.health_check_type),
        p("HealthCheckGracePeriod", row.grace_period),
    ];
    if let Some(arn) = target_group {
        params.push(p("TargetGroupARNs.member.1", arn));
    }
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateAutoScalingGroup({name:?}) expected 200, got {status}: {body}",
        row.case
    );
}

/// Every member the group `name` holds, as `(InstanceId, LifecycleState, HealthStatus)`.
async fn members(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> Vec<(String, String, String)> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups({name:?}) expected 200, got {status}: {body}"
    );
    list_members(&body, "Instances")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "InstanceId"),
                tag_value(member, "LifecycleState"),
                tag_value(member, "HealthStatus"),
            )
        })
        .collect()
}

/// Look again until the group `name` holds exactly `count` members, every one of them in service,
/// and answer their ids.
async fn in_service(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    count: usize,
) -> Vec<String> {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = members(router, case, name).await;
        let settled = held.len() == count && held.iter().all(|(_, state, _)| state == IN_SERVICE);
        if settled {
            return held.into_iter().map(|(id, _, _)| id).collect();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name:?} to hold {count} member(s), every one of them \
             {IN_SERVICE}, got {held:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Re-read the group and require every one of its `count` members to be in service and reported
/// healthy each time: the absence of a move the load balancer's verdict might have caused,
/// asserted over a run of reads rather than one.
async fn held_in_service(router: &MultiServiceRouter, case: &str, name: &str, count: usize) {
    for read in 0..HELD_READS {
        let held = members(router, case, name).await;
        assert!(
            held.len() == count
                && held
                    .iter()
                    .all(|(_, state, health)| state == IN_SERVICE && health == MEMBER_HEALTHY),
            "case {case:?}: read {read}: expected {name:?} to keep {count} member(s) \
             {IN_SERVICE} and {MEMBER_HEALTHY}, got {held:?}"
        );
        // Between the reads only: the last one is followed by nothing to wait for.
        if read + 1 < HELD_READS {
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// Look again until the target group `arn` reports `member` in `wanted`.
async fn reaches(router: &MultiServiceRouter, case: &str, arn: &str, member: &str, wanted: &str) {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let reported = target_health(router, case, arn).await;
        let found = reported
            .iter()
            .any(|(id, state)| id == member && state == wanted);
        if found {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {arn:?} to report {member} {wanted}, got {reported:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `TargetHealth$State` the target group `arn` reports for every target it holds, by id.
async fn target_health(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<(String, String)> {
    let (status, body) =
        elbv2_query(router, "DescribeTargetHealth", &[p("TargetGroupArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTargetHealth({arn:?}) expected 200, got {status}: {body}"
    );
    list_members(&body, "TargetHealthDescriptions")
        .into_iter()
        .map(|description| {
            (
                tag_value(description, "Id"),
                tag_value(description, "State"),
            )
        })
        .collect()
}
