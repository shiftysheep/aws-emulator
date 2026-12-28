// SPDX-License-Identifier: CC0-1.0

//! WHO a gateway presents itself as when it reaches a target configured with the GATEWAY'S OWN
//! IAM ROLE.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A gateway target whose `credentialProviderConfigurations` name `GATEWAY_IAM_ROLE` is
//! > reached with the credentials of a SESSION OF THE GATEWAY'S OWN `roleArn` — an STS
//! > assumed-role session of that role — and never with the principal of whoever called the
//! > gateway. `CredentialProviderType` carries `GATEWAY_IAM_ROLE` and `CALLER_IAM_CREDENTIALS`
//! > as two distinct values
//! > (`smithy_query(query="shape",shape="CredentialProviderType")`), and a target's
//! > configurations "specify how the gateway authenticates with the target endpoint"
//! > (`smithy_query(query="doc",shape="CreateGatewayTargetRequest",
//! > member="credentialProviderConfigurations")`), so the first of the two must not present the
//! > caller's own identity. The rule holds for every target shape the gateway itself calls,
//! > whatever operation of it the call reaches.
//!
//! The rows differ along what the rule generalises over: the target configuration shape
//! (`mcp.openApiSchema`, reached by a `tools/call`, and `http.passthrough`, reached on the
//! target's own path), the operation that call makes (a `POST` carrying a JSON body and a `GET`
//! carrying a query parameter), and WHICH gateway serves it — two gateways created with two
//! different roles, one of them held under an IAM path, so the principal presented is read off
//! the gateway's own `roleArn` rather than off anything fixed.
//!
//! Lambda is mounted beside this service, so the endpoint every row reaches is a real function
//! URL of a real function whose `AuthType` is `AWS_IAM`: the principal asserted on is the one
//! that endpoint's own IAM authorizer resolved for the request the gateway made and echoed back
//! (`requestContext.authorizer.iam.userArn`), never a value this suite composed. The gateway
//! roles live in the IAM store of the SAME shared engine, which is where a session of one is
//! minted from.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;

use crate::gateway_http_target_interceptors::{
    call, create_function, dispatch, router_with_engine, settled, text, Answer,
};

/// The function every gateway here reaches: it answers the principal the function URL's own
/// `AWS_IAM` authorizer resolved for the request, beside the note and the path that request
/// carried — so one call shows who the gateway presented itself as AND that the request the
/// tool describes is the one that arrived.
const TARGET_HANDLER: &str = r#"
import json


def handler(event, context):
    authorizer = (event.get("requestContext") or {}).get("authorizer") or {}
    iam = authorizer.get("iam") or {}
    raw = event.get("body") or ""
    try:
        sent = json.loads(raw) if raw else {}
    except ValueError:
        sent = {}
    if not isinstance(sent, dict):
        sent = {}
    query = event.get("queryStringParameters") or {}
    return {
        "caller": iam.get("userArn"),
        "note": sent.get("note") or query.get("note"),
        "path": event.get("rawPath"),
    }
"#;

/// The inline document a gateway role carries, allowing the two actions a call of a function
/// URL is performed under on the one function behind every target here.
const POLICY_NAME: &str = "gateway-invoke-target";

/// How long a session minted for one outbound call may last, which every seeded role admits:
/// `Role$MaxSessionDuration`'s own minimum ("Minimum value of 3600", `UpdateRole`).
const SESSION_SECONDS: i32 = 3600;

/// The path at the target every row reaches, which the function echoes back as its `rawPath`.
const TARGET_PATH: &str = "/echo";

/// The separator a gateway qualifies an aggregated tool name with.
const SEPARATOR: &str = "___";

/// The function URL of `function`, whose `AuthType` is `AWS_IAM` — the endpoint whose own IAM
/// authorizer reports the principal that reached it.
async fn create_iam_function_url(router: &MultiServiceRouter, function: &str) -> String {
    let created = call(
        router,
        "lambda",
        "POST",
        &format!("/2021-10-31/functions/{function}/url"),
        json!({"AuthType": "AWS_IAM"}),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup {function:?}: expected HTTP 201 from CreateFunctionUrlConfig, got {} with {}",
        created.status, created.text
    );
    text(&created.body, "FunctionUrl")
}

/// Record the role `resource_path` names as `iam:CreateRole` records it, holding an inline
/// document that allows the actions a function-URL call is performed under on `function_arn`.
/// Answers the role's ARN.
///
/// `resource_path` is the ARN's resource after `role/`, so a role held under an IAM path is
/// recorded the way IAM holds one.
fn given_role(
    engine: &Arc<engine::InMemoryEngine>,
    resource_path: &str,
    function_arn: &str,
) -> String {
    let role_name = resource_path
        .rsplit('/')
        .next()
        .expect("a role resource names a role");
    let path = match resource_path.rsplit_once('/') {
        Some((leading, _)) => format!("/{leading}/"),
        None => "/".to_string(),
    };
    let role_arn = format!(
        "arn:aws:iam::{}:role/{resource_path}",
        ::engine::emulator_account_id()
    );
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.roles.insert(
        iam::name_key(role_name),
        Role {
            path,
            role_name: role_name.to_string(),
            role_id: sts::role_id(&role_arn),
            arn: role_arn.clone(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: Some(SESSION_SECONDS),
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
    store.role_inline_policies.insert(
        iam::name_key(role_name),
        BTreeMap::from([(
            iam::name_key(POLICY_NAME),
            iam::InlinePolicy {
                policy_name: POLICY_NAME.to_string(),
                policy_document: json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": ["lambda:InvokeFunctionUrl", "lambda:InvokeFunction"],
                        "Resource": function_arn,
                    }],
                })
                .to_string(),
            },
        )]),
    );
    role_arn
}

