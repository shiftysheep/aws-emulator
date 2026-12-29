// SPDX-License-Identifier: CC0-1.0

//! TCP between two machines in PEERED VPCs, observed from inside the machines themselves, on
//! the whole assembled emulator a client talks to.
//!
//! TWO rules about one pair of networks, each driven end to end:
//!
//! * a packet between two VPCs joined by an ACTIVE peering connection is carried only while
//!   EACH side's route table holds a route to the other's address range through that connection
//!   — "to send private IPv4 traffic from your instance to an instance in a peer VPC, you must
//!   add a route to the route table" (`CreateRoute`) — so a peer route present on one side only
//!   carries nothing in EITHER direction, while the peering connection itself stays `active`,
//!   and restoring the route brings traffic back both ways;
//! * a route whose target is a peering connection reports `Route$State` `active` exactly while
//!   that connection is `active` and `blackhole` while it is not — "the `blackhole` state
//!   indicates that the route's target isn't available" (`Route$State`) — and carries the
//!   packets it matches on exactly the same terms, so the acceptance alone and the deletion
//!   alone move the SAME, never-rewritten route and what it does with traffic.
//!
//! This suite drives the ASSEMBLED router — every service mounted on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour is derived across three of
//! those services: a client builds the two networks, the peering connection, the routes and the
//! two machines through Amazon EC2, the role each machine runs as through IAM, and then observes
//! the data plane from INSIDE each guest through Systems Manager's Run Command, which is what
//! delivers a program to a guest. Nothing reaches into a state struct: every fact is written and
//! read through the service that owns it, and each observation is what the machine's own `curl`
//! reported.
//!
//! Nothing here waits a fixed time: every span this suite crosses — the move to `running`, the
//! peering's move to `pending-acceptance`, then `active`, then `deleted`, the node's
//! registration and the invocation's move off `Pending` — is a stored due instant, so a case
//! LOOKS AGAIN until the condition holds or [`DEADLINE`] passes, and no assertion is made about
//! elapsed time.
//!
//! The first rule's rows span WHICH side's route is missing (neither, the requester's, the
//! accepter's) and, for each, the traffic in BOTH directions — so a rule about the pair of route
//! tables is shown not to be a rule about one of them. The second rule's rows span the three
//! states one connection goes through under a route nothing rewrites (waiting for its accepter,
//! accepted, deleted), each read on BOTH tables and probed in BOTH directions. Each table also
//! holds the DEFAULT route through its own internet gateway, which matches the peer's private
//! address as well: an internet-facing target delivers nothing to an address of a VPC's own
//! private space, so the rows observe what a route DELIVERS rather than which prefix matched.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, blocks_of, element, elements, form_encode, opt_element};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version a client sends in an awsQuery body.
const IAM_API_VERSION: &str = "2010-05-08";

/// The public Systems Manager parameter a client resolves the Amazon Linux 2023 image id
/// through, which is the image both machines are launched from.
const AL2023_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The AWS-managed policy a client attaches to an instance profile's role so the agent in the
/// guest registers the node and takes the commands sent to it.
const SSM_CORE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore";

/// The service principal a role has to admit for Amazon EC2 to act as it on an instance's
/// behalf.
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The document Run Command runs a shell script on a Linux node with.
const SHELL_DOCUMENT: &str = "AWS-RunShellScript";

/// The instance state a client's `instance_running` waiter waits for.
const RUNNING: &str = "running";

/// The `PingStatus` of a node whose agent is responding.
const ONLINE: &str = "Online";

/// The invocation status a script that ran to success reports.
const SUCCESS_STATUS: &str = "Success";

/// The statuses an invocation has reached its end in
/// (`smithy_query(query="shape",shape="CommandInvocationStatus")`).
const TERMINAL_STATUSES: &[&str] = &["Success", "Cancelled", "TimedOut", "Failed"];

/// The `VpcPeeringConnectionStateReason$Code` a peering request waits for its accepter in, and
/// the one it carries traffic in
/// (`smithy_query(query="shape",shape="VpcPeeringConnectionStateReasonCode")`).
const PEERING_PENDING_ACCEPTANCE: &str = "pending-acceptance";
const PEERING_ACTIVE: &str = "active";
/// ... and the one a deleted connection reports.
const PEERING_DELETED: &str = "deleted";

/// The `RouteState` members a route whose target is a peering connection is read back in
/// (`smithy_query(query="shape",shape="RouteState")`): `active` while that target is
/// available and `blackhole` while it is not.
const ROUTE_ACTIVE: &str = "active";
const ROUTE_BLACKHOLE: &str = "blackhole";

/// "The route was manually added to the route table" (`RouteOrigin`'s `CreateRoute` member),
/// which is what a route a client wrote reports for as long as nothing rewrites it.
const ROUTE_ORIGIN_CREATE: &str = "CreateRoute";

