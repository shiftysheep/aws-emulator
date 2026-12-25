// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` LAUNCH DIFFERENTIAL of two Amazon ECS task targets of one EventBridge
//! rule, on the WHOLE assembled emulator with request signatures VERIFIED — the configuration
//! the emulator serves traffic in.
//!
//! The RULE under test: a rule target naming an Amazon ECS cluster is invoked by RUNNING the
//! task its `EcsParameters` describe in that cluster, acting as the role the target names
//! ("the Amazon Resource Name (ARN) of the IAM role to be used for this target when the rule
//! is triggered", `Target$RoleArn`) — which performs `ecs:RunTask` on the revision the
//! reference resolves to and HANDS Amazon ECS the roles that task assumes, so the invocation
//! needs `iam:PassRole` on each of them ("to pass a role to a service, a user must have
//! permission to pass the role to the service"). The decision is taken at every INVOCATION,
//! not when the target is registered: `PutTargets` accepts both targets
//! (`FailedEntryCount` 0), each matching event then launches a task for the target whose role
//! carries both grants — whose container runs the command its `InputTransformer` rendered and
//! whose `awslogs` driver "sends container logs to Amazon CloudWatch Logs", one new stream per
//! task — and launches nothing at all for the otherwise identical target whose role lacks the
//! hand-over grant; granting exactly that permission makes the SAME target launch for the next
//! event, never for the events published before the grant.
//!
//! `service-com-amazonaws-eventbridge-awsevents`'s own suites pin this differential over the
//! services a delivery reaches mounted alone with request authentication OFF
//! (`tests/all/ecs_target_pass_role_differential_logs.rs` and its siblings). What this suite
//! adds is the two axes those cannot see:
//!
//! * **The signatures are verified.** Every call below is signed with the keys this process
//!   publishes once authentication is on — and so are the `ecs:RunTask`, the
//!   `logs:CreateLogStream` and the `logs:PutLogEvents` the emulator makes THROUGH ITS OWN
//!   CALLBACK for the delivery and for the launched container's output, which a router that
//!   authenticates every request has to accept before a line ever reaches the group.
//! * **Every service is mounted.** The publication, the run, the networking and the log
//!   delivery are claimed, routed and authorized on the assembled router rather than on a
//!   handful of services.
//!
//! The estate is the one a client wires this pattern with: its own VPC, a subnet with an
//! EXPLICITLY associated route table carrying the default route to an internet gateway, and a
//! security group of that network named by the placement.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on an explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{element, form_encode};

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call is signed for and addressed in.
const REGION: &str = "us-east-1";

/// The estate the differential stands on.
const VPC_CIDR: &str = "10.52.0.0/16";
const SUBNET_CIDR: &str = "10.52.1.0/24";
const CLUSTER: &str = "passrole-differential-signed";
const FAMILY: &str = "ebecs-passrole-signed";
const CONTAINER: &str = "work";
const GROUP: &str = "/ecs/passrole-differential-signed";
const STREAM_PREFIX: &str = "proof";
const RULE: &str = "ecs-passrole-differential-signed";

/// The image the revision's container starts from: a release of the public gallery's
/// `busybox`, whose shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The source and detail type the rule matches on.
const SOURCE: &str = "com.demo.passrole-differential";
const DETAIL_TYPE: &str = "Launch Request";

/// The two actions one delivery to a task target performs, and the condition keys Amazon ECS
/// and IAM publish for them.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principals the two roles trust: EventBridge, which assumes a target's role, and
/// the one Amazon ECS assumes a task's roles as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The managed policy AWS publishes for a task execution role, which is how the
/// `logs:CreateLogStream` / `logs:PutLogEvents` the `awslogs` driver is initialised with are
/// granted.
const EXECUTION_ROLE_POLICY_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// How long a delivery is given to reach the group, and how often the group is looked at
/// meanwhile. Generous: what is asserted is that the line arrives at all, never how fast the
/// host runs.
const DELIVERY_WAIT: Duration = Duration::from_secs(90);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// How long the withheld half keeps looking at the group before concluding that the target
/// whose role may not hand the execution role over launched nothing. A bound on an ABSENCE,
/// so it is the one span a slow host may spend without changing the verdict: the control half
/// proves the same wiring delivers in a fraction of it.
const WITHHELD_WINDOW: Duration = Duration::from_secs(5);

