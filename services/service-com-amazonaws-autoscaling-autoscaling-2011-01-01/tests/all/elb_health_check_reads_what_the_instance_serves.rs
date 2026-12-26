// SPDX-License-Identifier: CC0-1.0

//! What an Auto Scaling group's own member is REPORTED AS by the target group checking it, and
//! what the group then does with that verdict.
//!
//! The rule asserted here: **a load balancer's health check of an `instance` target is answered
//! only on a port the instance's guest is LISTENING on — what Amazon EC2 holds for that machine
//! is the whole truth about its ports wherever it is known at all, the empty set included — so a
//! member of an Auto Scaling group that answers nothing on its target group's effective
//! health-check port is reported `unhealthy` there, whether that port is the one its registration
//! receives traffic on or a `HealthCheckPort` of the group's own. A group whose `HealthCheckType`
//! names `ELB` is held to that verdict — it reports the member `Unhealthy` and replaces it — and
//! a group checked by `EC2` alone keeps the member `Healthy`, because no load balancer's verdict
//! is its health check.**
//!
//! `HealthCheckType` is "the service to use for the health checks. The two valid values are `EC2`
//! and `ELB`. ... `ELB` - Use Elastic Load Balancing health checks", `HealthCheckPort` "the port
//! the load balancer uses when performing health checks on targets", `TargetDescription$Port`
//! "the port on which the target is listening", and `SetInstanceHealth$HealthStatus` states what
//! a group owes a member it reports unhealthy: "Amazon EC2 Auto Scaling terminates and replaces
//! the unhealthy instance"
//! (`smithy_query(query="doc",shape="CreateAutoScalingGroupType",member="HealthCheckType")`,
//! `smithy_query(query="operation",operation="CreateTargetGroup")`).
//!
//! The rows differ along what the rule generalises over: what the member's guest is running (a
//! web server of the distribution's own package on the port the traffic goes to, a server of its
//! own on another port, and no program at all, so nothing listens anywhere), which port the
//! checks connect to (the one the registration receives traffic on, and a `HealthCheckPort` of
//! the group's own), the cadence those checks come at (none asked for, and the shortest the
//! member admits), and which service the group's own `HealthCheckType` names. The recorded shape
//! — a member nothing answers for under a group that only comes to be `ELB` health checked — is
//! two of those rows read together.
//!
//! Every wait polls for its CONDITION, and the three services are the ones [`crate::support`]
//! mounts on one engine: the instance is Amazon EC2's record, its servers are the ones its own
//! user data started, and the registration and its verdict are Elastic Load Balancing v2's.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, ec2_query, elbv2_query, emulator, list_members, p, query, seed_subnets, tag_value,
    vpc_of, SeededSubnet,
};

/// How long a row waits for a verdict the clock owes, and how often it looks. Many times the
/// longest run of checks a row below configures, because the deadline is only here so a failure
/// is a failure rather than a hang: nothing here asserts on elapsed time.
const POLL_BUDGET: Duration = Duration::from_secs(90);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many times a row re-reads a member that must NOT be replaced, so the absence is asserted
/// over a run of reads rather than one.
const HELD_READS: usize = 10;

/// The AMI and instance type the launch templates below name; this suite asserts nothing about
/// either.
const AMI: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// The port every target group here receives its traffic on, which its instances' own security
/// group admits the load balancer's checks on.
const TRAFFIC_PORT: &str = "80";

/// A port of its own a group may point its checks at, which is also the port one row's guest
/// serves with the interpreter's own HTTP server module.
const OTHER_PORT: &str = "8080";

/// The `TargetHealthStateEnum` values this suite reads
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
pub(crate) const TARGET_HEALTHY: &str = "healthy";
const TARGET_UNHEALTHY: &str = "unhealthy";

/// The `HealthStatus` values a group reports a member with ("`Healthy` means that the instance is
/// healthy and should remain in service").
pub(crate) const MEMBER_HEALTHY: &str = "Healthy";
const MEMBER_UNHEALTHY: &str = "Unhealthy";

/// The two `HealthCheckType` values a group here is configured with.
const CHECKED_BY_EC2: &str = "EC2";
pub(crate) const CHECKED_BY_ELB: &str = "ELB";

