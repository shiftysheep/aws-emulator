// SPDX-License-Identifier: CC0-1.0

//! The address an Application Load Balancer in front of an Amazon ECS service PUBLISHES,
//! DIALLED AS IT STANDS by a client that resolves nothing of this emulator's own.
//!
//! RULE under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer" — the
//! ONE address a client is handed for it, and what a client DOES with it is open a connection
//! there and send its request. So the value published is an authority a client OUTSIDE this
//! emulator's own plumbing reaches as given: a host of the interface this process's listeners
//! are bound on, with the port of the socket opened for THAT load balancer. A client dialling
//! exactly that value, stating it as the request's `Host` and carrying no AWS credential, is
//! answered there out of the load balancer's own stored configuration: the `forward` of its
//! listener reaches the task this service registered as the group's `ip` target, so the client is
//! answered with that task's own status and bytes for whatever request target it asked for; and
//! once the group holds no target the load balancer may send a request to, the same dial is
//! answered by the LOAD BALANCER ITSELF with the `HTTP 503` its "target groups … have no
//! registered targets" condition names, carrying none of the target's bytes.**
//!
//! Why it is pinned here. The sibling suites of this crate reach the published address through
//! the router's own dispatch (`load_balancer_health_decides_the_rollout`), which answers whatever
//! the published value happens to be: a value naming a host no client on this machine resolves,
//! or one no socket of this process answers at, still passes them. This suite opens a REAL
//! connection to the published authority instead — the thing a client handed `DNSName` does — so
//! an address that is not dialable fails it before anything is asserted about the answer. Three
//! stores have to agree for that to hold, so all three services are mounted on one engine, as
//! the production router mounts them: Amazon EC2 owns the network and the security-group rule
//! that lets the load balancer reach the task, this service places the task and registers it, and
//! Elastic Load Balancing v2 publishes the address, opens the socket and serves the request.
//!
//! The rows differ along what the rule generalises over: WHICH request target the client asks for
//! — the document the container wrote at the root, a second document of its own, that same
//! document with a query string beside it, and a path the container holds nothing at, whose
//! status is the TARGET's own and not the load balancer's — and then WHAT END produced the
//! answer: the same rows are dialled against a group whose ONLY registration the checks
//! REJECTED, which the load balancer still forwards to (the fail-open the target-group
//! health-check documentation states, with `Target.ResponseCodeMismatch` described by the status
//! the checks got back), against that registration once the check is pointed back at a path the
//! container serves and it returns to `healthy`, and against a group holding no target to send a
//! request to at all — emptied by the service being asked for no tasks in the first test and by
//! deregistering the one registration in the second — which only the load balancer itself can
//! answer.
//!
//! This is the home of that whole differential: it used to be driven from the router's own
//! `tests/all/alb_fails_open_to_its_unhealthy_ecs_target.rs`, and it is driven here because this
//! crate's test target already links the three services it needs while the router's links every
//! service of the workspace — so the rule is measured once, where it costs least to link.
//!
//! The last suite drives that differential for the shape a client reaches it by with NO service
//! and NO network of its own: a task it ran itself (`RunTask`) in a default subnet of the
//! account's default VPC, registered by the address of the interface that task was allocated,
//! with the listener moved to a second group holding no registration for the load balancer's own
//! answer — and the task read back across every one of those answers, because which answer a
//! listener gives follows the target group its action names and the health of that group's
//! registrations rather than anything about the task.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and each deadline is
//! generous: what a row asserts is that the move HAPPENS, not how fast this host runs.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::default_network_alb_service::{
    default_network, elb_ok, emulator, gatewayed_vpc, paired_security_groups, Network,
};
use crate::ecs_wire::{create_cluster, ok, AWSVPC_START};
use crate::load_balancer_target_groups::{all_texts, first_text, health_texts};

/// The cluster the service below runs in, and the container its revision declares.
const CLUSTER: &str = "albdial";
const CONTAINER: &str = "app";

/// An image whose own server serves a directory of its filesystem, so what a client is answered
/// is what the container's own program wrote there.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";

/// The directory that server serves, and the port it listens on — the `containerPort` the
/// revision declares, the port the binding names and the target group's own.
const DOCUMENT_ROOT: &str = "/usr/share/nginx/html";
const PORT: i64 = 80;

