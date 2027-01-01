// SPDX-License-Identifier: CC0-1.0

//! What a health check of a registration a LOAD BALANCER of this store stands behind observes.
//!
//! The rule asserted here: **a health check of a registration a load balancer of this store
//! stands behind — one an `alb` target group names by its ARN, or one whose address an own
//! network interface of such a load balancer holds — is ANSWERED by that load balancer's own
//! listener, exactly as a `forward` of a client's request to the same target is; the STATUS that
//! answer carries is judged against the checking group's own `Matcher`, so the registration
//! settles `unhealthy` once `UnhealthyThresholdCount` consecutive checks were answered outside
//! it and returns to `healthy` (no `Reason`, no `Description`) once the listener answers inside
//! it again. WHICH reason that `unhealthy` carries is the one the FAMILY of load balancer making
//! the checks publishes for a failed check.**
//!
//! `TargetGroup$Matcher` is "[HTTP/HTTPS health checks] The HTTP or gRPC codes to use when
//! checking for a successful response from a target" and `TargetHealth$Reason` words the two
//! findings these rows reach — "`Target.ResponseCodeMismatch` - The health checks did not return
//! an expected HTTP code" and "`Target.FailedHealthChecks` - The load balancer received an error
//! while establishing a connection to the target or the target response was malformed"
//! (`smithy_query(query="doc",shape="TargetHealth",member="Reason")`). An Application Load
//! Balancer's own target-health reference publishes the mismatch; a Network Load Balancer's
//! carries one wording for every check that did not succeed, which is the failed check — the
//! same per-family reading this crate already makes of a check nothing answered
//! (`state::target_health::unanswered_report`).
//!
//! The rows differ along what the rule generalises over: how the registration names the load
//! balancer behind it (an `alb` group naming its ARN, and an `ip` group naming an address its
//! interface holds), the FAMILY of load balancer making the checks (network and application,
//! which word the same finding differently), the kind of action the answering listener's answer
//! comes from (a `fixed-response` status and a `redirect`'s own status code), and the success
//! criterion the answer is judged against (a single code and a documented range).
//!
//! Everything is driven over the two services' own APIs on one engine
//! ([`crate::target_security_group_health_check::emulator_with_ec2_engine`]): the VPC, its
//! subnets and the security group are EC2's records, and the addresses registered are the ones
//! the backing load balancer's own interfaces really hold, read back through EC2's own
//! `DescribeNetworkInterfaces`. No row asks for a health-check cadence, so each is checked at the
//! span this emulator owes a transition of its own; nothing is timed by the wall clock — every
//! wait looks for its CONDITION.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// How long a wait gives the condition it looks for, and how long between two looks. Generous on
/// purpose: everything waited for happens in this process, the deadline is only here so a failure
/// is a failure rather than a hang, and nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The network every row of this suite is built in: one VPC and two subnets of it in different
/// zones, which is what a load balancer is placed across. The zones belong to the Region every
/// request of this crate's suites is signed for.
const VPC_CIDR: &str = "10.74.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.74.0.0/24", "us-west-2a"),
    ("10.74.1.0/24", "us-west-2b"),
];

/// The `TargetHealthStateEnum` values the rows settle at.
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";

/// One row: how the group names what stands behind its registration, which family checks it, and
/// what each leg of the backing listener's answer must be read as.
struct Row {
    case: &'static str,
    /// What this row's resources are named after.
    slug: &'static str,
    /// The `TargetType` of the checking group, which decides what its registration names.
    target_type: &'static str,
    /// The checking load balancer's `Type` and its group's `Protocol`, which is the family whose
    /// own wording the verdict carries.
    front_type: &'static str,
    protocol: &'static str,
    /// The group's `Matcher`'s `HttpCode`, the criterion the backing answer is judged against.
    matcher: &'static str,
    /// The default action the backing load balancer's listener answers with while the
    /// registration must read healthy, and while it must read unhealthy — each as the awsQuery
    /// fields of one `DefaultActions.member.1`.
    answers_inside: &'static [(&'static str, &'static str)],
    answers_outside: &'static [(&'static str, &'static str)],
    /// The `(Reason, Description)` the `unhealthy` verdict must carry, which is the family's own
    /// wording of the finding.
    unhealthy_reason: &'static str,
    unhealthy_description: &'static str,
}