/// The user data of a guest that installs the distribution's web server, starts its unit and
/// writes the document a health check's own default path asks for — every command of which this
/// emulator performs, so what that machine listens on is known.
const PACKAGE_SERVER: &str = "#!/bin/bash\n\
     yum update -y\n\
     yum install -y httpd\n\
     systemctl start httpd\n\
     echo ok > /var/www/html/index.html\n";

/// The user data of a guest that serves a directory of its own with the interpreter's own HTTP
/// server module, on a port of its own.
const MODULE_SERVER: &str = "#!/bin/bash\n\
     mkdir -p /srv/site\n\
     echo ok > /srv/site/index.html\n\
     python3 -m http.server 8080 --directory /srv/site\n";

/// One row: what the member's guest runs, where its group's checks go, how often, and what the
/// two services then report.
///
/// `pub(crate)` with [`drive`], because the SILENCE half of this rule — a member whose guest's
/// listening ports Amazon EC2 does not know at all — is stated as its own row by
/// [`crate::zz_probe_elb_health`] and driven through this same harness rather than a second one.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    /// What every resource of this row is named after.
    pub(crate) slug: &'static str,
    /// The launch template's `UserData`, or `None` for a member given no program of its own —
    /// a guest this emulator knows runs nothing at all.
    pub(crate) user_data: Option<&'static str>,
    /// The target group's `HealthCheckPort`, or `None` for a group that leaves its checks on the
    /// port the registration receives traffic on.
    pub(crate) health_check_port: Option<&'static str>,
    /// The target group's `HealthCheckIntervalSeconds`, or `None` for a group that asks for no
    /// cadence at all.
    pub(crate) interval_seconds: Option<&'static str>,
    /// The group's `HealthCheckType`.
    pub(crate) health_check_type: &'static str,
    /// The `TargetHealth$State` the member's registration reaches.
    pub(crate) target_state: &'static str,
    /// The `HealthStatus` the group reports the member with once that verdict is in, and whether
    /// the group replaces it.
    pub(crate) member_status: &'static str,
    pub(crate) replaced: bool,
}

/// The rows, each driven end to end on its own estate.
const ROWS: [Row; 5] = [
    Row {
        case: "a member whose guest serves the port the checks go to",
        slug: "serves",
        user_data: Some(PACKAGE_SERVER),
        health_check_port: None,
        interval_seconds: None,
        health_check_type: CHECKED_BY_ELB,
        target_state: TARGET_HEALTHY,
        member_status: MEMBER_HEALTHY,
        replaced: false,
    },
    Row {
        case: "a member running no server at all, under a group checked by Amazon EC2 alone",
        slug: "bare-ec2",
        user_data: None,
        health_check_port: None,
        interval_seconds: None,
        health_check_type: CHECKED_BY_EC2,
        target_state: TARGET_UNHEALTHY,
        member_status: MEMBER_HEALTHY,
        replaced: false,
    },
    Row {
        case: "the same member under a group that takes the load balancer's verdict",
        slug: "bare-elb",
        user_data: None,
        health_check_port: None,
        interval_seconds: None,
        health_check_type: CHECKED_BY_ELB,
        target_state: TARGET_UNHEALTHY,
        member_status: MEMBER_UNHEALTHY,
        replaced: true,
    },
    Row {
        case: "a member whose guest serves another port than the one the checks go to, at the \
               shortest cadence the member admits",
        slug: "other-port",
        user_data: Some(MODULE_SERVER),
        health_check_port: None,
        interval_seconds: Some("5"),
        health_check_type: CHECKED_BY_ELB,
        target_state: TARGET_UNHEALTHY,
        member_status: MEMBER_UNHEALTHY,
        replaced: true,
    },
    Row {
        case: "a member whose guest serves a port of its own, checked on exactly that \
               health-check port",
        slug: "own-port",
        user_data: Some(MODULE_SERVER),
        health_check_port: Some(OTHER_PORT),
        interval_seconds: None,
        health_check_type: CHECKED_BY_ELB,
        target_state: TARGET_HEALTHY,
        member_status: MEMBER_HEALTHY,
        replaced: false,
    },
];