/// The path the group's health check asks for, which this container DOES answer: what the rows
/// are about is the address a client dials, so the registration reaches the verdict that lets the
/// load balancer send it requests rather than the fail-open one.
///
/// `pub(crate)` for the reason [`front_door`] is: a suite that builds its front door here has to
/// write a document at the path those checks ask for.
pub(crate) const HEALTH_CHECK_PATH: &str = "/health";

/// The documents the container's own program writes into that directory, each at the path a row
/// asks for.
const ROOT_BODY: &str = "DIALLED-ROOT-DOCUMENT";
const SECOND_PATH: &str = "/second.html";
const SECOND_BODY: &str = "DIALLED-SECOND-DOCUMENT";

/// The network the service runs in: the VPC and the two subnets the load balancer and the task
/// are placed in.
const VPC_CIDR: &str = "10.77.0.0/16";
const SUBNET_CIDRS: [&str; 2] = ["10.77.1.0/24", "10.77.2.0/24"];

/// The thresholds the target group is created with: a verdict takes a threshold of consecutive
/// checks, so this suite asks for the fewest a threshold may ask for ("the range is 2-10") in
/// each direction. The CADENCE is left unasked-for, so those checks are spaced by the span this
/// emulator gives a transition of its own.
const THRESHOLD: &str = "2";

/// The `TargetHealthStateEnum` values read back here: the one a registration the checks passed
/// reaches, the one they rejected it with, and the two a registration that is leaving the group is
/// reported in — neither of which receives requests.
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";
const DRAINING: &str = "draining";
const UNUSED: &str = "unused";

/// The `TargetHealthReasonEnum` value a registration whose checks the target ANSWERED with a
/// status its group's `Matcher` does not accept is reported under: "`Target.ResponseCodeMismatch`
/// - The health checks did not return an expected HTTP code" (`TargetHealth$Reason`).
const RESPONSE_CODE_MISMATCH: &str = "Target.ResponseCodeMismatch";

/// The status a client is answered with by the target that is serving, the status that target
/// answers for a path it holds no document at, and the status the LOAD BALANCER itself answers
/// for a `forward` to a group with no target to send the request to.
const SERVED_STATUS: u16 = 200;
const TARGET_NOT_FOUND_STATUS: u16 = 404;
const NO_TARGET_STATUS: u16 = 503;

/// The response header a load balancer names ITSELF in, and the value an Elastic Load Balancing
/// v2 load balancer reports there — what tells an answer the LOAD BALANCER produced from one a
/// target produced.
const SERVER_HEADER: &str = "server";
const LOAD_BALANCER_SERVER: &str = "awselb/2.0";

/// How long one clock-owed move is waited for, and how often it is looked at again. Generous on
/// purpose: every wait ends on its CONDITION, and the deadline is only here so a move that never
/// happens FAILS the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// How long one exchange on the published address waits. Generous for the same reason: nothing a
/// row asserts depends on how fast this host runs.
const EXCHANGE_BUDGET: Duration = Duration::from_secs(60);

/// One row: what the client asks the published address for, the status it must be answered with,
/// and the body that answer must carry — `None` for a row whose answer carries no document.
struct Row {
    case: &'static str,
    request_target: &'static str,
    status: u16,
    body: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the root the container wrote its own document at",
        request_target: "/",
        status: SERVED_STATUS,
        body: Some(ROOT_BODY),
    },
    Row {
        case: "a second document of that same container",
        request_target: SECOND_PATH,
        status: SERVED_STATUS,
        body: Some(SECOND_BODY),
    },
    Row {
        case: "that same document asked for with a query string beside it",
        request_target: "/second.html?revision=2&trace=on",
        status: SERVED_STATUS,
        body: Some(SECOND_BODY),
    },
    Row {
        case: "a path the container holds no document at",
        request_target: "/no-such-document.html",
        status: TARGET_NOT_FOUND_STATUS,
        body: None,
    },
];

/// The network every call below places into, built through the operations a caller calls: a VPC
/// of its own with an internet gateway, and the two security groups whose inbound rule lets the
/// load balancer reach the task — both read from the fixture the sibling suites of this crate
/// build a reachable ALB network with, so no second reading of one lives here.
async fn network(router: &MultiServiceRouter, case: &str, label: &str) -> Network {
    let (vpc, subnets) = gatewayed_vpc(router, case, VPC_CIDR, SUBNET_CIDRS).await;
    let (load_balancer_group, task_group) =
        paired_security_groups(router, &vpc, label, case).await;
    Network {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    }
}

