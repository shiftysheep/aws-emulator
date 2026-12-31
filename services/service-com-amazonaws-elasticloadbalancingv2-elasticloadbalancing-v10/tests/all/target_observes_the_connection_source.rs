// SPDX-License-Identifier: CC0-1.0

//! WHICH address a registered target OBSERVES the connection a load balancer opens to it coming
//! from.
//!
//! RULE under test: **a load balancer does not hand a target the client's own connection — it
//! opens one of its own — and the address the target observes that connection coming from is the
//! CLIENT's own address where the target group preserves the client IP, and the address of the
//! load balancer's own NODE in the target's subnet where it does not.** Which groups preserve it
//! is the family's: an Application Load Balancer terminates the client's connection and opens its
//! own, so its targets never observe the client (which is why `X-Forwarded-For` exists), while a
//! Network Load Balancer's targets observe whichever `preserve_client_ip.enabled` names —
//! "indicates whether client IP preservation is enabled", whose own catalog entry states the value
//! a group that never set it carries ("the default is disabled if the target group type is IP
//! address and the target group protocol is TCP or TLS. Otherwise, the default is enabled").
//!
//! Why it matters: a workload behind a load balancer reads the source of each connection off that
//! connection — to answer by source, to log it, to rate-limit it — so a target that is told every
//! connection came from the same loopback address cannot tell a client apart from the load
//! balancer, and the whole preserve-client-IP setting is unobservable.
//!
//! The rows span what the rule generalises over: the FAMILY of load balancer (Network,
//! Application), and, for a Network Load Balancer, how the attribute's value was reached (left at
//! the default its catalog entry gives an `ip`/TCP group, set to `false` outright, set to `true`
//! outright). Each row reads the observed address where the workload reads it — the server behind
//! the registration answers with the address the connection it was reached by came from — over a
//! connection really opened to the address the load balancer published, from an address the client
//! STATES.
//!
//! Nothing is staged in this service's store: the VPC, its two subnets, the security group and the
//! interface holding the workload's address are written through Amazon EC2's own API, and the load
//! balancers, their listeners, their target groups and the registrations through this service's
//! own operations. The one test double is the workload's SERVER, published in the register a
//! service that starts a workload records its servers in
//! (`service_common::served_http_addresses`) — the very seam a `forward` to an `ip` target reads.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use base64::Engine as _;
use service_common::served_http_addresses::{AddressAnswer, ServedAddresses, ServesHttp};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::alb_data_plane::settle;
use crate::alb_https_listener_tls::published_port;
use crate::provisioning_loop::{action, call, first_text, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// The network every row runs in: one VPC and two subnets of it in different zones, which is what
/// a load balancer of either family is placed across. The workload sits in the SECOND one, so the
/// node whose address the rule names is not simply the first interface the load balancer holds.
const VPC_CIDR: &str = "10.90.0.0/16";
const FIRST_SUBNET: (&str, &str) = ("10.90.1.0/24", "us-west-2a");
const WORKLOAD_SUBNET: (&str, &str) = ("10.90.2.0/24", "us-west-2b");

/// The address the workload holds, inside [`WORKLOAD_SUBNET`], which is how every target group
/// below registers it.
const WORKLOAD_ADDRESS: &str = "10.90.2.50";

/// The port every target group receives traffic on, which is the port the workload's server is
/// published at and the port every listener takes connections on.
const TRAFFIC_PORT: i32 = 80;

/// The address the client STATES it opens its connection from — a documentation address
/// (RFC 5737), so it can be no address of this host and no address of the emulated network.
const CLIENT_ADDRESS: &str = "198.51.100.7";
const CLIENT_PORT: u16 = 54_321;

/// The path every row asks for. The workload's server answers every path the same way; the path
/// is here so the request is a request rather than a probe of the root.
const ASKED_PATH: &str = "/whoami";

/// What the workload's server answers with for a request whose source the caller could name
/// nothing for — which is what a reader of a row's body must never see.
const NO_SOURCE_STATED: &str = "no-source-stated";

/// How long one exchange on a connection opened in this process is given. Generous on purpose:
/// every hop is in this process, so a loaded host decides no verdict.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(30);

/// The SERVER the workload behind the registration is listening with: it answers every request
/// with the address the connection it was reached by came from, which is exactly what a program
/// reading `client_address` off its own connection answers.
#[derive(Debug)]
struct ReportsItsClient;

impl ServesHttp for ReportsItsClient {
    /// A caller that names no source at all: the body says so, so a row that reads it knows the
    /// source never reached the workload rather than reading a plausible address.
    fn serve(&self, _method: &str, _path: &str) -> Option<AddressAnswer> {
        Some(answered(NO_SOURCE_STATED))
    }

    /// The address the connection came from, as the workload's own server reads it.
    fn serve_from(&self, method: &str, path: &str, from: Option<&str>) -> Option<AddressAnswer> {
        match from {
            Some(from) => Some(answered(from)),
            None => self.serve(method, path),
        }
    }
}

/// One answer of that server: `text` as a plain-text document.
fn answered(text: &str) -> AddressAnswer {
    AddressAnswer {
        status: 200,
        content_type: Some("text/plain".to_string()),
        body: text.as_bytes().to_vec(),
    }
}

/// The account's network, as the two services read it.
struct Network {
    vpc: String,
    /// Both subnets, in the order a load balancer is placed across them.
    subnets: Vec<String>,
    /// The subnet the workload sits in, which is [`Network::subnets`]'s second entry.
    workload_subnet: String,
    /// The group the load balancers are associated with and the group governing the workload's
    /// interface: one group with one inbound rule admitting the traffic port, which is the
    /// recorded shape.
    group: String,
}

/// Write that network through Amazon EC2's own API, and the interface holding the workload's
/// address with it.
async fn seed_network(router: &MultiServiceRouter) -> Network {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in [FIRST_SUBNET, WORKLOAD_SUBNET] {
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
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", "source-address-group"),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    let group = reported("setup", &created, "groupId");
    ec2_ok(
        router,
        "setup",
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &group),
            p("IpPermissions.1.IpProtocol", "tcp"),
            p("IpPermissions.1.FromPort", &TRAFFIC_PORT.to_string()),
            p("IpPermissions.1.ToPort", &TRAFFIC_PORT.to_string()),
            p("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
        ],
    )
    .await;
    let workload_subnet = subnets[1].clone();
    ec2_ok(
        router,
        "setup",
        "CreateNetworkInterface",
        &[
            p("SubnetId", &workload_subnet),
            p("PrivateIpAddress", WORKLOAD_ADDRESS),
            p("SecurityGroupId.1", &group),
            p("Description", "the workload of this suite"),
        ],
    )
    .await;
    Network {
        vpc,
        subnets,
        workload_subnet,
        group,
    }
}

/// Every private address an interface in `subnet` holds, as Amazon EC2 reports them.
async fn addresses_in(router: &MultiServiceRouter, subnet: &str) -> BTreeSet<String> {
    let described = ec2_ok(
        router,
        "setup",
        "DescribeNetworkInterfaces",
        &[
            p("Filter.1.Name", "subnet-id"),
            p("Filter.1.Value.1", subnet),
        ],
    )
    .await;
    element_values(&described, "privateIpAddress")
}

/// Every value of the element `tag` in `body`, deduplicated — the same address is reported both on
/// an interface and inside the set of addresses it holds.
fn element_values(body: &str, tag: &str) -> BTreeSet<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut found = BTreeSet::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        rest = &rest[start + open.len()..];
        let Some(end) = rest.find(&close) else {
            break;
        };
        found.insert(rest[..end].to_string());
        rest = &rest[end + close.len()..];
    }
    found
}

