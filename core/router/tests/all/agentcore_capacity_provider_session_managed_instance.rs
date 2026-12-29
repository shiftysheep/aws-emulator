// SPDX-License-Identifier: CC0-1.0

//! The COMPUTE an AgentCore Instances capacity provider runs a runtime session on, over the
//! whole assembled emulator — the rule only holds if four services agree over one engine:
//! Amazon S3 holds the agent's code, IAM holds the operator and execution role, the AgentCore
//! control plane owns the capacity provider and the runtime, the AgentCore data plane serves
//! the invocation, and Amazon EC2 is where the compute itself lives.
//!
//! RULE (1): the first `InvokeAgentRuntime` for a runtime session on an agent runtime whose
//! version names a capacity provider launches exactly ONE managed Amazon EC2 instance for that
//! session, in a subnet and security group of the provider's own `vpcConfiguration` and on an
//! instance type of its own `allowedInstanceTypes`, tagged
//! `bedrock-agentcore:capacity-provider-id` = the provider's id and
//! `bedrock-agentcore:runtime-session-id` = the session's id, reported as managed by the
//! AgentCore service principal, and the host the deployed agent reports as the machine it is
//! running on is that instance's own `privateDnsName`. A later invocation of the SAME session
//! runs on the instance it already has AND reaches the agent process that first invocation
//! started there — a runtime session being sticky for as long as it lives, so what the agent
//! left in that process's memory is what the next call of the session finds — and a runtime
//! bound to no capacity provider launches none at all.
//!
//! RULE (2): such an instance is a MANAGED resource of the account — `Operator.HiddenByDefault`
//! — so a `DescribeInstances` that did not ask for managed resources lists none of them, and
//! one carrying `IncludeManagedResources=true` lists them; a request that NAMES the instance by
//! id reports it either way, the caller having asked for that instance.
//!
//! RULE (3): `DeleteCapacityProviderSession` naming a session the provider never started is
//! refused `ResourceNotFoundException` (404) with `CapacityProviderSession not found: ` and the
//! session id the request carried, and the live session's instance keeps running; the live
//! session's own delete answers `Deprovisioning` and that instance reaches `terminated`.
//!
//! The rows of the first test span what rule (1) generalises over: the PLACEMENT the provider
//! configures (two providers, each with its own subnet, zone, security group and allowed
//! instance type) and whether the runtime names a provider at all. Every expected tag key,
//! status word and sentence is written out here rather than taken from a service's own
//! constant: a case that re-used the implementation's literal would assert nothing about it.
//!
//! Nothing here waits a fixed length of time: each leg looks again for the CONDITION it needs
//! until a generous deadline passes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The `@httpLabel` percent-encoder the AgentCore data-plane suites share.
use crate::bedrock_agentcore_data_plane_parent_resources::label;
// The ONE percent-encoder and element readers this test crate keeps for query suites.
use crate::query_wire::{block_of, blocks_of, element, elements, form_encode, items_of};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The API version every ec2Query request here carries.
const EC2_API_VERSION: &str = "2016-11-15";

/// The signing name both AgentCore planes share (`sigv4Name: bedrock-agentcore`): the route
/// decides which of the two serves a request.
const AGENTCORE: &str = "bedrock-agentcore";

/// The service principal an operator or execution role of AgentCore has to admit, and the
/// principal a managed instance of this service names as its operator.
const AGENTCORE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// The bucket the agent's code is stored in.
const CODE_BUCKET: &str = "agentcore-capacity-provider-code";

/// The `AgentManagedRuntimeType` the deployed code is run under.
const PYTHON_RUNTIME: &str = "PYTHON_3_13";

/// The `OperatingSystem` every capacity provider here launches its instances with.
const OPERATING_SYSTEM: &str = "LINUX_X86_64";