/// A `fixed-response` answering `status`, as the action's own fields.
const fn fixed(status: &'static str) -> [(&'static str, &'static str); 3] {
    [
        ("Type", "fixed-response"),
        ("FixedResponseConfig.StatusCode", status),
        ("FixedResponseConfig.ContentType", "text/plain"),
    ]
}

/// The action each leg of each row configures. Declared as constants so the rows below can share
/// the same answers without re-stating them.
const ANSWERS_200: [(&str, &str); 3] = fixed("200");
const ANSWERS_503: [(&str, &str); 3] = fixed("503");
/// A `redirect`, whose `RedirectActionConfig$StatusCode` is `HTTP_301` or `HTTP_302` — a status
/// inside the documented `200-399` range a target group defaults its matcher to.
const ANSWERS_REDIRECT: [(&str, &str); 3] = [
    ("Type", "redirect"),
    ("RedirectConfig.StatusCode", "HTTP_301"),
    ("RedirectConfig.Path", "/elsewhere"),
];
/// And a `fixed-response` outside that range.
const ANSWERS_418: [(&str, &str); 3] = fixed("418");

const ROWS: [Row; 3] = [
    Row {
        case: "an `alb` registration of a Network Load Balancer's group, judged on one code",
        slug: "albtgt",
        target_type: "alb",
        front_type: "network",
        protocol: "TCP",
        matcher: "200",
        answers_inside: &ANSWERS_200,
        answers_outside: &ANSWERS_503,
        // A Network Load Balancer's reference publishes one wording for a failed check.
        unhealthy_reason: "Target.FailedHealthChecks",
        unhealthy_description: "Health checks failed",
    },
    Row {
        case: "an `ip` registration naming an address the backing load balancer holds, checked \
               by an Application Load Balancer",
        slug: "ipaddr",
        target_type: "ip",
        front_type: "application",
        protocol: "HTTP",
        matcher: "200",
        answers_inside: &ANSWERS_200,
        answers_outside: &ANSWERS_503,
        unhealthy_reason: "Target.ResponseCodeMismatch",
        unhealthy_description: "Health checks failed with these codes: [503]",
    },
    Row {
        case: "an `alb` registration judged on the documented range, answered by a redirect",
        slug: "range",
        target_type: "alb",
        front_type: "network",
        protocol: "TCP",
        matcher: "200-399",
        answers_inside: &ANSWERS_REDIRECT,
        answers_outside: &ANSWERS_418,
        unhealthy_reason: "Target.FailedHealthChecks",
        unhealthy_description: "Health checks failed",
    },
];

/// The port every load balancer of this suite listens on and every check connects to.
const PORT: &str = "80";

/// Everything one row stood up: the listener of the backing load balancer whose answer the row
/// changes, and the target group whose registration reads it.
struct Standing {
    backing_listener: String,
    group: String,
}

