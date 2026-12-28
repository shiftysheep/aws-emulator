// SPDX-License-Identifier: CC0-1.0

//! A VPC ENDPOINT POLICY deciding an AWS call made from INSIDE an instance's guest, on the
//! whole assembled emulator a client talks to.
//!
//! RULE under test: a call an AWS SDK makes inside an instance's guest is a real call made by
//! the role the instance profile carries — so its effects are the account's own — and when the
//! instance's VPC holds a VPC endpoint for the called service, that endpoint's policy decides
//! it: a call the endpoint policy does not allow is refused `AccessDenied` however the role's
//! own IAM policies read, and nothing is written for it; a call it allows travels, and the
//! object the write made is the object a later read of the bucket answers with.
//!
//! This suite drives the ASSEMBLED router — every service mounted on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour is derived across five of
//! those services: a client creates the network, the endpoint and the instance through Amazon
//! EC2, the role the instance runs as through IAM, the bucket through Amazon S3, and then runs
//! the in-guest program through Systems Manager's Run Command, which is what delivers a program
//! to a guest. Nothing reaches into a state struct: every fact is written and read through the
//! service that owns it, and the write itself happens inside the guest, as the program's own
//! `boto3` call. Assembling the whole router costs stack (see `boot_serve.rs`), so it is built
//! — and the requests driven — on a sized thread.
//!
//! Nothing here waits a fixed time, and NOTHING about a case is decided by the host's own
//! clock: every span this suite crosses — Amazon EC2's move to `running`, the endpoint's move
//! to `available`, the node's registration and the invocation's move off `Pending` — is a
//! stored due instant, so a case LOOKS AGAIN until the condition holds ([`looked_again`], the
//! one place anything here waits), it gives up after a NUMBER OF LOOKS rather than after a span
//! of the clock ([`MAX_LOOKS`]), and no assertion is made about elapsed time. A host running
//! every other suite of a build beside this one therefore takes LONGER over the same looks
//! rather than reaching a different verdict.
//!
//! For the same reason a case is decided on a program this emulator RAN: what it answers for a
//! program it ran none of — no interpreter of the process was free, the request's allowance was
//! spent, or it gave up on or stopped a run over the time THIS HOST took — is an answer about
//! how loaded this process is and not about what the program came to, so the command is simply
//! sent again ([`CAPACITY_ANSWERS`], [`ran_in_guest`]) and every assertion below is made on a
//! run that happened.
//!
//! The rows of the table span what the rule generalises over: WHAT the endpoint's document says
//! (the full-access default, an explicit deny of the write, a document that allows reads alone,
//! a deny scoped to another bucket's objects, and a document naming this one object), and each
//! row drives TWO actions through the endpoint — a write and a read — so a decision scoped to
//! one action is shown to leave the other alone. The table is written once ([`rows`]) and its
//! rows are driven by SEVERAL cases, each standing up an estate of its own: every row is two
//! programs delivered into a guest, so a case that drove every row would be one long test whose
//! last row waits for the twelve before it.

use std::sync::Arc;
use std::time::Duration;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, element, elements, form_encode};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version a client sends in an awsQuery body.
const IAM_API_VERSION: &str = "2010-05-08";

/// The public Systems Manager parameter a client resolves the Amazon Linux 2023 image id
/// through, which is the image this instance is launched from.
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

/// The state a VPC endpoint serves traffic in.
const ENDPOINT_AVAILABLE: &str = "available";

/// The invocation status a script that ran to success reports.
const SUCCESS_STATUS: &str = "Success";

/// The statuses an invocation has reached its end in
/// (`smithy_query(query="shape",shape="CommandInvocationStatus")`).
const TERMINAL_STATUSES: &[&str] = &["Success", "Cancelled", "TimedOut", "Failed"];

/// The endpoint service of Amazon S3 in this Region, as `CreateVpcEndpoint` names one:
/// `com.amazonaws.<region>.<service>`.
const S3_ENDPOINT_SERVICE: &str = "com.amazonaws.us-east-1.s3";

/// The bucket the in-guest program writes to and reads from.
const BUCKET: &str = "vpce-policy-in-guest-bucket";

/// A second bucket, named by a row's policy and written by nothing: what a deny scoped to
/// ANOTHER bucket's objects is scoped to.
const OTHER_BUCKET: &str = "vpce-policy-other-bucket";

/// The object the in-guest program READS, stored through Amazon S3's own API first so a row
/// reads an object that is there.
const SEEDED_KEY: &str = "seeded/object.txt";

/// What that object holds, which is what a read through the endpoint has to answer with.
const SEEDED_CONTENT: &str = "stored before the program ran";

/// The error code Amazon S3 refuses an unauthorized request with.
const ACCESS_DENIED: &str = "AccessDenied";

/// The account id every ARN this emulator mints carries (`engine::mock_account_id`), which the
/// session of the role an instance runs as is named under.
const ACCOUNT: &str = "000000000000";

/// What the in-guest write carries, which is what a later read of the object answers with.
const WRITTEN_IN_THE_GUEST: &str = "written in the guest";

/// The file of the machine's own storage the CLI script writes its payload into, and the one it
/// reads the seeded object back into: a local path the command names is a path of that machine.
const PAYLOAD_PATH: &str = "/tmp/vpce-policy-payload";
const READ_PATH: &str = "/tmp/vpce-policy-read";

/// The status the AWS CLI exits with when the service refused its request: "254 -- … the service
/// returned an error" (AWS CLI return codes).
const CLI_SERVICE_ERROR: i64 = 254;

/// What the CLI writes in FRONT of a diagnostic of its own — its program name and the severity of
/// what it is reporting — which is what a script's capture of a refused command holds in front of
/// the sentence the call came back with.
const CLI_DIAGNOSTIC_PREFIX: &str = "aws: [ERROR]: ";

/// ... and when it carried the command out: "0 -- Command was successful" (same reference).
const CLI_SUCCEEDED: i64 = 0;

