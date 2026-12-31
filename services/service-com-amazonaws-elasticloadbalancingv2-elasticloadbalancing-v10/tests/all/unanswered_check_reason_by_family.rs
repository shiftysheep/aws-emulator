// SPDX-License-Identifier: CC0-1.0

//! WHICH `TargetHealth$Reason` an `unhealthy` verdict reached by health checks NOTHING answered
//! is reported under.
//!
//! The rule asserted here: **a registration whose health checks nothing answers settles
//! `unhealthy` under the reason the FAMILY of load balancer making those checks words such a
//! check as — an Application and a Gateway Load Balancer report the probe that got no answer
//! (`Target.Timeout`, described by what that probe IS: the request an HTTP-semantic check makes,
//! or the connection a check that only opens one makes), and a Network Load Balancer reports the
//! connection its check is as one it could get no answer over (`Target.FailedHealthChecks`,
//! "Health checks failed") — whatever the group's own protocol, the port its checks are made
//! over, and the reason it would have been reported under in another family's group.**
//!
//! `TargetHealthReasonEnum` carries both
//! (`smithy_query(query="shape",shape="TargetHealthReasonEnum")`) and `TargetHealth$Reason`
//! words them "`Target.Timeout` - The health check requests timed out" and
//! "`Target.FailedHealthChecks` - The load balancer received an error while establishing a
//! connection to the target or the target response was malformed"
//! (`smithy_query(query="doc",shape="TargetHealth",member="Reason")`); the model pairs neither
//! with a family, so WHICH of the two a check nothing answered reaches is recorded behaviour:
//! a Network Load Balancer's group whose probe the target's own firewall admits nothing of
//! reads the failed checks, while a Gateway Load Balancer's group checking an address that
//! answers nothing, and an Application Load Balancer's whose probe is dropped the same way,
//! read the timeout.
//!
//! The rows differ along what the rule generalises over: the family making the checks, the
//! target group's own `Protocol` (two of them in the one family that reports the failed
//! checks), whether the checks go to a port and over a protocol of their own or to the port the
//! traffic goes to over that family's default, and whether the create configured the schedule
//! at all. What makes every check of every row unanswered is one and the same fact — each
//! registration names an address inside the group's VPC that no network interface of the
//! account holds — so what differs between the rows is the family and nothing about the target.
//!
//! Everything runs over the two services' own APIs on one engine
//! ([`crate::target_security_group_health_check::emulator_with_ec2_engine`]): the VPC and its
//! subnets are EC2's records. Nothing is timed by the wall clock — every wait looks for its
//! CONDITION, and each look first places the instant the next check of every registration is
//! owed at ([`make_checks_due`]), so a verdict waits for the checks the clock makes rather than
//! for a cadence to run out on this host.

use std::sync::Arc;
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::alb_lambda_target_health_check::make_checks_due;
use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// How long a wait gives the condition it looks for, and how long between two looks. Generous
/// on purpose: everything waited for happens in this process, the deadline is only here so a
/// failure is a failure rather than a hang, and nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);

/// The network every group of this suite names: one VPC and two subnets of it in different
/// zones, which is what an Application Load Balancer is placed across. The zones belong to the
/// Region every request of this crate's suites is signed for.
const VPC_CIDR: &str = "10.66.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.66.1.0/24", "us-west-2a"),
    ("10.66.2.0/24", "us-west-2b"),
];

/// The `LoadBalancerState$Code` a load balancer reaches from `provisioning`.
const ACTIVE: &str = "active";

/// The `TargetHealth$State` values this suite reads.
const INITIAL: &str = "initial";
const UNHEALTHY: &str = "unhealthy";

/// The two `TargetHealthReasonEnum` values, with the description Elastic Load Balancing words
/// each with, that a check NOTHING answered is reported under — which of them is the family's
/// own.
const TIMED_OUT: (&str, &str) = ("Target.Timeout", "Request timed out");
const CONNECTION_TIMED_OUT: (&str, &str) = ("Target.Timeout", "Connection to target timed out");
const FAILED_CHECKS: (&str, &str) = ("Target.FailedHealthChecks", "Health checks failed");

/// One row: the family making the checks, the target group it checks, and the reason an
/// unanswered check of that group is reported under.
struct Row {
    case: &'static str,
    /// What every resource name of this row is suffixed with.
    slug: &'static str,
    /// `CreateLoadBalancer$Type`.
    lb_type: &'static str,
    /// `CreateTargetGroup$Protocol` and `$Port`.
    protocol: &'static str,
    port: &'static str,
    /// `HealthCheckProtocol`, `HealthCheckPort` and `HealthCheckPath` where the row asks for
    /// them, and `None` for a row left at the defaults its group's protocol carries.
    health_check_protocol: Option<&'static str>,
    health_check_port: Option<&'static str>,
    health_check_path: Option<&'static str>,
    /// `HealthCheckIntervalSeconds` and `UnhealthyThresholdCount` where the row asks for them.
    schedule: Option<(&'static str, &'static str)>,
    /// The address this row registers: inside a subnet of the group's VPC, held by no network
    /// interface of the account, so nothing answers a check of it.
    address: &'static str,
    /// The `(Reason, Description)` the verdict its checks reach must be reported under.
    unanswered: (&'static str, &'static str),
}

