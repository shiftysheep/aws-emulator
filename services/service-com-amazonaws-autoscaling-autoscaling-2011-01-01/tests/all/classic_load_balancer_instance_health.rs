// SPDX-License-Identifier: CC0-1.0

//! The `HealthStatus` an Auto Scaling group whose `HealthCheckType` names `ELB` reports for
//! its instances when the load balancer checking them is a CLASSIC Load Balancer.
//!
//! RULE under test: with `HealthCheckType` naming `ELB`, a group takes the verdict of the load
//! balancers it is attached to as the health of its instances —
//! `CreateAutoScalingGroup$HealthCheckType` is "the service you want the health status from"
//! and `ELB` means "use Elastic Load Balancing health checks" — so an instance whose
//! registration a load balancer the group is attached to reports as having failed that load
//! balancer's health checks is reported `HealthStatus` unhealthy by
//! `DescribeAutoScalingInstances` and `DescribeAutoScalingGroups`, and healthy while no such
//! load balancer reports it failing. A member reported unhealthy then owes what any failed
//! health check of a group owes — "Amazon EC2 Auto Scaling terminates and replaces the
//! unhealthy instance" (`SetInstanceHealth$HealthStatus`) — so the verdict is one the group
//! acts on and not only one it reports.
//!
//! The verdict belongs to the service that performs the checks: a Classic Load Balancer
//! reports a registration whose checks it has run `InService` while they are answered, and
//! `OutOfService` with `ReasonCode=Instance` once `UnhealthyThreshold` consecutive checks were
//! not — "information about the cause of `OutOfService` instances. Specifically, whether the
//! cause is Elastic Load Balancing or the instance" (`InstanceState$ReasonCode`).
//!
//! The rows span what the rule generalises over: how the group came to hold the attachment
//! (its own `LoadBalancerNames`, or an `AttachLoadBalancers` after the create), the form its
//! `HealthCheckType` takes (`ELB` alone, and the comma-separated list the member documents),
//! and — in the second test — the `HealthCheckGracePeriod` the derivation waits out before it
//! marks an instance on a failed check at all.
//!
//! Auto Scaling, Amazon EC2 and Elastic Load Balancing (Classic) are mounted on ONE engine by
//! this crate's own harness ([`crate::support::emulator_with_classic_elb`]) and driven over
//! their own wires, which is every service this rule needs — the reason the suite lives in the
//! crate that owns the rule rather than in the router's test target, which links every service
//! crate of the workspace and is bounded by what the x86-64 release can link.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2::state as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, classic_elb_query, ec2_query, emulator_with_classic_elb, list_members, p, query,
    tag_value, REGION,
};

/// The AMI and instance type every launch template here names.
const IMAGE_ID: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// The port every backend of this suite serves, which is the port its load balancer's
/// listener forwards traffic to and its health check connects to, and the directory that
/// server serves.
///
/// A Classic Load Balancer health check is the check its `HealthCheck$Target` describes — "a
/// HTTP GET request is issued to the instance on the given port and path" — so a registration
/// whose checks are answered is one whose instance runs a server holding the document at that
/// path ([`start_server_in_guest`]).
const SERVED_PORT: i32 = 80;
const SERVED_ROOT: &str = "/srv/site";

/// The thresholds every load balancer of this suite is configured with: the fewest
/// consecutive checks a verdict can take either way, because a verdict about a registration is
/// that many checks away. What this suite asserts is WHICH verdict the group reads, not how
/// long Elastic Load Balancing takes to reach one.
const HEALTHY_THRESHOLD: &str = "2";
const UNHEALTHY_THRESHOLD: &str = "2";

/// How long a leg waits for the clock-owed moves it depends on — the instance's launch, its
/// registration, and the health checks of it, which come one cadence apart so a verdict is a
/// threshold of them away — and how often it looks. Generous, because the deadline is only
/// here so a failure is a failure rather than a hang: every wait below looks for its
/// CONDITION, so machine load decides when a leg finishes and never whether it passes.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(100);

/// How long a leg keeps re-reading a status that must NOT change, and how often: the absence
/// of a change is asserted over a run of reads rather than over one.
const HELD_READS: usize = 20;