/// How many times ONE wait LOOKS AGAIN for the condition it waits on before it reports a move
/// that never came.
///
/// A COUNT OF LOOKS and not a span of the host's clock, because every look ASKS the emulator and
/// the answer is what decides the case: a host running every other suite of a build beside this
/// one serves the same looks more slowly, so a count takes LONGER there over the same work
/// instead of giving up on a move this emulator is still performing. A bound read off the clock
/// reports that move as one that never came as soon as the host is loaded enough, which is how a
/// suite passes alone and fails in a build.
///
/// Generous ON PURPOSE: every span this suite crosses is a stored due instant and nothing sleeps
/// for one, so these are looks a case takes while the emulator finishes work of its own. The
/// count is set ABOVE the looks the longest piece of work a case waits on could need — a script
/// delivered into a guest, which Systems Manager performs under spans of its own
/// (`services/service-com-amazonaws-ssm-amazonssm/src/state/guest_python.rs`, where
/// `MAX_HOST_TIME_PER_REQUEST`, `PLACE_WAIT` and `HOST_WAIT` are 600, 250 and 253 seconds): at
/// [`POLL_INTERVAL`] between looks, this many of them is over twenty minutes of pausing on an
/// idle host and longer on a loaded one, because each look ALSO waits for the answer it asks for.
/// All the bound is for is that a move that never comes fails instead of hanging; nothing asserts
/// on elapsed time.
const MAX_LOOKS: usize = 60_000;