/// The `ip` target group, the load balancer in front of it and the listener that forwards to it,
/// as the group's ARN, the address the load balancer PUBLISHED and the listener's own ARN — the
/// listener being what a later call points at ANOTHER group of the same load balancer.
///
/// `pub(crate)`: the sibling suite that holds a LIVE service to the revisions it may be moved onto
/// needs the same front door — a checked `ip` group with a load balancer forwarding to it — and a
/// second copy of this build is how the two would come to front their services differently.
pub(crate) async fn front_door(
    router: &MultiServiceRouter,
    network: &Network,
    label: &str,
    case: &str,
) -> (String, String, String) {
    let group = first_text(
        &elb_ok(
            router,
            "CreateTargetGroup",
            &[
                ("Name", label),
                ("Protocol", "HTTP"),
                ("Port", &PORT.to_string()),
                ("TargetType", "ip"),
                ("VpcId", &network.vpc),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", HEALTH_CHECK_PATH),
                ("Matcher.HttpCode", "200"),
                ("HealthyThresholdCount", THRESHOLD),
                ("UnhealthyThresholdCount", THRESHOLD),
            ],
            case,
        )
        .await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the target group must be created"));
    let balanced = elb_ok(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", label),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", &network.subnets[0]),
            ("Subnets.member.2", &network.subnets[1]),
            ("SecurityGroups.member.1", &network.load_balancer_group),
        ],
        case,
    )
    .await;
    let balancer = first_text(&balanced, "LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: the load balancer must be created"));
    let published = first_text(&balanced, "DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: the load balancer publishes an address"));
    let listener = first_text(
        &elb_ok(
            router,
            "CreateListener",
            &[
                ("LoadBalancerArn", &balancer),
                ("Protocol", "HTTP"),
                ("Port", &PORT.to_string()),
                ("DefaultActions.member.1.Type", "forward"),
                ("DefaultActions.member.1.TargetGroupArn", &group),
            ],
            case,
        )
        .await,
        "ListenerArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the listener must be created"));
    (group, published, listener)
}

/// Register the revision a service runs: an `awsvpc`, Fargate-compatible revision whose one
/// container writes the documents the rows ask for and then runs that image's own server in the
/// foreground, which is what keeps the task up and what answers both the client and the checks.
///
/// `serves_health_path` decides whether it writes a document at the path the group's health check
/// asks for, which is what decides the VERDICT those checks reach about its registration — and
/// nothing about what it answers a client at the paths the rows ask for.
async fn register(router: &MultiServiceRouter, serves_health_path: bool, case: &str) -> String {
    let checked = match serves_health_path {
        true => format!("echo ok > {DOCUMENT_ROOT}{HEALTH_CHECK_PATH} && "),
        false => String::new(),
    };
    let program = format!(
        "mkdir -p {DOCUMENT_ROOT} && echo \"{ROOT_BODY}\" > {DOCUMENT_ROOT}/index.html && \
         echo \"{SECOND_BODY}\" > {DOCUMENT_ROOT}{SECOND_PATH} && \
         {checked}nginx -g 'daemon off;'",
    );
    let family = match serves_health_path {
        true => "albdialchecked",
        false => "albdialunchecked",
    };
    let registered = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "portMappings": [{ "containerPort": PORT }],
                "command": ["/bin/sh", "-c", program],
            }],
        }),
        case,
    )
    .await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the registration answers an ARN, got {registered}"))
        .to_string()
}

/// Create the Fargate service of `revision` behind `group`, asking for the one task the rows are
/// answered by.
async fn create_service(
    router: &MultiServiceRouter,
    network: &Network,
    service_name: &str,
    revision: &str,
    group: &str,
    case: &str,
) {
    ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnets[0]],
                    "securityGroups": [network.task_group],
                    // The task's own public address, which is what makes the internet gateway
                    // its subnet routes through a path to the image's registry.
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": PORT,
            }],
        }),
        case,
    )
    .await;
}

/// What `DescribeServices` reports for the service, for a failure message that says where the
/// service had got to.
async fn describe(router: &MultiServiceRouter, service_name: &str, case: &str) -> Value {
    ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await
}