/// The `HealthStatus` values Auto Scaling reports for an instance
/// (`smithy_query(query="doc",shape="SetInstanceHealthQuery",member="HealthStatus")`), in the
/// token the ACCOUNT-level instance read publishes them under.
///
/// `AutoScalingInstanceDetails$HealthStatus` is an unconstrained string whose states the
/// model documents in prose only, and `DescribeAutoScalingInstances` — the read every leg
/// below takes the verdict from ([`reported_health`]) — publishes the upper-case token, while
/// the group's own per-instance projection publishes the mixed-case spelling.
const HEALTHY: &str = "HEALTHY";
const UNHEALTHY: &str = "UNHEALTHY";

/// The `LifecycleState` of an instance the group has brought into service.
const IN_SERVICE: &str = "InService";

/// The `InstanceState$State` and `$ReasonCode` a Classic Load Balancer reports for a
/// registration it routes traffic to, and for one that has failed its checks.
const ELB_IN_SERVICE: &str = "InService";
const ELB_OUT_OF_SERVICE: &str = "OutOfService";
const ELB_REASON_INSTANCE: &str = "Instance";

/// The Availability Zone every group places its instance in and every load balancer is enabled
/// for: the first of the Region's own catalog, read from Amazon EC2 rather than written out.
fn zone() -> String {
    ec2::availability_zones_in_region(REGION)
        .first()
        .map(|zone| zone.zone_name.clone())
        .expect("the Region has Availability Zones")
}

/// One ec2Query action that must succeed.
async fn ec2_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = ec2_query(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EC2 {action} must succeed, got {status} with body {body}"
    );
    body
}

/// One Classic Elastic Load Balancing action that must succeed.
async fn elb(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = classic_elb_query(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Elastic Load Balancing {action} must succeed, got {status} with body \
         {body}"
    );
    body
}