/// How long one look-again cycle pauses before polling again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Look again for the condition `waiting_for` names until `look` answers it, or [`MAX_LOOKS`]
/// looks have been taken — the one place this suite waits for anything.
///
/// `look` answers `Ok` with what the condition held, or `Err` carrying the last read for the
/// message a case that never reached it fails with. EACH wait is given the WHOLE count: what one
/// condition spent is never taken out of the bound of the one after it, so a case that crossed
/// one span slowly is not left with fewer looks for the next.
fn looked_again<T>(
    case: &str,
    waiting_for: &str,
    mut look: impl FnMut() -> Result<T, String>,
) -> T {
    let mut taken = 0_usize;
    loop {
        let last_read = match look() {
            Ok(held) => return held,
            Err(last_read) => last_read,
        };
        taken += 1;
        assert!(
            taken < MAX_LOOKS,
            "case {case:?}: expected {waiting_for} within {MAX_LOOKS} looks, last read \
             {last_read}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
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
    method: &'a str,
    path: &'a str,
    content_type: &'a str,
    /// `x-amz-target`, for the RPC wires that carry the operation in a header.
    target: Option<String>,
    body: String,
}

/// One request at `call.signing_name`'s endpoint in [`REGION`].
fn send(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime, call: Call<'_>) -> Answer {
    let Call {
        signing_name,
        method,
        path,
        content_type,
        target,
        body,
    } = call;
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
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

/// One form-encoded action at `signing_name`'s endpoint — the ec2Query and awsQuery wires.
fn form_call<'a>(
    signing_name: &'a str,
    version: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> Call<'a> {
    Call {
        signing_name,
        method: "POST",
        path: "/",
        content_type: "application/x-www-form-urlencoded",
        target: None,
        body: form_body(action, version, parameters),
    }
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
        form_call("ec2", EC2_API_VERSION, action, parameters),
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
        form_call("iam", IAM_API_VERSION, action, parameters),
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
            method: "POST",
            path: "/",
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

/// One Amazon S3 call on the path-style address.
fn s3(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    send(
        router,
        runtime,
        Call {
            signing_name: "s3",
            method,
            path,
            content_type: "application/octet-stream",
            target: None,
            body: body.to_string(),
        },
    )
}

/// Create `named` through Amazon S3's own API.
fn create_bucket(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime, named: &str) {
    let created = s3(router, runtime, "PUT", &format!("/{named}"), "");
    assert_eq!(
        created.status, 200,
        "setup: CreateBucket({named:?}) must be served, got {created:?}"
    );
}

/// A trust policy admitting `principal` and nothing else, written with none of `&`, `=`, `+`
/// or `%` in it.
fn trust_policy(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// Build the instance profile the instance below runs as, the way a client builds one: the agent
/// in the guest registers its node and takes the commands sent to it, and the role's own
/// identity-based policy ALLOWS the object calls the in-guest program makes — so what a row
/// observes is the endpoint policy's decision and never the role's. It allows the one Amazon EC2
/// read a program of the guest makes too, which is the call that re-enters the service
/// performing the script.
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
    let allows_objects = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
         \"Action\":[\"s3:PutObject\",\"s3:GetObject\"],\"Resource\":\"arn:aws:s3:::*\"},\
         {\"Effect\":\"Allow\",\"Action\":\"ec2:DescribeSecurityGroups\",\"Resource\":\"*\"}]}";
    iam_ok(
        router,
        runtime,
        profile,
        "PutRolePolicy",
        &[
            ("RoleName", role),
            ("PolicyName", "objects"),
            ("PolicyDocument", allows_objects),
        ],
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

/// The network this suite's instance runs in: a VPC of its own, one subnet, and a route table
/// that subnet is associated with — which is the table a gateway endpoint is created for — with
/// a route that carries the subnet's traffic OUT of the VPC through an internet gateway.
///
/// That route is the suite's PREMISE rather than part of what it decides: what every case here
/// asks is what an endpoint POLICY says about a call, and a call is decided by a policy only
/// once the machine reaches the service at all — a subnet whose table carries nothing out of the
/// VPC and holds no endpoint for the service reaches that service's endpoint not at all, which
/// is what the machine's own network decides before any document is read
/// (`service_common::vpc_endpoint_calls::CallEgress::carries`). The route states "this machine
/// can reach Amazon S3", so each case below is about the document alone; the control that runs
/// with NO endpoint is then the account's own call rather than a machine that is wired not to
/// make one.
fn dedicated_network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
) -> (String, String, String) {
    let created = ec2_ok(
        router,
        runtime,
        "the network",
        "CreateVpc",
        &[("CidrBlock", "10.92.0.0/16")],
    );
    let vpc = element(&created, "vpcId");
    let created = ec2_ok(
        router,
        runtime,
        "the subnet",
        "CreateSubnet",
        &[
            ("VpcId", &vpc),
            ("CidrBlock", "10.92.1.0/24"),
            ("AvailabilityZone", &format!("{REGION}a")),
        ],
    );
    let subnet = element(&created, "subnetId");
    let created = ec2_ok(
        router,
        runtime,
        "the route table",
        "CreateRouteTable",
        &[("VpcId", &vpc)],
    );
    let route_table = element(&created, "routeTableId");
    ec2_ok(
        router,
        runtime,
        "the association",
        "AssociateRouteTable",
        &[("RouteTableId", &route_table), ("SubnetId", &subnet)],
    );
    // ... and the route that carries this subnet's traffic out of the VPC, which is the suite's
    // premise (see above).
    let created = ec2_ok(
        router,
        runtime,
        "the internet gateway",
        "CreateInternetGateway",
        &[],
    );
    let gateway = element(&created, "internetGatewayId");
    ec2_ok(
        router,
        runtime,
        "the attachment",
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
    );
    ec2_ok(
        router,
        runtime,
        "the route out",
        "CreateRoute",
        &[
            ("RouteTableId", &route_table),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway),
        ],
    );
    (vpc, subnet, route_table)
}

/// Create the S3 GATEWAY endpoint of `vpc` for `route_table` and look again until Amazon EC2
/// reports it `available`, which is the state it serves traffic in. `policy` is the document
/// attached to it, or `None` to take the full-access default the service gives one.
fn available_gateway_endpoint(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    vpc: &str,
    route_table: &str,
    policy: Option<&str>,
) -> String {
    let mut parameters = vec![
        ("VpcId", vpc),
        ("ServiceName", S3_ENDPOINT_SERVICE),
        ("VpcEndpointType", "Gateway"),
        ("RouteTableId.1", route_table),
    ];
    if let Some(policy) = policy {
        parameters.push(("PolicyDocument", policy));
    }
    let created = ec2_ok(
        router,
        runtime,
        "the endpoint",
        "CreateVpcEndpoint",
        &parameters,
    );
    let endpoint = element(&created, "vpcEndpointId");
    looked_again(
        "setup",
        &format!("{endpoint} to reach {ENDPOINT_AVAILABLE}"),
        || {
            let described = ec2_ok(
                router,
                runtime,
                "the endpoint",
                "DescribeVpcEndpoints",
                &[("VpcEndpointId.1", &endpoint)],
            );
            if elements(&described, "state")
                .iter()
                .any(|state| state == ENDPOINT_AVAILABLE)
            {
                Ok(())
            } else {
                Err(described)
            }
        },
    );
    endpoint
}

/// Attach `policy` to the endpoint `endpoint`, the way a client narrows what its network may do
/// with the service.
fn attach_policy(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    endpoint: &str,
    policy: &str,
) {
    ec2_ok(
        router,
        runtime,
        case,
        "ModifyVpcEndpoint",
        &[("VpcEndpointId", endpoint), ("PolicyDocument", policy)],
    );
}

/// Launch one instance in `subnet`, running as `profile`, as the instance id Amazon EC2
/// answered with.
fn launch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    image: &str,
    subnet: &str,
    profile: &str,
) -> String {
    let launched = ec2_ok(
        router,
        runtime,
        "the launch",
        "RunInstances",
        &[
            ("ImageId", image),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("SubnetId", subnet),
            ("IamInstanceProfile.Name", profile),
        ],
    );
    element(&launched, "instanceId")
}

/// Look again until Amazon EC2 reports `instance_id` running — the condition a client's
/// `instance_running` waiter waits for — and then until Systems Manager reports it as a
/// managed node whose agent is responding.
fn when_managed(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    instance_id: &str,
) {
    looked_again(
        "setup",
        &format!("Amazon EC2 to report {instance_id} {RUNNING}"),
        || {
            let described = ec2_ok(
                router,
                runtime,
                "the launch",
                "DescribeInstances",
                &[("InstanceId.1", instance_id)],
            );
            let state = block_of(&described, "instanceState")
                .unwrap_or_default()
                .to_string();
            if elements(&state, "name").iter().any(|name| name == RUNNING) {
                Ok(())
            } else {
                Err(described)
            }
        },
    );
    looked_again(
        "setup",
        &format!("{instance_id} to become a managed node reporting {ONLINE}"),
        || {
            let reported = ssm_ok(
                router,
                runtime,
                "the node",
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
                Ok(())
            } else {
                Err(reported.to_string())
            }
        },
    );
}

/// The program the guest runs with the AWS CLI the machine's image ships — the OTHER form the
/// same script is written in: a shell line that invokes `aws s3api` and reports the status it
/// exited with, which is what a probe shipped to an in-VPC machine does.
///
/// It makes the same two calls through the same endpoint, a write of `key` whose bytes are a
/// file the script itself wrote and a read of the seeded object into another file of the
/// machine's storage, and reports each one's exit status. `set +e` is what lets the line after a
/// refused call still run, so the script reports BOTH.
fn cli_calls_script(key: &str) -> Vec<String> {
    vec![
        "set +e".to_string(),
        format!("printf '%s' '{WRITTEN_IN_THE_GUEST}' > {PAYLOAD_PATH}"),
        format!(
            "aws s3api put-object --bucket {BUCKET} --key {key} --body {PAYLOAD_PATH} \
             --region {REGION}"
        ),
        "echo PUTRC:$?".to_string(),
        format!(
            "aws s3api get-object --bucket {BUCKET} --key {SEEDED_KEY} --region {REGION} \
             {READ_PATH}"
        ),
        "echo GETRC:$?".to_string(),
        format!("echo READ:$(cat {READ_PATH})"),
    ]
}

/// The status one labelled line of the CLI script reports, read off what the invocation wrote.
fn exit_status(case: &str, report: &Value, label: &str) -> i64 {
    let output = report["StandardOutputContent"].as_str().unwrap_or_default();
    let prefix = format!("{label}:");
    output
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .and_then(|status| status.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the script to report a {label} status, got {report:?}")
        })
}

/// The sentences this emulator writes for a program it RAN NONE OF, or stopped over the time
/// THIS HOST took rather than over anything the program did: no interpreter of the process was
/// free, the programs of one request had spent their allowance, the run was given up on, or it
/// was stopped for taking more of this host's own time than one program may. They are the
/// diagnostics the guest's interpreter reports those with
/// (`services/service-com-amazonaws-ssm-amazonssm/src/state/guest_python.rs`).
///
/// Such an answer is about how loaded this process is at that instant and not about what the
/// program came to, so a case does not read a decision out of it: the command is sent again
/// ([`ran_in_guest`]), exactly as a client re-sends a call a service answered with a
/// capacity refusal, and the assertions are made on a run that happened.
///
/// The sentences for a run this emulator GAVE UP ON or STOPPED over this host's own time belong
/// here for the same reason the others do — both are read off the host's clock, so which of them
/// a send meets is decided by what runs beside this suite. Nothing is masked by re-sending them:
/// the sends are bounded ([`MAX_SENDS`]), and a program this emulator never runs fails the case
/// with the whole report it answered last.
const CAPACITY_ANSWERS: &[&str] = &[
    "no interpreter of this emulator was free",
    "programs one request may run",
    "the program was given up on",
    "more of this host's own time",
    "the program could not be given a thread to run on",
];

/// How many times one script is SENT before a case gives up on this emulator running it.
///
/// A count, for the reason [`MAX_LOOKS`] is one: a send that reports no run of the program is
/// what this process answers while every one of its interpreters is taken, and whether that
/// happens is decided by what is running beside this suite.
const MAX_SENDS: usize = 8;

/// Which of [`CAPACITY_ANSWERS`] a report carries, for a report that is this emulator's answer
/// about its own capacity rather than the program's outcome — and `None` for the report of a
/// program that RAN, whatever that program then came to.
fn capacity_answer(report: &Value) -> Option<&'static str> {
    let written = report["StandardErrorContent"].as_str().unwrap_or_default();
    CAPACITY_ANSWERS
        .iter()
        .copied()
        .find(|answer| written.contains(answer))
}