/// One registration a group reports, as this suite judges it: the address it names, the state the
/// checks left it in, and the reason and description reported with that state.
///
/// The state, reason and description are read out of the health's OWN block, because the
/// administrative override reported beside it carries members of those names too.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Registration {
    id: String,
    state: String,
    reason: String,
    description: String,
}

/// Every registration one group reports, in the order the answer reports them.
async fn health(router: &MultiServiceRouter, group: &str, case: &str) -> Vec<Registration> {
    let body = elb_ok(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
        case,
    )
    .await;
    let states = health_texts(&body, "State");
    let reasons = health_texts(&body, "Reason");
    let descriptions = health_texts(&body, "Description");
    all_texts(&body, "Id")
        .into_iter()
        .enumerate()
        .map(|(at, id)| Registration {
            id,
            state: states.get(at).cloned().unwrap_or_default(),
            reason: reasons.get(at).cloned().unwrap_or_default(),
            description: descriptions.get(at).cloned().unwrap_or_default(),
        })
        .collect()
}

/// Look again at `group` until it reports exactly one registration in `state` — with `reason`
/// where one is named — and answer that registration as it was reported.
async fn reaching(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    service_name: Option<&str>,
    state: &str,
    reason: Option<&str>,
) -> Registration {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let reported = health(router, group, case).await;
        let settled = reported.len() == 1
            && reported[0].state == state
            && reason.is_none_or(|reason| reported[0].reason == reason);
        if settled {
            return reported[0].clone();
        }
        if Instant::now() >= deadline {
            let service = match service_name {
                Some(name) => describe(router, name, case).await,
                // A task the caller ran itself belongs to no service, so there is none to read:
                // what the group reports is the whole account of where the registration got to.
                None => Value::Null,
            };
            panic!(
                "case {case:?}: expected one registration reported {state} {reason:?}, got \
                 {reported:?}; the service reports {service}"
            );
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Look again at `group` until it holds NO registration the load balancer may send a request to:
/// every registration it still reports is one that is leaving the group (`draining`) or one it no
/// longer holds at all (`unused`), which is the condition the load balancer's own `503` names.
async fn emptied(router: &MultiServiceRouter, case: &str, group: &str, service_name: &str) {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let reported = health(router, group, case).await;
        let receives = reported
            .iter()
            .any(|held| held.state != DRAINING && held.state != UNUSED);
        if !receives {
            return;
        }
        if Instant::now() >= deadline {
            let service = describe(router, service_name, case).await;
            panic!(
                "case {case:?}: expected the group to hold no target that receives requests, got \
                 {reported:?}; the service reports {service}"
            );
        }
        tokio::time::sleep(POLL).await;
    }
}

/// One answer read off a connection to the published address: the status line's code and the
/// whole answer as it came off the wire.
///
/// `pub(crate)` for the reason [`dialled`] is.
pub(crate) struct Answered {
    pub(crate) status: u16,
    pub(crate) raw: String,
}

impl Answered {
    /// One response header, lower-cased as HTTP names compare — `None` for an answer carrying
    /// none under that name.
    fn header(&self, name: &str) -> Option<String> {
        let head = self.raw.split("\r\n\r\n").next().unwrap_or(&self.raw);
        head.lines().skip(1).find_map(|line| {
            let (field, value) = line.split_once(':')?;
            field
                .trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_string())
        })
    }
}

/// Dial the socket the authority `published` names and exchange one request for `request_target`,
/// stating the published value as the request's `Host` and carrying no AWS credential, exactly as
/// a client handed `DNSName` sends it.
///
/// The authority is held to being one a client outside this process reaches before anything is
/// dialled ([`::service_common::data_plane_addressing::authority_names_a_bound_socket`], the
/// tree's one reading of that question): a value naming a host only this emulator's own resolvers
/// answer leads such a client nowhere, so it fails here rather than later. Its PORT is read
/// through the same module ([`::service_common::data_plane_addressing::addressed_port`]), and the
/// connection is opened on the loopback interface the core binds its listeners on — the one
/// interface a test in this process shares with them.
///
/// `pub(crate)`: the sibling suite that asks whether a service behind a load balancer is still
/// SERVING across a refused update asks it the way a client does, by dialling the published
/// address — and a second copy of this exchange is how the two would come to call different
/// answers an answer.
pub(crate) async fn dialled(case: &str, published: &str, request_target: &str) -> Answered {
    assert!(
        ::service_common::data_plane_addressing::authority_names_a_bound_socket(published),
        "case {case:?}: expected an authority a client reaches without resolving a name of this \
         emulator's own, got {published:?}"
    );
    let port = ::service_common::data_plane_addressing::addressed_port(Some(published))
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the published address {published:?} carries no port to dial")
        });
    let request =
        format!("GET {request_target} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n\r\n");
    let mut stream = tokio::time::timeout(
        EXCHANGE_BUDGET,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    .unwrap_or_else(|_| panic!("case {case:?}: {published} did not accept a connection"))
    .unwrap_or_else(|error| {
        panic!("case {case:?}: {published} could not be dialled as it stands: {error}")
    });
    stream
        .write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not sent: {error}"));
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_BUDGET, stream.read_to_end(&mut answer))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: {published} did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    let raw = String::from_utf8_lossy(&answer).to_string();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: no status line in {raw:?}"));
    Answered { status, raw }
}