/// One leg of the differential: a target of the rule, told apart by the marker its rendered
/// command echoes.
struct Leg {
    /// `Target$Id`, this target's own within the rule.
    target_id: &'static str,
    /// The name IAM holds this target's role under.
    role_name: &'static str,
    /// The marker its command echoes, which is what a line in the group is read by.
    marker: &'static str,
}

/// The target whose role may hand the execution role over, and its twin that may not —
/// identical in everything else.
const CONTROL: Leg = Leg {
    target_id: "good",
    role_name: "events-ecs-signed-good",
    marker: "signed-good",
};
const GATED: Leg = Leg {
    target_id: "bad",
    role_name: "events-ecs-signed-bad",
    marker: "signed-bad",
};

/// The credential every call below signs with: the pair this process publishes once request
/// authentication is on.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries.
    fn sign(
        &self,
        mut request: http::Request<Vec<u8>>,
        signing_name: &str,
    ) -> http::Request<Vec<u8>> {
        let identity = Credentials::new(&self.key_id, &self.secret, None, None, "test").into();
        let params = SigningParams::builder()
            .identity(&identity)
            .region(REGION)
            .name(signing_name)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .expect("the signing parameters are complete")
            .into();
        let (method, uri) = (request.method().to_string(), request.uri().to_string());
        let headers: Vec<(String, String)> = request
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().expect("a text header").to_string(),
                )
            })
            .collect();
        let signable = SignableRequest::new(
            &method,
            &uri,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
            SignableBody::Bytes(request.body()),
        )
        .expect("the request is signable");
        let (instructions, _) = sign(signable, &params)
            .expect("the request signs")
            .into_parts();
        instructions.apply_to_request_http1x(&mut request);
        request
    }
}

/// One SIGNED call to `signing_name`, answering the HTTP status and the body as text.
async fn dispatch(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    headers: &[(&str, String)],
    body: String,
) -> (u16, String) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host);
    for (name, value) in headers {
        builder = builder.header(*name, value);
    }
    let built = builder
        .body(body.into_bytes())
        .expect("the test request is well formed");
    let signed = signer.sign(built, signing_name);
    let (parts, payload) = signed.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(payload));
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One SIGNED `X-Amz-Target` RPC call, answering the HTTP status and the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    content_type: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let (status, text) = dispatch(
        router,
        signer,
        signing_name,
        &[
            ("content-type", content_type.to_string()),
            ("x-amz-target", target.to_string()),
        ],
        body.to_string(),
    )
    .await;
    let parsed: Value = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One SIGNED awsQuery call, as an SDK client sends one.
async fn query(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    dispatch(
        router,
        signer,
        signing_name,
        &[(
            "content-type",
            "application/x-www-form-urlencoded".to_string(),
        )],
        body,
    )
    .await
}

/// One Amazon EC2 call, which must be served; answers its XML body.
async fn ec2(
    router: &MultiServiceRouter,
    signer: &Signer,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let (status, body) = query(router, signer, "ec2", "2016-11-15", action, params).await;
    assert_eq!(status, 200, "ec2 {action} answered {status}: {body}");
    body
}

/// One IAM call, which must be served; answers its XML body.
async fn iam(
    router: &MultiServiceRouter,
    signer: &Signer,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let (status, body) = query(router, signer, "iam", "2010-05-08", action, params).await;
    assert_eq!(status, 200, "iam {action} answered {status}: {body}");
    body
}