/// Create a load balancer of `family` across both subnets and answer `(ARN, published address)`.
async fn load_balancer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    family: &str,
    network: &Network,
) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", family));
    form.push(p("Scheme", "internal"));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("SecurityGroups.member.1", &network.group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body));
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", reply.body));
    (arn, published)
}

/// Create an `ip` target group speaking `protocol`, register the workload's address with it, and
/// answer its ARN.
async fn target_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    protocol: &str,
    network: &Network,
) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", protocol));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", &network.vpc));
    // The cadence is the default pace of a health check; what a row reads is the finding of the
    // ONE check the placement below makes due, so the schedule decides no verdict here. A
    // `HealthCheckIntervalSeconds` has to be greater than the timeout its family defaults to,
    // which is what this value leaves room for.
    form.push(p("HealthCheckIntervalSeconds", "30"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body));
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", &arn));
    form.push(p("Targets.member.1.Id", WORKLOAD_ADDRESS));
    form.push(p("Targets.member.1.Port", &TRAFFIC_PORT.to_string()));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
    arn
}

/// Set `preserve_client_ip.enabled` on the group `arn` names to `value`.
async fn preserve_client_ip(router: &MultiServiceRouter, case: &str, arn: &str, value: &str) {
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Attributes.member.1.Key", "preserve_client_ip.enabled"));
    form.push(p("Attributes.member.1.Value", value));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyTargetGroupAttributes, got {} body {}",
        reply.status, reply.body
    );
}