/// Where each machine's own server sends the line it logs for every request it ANSWERS, which
/// is the file a probe counts a machine's answered requests in.
const ACCESS_LOG: &str = "/var/log/served.log";

/// What such a line carries for every request the server answered, whatever else it reports:
/// the request line the server received.
const LOGGED_REQUEST: &str = "\"GET ";

/// The port each machine's own program serves on, and the document it serves.
const SERVED_PORT: &str = "8080";
const SERVED_PATH: &str = "nonce";

/// Where each machine's program writes the document it serves.
const DOCUMENT_ROOT: &str = "/srv/app";

/// The status the machine's transfer program exits with when it fetched what it was asked for,
/// and the one it exits with when nothing came back at all — "28  Operation timeout" (the curl
/// manual's exit codes), which is what a client observes for a packet the network dropped.
const FETCHED: i64 = 0;
const TIMED_OUT: i64 = 28;

/// How long a case is given for a condition another component's clock owes.
///
/// Generous on purpose: each span is a stored due instant and nothing sleeps for one, so a case
/// looks again until the condition holds. All this bound is for is that a move that never comes
/// fails instead of hanging; nothing asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(180);

/// How long one look-again cycle pauses before polling again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One side of the peering: the network a client built and the machine it put in it.
struct Side {
    /// How assertions name this side.
    name: &'static str,
    /// The route table the side's one subnet is associated with, which its peer route goes in.
    route_table: String,
    /// The address range of the VPC on the OTHER side, which the peer route of this side's
    /// table is written for.
    peer_cidr: &'static str,
    /// The machine of this side and the address its own interface answers at.
    instance: String,
    address: &'static str,
    /// The document this machine's own program wrote and serves, which is what a fetch of it
    /// from the other side has to answer with.
    nonce: String,
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request and where its Region comes from; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One answer, reduced to what a client branches on.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The body as the service wrote it, which is what an XML wire is read from.
    text: String,
    /// The same body parsed, for a JSON wire.
    body: Value,
}

/// One request this suite sends: where it goes, and what it carries.
struct Call<'a> {
    /// The signing name whose endpoint it is sent to, which is what routes it.
    signing_name: &'a str,
    content_type: &'a str,
    /// `x-amz-target`, for the RPC wires that carry the operation in a header.
    target: Option<String>,
    body: String,
}

/// One request at `call.signing_name`'s endpoint in [`REGION`].
fn send(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime, call: Call<'_>) -> Answer {
    let Call {
        signing_name,
        content_type,
        target,
        body,
    } = call;
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header("content-type", content_type);
    if let Some(target) = target {
        builder = builder.header("x-amz-target", target);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Answer { status, text, body }
}

/// A form body carrying `action`, `version` and the parameters as written.
fn form_body(action: &str, version: &str, parameters: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// One ec2Query action of Amazon EC2 that must be served, as its XML body.
fn ec2_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "ec2",
            content_type: "application/x-www-form-urlencoded",
            target: None,
            body: form_body(action, EC2_API_VERSION, parameters),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: Amazon EC2 {action} must be served, got {answer:?}"
    );
    answer.text
}

/// One awsQuery action of IAM that must be served.
fn iam_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "iam",
            content_type: "application/x-www-form-urlencoded",
            target: None,
            body: form_body(action, IAM_API_VERSION, parameters),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: IAM {action} must be served, got {answer:?}"
    );
}

/// One Systems Manager operation over its awsJson1_1 wire that must be served.
fn ssm_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "ssm",
            content_type: "application/x-amz-json-1.1",
            target: Some(format!("AmazonSSM.{operation}")),
            body: body.to_string(),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: Systems Manager {operation} must be served, got {answer:?}"
    );
    answer.body
}

