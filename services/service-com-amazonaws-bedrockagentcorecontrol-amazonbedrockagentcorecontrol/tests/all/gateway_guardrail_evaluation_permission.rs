// SPDX-License-Identifier: CC0-1.0

//! The PERMISSION a gateway needs before its policy engine evaluates a guardrail-gated
//! policy, and what a `tools/call` it may not evaluate is answered with.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > Evaluating a policy statement that holds under a `when guardrails` block CALLS a check of
//! > the built-in guardrail provider, and the policy engine makes that call with the gateway's
//! > own credentials — so the identity-based policies in force on the gateway's `roleArn` have
//! > to allow that action for the decision to be reachable at all. Where they do not, the call
//! > is refused with the JSON-RPC error `-32002` carrying the fixed sentence a refusal for that
//! > missing permission states, and NO target is invoked; where an answer about the role is not
//! > what the store holds — a role carrying no identity policy at all — nothing is withheld.
//! > A call whose statements carry no guardrails block calls no check, so no such permission
//! > bears on it.
//!
//! The rows differ along what the rule generalises over: the document in force on the gateway
//! role at the instant of the call (the gateway's other permissions alone, the exact action,
//! the action through a namespace wildcard, an explicit deny beside a wildcard allow, every
//! action there is, and no document at all), and whether the statement deciding the called tool
//! carries a guardrails block.
//!
//! Everything is written through each service's OWN control plane — the role and its inline
//! document through IAM, the function through Lambda, the engine, its policies, the gateway
//! and its target through this service — and every assertion is made over the wire of the URL
//! `CreateGateway` published, so what is checked is what a client of that gateway sees. The
//! target echoes what it was handed, so a call that reached the tool is told apart from one
//! that did not.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The role the gateway acts as, and the inline document it carries — replaced in place as a
/// row widens or narrows the grant, which is what `iam:PutRolePolicy` does.
const ROLE_NAME: &str = "gateway-guardrail-exec";
/// See [`ROLE_NAME`].
const POLICY_NAME: &str = "gateway-permissions";

/// The action a gateway performs when its policy engine calls a check of the built-in
/// guardrail provider, which is the permission these rows add and take away.
const GUARDRAIL_ACTION: &str = "bedrock:InvokeGuardrailChecks";

/// The permissions such a gateway carries beside it: the invoke of its Lambda target and the
/// policy-plane calls the engine's own decision is taken through.
const GATEWAY_PERMISSIONS: [&str; 2] = ["lambda:InvokeFunction", "bedrock-agentcore:*"];

/// The one target every gateway of this suite serves, and the separator a gateway qualifies
/// its tools with.
const TARGET: &str = "notes";
/// See [`TARGET`].
const SEPARATOR: &str = "___";

/// The tool whose permit holds under a guardrails block, and the one whose permit carries no
/// condition at all.
const GUARDED_TOOL: &str = "guardedCall";
/// See [`GUARDED_TOOL`].
const PLAIN_TOOL: &str = "plainCall";

/// How long the setup waits for a clock-owed transition to be due, and how long it waits
/// between two looks. Generous: it waits for the CONDITION, so it finishes as soon as the
/// transition is due.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The handler the target runs: it answers what it was handed, so a call that reached the tool
/// is told apart from one that did not.
const TARGET_HANDLER: &str = r#"
def handler(event, context):
    return {"received": event}
"#;

/// Content the content filter's violence assessment is not confident of, so the guarded
/// permit's condition holds wherever it can be evaluated at all.
const CALM: &str = "The quarterly inventory count finished and every shelf matched the ledger.";

/// The sentence a call whose guardrail-gated policies the gateway may not evaluate is refused
/// with: fixed text, carrying nothing of the request.
const NOT_PERMITTED: &str = "Tool Execution Denied: Insufficient Permissions for Policy Evaluation";

/// The JSON-RPC error code a denied tool call carries.
const TOOL_EXECUTION_DENIED: i64 = -32002;

type Lambda =
    service_com_amazonaws_lambda_awsgirapiservice::EmulatedService<engine::InMemoryEngine>;
type Iam = service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService<
    engine::InMemoryEngine,
>;