/// The value the group `arn` names reports for `preserve_client_ip.enabled`, or `None` for a group
/// whose family carries no such attribute at all.
async fn reported_preserve_client_ip(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Option<String> {
    let mut form = action("DescribeTargetGroupAttributes");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetGroupAttributes, got {} body {}",
        reply.status, reply.body
    );
    let members = crate::provisioning_loop::members(&reply.body, "Attributes");
    members
        .iter()
        .find(|member| first_text(member, "Key").as_deref() == Some("preserve_client_ip.enabled"))
        .and_then(|member| first_text(member, "Value"))
}

/// Create the listener of `arn` on the traffic port, speaking `protocol`, forwarding every
/// connection to the group `target_group` names.
async fn listener(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    protocol: &str,
    target_group: &str,
) {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", arn));
    form.push(p("Protocol", protocol));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", target_group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateListener, got {} body {}",
        reply.status, reply.body
    );
}

/// Open a connection to the address the control plane PUBLISHED, from the address
/// [`CLIENT_ADDRESS`] states, ask for `path` on it and answer the body the load balancer served.
async fn asked_from_the_client(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    published: &str,
    path: &str,
) -> String {
    let planes = service_common::dialable_data_planes::DialablePlanes::of(&**engine)
        .unwrap_or_else(|| panic!("case {case:?}: the engine must hold the register of planes"));
    let port = published_port(published);
    let dialed = planes
        .dialable("127.0.0.1", port)
        .unwrap_or_else(|| panic!("case {case:?}: nothing serves the published {published}"));
    let from = std::net::SocketAddr::new(
        CLIENT_ADDRESS
            .parse()
            .expect("the client address is an address"),
        CLIENT_PORT,
    );
    let mut conn = dialed
        .plane
        .dial(Some(from))
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the connection must open, got {error}"));
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n\r\n");
    conn.write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not sent: {error}"));
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_TIMEOUT, conn.read_to_end(&mut answer))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the load balancer did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    let raw = String::from_utf8_lossy(&answer).to_string();
    assert!(
        raw.starts_with("HTTP/1.1 200"),
        "case {case:?}: expected the workload's own 200, got {raw:?}"
    );
    let (_, body) = raw
        .split_once("\r\n\r\n")
        .unwrap_or_else(|| panic!("case {case:?}: the answer carries no body: {raw:?}"));
    body.trim().to_string()
}

/// Which address a row expects the workload to observe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Observes {
    /// The client's own address, which the client stated when it opened the connection.
    TheClient,
    /// The load balancer's own node in the target's subnet.
    TheNodeInTheTargetsSubnet,
}

/// One row: a load balancer of one family whose group reaches the attribute's value one way.
struct Row {
    case: &'static str,
    /// The names the row's load balancer and target group are created with.
    name: &'static str,
    /// `application` or `network`.
    family: &'static str,
    /// The protocol the group and the listener speak, which is what pairs with the family.
    protocol: &'static str,
    /// The value the row sets `preserve_client_ip.enabled` to, or `None` for a group left at the
    /// value its catalog entry gives it.
    sets: Option<&'static str>,
    /// What `DescribeTargetGroupAttributes` must then report for it — `None` for a family that
    /// carries no such attribute at all.
    reports: Option<&'static str>,
    /// Which address the workload must observe.
    observes: Observes,
}