/// The two tags AWS records on the managed instance of a capacity provider session.
const CAPACITY_PROVIDER_ID_TAG: &str = "bedrock-agentcore:capacity-provider-id";
const RUNTIME_SESSION_ID_TAG: &str = "bedrock-agentcore:runtime-session-id";

/// The status `DeleteCapacityProviderSession` answers for a session whose compute is being
/// given up, one of `CapacityProviderSessionStatus`'s own values.
const DEPROVISIONING: &str = "Deprovisioning";

/// The whole sentence a delete naming a session the provider never started is refused with,
/// around the session id the request carried.
const SESSION_NOT_FOUND_PREFIX: &str = "CapacityProviderSession not found: ";

/// The instance states Amazon EC2 reports for a machine that is up and for one it has
/// released (`instance-state-name`: `pending | running | shutting-down | terminated |
/// stopping | stopped`).
const RUNNING: &str = "running";
const TERMINATED: &str = "terminated";

/// How long a leg looks for the condition it needs, and how often it looks again. The deadline
/// is generous and only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// The deployed agent: it reports the host it is running on, which is the machine the session
/// is served by, and counts the invocations the PROCESS it runs in has served, which is what
/// tells one process from a fresh one.
const AGENT_SOURCE: &str = r#"
"""A probe agent that reports its host and what its own process has served."""

import socket

_served = 0


def answer(payload, context):
    global _served
    _served += 1
    return {"host": socket.gethostname(), "served": _served}
"#;