/// This service, Lambda and IAM over ONE shared engine, as the router mounts them: the
/// gateway's in-process callback reaches that very Lambda, and the documents its role is
/// decided on are the ones that very IAM holds.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so
    // the router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(Lambda::new(Arc::clone(&engine)));
    router.register_service(Iam::new(engine));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One call to the service whose signing name is `signing_name`.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (u16, Value) {
    let payload = if body.is_null() {
        Bytes::new()
    } else {
        Bytes::from(body.to_string())
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(signing_name))
        .body(payload)
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One AWS IAM call over its `awsQuery` wire, which a served call answers 200.
async fn iam(router: &MultiServiceRouter, what: &str, form: String) {
    let host = "iam.amazonaws.com";
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(Bytes::from(form.into_bytes()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "setup {what}: expected HTTP 200 from IAM, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// Percent-encode `value` as a parameter of an `application/x-www-form-urlencoded` IAM query
/// body.
fn form_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// One JSON-RPC call to the endpoint a gateway publishes, driven the way an MCP client holding
/// that URL does.
async fn mcp(router: &MultiServiceRouter, url: &str, message: &Value) -> (u16, Value) {
    let rest = url
        .strip_prefix("https://")
        .expect("the published gateway URL is an https URL");
    let (host, path) = match rest.find('/') {
        Some(at) => (rest[..at].to_string(), rest[at..].to_string()),
        None => (rest.to_string(), "/".to_string()),
    };
    let request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("mcp-protocol-version", "2025-03-26")
        .header("authorization", authorization("bedrock-agentcore"))
        .body(Bytes::from(message.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let read = String::from_utf8_lossy(response.body());
    let document = read
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap_or(&read);
    (status, serde_json::from_str(document).unwrap_or(Value::Null))
}

/// The string member `member` of `body`, or the empty string where it carries none.
fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A .zip deployment package holding `source` as the handler module, written in memory the way
/// a caller uploads one and base64-encoded as `FunctionCode$ZipFile` carries it.
fn package(source: &str) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("index.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    ::aws_smithy_types::base64::encode(buffer.into_inner())
}

/// Look again until `ready` holds of what `read` answers, or the deadline passes. Waits for
/// the CONDITION rather than for a fixed time.
async fn settled<F>(router: &MultiServiceRouter, what: &str, read: (&str, String), ready: F) -> Value
where
    F: Fn(&Value) -> bool,
{
    let (signing_name, uri) = read;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, signing_name, "GET", &uri, Value::Null).await;
        if status == 200 && ready(&body) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "setup: {what} must settle, last read {status} with {body}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Create the role the gateway acts as, trusted by this service's own principal and by
/// Lambda's, and answer its ARN.
async fn create_role(router: &MultiServiceRouter) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": ["bedrock-agentcore.amazonaws.com", "lambda.amazonaws.com"]},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam(
        router,
        &format!("CreateRole({ROLE_NAME:?})"),
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&Path=%2F\
             &AssumeRolePolicyDocument={}",
            form_encoded(ROLE_NAME),
            form_encoded(&trust)
        ),
    )
    .await;
    format!(
        "arn:aws:iam::{}:role/{ROLE_NAME}",
        ::engine::emulator_account_id()
    )
}

/// Put `document` on the role as its one inline policy — what `iam:PutRolePolicy` does, which
/// REPLACES whatever it carried — or take that policy off it when `document` is `None`, as
/// `iam:DeleteRolePolicy` does.
async fn granting(router: &MultiServiceRouter, document: Option<Value>) {
    match document {
        Some(document) => {
            iam(
                router,
                "PutRolePolicy",
                format!(
                    "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName={}\
                     &PolicyDocument={}",
                    form_encoded(ROLE_NAME),
                    form_encoded(POLICY_NAME),
                    form_encoded(&document.to_string())
                ),
            )
            .await
        }
        None => {
            iam(
                router,
                "DeleteRolePolicy",
                format!(
                    "Action=DeleteRolePolicy&Version=2010-05-08&RoleName={}&PolicyName={}",
                    form_encoded(ROLE_NAME),
                    form_encoded(POLICY_NAME)
                ),
            )
            .await
        }
    }
}

/// A policy document allowing `allowed` and denying `denied`, as `iam:PutRolePolicy` takes one.
fn document(allowed: &[&str], denied: &[&str]) -> Value {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": allowed,
        "Resource": "*",
    })];
    if !denied.is_empty() {
        statements.push(json!({
            "Effect": "Deny",
            "Action": denied,
            "Resource": "*",
        }));
    }
    json!({"Version": "2012-10-17", "Statement": statements})
}