/// A trust policy admitting `principal` and nothing else.
fn trust_policy(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// Build the instance profile both machines run as, the way a client builds one: the agent in
/// each guest registers its node and takes the commands sent to it.
fn create_profile(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    profile: &str,
    role: &str,
) {
    let trust = trust_policy(EC2_PRINCIPAL);
    iam_ok(
        router,
        runtime,
        profile,
        "CreateRole",
        &[("RoleName", role), ("AssumeRolePolicyDocument", &trust)],
    );
    iam_ok(
        router,
        runtime,
        profile,
        "AttachRolePolicy",
        &[("RoleName", role), ("PolicyArn", SSM_CORE_POLICY)],
    );
    iam_ok(
        router,
        runtime,
        profile,
        "CreateInstanceProfile",
        &[("InstanceProfileName", profile)],
    );
    iam_ok(
        router,
        runtime,
        profile,
        "AddRoleToInstanceProfile",
        &[("InstanceProfileName", profile), ("RoleName", role)],
    );
}

/// The image id the public Systems Manager parameter resolves to.
fn image_id(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> String {
    let answered = ssm_ok(
        router,
        runtime,
        "the image",
        "GetParameter",
        &json!({ "Name": AL2023_PARAMETER }),
    );
    answered["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("GetParameter must report an image id, got {answered}"))
        .to_string()
}

/// One VPC with one subnet and a route table that subnet is associated with, plus the security
/// group that admits the peer's traffic to the served port.
fn network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cidr: &str,
    subnet_cidr: &str,
    peer_cidr: &str,
) -> (String, String, String, String) {
    let created = ec2_ok(router, runtime, case, "CreateVpc", &[("CidrBlock", cidr)]);
    let vpc = element(&created, "vpcId");
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSubnet",
        &[
            ("VpcId", &vpc),
            ("CidrBlock", subnet_cidr),
            ("AvailabilityZone", &format!("{REGION}a")),
        ],
    );
    let subnet = element(&created, "subnetId");
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateRouteTable",
        &[("VpcId", &vpc)],
    );
    let route_table = element(&created, "routeTableId");
    ec2_ok(
        router,
        runtime,
        case,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table), ("SubnetId", &subnet)],
    );
    // The internet gateway and the DEFAULT route through it every such network is built with.
    // It matters to the rows below: `0.0.0.0/0` matches the peer's private address too, so a
    // row that takes the peer route off a table leaves a matching route behind — and an
    // internet-facing target delivers nothing to an address of a VPC's own private space, so
    // what the rows observe is delivery rather than a matching prefix.
    let created = ec2_ok(router, runtime, case, "CreateInternetGateway", &[]);
    let gateway = element(&created, "internetGatewayId");
    ec2_ok(
        router,
        runtime,
        case,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
    );
    ec2_ok(
        router,
        runtime,
        case,
        "CreateRoute",
        &[
            ("RouteTableId", &route_table),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway),
        ],
    );
    // The machines are reached on the served port from the peer's range alone, which is what a
    // client opens for peered traffic: "you must also ensure that the security groups ... allow
    // the traffic" (Amazon VPC peering guide).
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSecurityGroup",
        &[
            ("VpcId", &vpc),
            ("GroupName", &format!("{case}-peered")),
            ("GroupDescription", "admits the peer on the served port"),
        ],
    );
    let group = element(&created, "groupId");
    ec2_ok(
        router,
        runtime,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", SERVED_PORT),
            ("IpPermissions.1.ToPort", SERVED_PORT),
            ("IpPermissions.1.IpRanges.1.CidrIp", peer_cidr),
        ],
    );
    (vpc, subnet, route_table, group)
}

/// The program each machine's guest runs at boot: it writes the document this machine serves and
/// starts a server on the served port, which is what makes the machine observable from the other
/// side at all.
fn user_data(nonce: &str) -> String {
    format!(
        "#!/bin/bash\nmkdir -p {DOCUMENT_ROOT}\n\
         echo {nonce} > {DOCUMENT_ROOT}/{SERVED_PATH}\n\
         python3 -m http.server {SERVED_PORT} --directory {DOCUMENT_ROOT}\n"
    )
}

/// Where one machine is placed and what it runs: the fields of the one launch below, grouped so
/// a caller names each of them.
struct Placement<'a> {
    /// How assertions about this launch name it.
    case: &'a str,
    /// The image the machine is launched from.
    image: &'a str,
    /// The subnet it is placed in and the security group its interface carries.
    subnet: &'a str,
    group: &'a str,
    /// The address its own interface answers at.
    address: &'a str,
    /// The instance profile it runs as, and the program its guest runs at boot.
    profile: &'a str,
    program: &'a str,
}

/// Launch one machine as `placement` describes it, as the instance id Amazon EC2 answered with.
fn launch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    placement: Placement<'_>,
) -> String {
    let Placement {
        case,
        image,
        subnet,
        group,
        address,
        profile,
        program,
    } = placement;
    let encoded = aws_smithy_types::base64::encode(program);
    let launched = ec2_ok(
        router,
        runtime,
        case,
        "RunInstances",
        &[
            ("ImageId", image),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceType", "t3.micro"),
            ("SubnetId", subnet),
            ("SecurityGroupId.1", group),
            ("PrivateIpAddress", address),
            ("IamInstanceProfile.Name", profile),
            ("UserData", encoded.as_str()),
        ],
    );
    element(&launched, "instanceId")
}