/// The rows, in creation order.
const ROWS: [Row; 4] = [
    Row {
        case: "a network load balancer whose ip/TCP group is left at the value its catalog gives \
               it, which is not to preserve the client address",
        name: "srcaddr-nlb-default",
        family: "network",
        protocol: "TCP",
        sets: None,
        reports: Some("false"),
        observes: Observes::TheNodeInTheTargetsSubnet,
    },
    Row {
        case: "a network load balancer whose group is told not to preserve the client address",
        name: "srcaddr-nlb-off",
        family: "network",
        protocol: "TCP",
        sets: Some("false"),
        reports: Some("false"),
        observes: Observes::TheNodeInTheTargetsSubnet,
    },
    Row {
        case: "a network load balancer whose group is told to preserve the client address",
        name: "srcaddr-nlb-on",
        family: "network",
        protocol: "TCP",
        sets: Some("true"),
        reports: Some("true"),
        observes: Observes::TheClient,
    },
    Row {
        case: "an application load balancer, which terminates the client's connection and opens \
               its own",
        name: "srcaddr-alb",
        family: "application",
        protocol: "HTTP",
        sets: None,
        reports: None,
        observes: Observes::TheNodeInTheTargetsSubnet,
    },
];

/// RULE: the address a registered target observes the load balancer's connection coming from is
/// the client's own where the target group preserves the client IP, and the load balancer node's
/// own address in the target's subnet where it does not.
#[tokio::test]
async fn a_target_observes_the_address_its_target_group_says_the_connection_comes_from() {
    let (router, engine) = emulator_with_ec2_engine();
    let network = seed_network(&router).await;

    // The workload's own server, published where a service that starts a workload records one.
    // Held for the whole test: dropping the handle withdraws the server.
    let addresses = ServedAddresses::of(&*engine)
        .expect("the shared engine holds the register of served addresses");
    let _serving = addresses.publish(WORKLOAD_ADDRESS, TRAFFIC_PORT, Arc::new(ReportsItsClient));

    // Every load balancer is created before anything waits, so the span each owes its move to
    // `active` runs at the same time.
    let mut deployed: Vec<(String, String)> = Vec::new();
    for row in &ROWS {
        let group = target_group(&router, row.case, row.name, row.protocol, &network).await;
        if let Some(value) = row.sets {
            preserve_client_ip(&router, row.case, &group, value).await;
        }
        assert_eq!(
            reported_preserve_client_ip(&router, row.case, &group)
                .await
                .as_deref(),
            row.reports,
            "case {:?}: expected preserve_client_ip.enabled to read back as {:?}",
            row.case,
            row.reports
        );
        let (arn, published) =
            load_balancer(&router, row.case, row.name, row.family, &network).await;
        listener(&router, row.case, &arn, row.protocol, &group).await;
        deployed.push((arn, published));
    }
    // The clock-owed moves, placed rather than slept for: every load balancer is active and every
    // registration has been checked.
    let past = SystemTime::now() - Duration::from_secs(1);
    for (arn, _) in &deployed {
        settle(&engine, arn, past);
    }

    // The node addresses the load balancers hold in the target's own subnet, as Amazon EC2 reports
    // the interfaces of that subnet: every private address there but the workload's own.
    let in_the_subnet = addresses_in(&router, &network.workload_subnet).await;
    let nodes: BTreeSet<String> = in_the_subnet
        .iter()
        .filter(|address| address.as_str() != WORKLOAD_ADDRESS)
        .cloned()
        .collect();
    assert_eq!(
        nodes.len(),
        ROWS.len(),
        "the subnet must hold one node interface per load balancer beside the workload's own, \
         got {in_the_subnet:?}"
    );
    let other_subnet = addresses_in(&router, &network.subnets[0]).await;

    for (row, (_, published)) in ROWS.iter().zip(deployed.iter()) {
        let observed = asked_from_the_client(row.case, &engine, published, ASKED_PATH).await;
        assert_ne!(
            observed, NO_SOURCE_STATED,
            "case {:?}: the load balancer named no source for the connection it opened",
            row.case
        );
        match row.observes {
            Observes::TheClient => assert_eq!(
                observed, CLIENT_ADDRESS,
                "case {:?}: expected the workload to observe the client's own {CLIENT_ADDRESS}, \
                 got {observed:?}",
                row.case
            ),
            Observes::TheNodeInTheTargetsSubnet => {
                assert!(
                    nodes.contains(&observed),
                    "case {:?}: expected the workload to observe one of the node addresses of its \
                     own subnet {nodes:?}, got {observed:?}",
                    row.case
                );
                assert!(
                    !other_subnet.contains(&observed),
                    "case {:?}: expected a node of the target's own subnet, got {observed:?}, \
                     which the other subnet {other_subnet:?} holds",
                    row.case
                );
            }
        }
    }
}