/// Create an `MCP` gateway authorized by IAM whose role is `role_arn`, and answer its
/// `(gatewayId, gatewayUrl)`.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    role_arn: &str,
) -> (String, String) {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        "/gateways/",
        json!({
            "name": name,
            "roleArn": role_arn,
            "protocolType": "MCP",
            "authorizerType": "AWS_IAM",
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGateway({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    (
        text(&created.body, "gatewayId"),
        text(&created.body, "gatewayUrl"),
    )
}

/// Create the target `name` on `gateway_id` with the configuration `configuration`, reached as
/// the gateway's own role signed for Lambda, and answer the path its record is read at.
async fn create_target(
    router: &MultiServiceRouter,
    gateway_id: &str,
    name: &str,
    configuration: Value,
) -> String {
    let created = call(
        router,
        "bedrock-agentcore",
        "POST",
        &format!("/gateways/{gateway_id}/targets/"),
        json!({
            "name": name,
            "targetConfiguration": configuration,
            "credentialProviderConfigurations": [{
                "credentialProviderType": "GATEWAY_IAM_ROLE",
                "credentialProvider": {"iamCredentialProvider": {"service": "lambda"}},
            }],
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "setup CreateGatewayTarget({name:?}): expected HTTP 202, got {} with {}",
        created.status, created.text
    );
    let target_id = text(&created.body, "targetId");
    format!("/gateways/{gateway_id}/targets/{target_id}/")
}

/// The OpenAPI document a schema target carries: one `POST` operation carrying the note in its
/// JSON request body, and one `GET` operation carrying it as a query parameter, both at
/// [`TARGET_PATH`] of the api `server` publishes.
fn api_document(server: &str) -> Value {
    json!({
        "openapi": "3.0.0",
        "info": {"title": "caller echo", "version": "1.0.0"},
        "servers": [{"url": server}],
        "paths": {TARGET_PATH: {
            "post": {
                "operationId": "echoCaller",
                "requestBody": {"required": true, "content": {"application/json": {"schema": {
                    "type": "object",
                    "properties": {"note": {"type": "string"}},
                    "required": ["note"],
                }}}},
            },
            "get": {
                "operationId": "readCaller",
                "parameters": [{
                    "name": "note",
                    "in": "query",
                    "required": true,
                    "schema": {"type": "string"},
                }],
            },
        }},
    })
}

/// One `tools/call` at the MCP endpoint the gateway publishing `url` serves.
async fn tools_call(
    router: &MultiServiceRouter,
    url: &str,
    tool: &str,
    note: &str,
) -> Answer {
    let (host, path) = crate::gateway_mcp_endpoint::split_url("the published gateway URL", url);
    dispatch(
        router,
        "bedrock-agentcore",
        "POST",
        &host,
        &path,
        json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": {"name": tool, "arguments": {"note": note}},
        }),
        &[],
    )
    .await
}

/// One POST on the own path of the target `target` of the gateway publishing `url`.
async fn target_path_call(
    router: &MultiServiceRouter,
    url: &str,
    target: &str,
    note: &str,
) -> Answer {
    let (host, path) = crate::gateway_mcp_endpoint::split_url("the published gateway URL", url);
    let at_target = format!("{}/{target}{TARGET_PATH}", path.trim_end_matches("/mcp"));
    dispatch(
        router,
        "bedrock-agentcore",
        "POST",
        &host,
        &at_target,
        json!({"note": note}),
        &[],
    )
    .await
}

/// What the function answered, for a call made through either surface: the JSON document it
/// returned, read out of the one text item of a tool result or out of a relayed answer's own
/// body.
fn answered(case: &str, kind: Surface, answer: &Answer) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the call to be served, got {} with {}",
        answer.status, answer.text
    );
    match kind {
        Surface::Tool => {
            assert_eq!(
                answer
                    .body
                    .pointer("/result/isError")
                    .and_then(Value::as_bool),
                Some(false),
                "case {case:?}: expected the tool call to report no error, got {}",
                answer.text
            );
            let text = answer
                .body
                .pointer("/result/content/0/text")
                .and_then(Value::as_str)
                .unwrap_or_default();
            serde_json::from_str(text).unwrap_or(Value::Null)
        }
        Surface::TargetPath => answer.body.clone(),
    }
}

/// Which surface of the gateway a row reaches the target through.
#[derive(Debug, Clone, Copy)]
enum Surface {
    /// A `tools/call` on a tool an `mcp.openApiSchema` target contributes.
    Tool,
    /// A request on an `http.passthrough` target's own path.
    TargetPath,
}

/// RULE: a target configured with `GATEWAY_IAM_ROLE` is reached as a session of the gateway's
/// own `roleArn`, whatever target shape serves it and whatever operation the call makes — and
/// never as the principal that called the gateway.
#[tokio::test]
async fn a_gateway_role_target_is_reached_as_a_session_of_the_gateways_role() {
    // This service and Lambda on one shared engine, built by the one construction of that pair
    // this crate's test target keeps, with the engine the rows seed the gateway roles in.
    let (router, engine) = router_with_engine();
    let function_arn = create_function(&router, "rolesessionecho", TARGET_HANDLER).await;
    let endpoint = create_iam_function_url(&router, "rolesessionecho").await;

    // Two gateways, two roles: one held at the account root and one under an IAM path, so what
    // a call presents is read off the gateway that served it.
    let alpha_role = given_role(&engine, "AgentCoreGatewayAlpha", &function_arn);
    let beta_role = given_role(&engine, "service-role/agentcore-gateway-beta", &function_arn);
    let (alpha_id, alpha_url) = create_gateway(&router, "rolesessionalpha", &alpha_role).await;
    let (beta_id, beta_url) = create_gateway(&router, "rolesessionbeta", &beta_role).await;

    let document = api_document(&endpoint);
    let schema_configuration =
        json!({"mcp": {"openApiSchema": {"inlinePayload": document.to_string()}}});
    let passthrough_configuration = json!({"http": {"passthrough": {
        "endpoint": endpoint,
        "protocolType": "CUSTOM",
    }}});
    // A gateway takes a target only once it is serving, so both are settled first; the targets
    // are then created together and settled together, so the clock-owed transitions of all of
    // them run down at once rather than one after the other.
    for gateway_id in [&alpha_id, &beta_id] {
        settled(&router, &format!("/gateways/{gateway_id}/")).await;
    }
    let settling = vec![
        create_target(
            &router,
            &alpha_id,
            "alphaschema",
            schema_configuration.clone(),
        )
        .await,
        create_target(&router, &alpha_id, "alphapass", passthrough_configuration).await,
        create_target(&router, &beta_id, "betaschema", schema_configuration).await,
    ];
    for uri in &settling {
        settled(&router, uri).await;
    }

    /// One row: the case, the surface the call reaches the target through, the gateway URL it
    /// is made at, the tool or target name it names, and the role whose session the endpoint
    /// must report.
    type Row = (&'static str, Surface, String, String, String);
    let rows: Vec<Row> = vec![
        (
            "an openApiSchema tool reached by POST with a JSON body",
            Surface::Tool,
            alpha_url.clone(),
            format!("alphaschema{SEPARATOR}echoCaller"),
            alpha_role.clone(),
        ),
        (
            "an openApiSchema tool reached by GET with a query parameter",
            Surface::Tool,
            alpha_url.clone(),
            format!("alphaschema{SEPARATOR}readCaller"),
            alpha_role.clone(),
        ),
        (
            "an http passthrough target reached on its own path",
            Surface::TargetPath,
            alpha_url.clone(),
            "alphapass".to_string(),
            alpha_role.clone(),
        ),
        (
            "a second gateway, created with another role",
            Surface::Tool,
            beta_url.clone(),
            format!("betaschema{SEPARATOR}echoCaller"),
            beta_role.clone(),
        ),
    ];

    // The principal the invoking caller itself speaks for, which is exactly what a target
    // configured with the gateway's role must NEVER be reached as.
    let invoker = ::service_common::caller_principal::ambient_user_arn();
    for (case, surface, url, named, role_arn) in rows {
        let note = format!("note for {case}");
        let answer = match surface {
            Surface::Tool => tools_call(&router, &url, &named, &note).await,
            Surface::TargetPath => target_path_call(&router, &url, &named, &note).await,
        };
        let served = answered(case, surface, &answer);
        // The request the configuration describes is the one that arrived, so the principal
        // below belongs to this call and not to some other request.
        assert_eq!(
            (served["note"].as_str(), served["path"].as_str()),
            (Some(note.as_str()), Some(TARGET_PATH)),
            "case {case:?}: expected the endpoint to be reached with the call's own note at \
             {TARGET_PATH:?}, it answered {served}"
        );

        let caller = served["caller"].as_str().unwrap_or_default().to_string();
        let role_name = role_arn
            .rsplit('/')
            .next()
            .expect("the seeded role ARN names a role");
        let prefix = format!(
            "arn:aws:sts::{}:assumed-role/{role_name}/",
            ::engine::emulator_account_id()
        );
        assert!(
            caller.starts_with(&prefix),
            "case {case:?}: expected a session of the gateway's role ({prefix}<session>), got \
             {caller:?}"
        );
        assert!(
            !caller[prefix.len()..].is_empty(),
            "case {case:?}: expected the session of the gateway's role to be named, got \
             {caller:?}"
        );
        assert_ne!(
            caller, invoker,
            "case {case:?}: expected the caller's own principal never to be presented to the \
             target, got {caller:?}"
        );
    }
}