/// Send `commands` to the guest of `instance_id` as one shell script and answer the whole
/// `GetCommandInvocation` report of a run that HAPPENED, which is what a client reads the
/// program's two streams and its exit code out of.
///
/// A send whose report is one of this emulator's own capacity answers ([`capacity_answer`]) is
/// sent again: nothing of the program ran, so there is no outcome of it to read, and which of
/// the two it is does not depend on the policy under test.
fn ran_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    commands: &[String],
) -> Value {
    let mut sent = 0_usize;
    loop {
        let report = one_send_in_guest(router, runtime, case, instance_id, commands);
        let Some(answer) = capacity_answer(&report) else {
            return report;
        };
        sent += 1;
        assert!(
            sent < MAX_SENDS,
            "case {case:?}: expected a run of the program within {MAX_SENDS} sends, and this \
             emulator ran none of it every time ({answer:?}), last report {report}"
        );
    }
}

/// ONE send of `commands` into the guest of `instance_id`: look again until the invocation has
/// reached a terminal status, and answer the whole report it reached it with.
fn one_send_in_guest(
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
    looked_again(
        case,
        &format!("the invocation of {command_id} to reach a terminal status"),
        || {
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
                Ok(reported)
            } else {
                Err(reported.to_string())
            }
        },
    )
}

/// The program the guest runs: the universal in-guest idiom — a shell script ending in an
/// inline Python program that uses the AWS SDK and prints one line per call for the client to
/// parse.
///
/// It makes TWO calls through the same endpoint, a write of `key` and a read of the seeded
/// object, and reports each one's outcome: whether the service served it, and the code and the
/// sentence of the refusal where it did not. Both are caught, so the invocation itself reports
/// what each call came to rather than the first failure.
fn object_calls_script(key: &str) -> Vec<String> {
    [
        "set -e",
        "python3 - <<'PY'",
        "import json",
        "import boto3",
        "client = boto3.client('s3')",
        "",
        "def outcome(label, call):",
        "    try:",
        "        call()",
        "        print(label + ':' + json.dumps({'served': True}))",
        "    except Exception as error:",
        "        answered = getattr(error, 'response', None) or dict()",
        "        detail = answered.get('Error') or dict()",
        "        print(label + ':' + json.dumps({",
        "            'served': False,",
        "            'code': detail.get('Code'),",
        "            'message': detail.get('Message'),",
        "        }))",
        "",
        "outcome('PUT', lambda: client.put_object(",
        &format!("    Bucket='{BUCKET}', Key='{key}', Body=b'written in the guest'))"),
        "outcome('GET', lambda: client.get_object(",
        &format!("    Bucket='{BUCKET}', Key='{SEEDED_KEY}'))"),
        "PY",
    ]
    .iter()
    .map(|line| (*line).to_string())
    .collect()
}

/// What the program reported for the call labelled `label`, parsed out of what the invocation
/// wrote to standard output.
fn reported(case: &str, report: &Value, label: &str) -> Value {
    let output = report["StandardOutputContent"].as_str().unwrap_or_default();
    let prefix = format!("{label}:");
    let line = output
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the program to report a {label} outcome, got \
                 {report:?}"
            )
        });
    serde_json::from_str(line).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a {label} outcome document, got {line:?}: {error}")
    })
}

/// Whether Amazon S3 holds an object under `key` — the backing a served write has and a refused
/// one must not.
fn object_is_held(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    key: &str,
) -> bool {
    object_text(router, runtime, key).is_some()
}