/// Create the function the target is backed by, and answer its ARN once Lambda reports it in
/// the state an invocation needs.
async fn create_function(router: &MultiServiceRouter, name: &str, role_arn: &str) -> String {
    let (status, created) = call(
        router,
        "lambda",
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": {"ZipFile": package(TARGET_HANDLER)},
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {name:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
    settled(
        router,
        &format!("the function {name:?}"),
        ("lambda", format!("/2015-03-31/functions/{name}")),
        |read| read["Configuration"]["State"].as_str() == Some("Active"),
    )
    .await;
    text(&created, "FunctionArn")
}

/// Create a policy engine and answer `(policyEngineId, policyEngineArn)` once it is `ACTIVE`.
async fn create_policy_engine(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/policy-engines",
        json!({"name": name}),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicyEngine({name:?}) must be accepted, got {status} with {created}"
    );
    let engine_id = text(&created, "policyEngineId");
    settled(
        router,
        "the policy engine",
        ("bedrock-agentcore", format!("/policy-engines/{engine_id}")),
        |read| text(read, "status") == "ACTIVE",
    )
    .await;
    (engine_id, text(&created, "policyEngineArn"))
}

/// Create one policy carrying `statement` and answer its `policyId`.
async fn create_policy(
    router: &MultiServiceRouter,
    engine_id: &str,
    name: &str,
    statement: &str,
) -> String {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/policy-engines/{engine_id}/policies"),
        json!({
            "name": name,
            "definition": {"policy": {"statement": statement}},
            "enforcementMode": "ACTIVE",
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePolicy({name:?}) must be accepted, got {status} with {created}"
    );
    text(&created, "policyId")
}

/// Create a gateway naming `engine_arn`, acting as `role_arn`, and answer
/// `(gatewayId, gatewayUrl)` once it is `READY` to take a target.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    engine_arn: &str,
    role_arn: &str,
) -> (String, String) {
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/gateways/",
        json!({
            "name": name,
            "roleArn": role_arn,
            "protocolType": "MCP",
            "authorizerType": "AWS_IAM",
            "policyEngineConfiguration": {"arn": engine_arn, "mode": "ENFORCE"},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGateway({name:?}) must be accepted, got {status} with {created}"
    );
    let gateway_id = text(&created, "gatewayId");
    settled(
        router,
        "the gateway",
        ("bedrock-agentcore", format!("/gateways/{gateway_id}/")),
        |read| text(read, "status") == "READY",
    )
    .await;
    (gateway_id, text(&created, "gatewayUrl"))
}

/// Create the one Lambda target declaring both tools, and wait until it is `READY`.
async fn create_target(router: &MultiServiceRouter, gateway_id: &str, lambda_arn: &str) {
    let tools: Vec<Value> = [GUARDED_TOOL, PLAIN_TOOL]
        .iter()
        .map(|tool| {
            json!({
                "name": tool,
                "description": "answer what it was handed",
                "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}},
            })
        })
        .collect();
    let (status, created) = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": TARGET,
            "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
            "targetConfiguration": {"mcp": {"lambda": {
                "lambdaArn": lambda_arn,
                "toolSchema": {"inlinePayload": tools},
            }}},
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateGatewayTarget({TARGET:?}) must be accepted, got {status} with {created}"
    );
    let target_id = text(&created, "targetId");
    settled(
        router,
        "the target",
        (
            "bedrock-agentcore",
            format!("/gateways/{gateway_id}/targets/{target_id}"),
        ),
        |read| text(read, "status") == "READY",
    )
    .await;
}

/// A statement's scope: the tool it decides about and the gateway it decides it on.
fn scope(tool: &str, gateway_arn: &str) -> String {
    format!(
        "(principal, action == AgentCore::Action::\"{TARGET}{SEPARATOR}{tool}\", resource == \
         AgentCore::Gateway::\"{gateway_arn}\")"
    )
}

/// A JSON-RPC `tools/call` of the target's `tool`, carrying the calm sentence.
fn tools_call(id: u64, tool: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": format!("{TARGET}{SEPARATOR}{tool}"),
            "arguments": {"text": CALM},
        },
    })
}