/// One Auto Scaling action that must succeed.
async fn asg(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = query(router, action, &borrowed(params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Auto Scaling {action} must succeed, got {status} with body {body}"
    );
    body
}

/// Create the launch template a group launches from: an AMI and an instance type, and no user
/// data at all — what each instance then RUNS is started in its guest once it is up
/// ([`start_server_in_guest`]), the way an application reaches a machine a group launched.
async fn launch_template(router: &MultiServiceRouter, case: &str, name: &str) {
    ec2_ok(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            p("LaunchTemplateName", name),
            p("LaunchTemplateData.ImageId", IMAGE_ID),
            p("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    )
    .await;
}

/// Start a web server in the guest of `instance_id`, through Amazon EC2's own seam for
/// running a program in a running guest — answering whether there was a booted guest that ran
/// it.
///
/// A Classic Load Balancer health check connects to the port its `HealthCheck$Target` names
/// and asks for that target's ping path there, so a registration whose checks are ANSWERED is
/// one whose instance runs a server holding that document. Nothing of an instance answers
/// before something starts one, so the application is installed on the machine the group
/// launched — which is what a client does with one.
fn start_server_in_guest(engine: &Arc<engine::InMemoryEngine>, instance_id: &str) -> bool {
    let Some(state) = ec2::service_state(&**engine) else {
        return false;
    };
    let mut store = state.lock();
    store
        .run_in_instance_guest(
            instance_id,
            &[
                format!("mkdir -p {SERVED_ROOT}"),
                format!("echo ok > {SERVED_ROOT}/index.html"),
                format!("python3 -m http.server {SERVED_PORT} --directory {SERVED_ROOT}"),
            ],
        )
        .is_some_and(|run| run.status == 0)
}

/// Create one Classic Load Balancer with an HTTP listener and a health check that reaches a
/// verdict in as few checks as the two thresholds allow.
async fn load_balancer(router: &MultiServiceRouter, case: &str, name: &str) {
    elb(
        router,
        case,
        "CreateLoadBalancer",
        &[
            p("LoadBalancerName", name),
            p("AvailabilityZones.member.1", zone()),
            p("Listeners.member.1.Protocol", "HTTP"),
            p("Listeners.member.1.LoadBalancerPort", "80"),
            p("Listeners.member.1.InstanceProtocol", "HTTP"),
            p("Listeners.member.1.InstancePort", SERVED_PORT.to_string()),
        ],
    )
    .await;
    elb(
        router,
        case,
        "ConfigureHealthCheck",
        &[
            p("LoadBalancerName", name),
            p("HealthCheck.Target", format!("HTTP:{SERVED_PORT}/")),
            p("HealthCheck.Interval", "5"),
            p("HealthCheck.Timeout", "2"),
            p("HealthCheck.HealthyThreshold", HEALTHY_THRESHOLD),
            p("HealthCheck.UnhealthyThreshold", UNHEALTHY_THRESHOLD),
        ],
    )
    .await;
}

/// The `(InstanceId, HealthStatus)` pairs `DescribeAutoScalingInstances` reports for the
/// instances of the group `group`, each read from the member that carries both.
async fn reported_health(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<(String, String)> {
    let body = asg(router, case, "DescribeAutoScalingInstances", &[]).await;
    list_members(&body, "AutoScalingInstances")
        .into_iter()
        .filter(|member| tag_value(member, "AutoScalingGroupName") == group)
        .map(|member| {
            (
                tag_value(member, "InstanceId"),
                tag_value(member, "HealthStatus"),
            )
        })
        .collect()
}

/// The `(LifecycleState, InstanceId)` pairs the group `group` reports for its own members,
/// through the reader whose subject the group is.
async fn group_instances(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<(String, String)> {
    let body = asg(
        router,
        case,
        "DescribeAutoScalingGroups",
        &[p("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    list_members(&body, "Instances")
        .into_iter()
        .map(|member| {
            (
                tag_value(member, "LifecycleState"),
                tag_value(member, "InstanceId"),
            )
        })
        .collect()
}

/// The `(State, ReasonCode)` the load balancer `name` reports for the registration of
/// `instance_id`, through Elastic Load Balancing's OWN read.
async fn registration_health(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    instance_id: &str,
) -> (String, String) {
    let body = elb(
        router,
        case,
        "DescribeInstanceHealth",
        &[
            p("LoadBalancerName", name),
            p("Instances.member.1.InstanceId", instance_id),
        ],
    )
    .await;
    (tag_value(&body, "State"), tag_value(&body, "ReasonCode"))
}

/// The one instance the group `group` holds, once the group has brought it into service, a
/// server is running in its guest and the load balancer `name` reports its registration
/// `InService` — the state a client waits for before it sends the load balancer traffic.
///
/// Every move is owed to the clock (the launch, the registration, and the threshold of
/// answered checks behind the verdict), so this waits for the CONDITION rather than for a
/// span, and it starts the server on whichever instance the group has brought up — including
/// a replacement — because nothing of a machine answers a check before something runs on it.
async fn serving_instance(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    group: &str,
    name: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = group_instances(router, case, group).await;
        let in_service: Vec<String> = held
            .iter()
            .filter(|(state, _)| state == IN_SERVICE)
            .map(|(_, id)| id.clone())
            .collect();
        let reported = match in_service.first() {
            Some(id) => {
                start_server_in_guest(engine, id);
                registration_health(router, case, name, id).await
            }
            None => (String::new(), String::new()),
        };
        if reported.0 == ELB_IN_SERVICE {
            return in_service[0].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the group's instance to be in service and its \
             registration with {name} to be reported {ELB_IN_SERVICE}, got instances {held:?} \
             and registration {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Wait until the load balancer `name` reports the registration of `instance_id` as having
/// FAILED its checks — out of service for the instance's own doing, which is the verdict the
/// group reads.
async fn failing_registration(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    instance_id: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = registration_health(router, case, name, instance_id).await;
        if reported == (ELB_OUT_OF_SERVICE.to_string(), ELB_REASON_INSTANCE.to_string()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to report {instance_id} \
             {ELB_OUT_OF_SERVICE}/{ELB_REASON_INSTANCE}, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Wait until the group `group` reports `wanted` as the `HealthStatus` of `instance_id`.
async fn health_reaching(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    instance_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = reported_health(router, case, group).await;
        let status = reported
            .iter()
            .find(|(id, _)| id == instance_id)
            .map(|(_, status)| status.clone())
            .unwrap_or_default();
        if status == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {group} to report {instance_id} {wanted}, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Wait until the group `group` has taken `condemned` out and holds another instance in
/// service instead — the one path a failed health check takes a member of a group out by:
/// "Amazon EC2 Auto Scaling terminates and replaces the unhealthy instance"
/// (`smithy_query(query="doc",shape="SetInstanceHealthQuery",member="HealthStatus")`), so the
/// verdict the group read is one it ACTS on rather than only reports.
async fn replaced_instance(router: &MultiServiceRouter, case: &str, group: &str, condemned: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = group_instances(router, case, group).await;
        let gone = !held.iter().any(|(_, id)| id == condemned);
        let serving = held
            .iter()
            .any(|(state, id)| state == IN_SERVICE && id != condemned);
        if gone && serving {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {group} to take {condemned} out and hold a replacement in \
             service, got {held:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Assert the group `group` goes on reporting `wanted` for `instance_id` over a run of reads.
async fn health_held(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    instance_id: &str,
    wanted: &str,
) {
    for read in 1..=HELD_READS {
        let reported = reported_health(router, case, group).await;
        let status = reported
            .iter()
            .find(|(id, _)| id == instance_id)
            .map(|(_, status)| status.clone())
            .unwrap_or_default();
        assert_eq!(
            status, wanted,
            "case {case:?}: read {read} of {HELD_READS}: expected {group} to go on reporting \
             {instance_id} {wanted}, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// One row: the configuration of the group whose instance the load balancer then stops
/// answering for.
struct Row {
    case: &'static str,
    group: &'static str,
    load_balancer: &'static str,
    template: &'static str,
    /// The `HealthCheckType` the group is created with.
    health_check_type: &'static str,
    /// Whether the group comes to hold the attachment through `AttachLoadBalancers` after the
    /// create, rather than through its own `LoadBalancerNames`.
    attached_after_create: bool,
}

/// The rows span how the group came to hold the attachment and the form its `HealthCheckType`
/// takes — "a comma-separated value string of one or more health check types"
/// (`CreateAutoScalingGroup$HealthCheckType`), so a group naming `ELB` beside another type
/// takes the load balancer's verdict exactly as one naming `ELB` alone does.
const ROWS: [Row; 3] = [
    Row {
        case: "a group attached by its own LoadBalancerNames",
        group: "asgclb-own",
        load_balancer: "asgclb-own-elb",
        template: "asgclb-own-lt",
        health_check_type: "ELB",
        attached_after_create: false,
    },
    Row {
        case: "a group attached by AttachLoadBalancers after the create",
        group: "asgclb-attached",
        load_balancer: "asgclb-attached-elb",
        template: "asgclb-attached-lt",
        health_check_type: "ELB",
        attached_after_create: true,
    },
    Row {
        case: "a group naming ELB beside another additional health check type",
        group: "asgclb-both",
        load_balancer: "asgclb-both-elb",
        template: "asgclb-both-lt",
        health_check_type: "ELB,EBS",
        attached_after_create: false,
    },
];

/// Create the group of `row` with `grace` as its `HealthCheckGracePeriod`, attached to its
/// Classic Load Balancer however that row holds the attachment.
async fn seed_group(router: &MultiServiceRouter, row: &Row, grace: &str) {
    launch_template(router, row.case, row.template).await;
    load_balancer(router, row.case, row.load_balancer).await;
    let mut params: Vec<(String, String)> = vec![
        p("AutoScalingGroupName", row.group),
        p("LaunchTemplate.LaunchTemplateName", row.template),
        p("AvailabilityZones.member.1", zone()),
        p("MinSize", "1"),
        p("MaxSize", "1"),
        p("DesiredCapacity", "1"),
        p("HealthCheckType", row.health_check_type),
        p("HealthCheckGracePeriod", grace),
    ];
    if !row.attached_after_create {
        params.push(p("LoadBalancerNames.member.1", row.load_balancer));
    }
    asg(router, row.case, "CreateAutoScalingGroup", &params).await;
    if row.attached_after_create {
        asg(
            router,
            row.case,
            "AttachLoadBalancers",
            &[
                p("AutoScalingGroupName", row.group),
                p("LoadBalancerNames.member.1", row.load_balancer),
            ],
        )
        .await;
    }
}

/// RULE: a group whose `HealthCheckType` names `ELB` reports the instance its Classic Load
/// Balancer has failed as `Unhealthy`, and then acts on that check the way it acts on any
/// other failed one — the member is taken out of service and replaced.
#[tokio::test]
async fn an_elb_health_checked_group_reports_the_verdict_of_its_classic_load_balancer() {
    for row in &ROWS {
        // Each row runs on its own emulator, so one row's load balancer cannot decide
        // another's instance.
        let (router, engine) = emulator_with_classic_elb();
        seed_group(&router, row, "0").await;

        // The instance is in service and its registration is one the load balancer routes
        // traffic to, so the group reports it healthy: a verdict that found nothing wrong is
        // not a failed check.
        let instance =
            serving_instance(&router, &engine, row.case, row.group, row.load_balancer).await;
        health_held(&router, row.case, row.group, &instance, HEALTHY).await;

        // Nothing on the instance answers the load balancer's checks any more. Stopping it
        // through Amazon EC2's own API is what a client does to a machine whose application
        // has gone away: the instance stays a member of the group, and the load balancer's
        // own checks are what notice.
        ec2_ok(
            &router,
            row.case,
            "StopInstances",
            &[p("InstanceId.1", instance.as_str())],
        )
        .await;
        failing_registration(&router, row.case, row.load_balancer, &instance).await;
        health_reaching(&router, row.case, row.group, &instance, UNHEALTHY).await;

        // And the group ACTS on the check it read: the member it reports unhealthy is taken
        // out of service and the capacity it was providing is launched again.
        replaced_instance(&router, row.case, row.group, &instance).await;
    }
}

/// RULE: `HealthCheckGracePeriod` is "the amount of time, in seconds, that Amazon EC2 Auto
/// Scaling waits before checking the health status of an EC2 instance that has come into
/// service and marking it unhealthy due to a failed health check", so an instance inside that
/// window keeps `Healthy` however its registration is reported.
///
/// The member here answers the load balancer's checks from the start — nothing is ever started
/// in its guest — so the failing verdict is reached while Amazon EC2 goes on RUNNING the
/// instance: the window this test is about is the one the `ELB` verdict is held off by, and a
/// member Amazon EC2 no longer runs is a different check's business, which no grace period
/// holds off.
#[tokio::test]
async fn an_instance_inside_the_grace_period_is_not_marked_on_a_failed_check() {
    let row = &Row {
        case: "an instance still inside its group's health-check grace period",
        group: "asgclb-grace",
        load_balancer: "asgclb-grace-elb",
        template: "asgclb-grace-lt",
        health_check_type: "ELB",
        attached_after_create: false,
    };
    let (router, _engine) = emulator_with_classic_elb();
    // An hour of grace, which no leg of this test waits out: the window is what the
    // derivation must respect, not a span anything here sleeps for.
    seed_group(&router, row, "3600").await;

    let instance = member_in_service(&router, row.case, row.group).await;
    // The load balancer has reached the failing verdict — so what the group reports from here
    // is the derivation's own reading of the grace period rather than a verdict that has not
    // arrived yet.
    failing_registration(&router, row.case, row.load_balancer, &instance).await;
    health_held(&router, row.case, row.group, &instance, HEALTHY).await;

    // And the consequence a failed check would have had is held off with the report: the
    // member is still the one the group holds, in service, rather than one it has replaced.
    let held = group_instances(&router, row.case, row.group).await;
    assert_eq!(
        held,
        vec![(IN_SERVICE.to_string(), instance.clone())],
        "case {:?}: expected {} to still hold {instance} in service, got {held:?}",
        row.case,
        row.group
    );
}

/// The one instance the group `group` holds, once the group has brought it into service —
/// without starting anything in its guest, so the load balancer's checks of it are answered by
/// nothing.
async fn member_in_service(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let held = group_instances(router, case, group).await;
        if let Some((_, instance_id)) = held.iter().find(|(state, _)| state == IN_SERVICE) {
            return instance_id.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {group} to bring its instance into service, got {held:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}