/// An AMI id the launch below names; nothing here asserts anything about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The instance target's own address, inside [`WORKLOAD_SUBNET`] beside the published workload's.
const INSTANCE_ADDRESS: &str = "10.90.2.60";

/// Where the instance's own server writes the line it logs for each request it answers: the file
/// the command that started it redirected that server's own stream to.
const INSTANCE_REQUEST_LOG: &str = "/var/log/served.log";

/// The user data of that instance: it writes the document its server serves and starts the
/// interpreter's own HTTP server module over the directory holding it, with that server's own
/// stream redirected into [`INSTANCE_REQUEST_LOG`] — the shape a deployment that wants its web
/// server's request log kept has.
fn instance_user_data() -> String {
    format!(
        "#!/bin/bash\n\
         mkdir -p /srv/site\n\
         echo ok > /srv/site/index.html\n\
         echo ok > /srv/site/from-the-node\n\
         echo ok > /srv/site/from-the-client\n\
         python3 -m http.server {TRAFFIC_PORT} --directory /srv/site 2>> {INSTANCE_REQUEST_LOG}\n"
    )
}

/// How long the launch's move to `running` is looked for, and how often. Generous on purpose: the
/// deadline is only here so a failure is a failure rather than a hang.
const RUNNING_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// Look at the instance until Amazon EC2 reports it `running`, which is when its guest has come up
/// and run its user data.
async fn running(router: &MultiServiceRouter, case: &str, instance: &str) {
    let deadline = Instant::now() + RUNNING_DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            case,
            "DescribeInstances",
            &[p("InstanceId.1", instance)],
        )
        .await;
        let is_running = described.contains("<name>running</name>");
        if is_running || Instant::now() >= deadline {
            assert!(
                is_running,
                "case {case:?}: expected Amazon EC2 to report {instance} running, got {described}"
            );
            return;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Create an `instance` target group of `protocol`, register `instance` on the traffic port, and
/// answer its ARN.
async fn instance_target_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    network: &Network,
    instance: &str,
) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "TCP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", &network.vpc));
    form.push(p("HealthCheckIntervalSeconds", "30"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body));
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", &arn));
    form.push(p("Targets.member.1.Id", instance));
    form.push(p("Targets.member.1.Port", &TRAFFIC_PORT.to_string()));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
    arn
}