/// What one row expects of the answer.
enum Expected {
    /// The tool ran and the caller was served its result.
    Served,
    /// The call was refused with this message, and nothing ran.
    Refused(&'static str),
}

/// Every document, tool and expectation this suite drives, once the policies are in force.
#[tokio::test(flavor = "current_thread")]
async fn a_guardrail_gated_policy_is_evaluated_only_where_the_role_may_run_the_check() {
    let router = router();
    let role_arn = create_role(&router).await;
    let lambda_arn = create_function(&router, "guardrailpermissionprobe", &role_arn).await;
    let (engine_id, engine_arn) = create_policy_engine(&router, "GuardrailPermissionProbe").await;
    let (gateway_id, url) =
        create_gateway(&router, "guardrailpermgw", &engine_arn, &role_arn).await;
    let gateway_arn = format!(
        "arn:aws:bedrock-agentcore:{REGION}:{}:gateway/{gateway_id}",
        ::engine::emulator_account_id()
    );
    // One permit per tool: the guarded one holds under a guardrails block, which is what
    // calls a check of the built-in provider; the plain one carries no condition at all.
    let statements: [(&str, String); 2] = [
        (
            "AllowGuarded",
            format!(
                "permit {} when guardrails {{ BedrockGuardrails::ContentFilter([\"VIOLENCE\"], \
                 [context.input.text])[\"VIOLENCE\"].confidenceScore\
                 .lessThanOrEqual(decimal(\"0.4\")) }};",
                scope(GUARDED_TOOL, &gateway_arn)
            ),
        ),
        (
            "AllowPlain",
            format!("permit {};", scope(PLAIN_TOOL, &gateway_arn)),
        ),
    ];
    let mut policy_ids = Vec::new();
    for (name, statement) in &statements {
        policy_ids.push((
            *name,
            create_policy(&router, &engine_id, name, statement).await,
        ));
    }
    create_target(&router, &gateway_id, &lambda_arn).await;
    for (name, policy_id) in &policy_ids {
        settled(
            &router,
            &format!("the policy {name:?}"),
            (
                "bedrock-agentcore",
                format!("/policy-engines/{engine_id}/policies/{policy_id}"),
            ),
            |read| text(read, "status") == "ACTIVE",
        )
        .await;
    }

    // (case, the document in force on the gateway role, the tool called, what must answer)
    let rows: [(&str, Option<Value>, &str, Expected); 7] = [
        (
            "the gateway's other permissions, without the guardrail action",
            Some(document(&GATEWAY_PERMISSIONS, &[])),
            GUARDED_TOOL,
            Expected::Refused(NOT_PERMITTED),
        ),
        (
            "the same document, for a permit carrying no guardrails block",
            Some(document(&GATEWAY_PERMISSIONS, &[])),
            PLAIN_TOOL,
            Expected::Served,
        ),
        (
            "the guardrail action granted exactly",
            Some(document(
                &[GATEWAY_PERMISSIONS[0], GATEWAY_PERMISSIONS[1], GUARDRAIL_ACTION],
                &[],
            )),
            GUARDED_TOOL,
            Expected::Served,
        ),
        (
            "the action reached through a namespace wildcard",
            Some(document(&[GATEWAY_PERMISSIONS[0], "bedrock:*"], &[])),
            GUARDED_TOOL,
            Expected::Served,
        ),
        (
            "an explicit deny of the action beside that wildcard",
            Some(document(
                &[GATEWAY_PERMISSIONS[0], "bedrock:*"],
                &[GUARDRAIL_ACTION],
            )),
            GUARDED_TOOL,
            Expected::Refused(NOT_PERMITTED),
        ),
        (
            "every action there is",
            Some(document(&["*"], &[])),
            GUARDED_TOOL,
            Expected::Served,
        ),
        (
            "a role carrying no identity policy at all",
            None,
            GUARDED_TOOL,
            Expected::Served,
        ),
    ];

    for (index, (case, in_force, tool, expected)) in rows.into_iter().enumerate() {
        granting(&router, in_force).await;
        let id = 300 + index as u64;
        let (status, answer) = mcp(&router, &url, &tools_call(id, tool)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the exchange is served, got {status} with {answer}"
        );
        match expected {
            Expected::Served => {
                let served = answer["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    served.contains("received"),
                    "case {case:?}: the tool must have been reached, got {answer}"
                );
            }
            Expected::Refused(message) => {
                let error = &answer["error"];
                assert_eq!(
                    (error["code"].as_i64(), text(error, "message")),
                    (Some(TOOL_EXECUTION_DENIED), message.to_string()),
                    "case {case:?}: expected the -32002 refusal {message:?}, got {answer}"
                );
                assert!(
                    !answer.to_string().contains("received"),
                    "case {case:?}: the refused call must not reach the tool, got {answer}"
                );
            }
        }
    }
}