/// Look again until Amazon EC2 reports `instance_id` running, and then until Systems Manager
/// reports it as a managed node whose agent is responding.
fn when_managed(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            runtime,
            case,
            "DescribeInstances",
            &[("InstanceId.1", instance_id)],
        );
        let state = block_of(&described, "instanceState").unwrap_or_default();
        if elements(state, "name").iter().any(|name| name == RUNNING) {
            break;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected Amazon EC2 to report {instance_id} {RUNNING}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "DescribeInstanceInformation",
            &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance_id] }] }),
        );
        let online = reported["InstanceInformationList"]
            .as_array()
            .is_some_and(|listed| {
                listed
                    .iter()
                    .any(|node| node["PingStatus"].as_str() == Some(ONLINE))
            });
        if online {
            break;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to become a managed node reporting {ONLINE}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Send `commands` to the guest of `instance_id` as one shell script and look again until the
/// invocation has reached a terminal status, answering the whole `GetCommandInvocation` report.
fn ran_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    commands: &[String],
) -> Value {
    let sent = ssm_ok(
        router,
        runtime,
        case,
        "SendCommand",
        &json!({
            "DocumentName": SHELL_DOCUMENT,
            "InstanceIds": [instance_id],
            "Parameters": { "commands": commands },
        }),
    );
    let command_id = sent["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: SendCommand must mint a command id, got {sent}"))
        .to_string();
    let until = Instant::now() + DEADLINE;
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "GetCommandInvocation",
            &json!({ "CommandId": command_id, "InstanceId": instance_id }),
        );
        if reported["Status"]
            .as_str()
            .is_some_and(|status| TERMINAL_STATUSES.contains(&status))
        {
            return reported;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the invocation of {command_id} to reach a terminal status, \
             last read {reported}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// What one fetch a machine's own program made came to: the status its transfer program exited
/// with and the document it got back.
#[derive(Debug)]
struct Fetch {
    status: i64,
    document: String,
}

/// Fetch `http://<host>:<served port>/<served path>` from inside the guest of `instance_id`, the
/// way a probe shipped to a machine does, and report what the machine's own client answered.
fn fetched_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    host: &str,
) -> Fetch {
    let script: Vec<String> = vec![
        "set +e".to_string(),
        format!("BODY=$(curl -s http://{host}:{SERVED_PORT}/{SERVED_PATH})"),
        "echo RC:$?".to_string(),
        "echo BODY:$BODY".to_string(),
    ];
    let report = ran_in_guest(router, runtime, case, instance_id, &script);
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the probe script itself must run to success, got {report}"
    );
    let output = report["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let status = output
        .lines()
        .find_map(|line| line.strip_prefix("RC:"))
        .and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the probe must report the client's exit status, got {output:?}")
        });
    let document = output
        .lines()
        .find_map(|line| line.strip_prefix("BODY:"))
        .unwrap_or_default()
        .trim()
        .to_string();
    Fetch { status, document }
}

/// The `VpcPeeringConnectionStateReason$Code` Amazon EC2 reports for `connection` right now.
fn peering_state(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    connection: &str,
) -> String {
    let described = ec2_ok(
        router,
        runtime,
        case,
        "DescribeVpcPeeringConnections",
        &[("VpcPeeringConnectionId.1", connection)],
    );
    elements(&described, "code").first().cloned().unwrap_or_default()
}