/// The `(State, Reason, Description)` of every registration the target group `group` holds.
async fn health(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<(String, String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the override beside it carries members of the
            // same names ([`health_block`]).
            let block = health_block(description);
            (
                first_text(&block, "State").unwrap_or_default(),
                first_text(&block, "Reason").unwrap_or_default(),
                first_text(&block, "Description").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look at `group` until every registration it holds reads `want`, and answer nothing — or panic
/// once the budget is spent.
///
/// The wait is for the CONDITION: what it looks for is the triple every registration reads, so a
/// row never depends on how fast this host runs a check.
async fn settles_at(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    want: &(String, String, String),
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = health(router, case, group).await;
        let settled = !found.is_empty() && found.iter().all(|read| read == want);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected every registration to read {want:?}, got {found:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Write `answers` as the default actions of the listener `arn` names.
async fn answers_with(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    answers: &[(&str, &str)],
) {
    let mut form = action("ModifyListener");
    form.push(p("ListenerArn", arn));
    for (field, value) in answers {
        form.push(p(&format!("DefaultActions.member.1.{field}"), value));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyListener, got {} body {}",
        reply.status, reply.body
    );
}

/// Create one load balancer of `lb_type` across `subnets`, in `groups`, and answer its ARN.
async fn load_balancer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    lb_type: &str,
    subnets: &[String],
    groups: &[String],
) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", lb_type));
    form.push(p("Scheme", "internal"));
    for (index, subnet) in subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    for (index, group) in groups.iter().enumerate() {
        form.push(p(&format!("SecurityGroups.member.{}", index + 1), group));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body))
}

/// Create one listener on `balancer` with `answers` as its default actions, and answer its ARN.
async fn listener(
    router: &MultiServiceRouter,
    case: &str,
    balancer: &str,
    protocol: &str,
    answers: &[(&str, &str)],
) -> String {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", balancer));
    form.push(p("Protocol", protocol));
    form.push(p("Port", PORT));
    for (field, value) in answers {
        form.push(p(&format!("DefaultActions.member.1.{field}"), value));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateListener, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("ListenerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no ListenerArn in {}", reply.body))
}

/// Every private address the network interfaces of `vpc` hold, read back through EC2's own API.
async fn private_addresses(router: &MultiServiceRouter, case: &str, vpc: &str) -> Vec<String> {
    let body = ec2_ok(
        router,
        case,
        "DescribeNetworkInterfaces",
        &[p("Filter.1.Name", "vpc-id"), p("Filter.1.Value.1", vpc)],
    )
    .await;
    let mut found: Vec<String> = Vec::new();
    let mut rest = body.as_str();
    while let Some(at) = rest.find("<privateIpAddress>") {
        let after = &rest[at + "<privateIpAddress>".len()..];
        let Some(end) = after.find("</privateIpAddress>") else {
            break;
        };
        let address = after[..end].to_string();
        if !found.contains(&address) {
            found.push(address);
        }
        rest = &after[end..];
    }
    found
}

/// RULE: the health a registration reads follows the ANSWER the load balancer standing behind it
/// gives, judged against the checking group's own `Matcher`, in both directions.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_target_follows_the_answer_of_the_load_balancer_behind_it() {
    let (router, _engine) = emulator_with_ec2_engine();

    // The account's network, and a security group admitting every connection, so what decides
    // each row is the ANSWER and not the firewall (`all/target_security_group_health_check.rs`
    // is the suite about the firewall).
    let created = ec2_ok(&router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            &router,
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
    let created = ec2_ok(
        &router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", "behind-everything"),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    let security_group = reported("setup", &created, "groupId");
    ec2_ok(
        &router,
        "setup",
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &security_group),
            p("IpPermissions.1.IpProtocol", "-1"),
            p("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
        ],
    )
    .await;

    // Every row stood up FIRST, so their checks run over the same span rather than one row
    // waiting out the next row's.
    let mut standing: Vec<(&Row, Standing)> = Vec::new();
    for row in &ROWS {
        // The load balancer that STANDS BEHIND the registration, and the listener whose answer
        // each leg of the row changes. The addresses the account holds are read on either side
        // of the create, so the ones THIS load balancer's own interfaces hold are the ones the
        // create added.
        let held_before = private_addresses(&router, row.case, &vpc).await;
        let backing = load_balancer(
            &router,
            row.case,
            &format!("behind-{}-alb", row.slug),
            "application",
            &subnets,
            std::slice::from_ref(&security_group),
        )
        .await;
        let own_addresses: Vec<String> = private_addresses(&router, row.case, &vpc)
            .await
            .into_iter()
            .filter(|address| !held_before.contains(address))
            .collect();
        assert!(
            !own_addresses.is_empty(),
            "case {:?}: expected the backing load balancer to hold an address of its own",
            row.case
        );
        let backing_listener =
            listener(&router, row.case, &backing, "HTTP", row.answers_inside).await;

        // The group that CHECKS it, naming the load balancer as its target type says.
        let mut form = action("CreateTargetGroup");
        form.push(p("Name", &format!("behind-{}-tg", row.slug)));
        form.push(p("Protocol", row.protocol));
        form.push(p("Port", PORT));
        form.push(p("TargetType", row.target_type));
        form.push(p("VpcId", &vpc));
        form.push(p("HealthCheckProtocol", "HTTP"));
        form.push(p("HealthCheckPort", PORT));
        form.push(p("HealthCheckPath", "/"));
        form.push(p("Matcher.HttpCode", row.matcher));
        form.push(p("HealthyThresholdCount", "2"));
        form.push(p("UnhealthyThresholdCount", "2"));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
            row.case, reply.status, reply.body
        );
        let group = reply
            .text("TargetGroupArn")
            .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body));

        let mut form = action("RegisterTargets");
        form.push(p("TargetGroupArn", &group));
        match row.target_type {
            // "if the target type is alb, specify the ARN of the Application Load Balancer
            // target" (`TargetDescription$Id`).
            "alb" => {
                form.push(p("Targets.member.1.Id", &backing));
                form.push(p("Targets.member.1.Port", PORT));
            }
            // "if the target type is ip, specify an IP address": the addresses the backing load
            // balancer's own interfaces really hold, as EC2 reports them.
            _ => {
                for (index, address) in own_addresses.iter().enumerate() {
                    form.push(p(&format!("Targets.member.{}.Id", index + 1), address));
                    form.push(p(&format!("Targets.member.{}.Port", index + 1), PORT));
                }
            }
        }
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected 200 from RegisterTargets, got {} body {}",
            row.case, reply.status, reply.body
        );

        // And the load balancer whose own checks decide the registration's health. A Network
        // Load Balancer created without security groups has none.
        let front_groups: Vec<String> = if row.front_type == "network" {
            Vec::new()
        } else {
            vec![security_group.clone()]
        };
        let front = load_balancer(
            &router,
            row.case,
            &format!("behind-{}-front", row.slug),
            row.front_type,
            &subnets,
            &front_groups,
        )
        .await;
        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", &front));
        form.push(p("Protocol", row.protocol));
        form.push(p("Port", PORT));
        form.push(p("DefaultActions.member.1.Type", "forward"));
        form.push(p("DefaultActions.member.1.TargetGroupArn", &group));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected 200 from CreateListener, got {} body {}",
            row.case, reply.status, reply.body
        );

        standing.push((
            row,
            Standing {
                backing_listener,
                group,
            },
        ));
    }

    let healthy = (HEALTHY.to_string(), String::new(), String::new());

    // A listener answering INSIDE the criterion is a check that passed: the registration reads
    // the state alone, with neither a reason nor a description.
    for (row, stood) in &standing {
        settles_at(&router, row.case, &stood.group, &healthy).await;
    }

    // Answering OUTSIDE it is a check that failed, and the verdict carries the family's own
    // wording of that finding.
    for (row, stood) in &standing {
        answers_with(&router, row.case, &stood.backing_listener, row.answers_outside).await;
    }
    for (row, stood) in &standing {
        let unhealthy = (
            UNHEALTHY.to_string(),
            row.unhealthy_reason.to_string(),
            row.unhealthy_description.to_string(),
        );
        settles_at(&router, row.case, &stood.group, &unhealthy).await;
    }

    // And answering inside it again returns the registration to healthy: the state is the
    // finding of the CHECKS at every read, never latched at the verdict they last reached.
    for (row, stood) in &standing {
        answers_with(&router, row.case, &stood.backing_listener, row.answers_inside).await;
    }
    for (row, stood) in &standing {
        settles_at(&router, row.case, &stood.group, &healthy).await;
    }
}