/// Dial the published value and assert the answer is the LOAD BALANCER's OWN: its no-target
/// status, the `server` header a load balancer names itself in, and none of the bytes any target
/// of this suite serves.
///
/// The one reading of "the load balancer answered this, not a target" in this suite, so no case
/// can judge that differently from another.
async fn answered_by_the_load_balancer(case: &str, published: &str) {
    let answered = dialled(case, published, "/").await;
    assert_eq!(
        answered.status, NO_TARGET_STATUS,
        "case {case:?}: expected the load balancer's own HTTP {NO_TARGET_STATUS}, got {} in {:?}",
        answered.status, answered.raw
    );
    let served = answered.header(SERVER_HEADER);
    assert_eq!(
        served.as_deref(),
        Some(LOAD_BALANCER_SERVER),
        "case {case:?}: expected the load balancer's own {SERVER_HEADER} header, got {served:?} \
         in {:?}",
        answered.raw
    );
    for body in [ROOT_BODY, SECOND_BODY] {
        assert!(
            !answered.raw.contains(body),
            "case {case:?}: an answer the load balancer generated carries none of the target's \
             bytes, {body:?} was in {:?}",
            answered.raw
        );
    }
}

/// Dial the published value for EVERY row and assert each answer is the one the TASK at `address`
/// produced: its own status for the request target the row asked for, carrying the document that
/// container wrote where the row names one, and never a status the load balancer generates for a
/// forward it could not make.
async fn answered_by_the_target(published: &str, address: &str) {
    for row in ROWS {
        let answered = dialled(row.case, published, row.request_target).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected HTTP {} from {published} for {}, got {} in {:?}",
            row.case, row.status, row.request_target, answered.status, answered.raw
        );
        if let Some(body) = row.body {
            assert!(
                answered.raw.contains(body),
                "case {:?}: expected the document the container at {address} wrote ({body:?}), \
                 got {:?}",
                row.case,
                answered.raw
            );
        }
        // An answer the TARGET produced is not one the load balancer generated: its own
        // no-target status here would be the load balancer answering instead of the task this
        // service registered.
        assert_ne!(
            answered.status, NO_TARGET_STATUS,
            "case {:?}: the load balancer must forward to the registered target, it answered \
             its own {NO_TARGET_STATUS} in {:?}",
            row.case, answered.raw
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: the value an ALB in front of an ECS service publishes is dialled as it stands by a client
// outside this process; the task this service registered answers what that client asked for, and
// the load balancer itself answers its own 503 once the group holds no target to send it to.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_is_dialled_as_it_stands_and_answers_from_the_registered_task() {
    let router = emulator();
    let case = "an ALB forwarding to the ip target of one awsvpc Fargate task";
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case, "albdial").await;
    let (group, published, _listener) = front_door(&router, &network, "albdial", case).await;
    let service_name = "albdialsvc";
    let revision = register(&router, true, case).await;
    create_service(&router, &network, service_name, &revision, &group, case).await;

    // The registration the service owes, with the verdict that lets the load balancer send it
    // requests: polled for, never slept for.
    let healthy = reaching(&router, case, &group, Some(service_name), HEALTHY, None).await;

    // Every row dials the published value itself and is answered by the TASK at that address.
    answered_by_the_target(&published, &healthy.id).await;

    // The other end of the rule: with the service asked for no tasks at all, the group holds no
    // target the load balancer may send a request to, and the SAME dial is answered by the load
    // balancer itself.
    let emptied_case = "the same address once the group holds no target to send a request to";
    ok(
        &router,
        "UpdateService",
        json!({ "cluster": CLUSTER, "service": service_name, "desiredCount": 0 }),
        emptied_case,
    )
    .await;
    emptied(&router, emptied_case, &group, service_name).await;

    answered_by_the_load_balancer(emptied_case, &published).await;
}