/// The bytes Amazon S3 holds under `key`, and `None` for a key it holds nothing under.
fn object_text(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    key: &str,
) -> Option<String> {
    let read = s3(router, runtime, "GET", &format!("/{BUCKET}/{key}"), "");
    (read.status == 200).then_some(read.text)
}

/// The lines one invocation wrote to standard output.
fn written_lines(report: &Value) -> Vec<String> {
    report["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// RULE: a call a program of the guest makes to the service that OWNS that guest is served
/// like any other — the store that holds the machine is not locked while the machine's own
/// script runs, so the call is answered inside the invocation rather than waiting for a guard
/// the script itself holds.
///
/// The row that matters is the one call that re-enters the service performing the script
/// (Amazon EC2's own `DescribeSecurityGroups`, which reads the store the guest's storage lives
/// in). A guest whose script asks for it must report what the account holds; the case asserts
/// the ANSWER rather than elapsed time, so it cannot pass on a call that was given up on.
#[test]
fn an_in_guest_call_to_the_service_that_owns_the_guest_is_served() {
    std::thread::Builder::new()
        .name("vpce-in-guest-reentrancy".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            create_profile(&router, &runtime, "vpce-ec2-node", "vpce-ec2-node-role");
            let image = image_id(&router, &runtime);
            let (_vpc, subnet, _route_table) = dedicated_network(&router, &runtime);
            let instance = launch(&router, &runtime, &image, &subnet, "vpce-ec2-node");
            when_managed(&router, &runtime, &instance);

            let script: Vec<String> = [
                "set -e",
                "python3 - <<'PY'",
                "import json",
                "import boto3",
                "answered = boto3.client('ec2').describe_security_groups()",
                "groups = answered.get('SecurityGroups') or []",
                "print('GROUPS:' + json.dumps({'count': len(groups)}))",
                "PY",
            ]
            .iter()
            .map(|line| (*line).to_string())
            .collect();
            let report = ran_in_guest(
                &router,
                &runtime,
                "a call back into the service that owns the guest",
                &instance,
                &script,
            );
            assert_eq!(
                report["Status"].as_str(),
                Some(SUCCESS_STATUS),
                "the program must run to success, got {report}"
            );
            let answered = reported(
                "a call back into the service that owns the guest",
                &report,
                "GROUPS",
            );
            let count = answered["count"].as_i64().unwrap_or_default();
            assert!(
                count >= 1,
                "the in-guest call must be ANSWERED with the groups the account holds (its \
                 VPC's own default group at least), got {answered}"
            );
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}

/// RULE: the probe shape a client drives an in-VPC machine with runs END TO END: a shell
/// script that writes a payload file, invokes the AWS CLI inside a SUBSHELL with each of its
/// two streams redirected to a file of the machine's own storage, and ends in an inline
/// `python3` program that opens those files and prints ONE JSON line — the line the client
/// parses. What that line carries is the call's own outcome: the status the CLI exited with,
/// what it wrote, and, for a call the endpoint policy refused, the refusal Amazon S3 answered
/// it with.
///
/// The two rows are the two decisions one endpoint policy makes about the same machine: the
/// write it denies and the read it allows.
#[test]
fn the_probe_shape_a_client_drives_a_machine_with_reports_each_calls_outcome() {
    std::thread::Builder::new()
        .name("vpce-probe-shape".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");
            create_profile(&router, &runtime, "probe-node", "probe-node-role");
            let image = image_id(&router, &runtime);
            let (vpc, subnet, route_table) = dedicated_network(&router, &runtime);
            create_bucket(&router, &runtime, BUCKET);
            let seeded = s3(
                &router,
                &runtime,
                "PUT",
                &format!("/{BUCKET}/{SEEDED_KEY}"),
                SEEDED_CONTENT,
            );
            assert_eq!(
                seeded.status, 200,
                "setup: the seeded object must be stored, got {seeded:?}"
            );
            let instance = launch(&router, &runtime, &image, &subnet, "probe-node");
            when_managed(&router, &runtime, &instance);
            let endpoint = available_gateway_endpoint(&router, &runtime, &vpc, &route_table, None);
            // The policy of this scenario: the write is denied and the read is left alone, so
            // one machine's two calls through one endpoint come to different ends.
            attach_policy(
                &router,
                &runtime,
                "the probe shape",
                &endpoint,
                &allowing("\"s3:GetObject\""),
            );

            // The WRITE leg, in the probe's own shape.
            let written = "probe-payload-bytes";
            let key = "probe/written-by-the-probe.txt";
            let report = ran_in_guest(
                &router,
                &runtime,
                "the refused write",
                &instance,
                &probe_script(&[
                    format!("printf '%s' '{written}' > {PROBE_PAYLOAD}"),
                    format!(
                        "( aws s3api put-object --bucket {BUCKET} --key {key} --body \
                         {PROBE_PAYLOAD} --region {REGION} > {PROBE_OUT} 2> {PROBE_ERR} )"
                    ),
                ]),
            );
            let reported = probe_line("the refused write", &report);
            assert_eq!(
                reported["rc"].as_i64(),
                Some(CLI_SERVICE_ERROR),
                "the probe must report the status the CLI exited with, got {reported}"
            );
            let message = reported["err"].as_str().unwrap_or_default();
            let expected = format!(
                "{CLI_DIAGNOSTIC_PREFIX}An error occurred ({ACCESS_DENIED}) when calling the \
                 PutObject operation: User: \
                 arn:aws:sts::{ACCOUNT}:assumed-role/probe-node-role/{instance} is not \
                 authorized to perform: s3:PutObject on resource: \
                 \"arn:aws:s3:::{BUCKET}/{key}\" because no VPC endpoint policy allows the \
                 s3:PutObject action"
            );
            assert_eq!(
                message.trim_end(),
                expected,
                "the probe must report the refusal Amazon S3 answered the call with, got \
                 {message:?}"
            );
            assert!(
                !object_is_held(&router, &runtime, key),
                "a refused write must leave no object behind"
            );

            // ... and the READ leg the same policy allows, whose bytes are the object's own.
            let report = ran_in_guest(
                &router,
                &runtime,
                "the allowed read",
                &instance,
                &probe_script(&[format!(
                    "( aws s3api get-object --bucket {BUCKET} --key {SEEDED_KEY} \
                     {PROBE_PAYLOAD} --region {REGION} > {PROBE_OUT} 2> {PROBE_ERR} )"
                )]),
            );
            let reported = probe_line("the allowed read", &report);
            assert_eq!(
                reported["rc"].as_i64(),
                Some(CLI_SUCCEEDED),
                "the probe must report the read as the call that was served, got {reported}"
            );
            assert_eq!(
                reported["err"].as_str(),
                Some(""),
                "a served call leaves nothing on the command's standard error, got {reported}"
            );
            assert_eq!(
                reported["body"].as_str(),
                Some(SEEDED_CONTENT),
                "the probe must report the bytes the read left on the machine, got {reported}"
            );
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}

/// The files of the machine's own storage the probe writes its payload and each of the
/// command's two streams into — paths under the one directory a delivered script keeps its
/// working files in.
const PROBE_PAYLOAD: &str = "/tmp/probe_payload";
const PROBE_OUT: &str = "/tmp/probe_stdout";
const PROBE_ERR: &str = "/tmp/probe_stderr";

/// The probe script: `set +e` so the lines after a refused call still run, `lines` as the work
/// itself, and the inline `python3` program that reads the files those lines left and prints
/// ONE JSON line for the client to parse.
fn probe_script(lines: &[String]) -> Vec<String> {
    let mut script = vec!["set +e".to_string()];
    script.extend(lines.iter().cloned());
    script.push("RC=$?".to_string());
    script.push(format!(
        "python3 -c 'import json,sys;print(json.dumps({{\"rc\": int(sys.argv[1]), \"out\": \
         open(\"{PROBE_OUT}\").read()[-600:], \"err\": open(\"{PROBE_ERR}\").read()[-600:], \
         \"body\": open(\"{PROBE_PAYLOAD}\").read()[-600:]}}))' $RC"
    ));
    script
}

/// The one JSON line the probe printed, read off the invocation's standard output the way a
/// client reads it: the last non-blank line.
fn probe_line(case: &str, report: &Value) -> Value {
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the probe script itself must run to success, got {report}"
    );
    let output = report["StandardOutputContent"].as_str().unwrap_or_default();
    let last = output
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    serde_json::from_str(last).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the probe's JSON line, got {last:?} ({error})")
    })
}

/// One row of the table: what the endpoint's policy says, and what the two calls through it
/// come to.
struct Row {
    /// What the case is about.
    case: &'static str,
    /// The document attached to the endpoint for this row.
    policy: String,
    /// The key the row's write addresses, so what each write left is read back on its own.
    key: &'static str,
    /// Whether the WRITE travels.
    write_served: bool,
    /// Whether the READ travels.
    read_served: bool,
    /// Where the write is refused, the clause the refusal states — which of the endpoint
    /// policy's readings withheld it.
    refusal_clause: Option<&'static str>,
}

/// The full-access document a client writes to open an endpoint to everything, which is also
/// what the service attaches to an endpoint created with none.
fn full_access() -> String {
    "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\"Principal\":\"*\",\
     \"Action\":\"*\",\"Resource\":\"*\"}]}"
        .to_string()
}

/// Full access with one `Deny` of `action` on the objects of `bucket` after it, which is how an
/// account narrows one call of a service its network otherwise reaches.
fn denying(action: &str, bucket: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":\"*\",\"Action\":\"*\",\"Resource\":\"*\"}},{{\"Effect\":\"Deny\",\
         \"Principal\":\"*\",\"Action\":\"{action}\",\"Resource\":\"arn:aws:s3:::{bucket}/*\"}}]}}"
    )
}