/// Look again until Amazon EC2 reports `connection` in `wanted`.
fn peering_reaches(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    connection: &str,
    wanted: &str,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        let code = peering_state(router, runtime, case, connection);
        if code == wanted {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the peering {connection} to reach {wanted}, last read \
             {code:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Write the peer route of `side` into its own route table: the route a client adds to send
/// private traffic to the peer VPC through the peering connection.
fn add_peer_route(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    side: &Side,
    connection: &str,
) {
    ec2_ok(
        router,
        runtime,
        case,
        "CreateRoute",
        &[
            ("RouteTableId", &side.route_table),
            ("DestinationCidrBlock", side.peer_cidr),
            ("VpcPeeringConnectionId", connection),
        ],
    );
}

/// Take it off again, which is the one change each row of the table below makes.
fn delete_peer_route(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    side: &Side,
) {
    ec2_ok(
        router,
        runtime,
        case,
        "DeleteRoute",
        &[
            ("RouteTableId", &side.route_table),
            ("DestinationCidrBlock", side.peer_cidr),
        ],
    );
}

/// RULE: a peer route on BOTH route tables is what carries traffic between two peered VPCs —
/// with both present each machine fetches the other's own document, and with either one missing
/// nothing comes back in EITHER direction while the peering connection stays `active`.
#[test]
fn a_peer_route_is_needed_on_both_sides_for_traffic_either_way() {
    std::thread::Builder::new()
        .name("dpeer-both-sides".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");
            let case = "peered machines";

            create_profile(&router, &runtime, "dpeer-node", "dpeer-node-role");
            let image = image_id(&router, &runtime);

            let (left_vpc, left_subnet, left_table, left_group) = network(
                &router,
                &runtime,
                "left",
                "10.61.0.0/16",
                "10.61.1.0/24",
                "10.62.0.0/16",
            );
            let (right_vpc, right_subnet, right_table, right_group) = network(
                &router,
                &runtime,
                "right",
                "10.62.0.0/16",
                "10.62.1.0/24",
                "10.61.0.0/16",
            );

            // The peering connection itself: a request the accepter's owner answers, which is
            // what joins the two networks.
            let created = ec2_ok(
                &router,
                &runtime,
                case,
                "CreateVpcPeeringConnection",
                &[("VpcId", &left_vpc), ("PeerVpcId", &right_vpc)],
            );
            let connection = element(&created, "vpcPeeringConnectionId");
            peering_reaches(
                &router,
                &runtime,
                case,
                &connection,
                PEERING_PENDING_ACCEPTANCE,
            );
            ec2_ok(
                &router,
                &runtime,
                case,
                "AcceptVpcPeeringConnection",
                &[("VpcPeeringConnectionId", &connection)],
            );
            peering_reaches(&router, &runtime, case, &connection, PEERING_ACTIVE);

            let left_nonce = "left-nonce-6101".to_string();
            let right_nonce = "right-nonce-6201".to_string();
            let left_instance = launch(
                &router,
                &runtime,
                Placement {
                    case: "left",
                    image: &image,
                    subnet: &left_subnet,
                    group: &left_group,
                    address: "10.61.1.10",
                    profile: "dpeer-node",
                    program: &user_data(&left_nonce),
                },
            );
            let right_instance = launch(
                &router,
                &runtime,
                Placement {
                    case: "right",
                    image: &image,
                    subnet: &right_subnet,
                    group: &right_group,
                    address: "10.62.1.10",
                    profile: "dpeer-node",
                    program: &user_data(&right_nonce),
                },
            );
            let left = Side {
                name: "left",
                route_table: left_table,
                peer_cidr: "10.62.0.0/16",
                instance: left_instance,
                address: "10.61.1.10",
                nonce: left_nonce,
            };
            let right = Side {
                name: "right",
                route_table: right_table,
                peer_cidr: "10.61.0.0/16",
                instance: right_instance,
                address: "10.62.1.10",
                nonce: right_nonce,
            };
            // Both machines come up on their own clock, so each is waited for after both were
            // launched rather than one after the other.
            when_managed(&router, &runtime, left.name, &left.instance);
            when_managed(&router, &runtime, right.name, &right.instance);

            // The barrier every leg below depends on: each machine's own program started its
            // server, which a fetch over its own loopback interface is what shows.
            for side in [&left, &right] {
                let own = fetched_in_guest(
                    &router,
                    &runtime,
                    side.name,
                    &side.instance,
                    "127.0.0.1",
                );
                assert_eq!(
                    own.status, FETCHED,
                    "case {:?}: the machine must answer its own listener, got {own:?}",
                    side.name
                );
                assert_eq!(
                    own.document, side.nonce,
                    "case {:?}: the machine must serve the document its own program wrote, got \
                     {own:?}",
                    side.name
                );
            }

            add_peer_route(&router, &runtime, case, &left, &connection);
            add_peer_route(&router, &runtime, case, &right, &connection);

            // The rows: which side's peer route is missing. Each row is observed in BOTH
            // directions, because the rule is about the PAIR of route tables.
            let rows: [(&str, Option<&Side>); 3] = [
                ("both peer routes present", None),
                ("only the accepter's peer route", Some(&left)),
                ("only the requester's peer route", Some(&right)),
            ];
            for (row, without) in rows {
                if let Some(side) = without {
                    delete_peer_route(&router, &runtime, row, side);
                }
                for (from, to) in [(&left, &right), (&right, &left)] {
                    let leg = format!("{row}: {} -> {}", from.name, to.name);
                    let fetch = fetched_in_guest(
                        &router,
                        &runtime,
                        &leg,
                        &from.instance,
                        to.address,
                    );
                    if without.is_none() {
                        assert_eq!(
                            fetch.status, FETCHED,
                            "case {leg:?}: expected the peer's document to be fetched, got \
                             {fetch:?}"
                        );
                        assert_eq!(
                            fetch.document, to.nonce,
                            "case {leg:?}: expected the peer's own document, got {fetch:?}"
                        );
                    } else {
                        assert_eq!(
                            fetch.status, TIMED_OUT,
                            "case {leg:?}: expected nothing to come back, got {fetch:?}"
                        );
                        assert_eq!(
                            fetch.document, "",
                            "case {leg:?}: expected no document at all, got {fetch:?}"
                        );
                    }
                }
                // Whatever the route tables hold, the peering connection itself is untouched.
                let code = peering_state(&router, &runtime, row, &connection);
                assert_eq!(
                    code, PEERING_ACTIVE,
                    "case {row:?}: the peering must stay {PEERING_ACTIVE}, got {code:?}"
                );
                if let Some(side) = without {
                    add_peer_route(&router, &runtime, row, side, &connection);
                }
            }

            // Restoring the last row's route brings traffic back both ways, which is what makes
            // the rows above a statement about the routes rather than about the machines.
            for (from, to) in [(&left, &right), (&right, &left)] {
                let leg = format!("restored: {} -> {}", from.name, to.name);
                let fetch =
                    fetched_in_guest(&router, &runtime, &leg, &from.instance, to.address);
                assert_eq!(
                    fetch.status, FETCHED,
                    "case {leg:?}: expected traffic to be carried again, got {fetch:?}"
                );
                assert_eq!(
                    fetch.document, to.nonce,
                    "case {leg:?}: expected the peer's own document, got {fetch:?}"
                );
            }
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}

/// Look again until Systems Manager reports `instance_id` as a managed node whose agent is
/// responding — the ONE barrier a client that drives a machine through Run Command has, asked
/// of Systems Manager alone.
///
/// [`when_managed`] waits for Amazon EC2's own `running` first, which a client building on
/// Systems Manager never asks for: it is the node's registration that tells it the machine is
/// there. Both readings are kept, because a suite that only ever waited for `running` would
/// never send an invocation to a machine still coming up.
fn when_online(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "DescribeInstanceInformation",
            &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance_id] }] }),
        );
        let online = reported["InstanceInformationList"]
            .as_array()
            .is_some_and(|listed| {
                listed
                    .iter()
                    .any(|node| node["PingStatus"].as_str() == Some(ONLINE))
            });
        if online {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to become a managed node reporting {ONLINE}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The peer route of one side's own table, as that table REPORTS it.
#[derive(Debug)]
struct PeerRoute {
    /// `Route$State` — what the rule below is about.
    state: String,
    /// The target it names, which nothing in the legs below rewrites.
    connection: String,
    /// `Route$Origin`, which says whether the route is still the one the client WROTE.
    origin: String,
}

/// Read the peer route of `side` out of its own table's `<routeSet>`.
///
/// Scoped to the route whose destination is the peer's range, so neither the table's local
/// route nor its default route through its own internet gateway can be read as this one.
fn peer_route(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    side: &Side,
) -> PeerRoute {
    let described = ec2_ok(
        router,
        runtime,
        case,
        "DescribeRouteTables",
        &[("RouteTableId.1", &side.route_table)],
    );
    let set = block_of(&described, "routeSet")
        .unwrap_or_else(|| panic!("case {case:?}: no route set in {described}"));
    let route = blocks_of(set, "item")
        .into_iter()
        .find(|item| opt_element(item, "destinationCidrBlock").as_deref() == Some(side.peer_cidr))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: {} holds no route for {}, got {described}",
                side.route_table, side.peer_cidr
            )
        });
    PeerRoute {
        state: opt_element(route, "state").unwrap_or_default(),
        connection: opt_element(route, "vpcPeeringConnectionId").unwrap_or_default(),
        origin: opt_element(route, "origin").unwrap_or_default(),
    }
}