// ---------------------------------------------------------------------------
// RULE: a group whose ONLY registration the checks REJECTED still has a target to send the
// request to, so the published address goes on answering with that target's own bytes — the
// fail-open the target-group health-check documentation states; the verdict follows the ANSWER
// the target gives the group's `HealthCheckPath`, so pointing the check back at a path the
// container serves returns the registration to `healthy`; and only a group with no target to send
// the request to earns the load balancer's own 503.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_fails_open_to_the_only_target_the_checks_rejected() {
    let router = emulator();
    let case = "an ALB whose only ip target answers nothing at the path its group checks";
    create_cluster(&router, CLUSTER, case).await;
    let network = network(&router, case, "albfailopen").await;
    let (group, published, _listener) = front_door(&router, &network, "albfailopen", case).await;
    let service_name = "albfailopensvc";
    // The same container, writing the documents the rows ask for and NOTHING at the path the
    // group's health check asks for — so its registration earns the verdict those checks reach
    // about a target that answered with a status the group's `Matcher` does not accept.
    let revision = register(&router, false, case).await;
    create_service(&router, &network, service_name, &revision, &group, case).await;
    let rejected = reaching(
        &router,
        case,
        &group,
        Some(service_name),
        UNHEALTHY,
        Some(RESPONSE_CODE_MISMATCH),
    )
    .await;
    // The checks were ANSWERED, and the verdict is described by the status they got back — the
    // one the container's own static server gives a path it holds no document at.
    assert_eq!(
        rejected.description,
        format!("Health checks failed with these codes: [{TARGET_NOT_FOUND_STATUS}]"),
        "case {case:?}: expected the reason to be described by the status the checks got back, \
         got {rejected:?}"
    );
    // And the registration names the task's own address inside the subnet it was placed in,
    // which is the address the forward below is answered from.
    let placed_in = VPC_CIDR.split('.').take(2).collect::<Vec<_>>().join(".");
    assert!(
        rejected.id.starts_with(&format!("{placed_in}.")),
        "case {case:?}: expected the registration to name the task's own address in {VPC_CIDR}, \
         got {rejected:?}"
    );

    // FAIL OPEN: with that verdict in, the client dialling the published address is still
    // answered by the task — a load balancer whose group holds no target it MAY send a request to
    // routes across the ones it holds rather than answering nothing.
    answered_by_the_target(&published, &rejected.id).await;

    // RESTORED: the check is pointed at a path the container DOES serve, so its checks pass and
    // the registration returns to `healthy`, which carries no reason and no description.
    let restored = "the health check pointed at a path the container serves";
    elb_ok(
        &router,
        "ModifyTargetGroup",
        &[("TargetGroupArn", group.as_str()), ("HealthCheckPath", "/")],
        restored,
    )
    .await;
    let healthy = reaching(&router, restored, &group, Some(service_name), HEALTHY, None).await;
    assert_eq!(
        (healthy.reason.as_str(), healthy.description.as_str()),
        ("", ""),
        "case {restored:?}: a healthy registration carries no reason and no description, got \
         {healthy:?}"
    );
    answered_by_the_target(&published, &healthy.id).await;

    // NO TARGET TO SEND IT TO: the one registration is deregistered, which stops it receiving new
    // requests while it drains out of the group — so the load balancer has no target for this
    // request and answers its own status, carrying no document of the target.
    let drained = "the only target deregistered";
    elb_ok(
        &router,
        "DeregisterTargets",
        &[
            ("TargetGroupArn", group.as_str()),
            ("Targets.member.1.Id", healthy.id.as_str()),
            ("Targets.member.1.Port", &PORT.to_string()),
        ],
        drained,
    )
    .await;
    emptied(&router, drained, &group, service_name).await;
    answered_by_the_load_balancer(drained, &published).await;
}

/// `Task$lastStatus` of a task that is running, which is what a task holding a foreground server
/// reports for as long as that program holds.
const RUNNING: &str = "RUNNING";