/// The whole emulator over one engine, exactly as the binary assembles it.
fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request. The signature is never checked: authentication is off above.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One form body: the action, the version and the parameters.
fn form(action: &str, version: &str, params: &[(String, String)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// Send one form-encoded request to the service `signing_name` addresses.
async fn send_form(
    router: &MultiServiceRouter,
    signing_name: &str,
    host: &str,
    body: String,
) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One Amazon EC2 action that must succeed, as the text it answered.
async fn ec2(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let host = format!("ec2.{REGION}.amazonaws.com");
    let (status, body) = send_form(router, "ec2", &host, form(action, EC2_API_VERSION, params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// One IAM action that must succeed, as the text it answered.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = send_form(
        router,
        "iam",
        "iam.amazonaws.com",
        form(action, "2010-05-08", params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: IAM {action} must succeed, got {status} with {body}"
    );
    body
}

/// One JSON request to a REST service of this emulator, answered as `(status, document)`.
async fn rest(
    router: &MultiServiceRouter,
    signing_name: &str,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization(signing_name));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(request.body(Bytes::from(body)).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
    };
    (status, parsed)
}

/// The IAM role AgentCore manages the capacity provider as, and runs the agent as: one role
/// whose trust policy admits this service's principal, created through IAM itself.
async fn given_role(router: &MultiServiceRouter, name: &str) -> String {
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": AGENTCORE_PRINCIPAL},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let answered = iam(
        router,
        "setup",
        "CreateRole",
        &[p("RoleName", name), p("AssumeRolePolicyDocument", policy)],
    )
    .await;
    element(&answered, "Arn")
}

/// The agent's module, stored where a deployment's artifact names it.
async fn given_artifact(router: &MultiServiceRouter, prefix: &str) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let (created, body) = rest(
        router,
        "s3",
        &host,
        "PUT",
        &format!("/{CODE_BUCKET}"),
        &[],
        Vec::new(),
    )
    .await;
    assert!(
        created == 200 || created == 409,
        "setup: CreateBucket must be served, got {created} with {body}"
    );
    let (stored, body) = rest(
        router,
        "s3",
        &host,
        "PUT",
        &format!("/{CODE_BUCKET}/{prefix}main.py"),
        &[("content-type", "text/x-python")],
        AGENT_SOURCE.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(
        stored, 200,
        "setup: PutObject must succeed, got {stored} with {body}"
    );
}

/// One VPC with one subnet in `zone` and one security group, all minted by Amazon EC2 itself,
/// so every id a capacity provider names is one that service really holds.
async fn given_network(router: &MultiServiceRouter, case: &str, row: &Row) -> Network {
    let vpc = element(
        &ec2(router, case, "CreateVpc", &[p("CidrBlock", row.vpc_cidr)]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            case,
            "CreateSubnet",
            &[
                p("VpcId", vpc.clone()),
                p("CidrBlock", row.subnet_cidr),
                p("AvailabilityZone", row.zone),
            ],
        )
        .await,
        "subnetId",
    );
    let group = element(
        &ec2(
            router,
            case,
            "CreateSecurityGroup",
            &[
                p("VpcId", vpc.clone()),
                p("GroupName", row.group_name),
                p("GroupDescription", "the capacity provider own group"),
            ],
        )
        .await,
        "groupId",
    );
    Network { vpc, subnet, group }
}

/// The network one capacity provider launches into.
#[derive(Debug, Clone)]
struct Network {
    vpc: String,
    subnet: String,
    group: String,
}

/// `PUT /capacity-providers` — the control plane's `CreateCapacityProvider` over `network`,
/// answering the `(capacityProviderId, capacityProviderArn)` that service minted.
async fn create_capacity_provider(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    operator_role_arn: &str,
    network: &Network,
    instance_type: &str,
) -> (String, String) {
    let payload = json!({
        "name": name,
        "permissionsConfiguration": {
            "capacityProviderOperatorRoleArn": operator_role_arn,
        },
        "computeConfiguration": {
            "ec2Configuration": {
                "launchTemplateSource": {
                    "launchParameters": {
                        "operatingSystem": OPERATING_SYSTEM,
                        "instanceRequirements": {"allowedInstanceTypes": [instance_type]},
                    }
                },
                "vpcConfiguration": {
                    "subnets": [network.subnet],
                    "securityGroups": [network.group],
                },
            }
        },
    });
    let (status, created) = rest(
        router,
        AGENTCORE,
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/capacity-providers",
        &[("content-type", "application/json")],
        payload.to_string().into_bytes(),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: CreateCapacityProvider must be accepted, got {status} with {created}"
    );
    let read = |member: &str| {
        created[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateCapacityProvider answers {member}: {created}")
            })
            .to_string()
    };
    (read("capacityProviderId"), read("capacityProviderArn"))
}

/// `PUT /runtimes/` — the control plane's `CreateAgentRuntime`, bound to `capacity_provider_arn`
/// when the row names one, answering the ARN that service minted.
async fn create_runtime(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    prefix: &str,
    capacity_provider_arn: Option<&str>,
) -> String {
    let mut payload = json!({
        "agentRuntimeName": name,
        "roleArn": role_arn,
        "agentRuntimeArtifact": {
            "codeConfiguration": {
                "code": {"s3": {"bucket": CODE_BUCKET, "prefix": prefix}},
                "runtime": PYTHON_RUNTIME,
                "entryPoint": ["main.py", "answer"],
            }
        },
        "networkConfiguration": {"networkMode": "PUBLIC"},
    });
    if let Some(arn) = capacity_provider_arn {
        payload["capacityProviderConfiguration"] = json!({"capacityProviderArn": arn});
    }
    let (status, created) = rest(
        router,
        AGENTCORE,
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[("content-type", "application/json")],
        payload.to_string().into_bytes(),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: CreateAgentRuntime must be accepted, got {status} with {created}"
    );
    created["agentRuntimeArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentRuntime answers an ARN: {created}"))
        .to_string()
}

/// `POST /runtimes/{agentRuntimeArn}/invocations` under `session`, answered as the document the
/// deployed agent returned.
async fn invoke(
    router: &MultiServiceRouter,
    case: &str,
    agent_runtime_arn: &str,
    session: &str,
) -> Value {
    let (status, answered) = rest(
        router,
        AGENTCORE,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "POST",
        &format!("/runtimes/{}/invocations", label(agent_runtime_arn)),
        &[
            ("content-type", "application/json"),
            ("accept", "application/json"),
            ("x-amzn-bedrock-agentcore-runtime-session-id", session),
        ],
        json!({"prompt": "where are you running"}).to_string().into_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the invocation must be served, got {status} with {answered}"
    );
    answered
}