/// A document that allows `actions` on the objects of [`BUCKET`] and states nothing else.
fn allowing(actions: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":\"*\",\"Action\":[{actions}],\
         \"Resource\":\"arn:aws:s3:::{BUCKET}/*\"}}]}}"
    )
}

/// The TABLE, in one place: every row of it, whatever case drives one.
///
/// A row is driven by a CASE OF ITS OWN ([`row_named`], [`the_endpoints_decision`]) rather than
/// by a loop over all of them, because each row is two programs delivered into a guest and a
/// case that drove every row is one long test whose last row waits for the twelve programs
/// before it — the shape that makes a verdict turn on how loaded the host is. Split, each case
/// stands up its own estate and drives its own rows, so what one row took decides nothing about
/// another.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the full-access default",
            policy: full_access(),
            key: "written/under-full-access.txt",
            write_served: true,
            read_served: true,
            refusal_clause: None,
        },
        Row {
            case: "a deny of the write on this bucket",
            policy: denying("s3:PutObject", BUCKET),
            key: "written/under-a-deny.txt",
            write_served: false,
            read_served: true,
            refusal_clause: Some("with an explicit deny in a VPC endpoint policy"),
        },
        Row {
            case: "a document allowing reads alone",
            policy: allowing("\"s3:GetObject\""),
            key: "written/under-reads-only.txt",
            write_served: false,
            read_served: true,
            refusal_clause: Some("because no VPC endpoint policy allows the s3:PutObject action"),
        },
        Row {
            case: "a deny scoped to another bucket",
            policy: denying("s3:PutObject", OTHER_BUCKET),
            key: "written/past-another-buckets-deny.txt",
            write_served: true,
            read_served: true,
            refusal_clause: None,
        },
        Row {
            case: "a document allowing both calls",
            policy: allowing("\"s3:PutObject\",\"s3:GetObject\""),
            key: "written/under-both-allowed.txt",
            write_served: true,
            read_served: true,
            refusal_clause: None,
        },
        Row {
            case: "a document allowing writes alone",
            policy: allowing("\"s3:PutObject\""),
            key: "written/under-writes-only.txt",
            write_served: true,
            read_served: false,
            refusal_clause: None,
        },
    ]
}