/// The names the standalone task's own front door takes: its target group, its load balancer and
/// the second group of that load balancer which nothing is registered in.
const STANDALONE_LABEL: &str = "albdialrun";
const STANDALONE_EMPTY_LABEL: &str = "albdialrunempty";

/// Place a STANDALONE task of `revision` — one the caller ran itself, belonging to no service —
/// in the first subnet of `network`, and answer its ARN.
///
/// `assignPublicIp` is `ENABLED` because the image is held in a public registry: "if you don't
/// specify an IP address ... the task won't have access to the internet"
/// (`AwsVpcConfiguration$assignPublicIp`), and the fetch is what the launch waits for.
async fn run_task(
    router: &MultiServiceRouter,
    network: &Network,
    revision: &str,
    case: &str,
) -> String {
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": revision,
            "count": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [network.subnets[0]],
                    "securityGroups": [network.task_group],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        case,
    )
    .await;
    placed["tasks"][0]["taskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {placed}"))
        .to_string()
}

/// One task, as `DescribeTasks` reports it.
async fn describe_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    body["tasks"][0].clone()
}

/// The `privateIPv4Address` the elastic network interface attachment of `task` reports — the
/// address a client registers such a task at — and `None` while that interface is not in place.
fn task_address(task: &Value) -> Option<String> {
    task["attachments"]
        .as_array()?
        .iter()
        .flat_map(|attachment| attachment["details"].as_array().into_iter().flatten())
        .find(|detail| detail["name"].as_str() == Some("privateIPv4Address"))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
}