/// One Amazon ECS call (`awsJson1_1`).
async fn ecs(
    router: &MultiServiceRouter,
    signer: &Signer,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(
        router,
        signer,
        "ecs",
        "application/x-amz-json-1.1",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        body,
    )
    .await
}

/// One Amazon ECS call that must be served; answers its body.
async fn ecs_ok(
    router: &MultiServiceRouter,
    signer: &Signer,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, answered) = ecs(router, signer, operation, body).await;
    assert_eq!(status, 200, "ecs {operation} answered {status}: {answered}");
    answered
}

/// One CloudWatch Logs call (`awsJson1_1`).
async fn logs(
    router: &MultiServiceRouter,
    signer: &Signer,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(
        router,
        signer,
        "logs",
        "application/x-amz-json-1.1",
        &format!("Logs_20140328.{operation}"),
        body,
    )
    .await
}

/// One EventBridge call (`awsJson1_1`).
async fn events(
    router: &MultiServiceRouter,
    signer: &Signer,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(
        router,
        signer,
        "events",
        "application/x-amz-json-1.1",
        &format!("AWSEvents.{operation}"),
        body,
    )
    .await
}

/// A trust policy with one statement, written as a client sends it.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The document allowing the RUN itself: `ecs:RunTask` on every revision of the family,
/// scoped to the one cluster the run places into.
fn run_task_grant(family_revisions: &str, cluster_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [RUN_TASK_ACTION],
            "Resource": family_revisions,
            "Condition": { "ArnEquals": { CLUSTER_CONDITION_KEY: cluster_arn } },
        }],
    })
    .to_string()
}

/// The document allowing the HAND-OVER: `iam:PassRole` on the execution role, scoped to the
/// service the run hands it to.
fn pass_role_grant(execution_role_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [PASS_ROLE_ACTION],
            "Resource": execution_role_arn,
            "Condition": {
                "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL },
            },
        }],
    })
    .to_string()
}

/// The VPC, the subnet, the internet gateway, the route table EXPLICITLY associated with that
/// subnet and carrying the default route to the gateway, and a security group of the same
/// network; answers `(subnet id, security group id)`.
async fn given_network(router: &MultiServiceRouter, signer: &Signer) -> (String, String) {
    let created = ec2(
        router,
        signer,
        "CreateVpc",
        &[("CidrBlock", VPC_CIDR.to_string())],
    )
    .await;
    let vpc = element(&created, "vpcId");
    let created = ec2(
        router,
        signer,
        "CreateSubnet",
        &[
            ("VpcId", vpc.clone()),
            ("CidrBlock", SUBNET_CIDR.to_string()),
        ],
    )
    .await;
    let subnet = element(&created, "subnetId");
    let created = ec2(router, signer, "CreateInternetGateway", &[]).await;
    let gateway = element(&created, "internetGatewayId");
    let _ = ec2(
        router,
        signer,
        "AttachInternetGateway",
        &[
            ("VpcId", vpc.clone()),
            ("InternetGatewayId", gateway.clone()),
        ],
    )
    .await;
    let created = ec2(
        router,
        signer,
        "CreateRouteTable",
        &[("VpcId", vpc.clone())],
    )
    .await;
    let table = element(&created, "routeTableId");
    let _ = ec2(
        router,
        signer,
        "CreateRoute",
        &[
            ("RouteTableId", table.clone()),
            ("DestinationCidrBlock", "0.0.0.0/0".to_string()),
            ("GatewayId", gateway.clone()),
        ],
    )
    .await;
    let _ = ec2(
        router,
        signer,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.clone()),
            ("SubnetId", subnet.clone()),
        ],
    )
    .await;
    let created = ec2(
        router,
        signer,
        "CreateSecurityGroup",
        &[
            ("GroupName", "passrole-differential-signed".to_string()),
            (
                "GroupDescription",
                "the group the placements of this suite name".to_string(),
            ),
            ("VpcId", vpc),
        ],
    )
    .await;
    let group = element(&created, "groupId");
    (subnet, group)
}