/// The row of [`rows`] the case `case` names.
fn row_named(case: &str) -> Row {
    rows()
        .into_iter()
        .find(|row| row.case == case)
        .unwrap_or_else(|| panic!("case {case:?} must be a row of the table"))
}

/// What a case is driven against: the whole router on one engine, the network the machine runs
/// in, and the managed node whose guest runs the programs.
struct Estate {
    router: MultiServiceRouter,
    runtime: tokio::runtime::Runtime,
    /// The network an endpoint of this estate is created in, and the route table a gateway
    /// endpoint of it is created for.
    vpc: String,
    route_table: String,
    /// The node whose guest the programs run in.
    instance: String,
}

/// Build that estate: the instance profile the machine runs as, its network, the two buckets,
/// the object a read answers with, and the node itself — waited for until Amazon EC2 reports it
/// running and Systems Manager reports its agent responding.
///
/// NO endpoint: a case that drives one creates it, so a case can observe the same calls before
/// any endpoint exists at all.
fn given_estate(profile: &str, role: &str) -> Estate {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // Signatures are not what this suite is about; the router still reads the SigV4 credential
    // scope, which is where each call's Region comes from.
    router.set_request_authentication(false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a current-thread runtime");

    create_profile(&router, &runtime, profile, role);
    let image = image_id(&router, &runtime);
    let (vpc, subnet, route_table) = dedicated_network(&router, &runtime);
    create_bucket(&router, &runtime, BUCKET);
    create_bucket(&router, &runtime, OTHER_BUCKET);
    let seeded = s3(
        &router,
        &runtime,
        "PUT",
        &format!("/{BUCKET}/{SEEDED_KEY}"),
        SEEDED_CONTENT,
    );
    assert_eq!(
        seeded.status, 200,
        "setup: the seeded object must be stored, got {seeded:?}"
    );

    let instance = launch(&router, &runtime, &image, &subnet, profile);
    when_managed(&router, &runtime, &instance);
    Estate {
        router,
        runtime,
        vpc,
        route_table,
        instance,
    }
}

/// The endpoint of this estate's network, created with no document of its own: what it is given
/// is the full-access default, so nothing the account may do is narrowed by it.
fn given_endpoint(estate: &Estate) -> String {
    available_gateway_endpoint(
        &estate.router,
        &estate.runtime,
        &estate.vpc,
        &estate.route_table,
        None,
    )
}

/// Run `body` on a thread with the stack the assembled router needs ([`BOOT_STACK_SIZE`]).
///
/// The body is handed to a non-generic inner driver as a trait object, so the thread and the
/// wait are compiled ONCE for this test target rather than once per caller: this target links
/// every service crate and its compiled code has to stay inside the link budget.
fn on_a_sized_thread(name: &str, body: impl FnOnce() + Send + 'static) {
    fn driven(name: &str, body: Box<dyn FnOnce() + Send + 'static>) {
        std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(BOOT_STACK_SIZE)
            .spawn(body)
            .expect("a sized thread")
            .join()
            .expect("the suite thread");
    }
    driven(name, Box::new(body));
}

/// Drive ONE row of the table through `endpoint`: attach the document it states, then make the
/// same two calls with each of the two programs a script reaches Amazon S3 with, and assert
/// what each of them came to.
fn the_endpoints_decision(estate: &Estate, endpoint: &str, row: &Row) {
    let router = &estate.router;
    let runtime = &estate.runtime;
    let instance = estate.instance.as_str();
    let case = row.case;
    attach_policy(router, runtime, case, endpoint, &row.policy);
    let report = ran_in_guest(
        router,
        runtime,
        case,
        instance,
        &object_calls_script(row.key),
    );
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the program itself must run to success, got {report}"
    );
    for (label, served) in [("PUT", row.write_served), ("GET", row.read_served)] {
        let outcome = reported(case, &report, label);
        assert_eq!(
            outcome["served"].as_bool(),
            Some(served),
            "case {case:?}: expected the {label} call served={served}, got {outcome}"
        );
        if served {
            continue;
        }
        // A call the endpoint policy did not carry is refused the way the called service
        // refuses an unauthorized request, and the sentence says which document withheld it
        // and what it withheld.
        assert_eq!(
            outcome["code"].as_str(),
            Some(ACCESS_DENIED),
            "case {case:?}: expected the {label} refusal's code, got {outcome}"
        );
        let message = outcome["message"].as_str().unwrap_or_default();
        assert!(
            message.contains("assumed-role/vpce-node-role/")
                && message.contains(&format!("arn:aws:s3:::{BUCKET}/")),
            "case {case:?}: expected the {label} refusal to name the session and the resource, \
             got {message:?}"
        );
    }
    if let Some(clause) = row.refusal_clause {
        let message = reported(case, &report, "PUT")["message"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            message.contains(clause),
            "case {case:?}: expected the refusal to state {clause:?}, got {message:?}"
        );
    }
    // The write leaves an object exactly where it travelled: a refused call writes nothing,
    // which is what makes the decision observable in the bucket itself.
    assert_eq!(
        object_is_held(router, runtime, row.key),
        row.write_served,
        "case {case:?}: expected the bucket to hold {:?}={}",
        row.key,
        row.write_served
    );

    // The SAME two calls through the same endpoint, made by the other program a script reaches
    // Amazon S3 with: the AWS CLI the machine's image ships, whose write carries a file the
    // script itself put on the machine's storage. One endpoint policy decides a call whichever
    // program makes it.
    let cli_key = format!("{}.cli", row.key);
    let report = ran_in_guest(
        router,
        runtime,
        case,
        instance,
        &cli_calls_script(&cli_key),
    );
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the script itself must run to success, got {report}"
    );
    let written = report["StandardErrorContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    for (label, served) in [("PUTRC", row.write_served), ("GETRC", row.read_served)] {
        let status = exit_status(case, &report, label);
        let expected = if served {
            CLI_SUCCEEDED
        } else {
            CLI_SERVICE_ERROR
        };
        assert_eq!(
            status, expected,
            "case {case:?}: expected the CLI's {label} to be {expected}, got {status}"
        );
    }
    if row.write_served && row.read_served {
        let output = written_lines(&report);
        assert!(
            output
                .iter()
                .any(|line| line == &format!("READ:{SEEDED_CONTENT}")),
            "case {case:?}: the CLI's read must leave the object's bytes on the machine, got \
             {output:?}"
        );
    } else {
        // The CLI reports a refused call the way it reports any service refusal: the code and
        // the sentence the request came back with, on its standard error.
        assert!(
            written.contains(&format!("({ACCESS_DENIED})"))
                && written.contains("assumed-role/vpce-node-role/"),
            "case {case:?}: expected the CLI to report the refusal, got {written:?}"
        );
    }
    if let Some(clause) = row.refusal_clause {
        assert!(
            written.contains(clause),
            "case {case:?}: expected the CLI's refusal to state {clause:?}, got {written:?}"
        );
    }
    assert_eq!(
        object_is_held(router, runtime, &cli_key),
        row.write_served,
        "case {case:?}: expected the bucket to hold {cli_key:?}={}",
        row.write_served
    );
}