/// One group per family, and two in the family whose wording differs from the other two.
const ROWS: [Row; 4] = [
    Row {
        case: "an Application Load Balancer's HTTP group, checked over HTTP at a path",
        slug: "alb",
        lb_type: "application",
        protocol: "HTTP",
        port: "80",
        health_check_protocol: Some("HTTP"),
        health_check_port: None,
        health_check_path: Some("/health"),
        schedule: Some(("5", "2")),
        address: "10.66.1.41",
        unanswered: TIMED_OUT,
    },
    Row {
        case: "a Network Load Balancer's TCP group, checked over HTTP on a port of its own \
               (the recorded configuration)",
        slug: "nlb",
        lb_type: "network",
        protocol: "TCP",
        port: "80",
        health_check_protocol: Some("HTTP"),
        health_check_port: Some("4000"),
        health_check_path: Some("/health-check"),
        schedule: Some(("10", "2")),
        address: "10.66.1.42",
        unanswered: FAILED_CHECKS,
    },
    Row {
        case: "a Network Load Balancer's UDP group, left at the health check its protocol \
               defaults to",
        slug: "nlbudp",
        lb_type: "network",
        protocol: "UDP",
        port: "53",
        health_check_protocol: None,
        health_check_port: None,
        health_check_path: None,
        schedule: None,
        address: "10.66.2.41",
        unanswered: FAILED_CHECKS,
    },
    Row {
        case: "a Gateway Load Balancer's GENEVE group, left at the health check its protocol \
               defaults to",
        slug: "gwlb",
        lb_type: "gateway",
        protocol: "GENEVE",
        port: "6081",
        health_check_protocol: None,
        health_check_port: None,
        health_check_path: None,
        schedule: None,
        address: "10.66.2.42",
        // Its check is the one a GENEVE group's protocol defaults to, which opens a connection
        // rather than requesting a path.
        unanswered: CONNECTION_TIMED_OUT,
    },
];

/// One registration as `DescribeTargetHealth` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    id: String,
    state: String,
    reason: Option<String>,
    description: Option<String>,
}

/// Create the VPC and the two subnets every group of this suite names, and answer their ids.
async fn seed_network(router: &MultiServiceRouter) -> (String, Vec<String>) {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    (vpc, subnets)
}

/// Send one request of this service that must be accepted, and answer the text of `tag` in it.
async fn elbv2_text(
    router: &MultiServiceRouter,
    case: &str,
    form: &[(String, String)],
    tag: &str,
) -> String {
    let reply = call(router, form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from the call carrying {form:?}, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text(tag)
        .unwrap_or_else(|| panic!("case {case:?}: no {tag} in {}", reply.body))
}

/// Create one row's `ip` target group in `vpc` and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, vpc: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("reasonfam-{}", row.slug)));
    form.push(p("Protocol", row.protocol));
    form.push(p("Port", row.port));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", vpc));
    form.push(p("HealthCheckEnabled", "true"));
    if let Some(protocol) = row.health_check_protocol {
        form.push(p("HealthCheckProtocol", protocol));
    }
    if let Some(port) = row.health_check_port {
        form.push(p("HealthCheckPort", port));
    }
    if let Some(path) = row.health_check_path {
        form.push(p("HealthCheckPath", path));
    }
    if let Some((interval, unhealthy)) = row.schedule {
        form.push(p("HealthCheckIntervalSeconds", interval));
        form.push(p("UnhealthyThresholdCount", unhealthy));
    }
    elbv2_text(router, row.case, &form, "TargetGroupArn").await
}

/// Register this row's one address with the target group `arn`.
async fn register(router: &MultiServiceRouter, row: &Row, arn: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", row.address));
    form.push(p("Targets.member.1.Port", row.port));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from RegisterTargets, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// Create this row's load balancer, across the subnets its family is placed over, and answer
/// its ARN.
///
/// A Gateway Load Balancer carries no scheme, so only the other two name one.
async fn load_balancer(router: &MultiServiceRouter, row: &Row, subnets: &[String]) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", &format!("reasonfam-{}", row.slug)));
    form.push(p("Type", row.lb_type));
    if row.lb_type != "gateway" {
        form.push(p("Scheme", "internal"));
    }
    for (index, subnet) in subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    elbv2_text(router, row.case, &form, "LoadBalancerArn").await
}