/// The task execution role the revision declares, carrying AWS's own managed policy for the
/// purpose; answers the ARN IAM minted for it.
async fn given_execution_role(router: &MultiServiceRouter, signer: &Signer) -> String {
    let created = iam(
        router,
        signer,
        "CreateRole",
        &[
            ("RoleName", "ecs-signed-execution".to_string()),
            (
                "AssumeRolePolicyDocument",
                trust_policy(TASKS_SERVICE_PRINCIPAL),
            ),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    let _ = iam(
        router,
        signer,
        "AttachRolePolicy",
        &[
            ("RoleName", "ecs-signed-execution".to_string()),
            ("PolicyArn", EXECUTION_ROLE_POLICY_ARN.to_string()),
        ],
    )
    .await;
    arn
}

/// A role trusting `events.amazonaws.com` carrying the run grant, and the hand-over grant as
/// well when `passes_roles`; answers its ARN.
async fn given_target_role(
    router: &MultiServiceRouter,
    signer: &Signer,
    name: &str,
    run_grant: &str,
    pass_grant: &str,
    passes_roles: bool,
) -> String {
    let created = iam(
        router,
        signer,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(EVENTS_PRINCIPAL)),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    put_role_policy(router, signer, name, "run", run_grant).await;
    if passes_roles {
        put_role_policy(router, signer, name, "pass", pass_grant).await;
    }
    arn
}

/// Write one inline document onto a role.
async fn put_role_policy(
    router: &MultiServiceRouter,
    signer: &Signer,
    role_name: &str,
    policy_name: &str,
    document: &str,
) {
    let _ = iam(
        router,
        signer,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", policy_name.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
}

/// The ARN of every revision of the family one revision ARN belongs to, which is what a grant
/// scoped to the family names.
fn family_revisions(revision_arn: &str) -> String {
    let family = revision_arn
        .rsplit_once(':')
        .map(|(family, _)| family.to_string())
        .unwrap_or_else(|| revision_arn.to_string());
    format!("{family}:*")
}

/// The target one leg of the differential writes: the shared cluster, revision and placement,
/// its own role, and the transformer that renders its own marker and the event's token into
/// the container's command.
fn target(leg: &Leg, cluster_arn: &str, revision: &str, role: &str, placement: &Value) -> Value {
    json!({
        "Id": leg.target_id,
        "Arn": cluster_arn,
        "RoleArn": role,
        "InputTransformer": {
            "InputPathsMap": { "token": "$.detail.token" },
            "InputTemplate": json!({
                "containerOverrides": [{
                    "name": CONTAINER,
                    "command": ["sh", "-c", format!("echo {}-<token>", leg.marker)],
                }],
            })
            .to_string(),
        },
        "EcsParameters": {
            "TaskDefinitionArn": revision,
            "TaskCount": 1,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": { "awsvpcConfiguration": placement },
        },
    })
}

/// The line a leg's container writes for the event carrying `token`.
fn proof_line(leg: &Leg, token: &str) -> String {
    format!("{}-{token}", leg.marker)
}

/// Publish one matching event carrying `token`.
async fn publish_token(router: &MultiServiceRouter, signer: &Signer, token: &str) {
    let (status, body) = events(
        router,
        signer,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "token": token }).to_string(),
            }],
        }),
    )
    .await;
    assert_eq!(status, 200, "PutEvents answered {status} {body}");
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "PutEvents reported a failed entry: {body}"
    );
}