/// Create one security group of `vpc` and answer its `GroupId`.
async fn security_group(router: &MultiServiceRouter, name: &str, vpc: &str) -> String {
    let (status, body) = ec2_query(
        router,
        "CreateSecurityGroup",
        &[
            p("GroupName", name),
            p("GroupDescription", "a group of the ELB health-check suite"),
            p("VpcId", vpc),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateSecurityGroup for {name:?} expected 200, got {status}: {body}"
    );
    tag_value(&body, "groupId")
}

/// Admit every protocol and port into `group` from `source`, so no row's verdict is decided by
/// the firewall (`load_balancer_target_registration.rs` is the suite about that).
async fn authorize_everything(router: &MultiServiceRouter, group: &str, source: &str) {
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
        "AuthorizeSecurityGroupIngress for {group:?} expected 200, got {status}: {body}"
    );
}

/// Create this row's launch template, naming the security group governing its instances and the
/// user data its guest runs.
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
        "case {:?}: CreateLaunchTemplate expected 200, got {status}: {body}",
        row.case
    );
}

/// Create this row's `instance` target group and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, name: &str, vpc: &str) -> String {
    let mut params = vec![
        p("Name", name),
        p("Protocol", "HTTP"),
        p("Port", TRAFFIC_PORT),
        p("VpcId", vpc),
        p("TargetType", "instance"),
        // The fewest consecutive checks either threshold admits ("the range is 2-10"), because
        // what a row asserts is WHICH verdict is reached.
        p("HealthyThresholdCount", "2"),
        p("UnhealthyThresholdCount", "2"),
    ];
    if let Some(port) = row.health_check_port {
        params.push(p("HealthCheckPort", port));
    }
    if let Some(interval) = row.interval_seconds {
        params.push(p("HealthCheckIntervalSeconds", interval));
    }
    let (status, body) = elbv2_query(router, "CreateTargetGroup", &params).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateTargetGroup expected 200, got {status}: {body}",
        row.case
    );
    tag_value(&body, "TargetGroupArn")
}

/// Put a load balancer in front of `target_group`, which is what makes its registrations ones a
/// load balancer checks at all.
async fn forward_to(
    router: &MultiServiceRouter,
    row: &Row,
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
        "case {:?}: CreateLoadBalancer expected 200, got {status}: {body}",
        row.case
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
        "case {:?}: CreateListener expected 200, got {status}: {body}",
        row.case
    );
}

/// Create this row's group, holding one member attached to `target_group`.
async fn create_group(
    router: &MultiServiceRouter,
    row: &Row,
    name: &str,
    template: &str,
    subnets: &[SeededSubnet],
    target_group: &str,
) {
    let ids: Vec<&str> = subnets.iter().map(|subnet| subnet.id.as_str()).collect();
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", template),
        p("MinSize", "1"),
        p("MaxSize", "2"),
        p("DesiredCapacity", "1"),
        p("VPCZoneIdentifier", ids.join(",")),
        p("HealthCheckType", row.health_check_type),
        // No grace period, so the verdict the load balancer reaches is one the group is held to
        // as soon as it is in ("the amount of time ... that Amazon EC2 Auto Scaling waits before
        // checking the health status of an EC2 instance that has come into service").
        p("HealthCheckGracePeriod", "0"),
        p("TargetGroupARNs.member.1", target_group),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateAutoScalingGroup for {name:?} expected 200, got {status}: {body}",
        row.case
    );
}

/// Every member the group `name` holds, as `(InstanceId, HealthStatus)`.
async fn members(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<(String, String)> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
    );
    list_members(&body, "Instances")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "InstanceId"),
                tag_value(member, "HealthStatus"),
            )
        })
        .collect()
}