/// Look at the load balancer until it reports `State.Code` `active`, which is the move its
/// create owes it: a client waits for it before reading the health of what it routes to, and so
/// does this suite.
async fn active(router: &MultiServiceRouter, case: &str, arn: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut form = action("DescribeLoadBalancers");
        form.push(p("LoadBalancerArns.member.1", arn));
        let reply = call(router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from DescribeLoadBalancers, got {} body {}",
            reply.status, reply.body
        );
        // The code of the load balancer's own `State` block, not the first element of that name
        // in the answer.
        let state = first_text(&reply.body, "State").unwrap_or_default();
        let code = first_text(&state, "Code").unwrap_or_default();
        if code == ACTIVE {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the load balancer to report {ACTIVE}, got {code:?} in {}",
            reply.body
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create the listener whose default action forwards to `group`: the socket members its load
/// balancer's family carries, which for a gateway listener is neither of them.
async fn listener(router: &MultiServiceRouter, row: &Row, balancer: &str, group: &str) {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", balancer));
    if row.lb_type != "gateway" {
        form.push(p("Protocol", row.protocol));
        form.push(p("Port", row.port));
    }
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", group));
    elbv2_text(router, row.case, &form, "ListenerArn").await;
}

/// Every registration the target group `arn` holds, as a client reads it.
async fn health(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Reported> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the administrative override beside it carries
            // members of the same names.
            let block = health_block(description);
            Reported {
                id: first_text(description, "Id").unwrap_or_default(),
                state: first_text(&block, "State").unwrap_or_default(),
                reason: first_text(&block, "Reason"),
                description: first_text(&block, "Description"),
            }
        })
        .collect()
}

/// Look at `arn` until its one registration reports a state other than `initial`, and answer
/// what was then reported beside every state reported on the way there.
///
/// Each look first places the instant the next check of the registration is owed at
/// ([`make_checks_due`]): a verdict is a RUN of the group's own checks, and those checks are the
/// clock's own pass to make, so what this waits for is the checks rather than a cadence passing
/// on this host.
async fn verdict_of(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> (Reported, Vec<String>) {
    let deadline = Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        make_checks_due(engine);
        let found = health(router, case, arn).await;
        for report in &found {
            if !seen.contains(&report.state) {
                seen.push(report.state.clone());
            }
        }
        let settled = found
            .iter()
            .find(|report| report.state != INITIAL)
            .cloned();
        if let Some(settled) = settled {
            return (settled, seen);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the registration to reach a verdict, got {found:?} (states \
             seen: {seen:?})"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: a verdict reached by health checks nothing answered is reported under the reason the
/// FAMILY of load balancer making those checks words such a check as — the timeout for an
/// Application and a Gateway Load Balancer, the failed checks for a Network Load Balancer — with
/// that reason's own fixed description beside it, while the state the checks reach is the same
/// `unhealthy` in every family and no registration is ever reported healthy on the way to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unanswered_check_is_worded_as_its_checking_family_words_one() {
    let (router, engine) = emulator_with_ec2_engine();
    let (vpc, subnets) = seed_network(&router).await;

    // Every row's group, registration, load balancer and listener, built before any health is
    // read, so the rows are checked by their own balancers at the same time.
    let mut groups: Vec<String> = Vec::new();
    for row in &ROWS {
        let group = target_group(&router, row, &vpc).await;
        register(&router, row, &group).await;
        let balancer = load_balancer(&router, row, &subnets).await;
        active(&router, row.case, &balancer).await;
        listener(&router, row, &balancer, &group).await;
        groups.push(group);
    }

    for (row, group) in ROWS.iter().zip(&groups) {
        let (verdict, seen) = verdict_of(&router, &engine, row.case, group).await;
        let (reason, description) = row.unanswered;
        assert_eq!(
            (
                verdict.id.as_str(),
                verdict.state.as_str(),
                verdict.reason.as_deref(),
                verdict.description.as_deref()
            ),
            (row.address, UNHEALTHY, Some(reason), Some(description)),
            "case {:?}: expected {} to read {UNHEALTHY}/{reason}/{description:?}, got {verdict:?}",
            row.case,
            row.address
        );
        // Nothing answers a check of an address no interface holds, from the first check on, so
        // the only state such a registration can pass through on the way to its verdict is
        // `initial`.
        assert!(
            seen.iter().all(|state| state == INITIAL || state == UNHEALTHY),
            "case {:?}: a registration whose checks nothing answers must never be reported \
             healthy, got the states {seen:?}",
            row.case
        );
    }
}