/// CONTROL, before any endpoint exists: a program's own call is a real call made by the role
/// the instance profile carries, so the object it writes is an object Amazon S3 holds and the
/// object it reads is the one the bucket holds — with each of the two programs a script reaches
/// Amazon S3 with.
#[test]
fn an_in_guest_call_with_no_endpoint_at_all_is_the_accounts_own_call() {
    on_a_sized_thread("vpce-no-endpoint-control", || {
        let estate = given_estate("vpce-node", "vpce-node-role");
        let router = &estate.router;
        let runtime = &estate.runtime;
        let instance = estate.instance.as_str();

        let report = ran_in_guest(
            router,
            runtime,
            "no endpoint at all",
            instance,
            &object_calls_script("written/with-no-endpoint.txt"),
        );
        assert_eq!(
            report["Status"].as_str(),
            Some(SUCCESS_STATUS),
            "case \"no endpoint at all\": the program must run to success, got {report}"
        );
        let put = reported("no endpoint at all", &report, "PUT");
        assert_eq!(
            put["served"].as_bool(),
            Some(true),
            "case \"no endpoint at all\": the write must be served, got {put}"
        );
        assert!(
            object_is_held(router, runtime, "written/with-no-endpoint.txt"),
            "case \"no endpoint at all\": the write must leave an object the bucket holds"
        );
        let got = reported("no endpoint at all", &report, "GET");
        assert_eq!(
            got["served"].as_bool(),
            Some(true),
            "case \"no endpoint at all\": the read must be served, got {got}"
        );

        // The same control for the other program a script reaches Amazon S3 with: the AWS CLI
        // the machine's image ships, whose write carries a file the script itself put on the
        // machine's storage — so the object the bucket holds is those very bytes.
        let cli_key = "written/by-the-cli.txt";
        let report = ran_in_guest(
            router,
            runtime,
            "the command line with no endpoint at all",
            instance,
            &cli_calls_script(cli_key),
        );
        assert_eq!(
            report["Status"].as_str(),
            Some(SUCCESS_STATUS),
            "case \"the command line with no endpoint at all\": the script must run to success, \
             got {report}"
        );
        for label in ["PUTRC", "GETRC"] {
            let status = exit_status("the command line with no endpoint at all", &report, label);
            assert_eq!(
                status, CLI_SUCCEEDED,
                "case \"the command line with no endpoint at all\": expected the CLI's {label} \
                 to be {CLI_SUCCEEDED}, got {status}"
            );
        }
        assert_eq!(
            object_text(router, runtime, cli_key).as_deref(),
            Some(WRITTEN_IN_THE_GUEST),
            "the CLI's write must leave the bytes the script put on the machine"
        );
        let output = written_lines(&report);
        assert!(
            output
                .iter()
                .any(|line| line == &format!("READ:{SEEDED_CONTENT}")),
            "the CLI's read must leave the object's bytes on the machine, got {output:?}"
        );
    });
}

#[test]
fn a_vpc_endpoint_policy_decides_an_sdk_call_made_inside_an_instance_guest() {
    on_a_sized_thread("vpce-policy-in-a-guest", || {
        let estate = given_estate("vpce-node", "vpce-node-role");
        let endpoint = given_endpoint(&estate);
        for case in [
            "the full-access default",
            "a deny of the write on this bucket",
        ] {
            the_endpoints_decision(&estate, &endpoint, &row_named(case));
        }
    });
}

/// The SAME rule, on the rows whose document decides one ACTION of the two and leaves the other
/// alone — a document that allows reads alone, and a deny scoped to another bucket's objects.
#[test]
fn a_vpc_endpoint_policy_decides_each_action_it_names_on_its_own() {
    on_a_sized_thread("vpce-policy-per-action", || {
        let estate = given_estate("vpce-node", "vpce-node-role");
        let endpoint = given_endpoint(&estate);
        for case in [
            "a document allowing reads alone",
            "a deny scoped to another bucket",
        ] {
            the_endpoints_decision(&estate, &endpoint, &row_named(case));
        }
    });
}

/// ... and on the rows whose document names the calls it ALLOWS, both of them and then the
/// write alone.
#[test]
fn a_vpc_endpoint_policy_carries_the_calls_its_document_allows() {
    on_a_sized_thread("vpce-policy-allowed-calls", || {
        let estate = given_estate("vpce-node", "vpce-node-role");
        let endpoint = given_endpoint(&estate);
        for case in [
            "a document allowing both calls",
            "a document allowing writes alone",
        ] {
            the_endpoints_decision(&estate, &endpoint, &row_named(case));
        }
    });
}