/// Look again until the group `name` holds one member, and answer its id.
async fn settled_member(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = members(router, case, name).await;
        if held.len() == 1 || Instant::now() >= deadline {
            assert_eq!(
                held.len(),
                1,
                "case {case:?}: expected {name:?} to hold one member, got {held:?}"
            );
            return held[0].0.clone();
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `TargetHealth$State` the target group `arn` reports for every target it holds, by id.
async fn target_health(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<(String, String)> {
    let (status, body) =
        elbv2_query(router, "DescribeTargetHealth", &[p("TargetGroupArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTargetHealth expected 200, got {status}: {body}"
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

/// Look again until the target group `arn` reports `member` in `wanted`.
async fn reaches(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    member: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let reported = target_health(router, case, arn).await;
        let found = reported
            .iter()
            .any(|(id, state)| id == member && state == wanted);
        if found || Instant::now() >= deadline {
            assert!(
                found,
                "case {case:?}: expected {arn:?} to report {member} {wanted}, got {reported:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the group `name` reports `member` with `wanted`.
async fn member_reported(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    member: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = members(router, case, name).await;
        let found = held
            .iter()
            .any(|(id, status)| id == member && status == wanted);
        // A member the group has already replaced is one it reported `Unhealthy` first: the row
        // that waits for that status accepts the replacement as proof it was reached.
        let gone = wanted == MEMBER_UNHEALTHY && !held.iter().any(|(id, _)| id == member);
        if found || gone || Instant::now() >= deadline {
            assert!(
                found || gone,
                "case {case:?}: expected {name:?} to report {member} {wanted}, got {held:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the group `name` no longer holds `member` but still holds one member: the
/// replacement the group owes a member its health check condemned.
async fn replaced(router: &MultiServiceRouter, case: &str, name: &str, member: &str) {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = members(router, case, name).await;
        let settled = !held.iter().any(|(id, _)| id == member);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected {name:?} to replace {member}, got {held:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Re-read the group `name` and require `member` to be held with `status` every time: the
/// absence of a replacement, asserted over a run of reads rather than one.
async fn held_with(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    member: &str,
    status: &str,
) {
    for read in 0..HELD_READS {
        let held = members(router, case, name).await;
        assert!(
            held.iter()
                .any(|(id, reported)| id == member && reported == status),
            "case {case:?}: read {read}: expected {name:?} to keep {member} {status}, got {held:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Drive one row end to end: build its estate, read the verdict its member's registration
/// reaches, and read what its group then does with it.
pub(crate) async fn drive(row: &Row) {
    let case = row.case;
    let (router, engine) = emulator();
    let subnets = seed_subnets(&engine, 2);
    let vpc = vpc_of(&router, &subnets[0]).await;

    let balancer_group = security_group(&router, &format!("elbhc-lb-{}", row.slug), &vpc).await;
    let instance_group =
        security_group(&router, &format!("elbhc-inst-{}", row.slug), &vpc).await;
    authorize_everything(&router, &instance_group, &balancer_group).await;

    let template = format!("lt-elbhc-{}", row.slug);
    launch_template(&router, row, &template, &instance_group).await;
    let arn = target_group(&router, row, &format!("tg-elbhc-{}", row.slug), &vpc).await;
    forward_to(
        &router,
        row,
        &format!("lb-elbhc-{}", row.slug),
        &subnets,
        &balancer_group,
        &arn,
    )
    .await;

    let name = format!("asg-elbhc-{}", row.slug);
    create_group(&router, row, &name, &template, &subnets, &arn).await;
    let member = settled_member(&router, case, &name).await;

    // THE VERDICT the member's own registration reaches, read where a client reads it.
    reaches(&router, case, &arn, &member, row.target_state).await;

    // And what the group makes of it: the status it reports the member with, and the
    // replacement it owes one its own health check condemned.
    member_reported(&router, case, &name, &member, row.member_status).await;
    if row.replaced {
        replaced(&router, case, &name, &member).await;
    } else {
        held_with(&router, case, &name, &member, row.member_status).await;
    }
}

/// RULE: a check of an `instance` target is answered only on a port that instance's guest is
/// listening on, so a member answering nothing on its group's checked port is reported
/// `unhealthy` — and a group whose `HealthCheckType` names `ELB` reports that member `Unhealthy`
/// and replaces it, while one checked by `EC2` alone keeps it.
#[tokio::test]
async fn a_members_verdict_is_what_its_guest_answers_on_the_checked_port() {
    for row in &ROWS {
        drive(row).await;
    }
}