/// Start the machine's own server from a RUN COMMAND invocation — the way a client stands a
/// listener up on a node it reaches through Systems Manager — with the line the server logs for
/// every request it answers sent to a file of that machine ([`ACCESS_LOG`]).
fn start_listener_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    side: &Side,
) {
    let report = ran_in_guest(
        router,
        runtime,
        side.name,
        &side.instance,
        &[
            "set -e".to_string(),
            format!("mkdir -p {DOCUMENT_ROOT}"),
            format!("echo {} > {DOCUMENT_ROOT}/{SERVED_PATH}", side.nonce),
            // ... and under the name a static server answers the ROOT of what it serves with,
            // which is the address a probe harness dials: "the index.html" a directory holds.
            format!("echo {} > {DOCUMENT_ROOT}/index.html", side.nonce),
            format!("touch {ACCESS_LOG}"),
            format!(
                "nohup python3 -m http.server {SERVED_PORT} --directory {DOCUMENT_ROOT} 2>> \
                 {ACCESS_LOG} &"
            ),
        ],
    );
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {:?}: the invocation that starts the machine's server must run to success, got \
         {report}",
        side.name
    );
}

/// What `http://<host>:<served port>/` answered a program of the guest of `instance_id`, read
/// the way a probe harness reads it: the status code its client reported
/// (`-w '%{http_code}'`, `000` for a transfer that never got one) and the document it got back.
fn fetched_root_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    host: &str,
) -> (String, String) {
    let report = ran_in_guest(
        router,
        runtime,
        case,
        instance_id,
        &[
            "set +e".to_string(),
            format!(
                "CODE=$(curl -s -o /dev/null -w '%{{http_code}}' http://{host}:{SERVED_PORT}/)"
            ),
            format!("BODY=$(curl -s http://{host}:{SERVED_PORT}/)"),
            "echo CODE:$CODE".to_string(),
            "echo BODY:$BODY".to_string(),
        ],
    );
    let written = report["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let read = |prefix: &str| {
        written
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    (read("CODE:"), read("BODY:"))
}

/// How many requests the server of `side` has ANSWERED, counted in the machine's own access log.
fn answered_requests(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    side: &Side,
) -> usize {
    let report = ran_in_guest(
        router,
        runtime,
        case,
        &side.instance,
        &["set +e".to_string(), format!("cat {ACCESS_LOG}")],
    );
    report["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains(LOGGED_REQUEST))
        .count()
}

/// RULE: a route whose target is a VPC peering connection reports `Route$State` `active` exactly
/// while that connection is `active` and `blackhole` otherwise — "the `blackhole` state
/// indicates that the route's target isn't available" (`Route$State`) — and the packets it
/// matches are carried exactly while it is `active`. So the SAME, never-rewritten route is a
/// blackhole that drops traffic while the connection waits for its accepter, carries traffic
/// once the acceptance alone has made the connection `active`, and is a blackhole that drops
/// traffic again once the deletion alone has taken that connection away.
#[test]
fn a_peer_routes_state_and_traffic_track_its_peering_connections_status() {
    std::thread::Builder::new()
        .name("dpeer-route-state".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            create_profile(&router, &runtime, "dpeer-state", "dpeer-state-role");
            let image = image_id(&router, &runtime);

            let (left_vpc, left_subnet, left_table, left_group) = network(
                &router,
                &runtime,
                "state-left",
                "10.63.0.0/16",
                "10.63.1.0/24",
                "10.64.0.0/16",
            );
            let (right_vpc, right_subnet, right_table, right_group) = network(
                &router,
                &runtime,
                "state-right",
                "10.64.0.0/16",
                "10.64.1.0/24",
                "10.63.0.0/16",
            );

            // Both machines are launched with NO program of their own: what each one serves is
            // started from a Run Command invocation below, which is how a client stands a
            // listener up on a node it reaches through Systems Manager.
            let left_nonce = "left-nonce-6301".to_string();
            let right_nonce = "right-nonce-6401".to_string();
            let left_instance = launch(
                &router,
                &runtime,
                Placement {
                    case: "state-left",
                    image: &image,
                    subnet: &left_subnet,
                    group: &left_group,
                    address: "10.63.1.10",
                    profile: "dpeer-state",
                    program: "#!/bin/bash\nmkdir -p /srv\n",
                },
            );
            let right_instance = launch(
                &router,
                &runtime,
                Placement {
                    case: "state-right",
                    image: &image,
                    subnet: &right_subnet,
                    group: &right_group,
                    address: "10.64.1.10",
                    profile: "dpeer-state",
                    program: "#!/bin/bash\nmkdir -p /srv\n",
                },
            );
            let left = Side {
                name: "state-left",
                route_table: left_table,
                peer_cidr: "10.64.0.0/16",
                instance: left_instance,
                address: "10.63.1.10",
                nonce: left_nonce,
            };
            let right = Side {
                name: "state-right",
                route_table: right_table,
                peer_cidr: "10.63.0.0/16",
                instance: right_instance,
                address: "10.64.1.10",
                nonce: right_nonce,
            };
            // The ONLY barrier a client that drives a machine through Systems Manager has: the
            // node reporting its agent is responding. Nothing here asks Amazon EC2 about the
            // launch — a client that waits for the node waits for nothing else — so the first
            // invocation below is sent to a machine whose own clock may still be bringing it up.
            when_online(&router, &runtime, left.name, &left.instance);
            when_online(&router, &runtime, right.name, &right.instance);

            // The barrier every leg depends on: each machine's own server is up, which a fetch
            // over its own loopback interface is what shows.
            for side in [&left, &right] {
                start_listener_in_guest(&router, &runtime, side);
                let own = fetched_in_guest(&router, &runtime, side.name, &side.instance, "127.0.0.1");
                assert_eq!(
                    own.status, FETCHED,
                    "case {:?}: the machine must answer its own listener, got {own:?}",
                    side.name
                );
                assert_eq!(
                    own.document, side.nonce,
                    "case {:?}: the machine must serve the document its own program wrote, got \
                     {own:?}",
                    side.name
                );
                // ... and at the ROOT of what it serves, which is the address a probe harness
                // dials and the one the legs below count answered requests at.
                let (code, document) =
                    fetched_root_in_guest(&router, &runtime, side.name, &side.instance, "127.0.0.1");
                assert_eq!(
                    (code.as_str(), document.as_str()),
                    ("200", side.nonce.as_str()),
                    "case {:?}: the machine must answer its own listener's root with the document \
                     its own program wrote, got {code:?} and {document:?}",
                    side.name
                );
            }

            // The connection the two routes point at, created and NOT answered: a request
            // waiting for its accepter.
            let created = ec2_ok(
                &router,
                &runtime,
                "the peering request",
                "CreateVpcPeeringConnection",
                &[("VpcId", &left_vpc), ("PeerVpcId", &right_vpc)],
            );
            let connection = element(&created, "vpcPeeringConnectionId");
            peering_reaches(
                &router,
                &runtime,
                "the peering request",
                &connection,
                PEERING_PENDING_ACCEPTANCE,
            );

            // Both routes are written while the connection is STILL waiting: the model declares
            // no error for that, so each write is accepted.
            for side in [&left, &right] {
                add_peer_route(&router, &runtime, side.name, side, &connection);
            }

            // The legs, in the order one connection goes through them: what the connection is
            // in, what the two routes must then report, and whether the traffic they match is
            // carried. NOTHING between the legs touches a route — each leg changes the
            // CONNECTION alone, which is the whole point of the rule.
            let legs: [(&str, &str, &str, bool); 3] = [
                (
                    "a peering waiting for its accepter",
                    PEERING_PENDING_ACCEPTANCE,
                    ROUTE_BLACKHOLE,
                    false,
                ),
                (
                    "the acceptance alone",
                    PEERING_ACTIVE,
                    ROUTE_ACTIVE,
                    true,
                ),
                (
                    "the deletion alone",
                    PEERING_DELETED,
                    ROUTE_BLACKHOLE,
                    false,
                ),
            ];
            for (leg, code, state, carries) in legs {
                match code {
                    PEERING_ACTIVE => {
                        ec2_ok(
                            &router,
                            &runtime,
                            leg,
                            "AcceptVpcPeeringConnection",
                            &[("VpcPeeringConnectionId", &connection)],
                        );
                    }
                    PEERING_DELETED => {
                        ec2_ok(
                            &router,
                            &runtime,
                            leg,
                            "DeleteVpcPeeringConnection",
                            &[("VpcPeeringConnectionId", &connection)],
                        );
                    }
                    _ => {}
                }
                peering_reaches(&router, &runtime, leg, &connection, code);

                // What the two tables report for the SAME route they have held since before the
                // first leg: the state its target's availability puts it in, the target it has
                // always named, and the origin of a route nothing rewrote.
                for side in [&left, &right] {
                    let case = format!("{leg}: {}'s own table", side.name);
                    let route = peer_route(&router, &runtime, &case, side);
                    assert_eq!(
                        route.state, state,
                        "case {case:?}: expected the peer route to read {state}, got {route:?}"
                    );
                    assert_eq!(
                        route.connection, connection,
                        "case {case:?}: expected the peer route to still name {connection}, got \
                         {route:?}"
                    );
                    assert_eq!(
                        route.origin, ROUTE_ORIGIN_CREATE,
                        "case {case:?}: expected the route the client wrote, got {route:?}"
                    );
                }

                // ... and what the machines themselves observe, in BOTH directions, counted
                // against what each peer's own server had answered before the probe.
                for (from, to) in [(&left, &right), (&right, &left)] {
                    let case = format!("{leg}: {} -> {}", from.name, to.name);
                    let answered_before = answered_requests(&router, &runtime, &case, to);
                    let fetch =
                        fetched_in_guest(&router, &runtime, &case, &from.instance, to.address);
                    let answered_after = answered_requests(&router, &runtime, &case, to);
                    if carries {
                        assert_eq!(
                            fetch.status, FETCHED,
                            "case {case:?}: expected the peer's document to be fetched, got \
                             {fetch:?}"
                        );
                        assert_eq!(
                            fetch.document, to.nonce,
                            "case {case:?}: expected the peer's own document, got {fetch:?}"
                        );
                        assert_eq!(
                            answered_after,
                            answered_before + 1,
                            "case {case:?}: expected the peer to have answered one more request \
                             than the {answered_before} it had, got {answered_after}"
                        );
                    } else {
                        assert_eq!(
                            fetch.status, TIMED_OUT,
                            "case {case:?}: expected nothing to come back, got {fetch:?}"
                        );
                        assert_eq!(
                            fetch.document, "",
                            "case {case:?}: expected no document at all, got {fetch:?}"
                        );
                        assert_eq!(
                            answered_after, answered_before,
                            "case {case:?}: expected the peer to have answered no further \
                             request, got {answered_after} against {answered_before}"
                        );
                    }
                    // Each machine still answers its OWN listener, so a dropped probe is the
                    // network's doing rather than a server that stopped.
                    let own =
                        fetched_in_guest(&router, &runtime, &case, &to.instance, "127.0.0.1");
                    assert_eq!(
                        own.status, FETCHED,
                        "case {case:?}: the peer must still answer its own listener, got {own:?}"
                    );
                }
            }
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}