/// `DELETE /capacity-providers/{id}/sessions/{sessionId}`, answered as `(status, document)`.
async fn delete_session(
    router: &MultiServiceRouter,
    capacity_provider_id: &str,
    session_id: &str,
) -> (u16, Value) {
    rest(
        router,
        AGENTCORE,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "DELETE",
        &format!(
            "/capacity-providers/{}/sessions/{}",
            label(capacity_provider_id),
            label(session_id)
        ),
        &[],
        Vec::new(),
    )
    .await
}

/// The instance ids Amazon EC2 answers for the capacity provider `capacity_provider_id`,
/// through the tag its managed instances carry — with managed resources asked for, or without.
async fn tagged_instances(
    router: &MultiServiceRouter,
    case: &str,
    capacity_provider_id: &str,
    include_managed: bool,
) -> Vec<String> {
    let mut params = vec![
        p("Filter.1.Name", format!("tag:{CAPACITY_PROVIDER_ID_TAG}")),
        p("Filter.1.Value.1", capacity_provider_id),
    ];
    if include_managed {
        params.push(p("IncludeManagedResources", "true"));
    }
    let mut ids = elements(&ec2(router, case, "DescribeInstances", &params).await, "instanceId");
    ids.sort();
    ids.dedup();
    ids
}

/// Look again until exactly one managed instance is listed for `capacity_provider_id`, and
/// answer its id.
async fn one_managed_instance(
    router: &MultiServiceRouter,
    case: &str,
    capacity_provider_id: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let ids = tagged_instances(router, case, capacity_provider_id, true).await;
        if ids.len() == 1 {
            if let Some(id) = ids.first() {
                return id.clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected exactly one managed instance for \
             {capacity_provider_id}, got {ids:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// What Amazon EC2 reports about ONE instance, read out of a `DescribeInstances` that named
/// exactly that instance, so every member belongs to it.
#[derive(Debug, Clone)]
struct Instance {
    state: String,
    instance_type: String,
    subnet_id: String,
    vpc_id: String,
    private_dns_name: String,
    security_groups: Vec<String>,
    tags: BTreeMap<String, String>,
    /// The `(managed, principal, hiddenByDefault)` of every `operator` the answer carries:
    /// the instance's own and those of the interfaces it holds, an answer naming ONE instance
    /// carrying no other resource's.
    operators: Vec<(String, String, String)>,
}

/// `DescribeInstances` naming `instance_id` alone — WITHOUT asking for managed resources, so
/// what it answers is also the reading of "an instance the request names is reported either
/// way".
async fn described_instance(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> Instance {
    let body = ec2(
        router,
        case,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    let first = |name: &str| elements(&body, name).into_iter().next().unwrap_or_default();
    let state = block_of(&body, "instanceState")
        .and_then(|state| elements(state, "name").into_iter().next())
        .unwrap_or_default();
    let operators: Vec<(String, String, String)> = blocks_of(&body, "operator")
        .into_iter()
        .map(|operator| {
            let read = |name: &str| {
                elements(operator, name)
                    .into_iter()
                    .next()
                    .unwrap_or_default()
            };
            (read("managed"), read("principal"), read("hiddenByDefault"))
        })
        .collect();
    // Every `groupId` of an answer that named ONE instance belongs to that instance: its own
    // group set and the set of the interfaces it holds, which are the groups it was launched
    // with. Read over the whole answer rather than from the first `groupSet`, because the
    // RESERVATION carries an empty group set of its own ahead of the instance's.
    let mut security_groups = elements(&body, "groupId");
    security_groups.sort();
    security_groups.dedup();
    let tags = block_of(&body, "tagSet")
        .map(|tag_set| {
            items_of(tag_set)
                .into_iter()
                .filter_map(|item| {
                    let key = elements(item, "key").into_iter().next()?;
                    let value = elements(item, "value").into_iter().next()?;
                    Some((key, value))
                })
                .collect()
        })
        .unwrap_or_default();
    Instance {
        state,
        instance_type: first("instanceType"),
        subnet_id: first("subnetId"),
        vpc_id: first("vpcId"),
        private_dns_name: first("privateDnsName"),
        security_groups,
        tags,
        operators,
    }
}

/// Look again until the instance `instance_id` reports `state`, and answer what it reports
/// then — the move is owed on Amazon EC2's own clock, so this waits for the OUTCOME.
async fn instance_in_state(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    state: &str,
) -> Instance {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = described_instance(router, case, instance_id).await;
        if reported.state == state {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {instance_id} to reach {state:?}, got {reported:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Whether `instance_id` has the form Amazon EC2 issues: `i-` and 8 to 17 lowercase hexadecimal
/// digits.
fn well_formed_instance_id(instance_id: &str) -> bool {
    let Some(digits) = instance_id.strip_prefix("i-") else {
        return false;
    };
    (8..=17).contains(&digits.len())
        && digits
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// One row of the placement table: the provider a session is run by and what it configures.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    provider_name: &'static str,
    runtime_name: &'static str,
    prefix: &'static str,
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    zone: &'static str,
    group_name: &'static str,
    instance_type: &'static str,
    session: &'static str,
}

/// RULE (1) and RULE (2): a capacity-provider-backed session runs on exactly one managed
/// instance of the provider's own placement, which is hidden from a plain describe and listed
/// when managed resources are asked for; a second invocation of the session runs on the same
/// one, and a runtime bound to no provider launches none.
#[tokio::test]
async fn a_capacity_provider_backed_session_runs_on_one_hidden_managed_instance() {
    let router = router();
    let role = given_role(&router, "AgentCoreCapacityProviderOperator").await;
    // The rows differ in every part of the placement the rule generalises over: the subnet and
    // its zone, the security group, and the instance type the provider allows.
    let rows = [
        Row {
            case: "a provider in its own subnet on m5.large",
            provider_name: "sessionHostOne",
            runtime_name: "sessionHostRuntimeOne",
            prefix: "session-host-one/",
            vpc_cidr: "10.10.0.0/16",
            subnet_cidr: "10.10.1.0/24",
            zone: "us-east-1a",
            group_name: "session-host-one",
            instance_type: "m5.large",
            session: "capacity-provider-session-one-0000",
        },
        Row {
            case: "a second provider in another subnet on c5.xlarge",
            provider_name: "sessionHostTwo",
            runtime_name: "sessionHostRuntimeTwo",
            prefix: "session-host-two/",
            vpc_cidr: "10.20.0.0/16",
            subnet_cidr: "10.20.2.0/24",
            zone: "us-east-1b",
            group_name: "session-host-two",
            instance_type: "c5.xlarge",
            session: "capacity-provider-session-two-0000",
        },
    ];
    for row in rows {
        let case = row.case;
        given_artifact(&router, row.prefix).await;
        let network = given_network(&router, case, &row).await;
        let (provider_id, provider_arn) = create_capacity_provider(
            &router,
            case,
            row.provider_name,
            &role,
            &network,
            row.instance_type,
        )
        .await;
        let runtime = create_runtime(
            &router,
            case,
            row.runtime_name,
            &role,
            row.prefix,
            Some(&provider_arn),
        )
        .await;

        // No instance exists for the provider before the session is invoked: the positive read
        // below is evidence rather than a vacuous one.
        let before = tagged_instances(&router, case, &provider_id, true).await;
        assert!(
            before.is_empty(),
            "case {case:?}: expected no managed instance before the first invocation, got \
             {before:?}"
        );

        let answered = invoke(&router, case, &runtime, row.session).await;
        let reported_host = answered["host"].as_str().unwrap_or_default().to_string();
        let first_served = answered["served"].as_i64().unwrap_or_default();
        assert_eq!(
            first_served, 1,
            "case {case:?}: expected the session's first invocation to be the first its process \
             served, got {answered}"
        );
        let instance_id = one_managed_instance(&router, case, &provider_id).await;
        assert!(
            well_formed_instance_id(&instance_id),
            "case {case:?}: expected an i- instance id of 8 to 17 hex digits, got \
             {instance_id:?}"
        );
        let instance = instance_in_state(&router, case, &instance_id, RUNNING).await;
        assert_eq!(
            instance.instance_type, row.instance_type,
            "case {case:?}: expected the provider's own instance type {:?}, got {:?}",
            row.instance_type, instance.instance_type
        );
        assert_eq!(
            instance.subnet_id, network.subnet,
            "case {case:?}: expected the provider's own subnet {:?}, got {:?}",
            network.subnet, instance.subnet_id
        );
        assert_eq!(
            instance.vpc_id, network.vpc,
            "case {case:?}: expected the provider's own VPC {:?}, got {:?}",
            network.vpc, instance.vpc_id
        );
        assert!(
            instance.security_groups.contains(&network.group),
            "case {case:?}: expected the provider's own security group {:?} among {:?}",
            network.group, instance.security_groups
        );
        assert_eq!(
            instance.tags.get(CAPACITY_PROVIDER_ID_TAG).map(String::as_str),
            Some(provider_id.as_str()),
            "case {case:?}: expected the provider id under {CAPACITY_PROVIDER_ID_TAG}, got {:?}",
            instance.tags
        );
        assert_eq!(
            instance.tags.get(RUNTIME_SESSION_ID_TAG).map(String::as_str),
            Some(row.session),
            "case {case:?}: expected the session id under {RUNTIME_SESSION_ID_TAG}, got {:?}",
            instance.tags
        );
        assert!(
            instance.operators.contains(&(
                "true".to_string(),
                AGENTCORE_PRINCIPAL.to_string(),
                "true".to_string(),
            )),
            "case {case:?}: expected the instance to report that {AGENTCORE_PRINCIPAL} manages \
             and hides it, got {:?}",
            instance.operators
        );
        assert_eq!(
            reported_host, instance.private_dns_name,
            "case {case:?}: expected the agent to report the instance's own host {:?}, got {:?}",
            instance.private_dns_name, reported_host
        );

        // RULE (2): the same filtered read WITHOUT managed resources lists none of them.
        let plain = tagged_instances(&router, case, &provider_id, false).await;
        assert!(
            plain.is_empty(),
            "case {case:?}: expected a plain DescribeInstances to list no managed instance, got \
             {plain:?}"
        );

        // A second invocation of the SAME session runs on the instance it already has, and
        // reaches the PROCESS that instance is already running the agent in: the session is
        // sticky, so the count that process keeps advances instead of starting over.
        let again = invoke(&router, case, &runtime, row.session).await;
        assert_eq!(
            again["host"].as_str().unwrap_or_default(),
            instance.private_dns_name,
            "case {case:?}: expected the second invocation on the same host {:?}, got {again}",
            instance.private_dns_name
        );
        assert_eq!(
            again["served"].as_i64().unwrap_or_default(),
            first_served + 1,
            "case {case:?}: expected the second invocation to reach the process the first one \
             started, which has then served {} invocations, got {again}",
            first_served + 1
        );
        let held = tagged_instances(&router, case, &provider_id, true).await;
        assert_eq!(
            held,
            vec![instance_id.clone()],
            "case {case:?}: expected the session to keep its one instance, got {held:?}"
        );

        // And a runtime bound to NO capacity provider launches no managed instance at all.
        let plain_runtime = create_runtime(
            &router,
            case,
            &format!("{}Plain", row.runtime_name),
            &role,
            row.prefix,
            None,
        )
        .await;
        invoke(&router, case, &plain_runtime, "capacity-provider-session-none-00").await;
        let after = tagged_instances(&router, case, &provider_id, true).await;
        assert_eq!(
            after,
            vec![instance_id],
            "case {case:?}: expected no further managed instance for a runtime bound to no \
             provider, got {after:?}"
        );
    }
}

/// RULE (3): a delete naming a session the provider never started is refused and leaves the
/// live session's instance running; the live session's own delete answers `Deprovisioning` and
/// terminates it, and a repeat of that delete answers the same.
#[tokio::test]
async fn deleting_a_capacity_provider_session_deprovisions_its_managed_instance() {
    let case = "the session's own delete";
    let router = router();
    let role = given_role(&router, "AgentCoreSessionDeleteOperator").await;
    let prefix = "session-delete/";
    given_artifact(&router, prefix).await;
    let row = Row {
        case,
        provider_name: "sessionDeleteProvider",
        runtime_name: "sessionDeleteRuntime",
        prefix,
        vpc_cidr: "10.30.0.0/16",
        subnet_cidr: "10.30.3.0/24",
        zone: "us-east-1a",
        group_name: "session-delete",
        instance_type: "m5.large",
        session: "capacity-provider-session-delete-0",
    };
    let network = given_network(&router, case, &row).await;
    let (provider_id, provider_arn) = create_capacity_provider(
        &router,
        case,
        row.provider_name,
        &role,
        &network,
        row.instance_type,
    )
    .await;
    let runtime = create_runtime(
        &router,
        case,
        row.runtime_name,
        &role,
        prefix,
        Some(&provider_arn),
    )
    .await;
    let session = row.session;
    invoke(&router, case, &runtime, session).await;
    let instance_id = one_managed_instance(&router, case, &provider_id).await;
    instance_in_state(&router, case, &instance_id, RUNNING).await;

    // A session this provider never started addresses nothing, and the live session's instance
    // is untouched by the refusal.
    let unstarted = "capacity-provider-session-never-0";
    let (status, refused) = delete_session(&router, &provider_id, unstarted).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected HTTP 404 for a session that was never started, got {status} \
         with {refused}"
    );
    assert_eq!(
        refused["message"].as_str().unwrap_or_default(),
        format!("{SESSION_NOT_FOUND_PREFIX}{unstarted}"),
        "case {case:?}: expected the refusal to name the session the request carried, got \
         {refused}"
    );
    let kept = described_instance(&router, case, &instance_id).await;
    assert_eq!(
        kept.state, RUNNING,
        "case {case:?}: expected the live session's instance to keep running, got {kept:?}"
    );

    // The live session's own delete gives that compute up.
    for attempt in ["the first delete", "a repeat of the same delete"] {
        let (status, answered) = delete_session(&router, &provider_id, session).await;
        assert_eq!(
            status, 202,
            "case {attempt:?}: expected HTTP 202 from the delete, got {status} with {answered}"
        );
        assert_eq!(
            answered["status"].as_str().unwrap_or_default(),
            DEPROVISIONING,
            "case {attempt:?}: expected status {DEPROVISIONING:?}, got {answered}"
        );
        assert_eq!(
            answered["sessionId"].as_str().unwrap_or_default(),
            session,
            "case {attempt:?}: expected the session the request named, got {answered}"
        );
        assert_eq!(
            answered["capacityProviderArn"].as_str().unwrap_or_default(),
            provider_arn,
            "case {attempt:?}: expected the provider's own ARN, got {answered}"
        );
    }
    let gone = instance_in_state(&router, case, &instance_id, TERMINATED).await;
    assert_eq!(
        gone.state, TERMINATED,
        "case {case:?}: expected the session's instance to be terminated, got {gone:?}"
    );
}