/// Look again at the task until it is `RUNNING` with the address of its own interface, and answer
/// that address: both are clock-owed, so this waits for the CONDITION rather than for a span.
async fn running_address(router: &MultiServiceRouter, task_arn: &str, case: &str) -> String {
    let deadline = Instant::now() + AWSVPC_START + DEADLINE;
    loop {
        let task = describe_task(router, task_arn, case).await;
        if task["lastStatus"].as_str() == Some(RUNNING) {
            if let Some(address) = task_address(&task) {
                return address;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task {RUNNING} with the address of its own interface, \
             last read was {task}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Assert the task is STILL running and still carries no stop: whatever the load balancer answers
/// a client, the task the client placed is its own resource.
async fn still_running(router: &MultiServiceRouter, task_arn: &str, case: &str) {
    let task = describe_task(router, task_arn, case).await;
    assert_eq!(
        task["lastStatus"].as_str(),
        Some(RUNNING),
        "case {case:?}: expected the task to be {RUNNING} still, got {task}"
    );
    assert!(
        task["stopCode"].is_null(),
        "case {case:?}: expected no stopCode on a task whose server is still holding, got {task}"
    );
}

/// Register `address` on the checked port as a target of `group`, the way a client registers a
/// task it ran itself: "if the target type is ip, specify an IP address" (`TargetDescription$Id`).
async fn register_targets(router: &MultiServiceRouter, group: &str, address: &str, case: &str) {
    elb_ok(
        router,
        "RegisterTargets",
        &[
            ("TargetGroupArn", group),
            ("Targets.member.1.Id", address),
            ("Targets.member.1.Port", &PORT.to_string()),
        ],
        case,
    )
    .await;
}

/// A second `ip` target group of the same VPC, which nothing is ever registered in.
async fn empty_target_group(
    router: &MultiServiceRouter,
    network: &Network,
    label: &str,
    case: &str,
) -> String {
    first_text(
        &elb_ok(
            router,
            "CreateTargetGroup",
            &[
                ("Name", label),
                ("Protocol", "HTTP"),
                ("Port", &PORT.to_string()),
                ("TargetType", "ip"),
                ("VpcId", &network.vpc),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", "/"),
            ],
            case,
        )
        .await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {case:?}: the second target group must be created"))
}

/// Point `listener`'s default action at `group` — "the actions for the default rule"
/// (`ModifyListener$DefaultActions`), which is what decides WHICH target group a request is
/// forwarded to.
async fn forwards_to(router: &MultiServiceRouter, listener: &str, group: &str, case: &str) {
    elb_ok(
        router,
        "ModifyListener",
        &[
            ("ListenerArn", listener),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", group),
        ],
        case,
    )
    .await;
}

// ---------------------------------------------------------------------------
// RULE: which of the two answers a listener gives follows the TARGET GROUP its action names at
// the moment of the request and the health the checks decided about that group's registrations —
// not the task behind them: a group whose only registration the checks REJECTED still has a target
// to send the request to, so the published address answers with that target's own bytes, while a
// listener pointed at a group holding NO registration earns the load balancer's own 503 — and the
// task goes on RUNNING and serving across both. It holds for a task the CLIENT ran itself
// (`RunTask`, belonging to no service) and registered by the address of its own interface, placed
// in the account's own DEFAULT network, which the caller creates nothing in.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_standalone_tasks_rejected_registration_is_failed_open_to_and_an_empty_group_is_not() {
    let router = emulator();
    let case = "a standalone awsvpc task registered as the only ip target of its group";
    create_cluster(&router, CLUSTER, case).await;

    // The account's OWN default VPC and two of its default subnets — created by nothing here, as
    // a caller that built no network of its own places into — with the two security groups whose
    // inbound rule admits the load balancer's checks on the checked port.
    let (vpc, subnets) = default_network(&router, case).await;
    let (load_balancer_group, task_group) =
        paired_security_groups(&router, &vpc, STANDALONE_LABEL, case).await;
    let network = Network {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    };
    let (serving, published, listener) =
        front_door(&router, &network, STANDALONE_LABEL, case).await;

    // The same container as the rows above, writing the documents they ask for and NOTHING at the
    // path the group's health check asks for.
    let revision = register(&router, false, case).await;
    let task_arn = run_task(&router, &network, &revision, case).await;
    let address = running_address(&router, &task_arn, case).await;

    // The client registers the task itself: nothing else holds that address for it.
    register_targets(&router, &serving, &address, case).await;
    let rejected = reaching(
        &router,
        case,
        &serving,
        None,
        UNHEALTHY,
        Some(RESPONSE_CODE_MISMATCH),
    )
    .await;
    assert_eq!(
        (rejected.id.as_str(), rejected.description.as_str()),
        (
            address.as_str(),
            format!("Health checks failed with these codes: [{TARGET_NOT_FOUND_STATUS}]").as_str()
        ),
        "case {case:?}: the registration must name the task's own address and be described by the \
         status the checks got back, got {rejected:?}"
    );

    // FAIL OPEN: the group holds no target the load balancer MAY send a request to, so it routes
    // across the one it holds — every row answered by the task itself — while that registration
    // goes on reporting the verdict the checks reached, and the task goes on running.
    answered_by_the_target(&published, &rejected.id).await;
    let still = health(&router, &serving, case).await;
    assert!(
        still.len() == 1 && still[0].state == UNHEALTHY && still[0].reason == RESPONSE_CODE_MISMATCH,
        "case {case:?}: the fail-open answers must not change what the checks found, got {still:?}"
    );
    still_running(&router, &task_arn, case).await;

    // NO TARGET TO SEND IT TO: the listener is pointed at a second group of the same load
    // balancer, which holds no registration at all — so the SAME dial is answered by the load
    // balancer itself, carrying none of the target's bytes, while the task it stopped forwarding
    // to is untouched: the 503 is the routing decision, not a task that went away.
    let empty = "the listener pointed at a group holding no registration";
    let unused = empty_target_group(&router, &network, STANDALONE_EMPTY_LABEL, empty).await;
    forwards_to(&router, &listener, &unused, empty).await;
    assert!(
        health(&router, &unused, empty).await.is_empty(),
        "case {empty:?}: the group this listener now names holds no registration"
    );
    answered_by_the_load_balancer(empty, &published).await;
    still_running(&router, &task_arn, empty).await;

    // RESTORED: the listener is pointed back at the group holding the task and that group's check
    // at a path the container serves, so its checks pass, the registration returns to `healthy`
    // with no reason at all, and the answers are the container's own again.
    let restored = "the listener back on the group whose check the container answers";
    forwards_to(&router, &listener, &serving, restored).await;
    elb_ok(
        &router,
        "ModifyTargetGroup",
        &[
            ("TargetGroupArn", serving.as_str()),
            ("HealthCheckPath", "/"),
        ],
        restored,
    )
    .await;
    let healthy = reaching(&router, restored, &serving, None, HEALTHY, None).await;
    assert_eq!(
        (healthy.reason.as_str(), healthy.description.as_str()),
        ("", ""),
        "case {restored:?}: a healthy registration carries no reason and no description, got \
         {healthy:?}"
    );
    answered_by_the_target(&published, &healthy.id).await;
    still_running(&router, &task_arn, restored).await;
}