/// The lines the instance's own server has logged, read out of the machine's storage the way an
/// operator reads that file.
fn logged_lines(engine: &Arc<engine::InMemoryEngine>, instance: &str) -> Vec<String> {
    let state = ec2::service_state(&**engine).expect("the shared engine holds an EC2 inventory");
    let store = state.lock();
    store
        .read_in_instance_guest(instance, INSTANCE_REQUEST_LOG)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// One row of the instance-target leg: whether its group preserves the client address, the path it
/// asks for (which is what tells its line apart in the shared log), and the address the line must
/// name.
struct LoggedRow {
    case: &'static str,
    name: &'static str,
    preserves: &'static str,
    path: &'static str,
    observes: Observes,
}

/// The rows of that leg, in creation order.
const LOGGED_ROWS: [LoggedRow; 2] = [
    LoggedRow {
        case: "an instance target whose group is told not to preserve the client address",
        name: "srcaddr-inst-off",
        preserves: "false",
        path: "/from-the-node",
        observes: Observes::TheNodeInTheTargetsSubnet,
    },
    LoggedRow {
        case: "an instance target whose group preserves the client address",
        name: "srcaddr-inst-on",
        preserves: "true",
        path: "/from-the-client",
        observes: Observes::TheClient,
    },
];

/// RULE, read where a workload of this account records it: the server an instance target runs logs
/// a line for the request the load balancer forwarded to it, and that line names the address the
/// connection came from — the client's own where the target group preserves the client IP, and the
/// load balancer node's own address in the target's subnet where it does not.
#[tokio::test]
async fn an_instance_targets_own_server_logs_the_address_the_connection_came_from() {
    let (router, engine) = emulator_with_ec2_engine();
    let network = seed_network(&router).await;
    let launched = ec2_ok(
        &router,
        "setup",
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", &network.workload_subnet),
            p("SecurityGroupId.1", &network.group),
            p("PrivateIpAddress", INSTANCE_ADDRESS),
            p(
                "UserData",
                &base64::engine::general_purpose::STANDARD.encode(instance_user_data()),
            ),
        ],
    )
    .await;
    let instance = reported("setup", &launched, "instanceId");
    running(&router, "setup", &instance).await;

    let mut deployed: Vec<String> = Vec::new();
    for row in &LOGGED_ROWS {
        let group = instance_target_group(&router, row.case, row.name, &network, &instance).await;
        preserve_client_ip(&router, row.case, &group, row.preserves).await;
        let (arn, published) =
            load_balancer(&router, row.case, row.name, "network", &network).await;
        listener(&router, row.case, &arn, "TCP", &group).await;
        deployed.push(arn.clone());
        deployed.push(published);
    }
    let past = SystemTime::now() - Duration::from_secs(1);
    for arn in deployed.iter().step_by(2) {
        settle(&engine, arn, past);
    }

    // The node addresses the two load balancers hold in the target's own subnet: every private
    // address Amazon EC2 reports there but the instance's own.
    let in_the_subnet = addresses_in(&router, &network.workload_subnet).await;
    let nodes: BTreeSet<String> = in_the_subnet
        .iter()
        .filter(|address| {
            address.as_str() != INSTANCE_ADDRESS && address.as_str() != WORKLOAD_ADDRESS
        })
        .cloned()
        .collect();
    assert_eq!(
        nodes.len(),
        LOGGED_ROWS.len(),
        "the subnet must hold one node interface per load balancer beside the two workload \
         addresses, got {in_the_subnet:?}"
    );
    let other_subnet = addresses_in(&router, &network.subnets[0]).await;

    for (row, published) in LOGGED_ROWS.iter().zip(deployed.iter().skip(1).step_by(2)) {
        let answered = asked_from_the_client(row.case, &engine, published, row.path).await;
        assert_eq!(
            answered, "ok",
            "case {:?}: expected the instance's own document, got {answered:?}",
            row.case
        );
        let request_line = format!("\"GET {} HTTP/1.1\"", row.path);
        let logged: Vec<String> = logged_lines(&engine, &instance)
            .into_iter()
            .filter(|line| line.contains(&request_line))
            .collect();
        assert_eq!(
            logged.len(),
            1,
            "case {:?}: expected exactly one logged line for {request_line}, got {logged:?}",
            row.case
        );
        let source = logged[0]
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        match row.observes {
            Observes::TheClient => assert_eq!(
                source, CLIENT_ADDRESS,
                "case {:?}: expected the line to name the client's own {CLIENT_ADDRESS}, got {:?}",
                row.case, logged[0]
            ),
            Observes::TheNodeInTheTargetsSubnet => {
                assert!(
                    nodes.contains(&source),
                    "case {:?}: expected the line to name one of the node addresses of the \
                     target's own subnet {nodes:?}, got {:?}",
                    row.case,
                    logged[0]
                );
                assert!(
                    !other_subnet.contains(&source),
                    "case {:?}: expected a node of the target's own subnet, got {:?}, whose \
                     address the other subnet {other_subnet:?} holds",
                    row.case,
                    logged[0]
                );
            }
        }
    }
}