/// Every event the group holds, as `(stream, message)` pairs, read the way a consumer of the
/// group reads it.
async fn group_lines(router: &MultiServiceRouter, signer: &Signer) -> Vec<(String, String)> {
    let (status, body) = logs(
        router,
        signer,
        "FilterLogEvents",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    if status != 200 {
        // The group holds no stream until a container's driver opens one, which is the poll's
        // own business rather than a failure of this read.
        return Vec::new();
    }
    body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| {
            Some((
                event["logStreamName"].as_str()?.to_string(),
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Look again until the group carries a line whose message is EXACTLY `wanted`, and answer the
/// stream it arrived in.
async fn delivered_stream(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    wanted: &str,
) -> String {
    let deadline = Instant::now() + DELIVERY_WAIT;
    loop {
        let lines = group_lines(router, signer).await;
        if let Some((stream, _)) = lines.iter().find(|(_, message)| message == wanted) {
            return stream.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a line {wanted:?} in {GROUP} within {DELIVERY_WAIT:?}, \
             got {lines:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Every task the cluster holds, described — across both desired statuses, because a container
/// that echoes one line has ended by the time a reader looks, and a task that RAN is still a
/// task the rule launched.
async fn placed_tasks(router: &MultiServiceRouter, signer: &Signer, cluster: &str) -> Vec<Value> {
    let mut described: Vec<Value> = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let listed = ecs_ok(
            router,
            signer,
            "ListTasks",
            &json!({ "cluster": cluster, "desiredStatus": desired }),
        )
        .await;
        let arns: Vec<String> = listed["taskArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        if arns.is_empty() {
            continue;
        }
        let answered = ecs_ok(
            router,
            signer,
            "DescribeTasks",
            &json!({ "cluster": cluster, "tasks": arns }),
        )
        .await;
        described.extend(
            answered["tasks"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned(),
        );
    }
    described
}

/// The commands one task's container overrides carry, flattened to the words in them.
fn overridden_words(task: &Value) -> Vec<String> {
    task["overrides"]["containerOverrides"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|entry| {
            entry["command"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|word| word.as_str().map(str::to_string))
                .collect::<Vec<String>>()
        })
        .collect()
}

/// Whether `task` was launched by the target of `leg`, which its own rendered command says.
fn launched_by(leg: &Leg, task: &Value) -> bool {
    overridden_words(task)
        .iter()
        .any(|word| word.contains(leg.marker))
}

/// RULE: the hand-over grant decides which of two otherwise identical Amazon ECS task targets
/// of one rule launches a task for a matching event — on the assembled emulator, with every
/// request's signature verified.
#[test]
fn the_pass_role_grant_decides_which_ecs_target_launches_under_verified_signatures() {
    std::thread::Builder::new()
        .name("ecs-target-passrole-signed".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(4)
                .thread_stack_size(BOOT_STACK_SIZE)
                .build()
                .expect("build a multi-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The whole differential, against ONE assembled router.
async fn drive() {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    // The estate both targets share.
    let (subnet, security_group) = given_network(&router, &signer).await;
    let created = ecs_ok(
        &router,
        &signer,
        "CreateCluster",
        &json!({ "clusterName": CLUSTER }),
    )
    .await;
    let cluster = created["cluster"]["clusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no clusterArn in {created}"))
        .to_string();
    let (status, group) = logs(
        &router,
        &signer,
        "CreateLogGroup",
        &json!({ "logGroupName": GROUP }),
    )
    .await;
    assert_eq!(status, 200, "CreateLogGroup answered {status}: {group}");
    let execution_role = given_execution_role(&router, &signer).await;
    let registered = ecs_ok(
        &router,
        &signer,
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": &execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    // No `awslogs-region`: the driver then delivers into the store of the
                    // Region the task was launched in, which is the one option a client
                    // wiring this pattern commonly leaves out.
                    "options": {
                        "awslogs-group": GROUP,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
    )
    .await;
    let revision = registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no taskDefinitionArn in {registered}"))
        .to_string();

    // The two roles differ in ONE statement, and in nothing else.
    let run_grant = run_task_grant(&family_revisions(&revision), &cluster);
    let pass_grant = pass_role_grant(&execution_role);
    let control_role = given_target_role(
        &router,
        &signer,
        CONTROL.role_name,
        &run_grant,
        &pass_grant,
        true,
    )
    .await;
    let gated_role = given_target_role(
        &router,
        &signer,
        GATED.role_name,
        &run_grant,
        &pass_grant,
        false,
    )
    .await;

    // Both targets are STORED: the hand-over is decided when the rule fires, not when a target
    // is written.
    let placement = json!({
        "Subnets": [&subnet],
        "SecurityGroups": [&security_group],
        // The address the task's own interface holds, which is what lets the placement reach
        // the registry its container's image is held in.
        "AssignPublicIp": "ENABLED",
    });
    let (status, body) = events(
        &router,
        &signer,
        "PutRule",
        &json!({
            "Name": RULE,
            "EventPattern": json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] })
                .to_string(),
            "State": "ENABLED",
        }),
    )
    .await;
    assert_eq!(status, 200, "PutRule answered {status} {body}");
    let (status, body) = events(
        &router,
        &signer,
        "PutTargets",
        &json!({
            "Rule": RULE,
            "Targets": [
                target(&CONTROL, &cluster, &revision, &control_role, &placement),
                target(&GATED, &cluster, &revision, &gated_role, &placement),
            ],
        }),
    )
    .await;
    assert_eq!(status, 200, "PutTargets answered {status} {body}");
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "both targets must be stored, the one with no hand-over grant included: {body}"
    );

    // The control target launched a task that wrote its own line into the group, and a second
    // event launched ANOTHER task — so its line arrived in another stream.
    let control_case = "the target whose role may hand the execution role over";
    publish_token(&router, &signer, "t1").await;
    let first = delivered_stream(&router, &signer, control_case, &proof_line(&CONTROL, "t1")).await;
    publish_token(&router, &signer, "t2").await;
    let second = delivered_stream(&router, &signer, control_case, &proof_line(&CONTROL, "t2")).await;
    assert_ne!(
        first, second,
        "case {control_case:?}: each delivery launches its own task, so each line arrives in \
         its own stream, got {first:?} twice"
    );

    // The gated target launched NOTHING for either event: no line of its marker, and no task.
    let gated_case = "its twin, whose role may not";
    let watching = Instant::now();
    while watching.elapsed() < WITHHELD_WINDOW {
        let lines = group_lines(&router, &signer).await;
        assert!(
            !lines
                .iter()
                .any(|(_, message)| message.contains(GATED.marker)),
            "case {gated_case:?}: no line of {:?} may reach {GROUP} before the grant, got \
             {lines:?}",
            GATED.marker
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    let tasks = placed_tasks(&router, &signer, &cluster).await;
    let gated_tasks: Vec<&Value> = tasks
        .iter()
        .filter(|task| launched_by(&GATED, task))
        .collect();
    assert!(
        gated_tasks.is_empty(),
        "case {gated_case:?}: no task may be placed for the gated target before the grant, got \
         {gated_tasks:?}"
    );
    let control_tasks = tasks
        .iter()
        .filter(|task| launched_by(&CONTROL, task))
        .count();
    assert_eq!(
        control_tasks, 2,
        "case {control_case:?}: the two events must have launched one task each, got \
         {control_tasks} over {tasks:?}"
    );

    // Granting exactly the missing statement makes the SAME target launch for the next event,
    // and only for it: no pre-repair token is launched retroactively.
    put_role_policy(&router, &signer, GATED.role_name, "pass", &pass_grant).await;
    publish_token(&router, &signer, "t3").await;
    delivered_stream(&router, &signer, gated_case, &proof_line(&GATED, "t3")).await;
    let repaired: Vec<Vec<String>> = placed_tasks(&router, &signer, &cluster)
        .await
        .iter()
        .filter(|task| launched_by(&GATED, task))
        .map(overridden_words)
        .collect();
    assert_eq!(
        repaired,
        vec![vec![
            "sh".to_string(),
            "-c".to_string(),
            format!("echo {}", proof_line(&GATED, "t3")),
        ]],
        "case {gated_case:?}: exactly the post-repair event must have launched one task, \
         carrying the command its own transformer rendered"
    );
}
