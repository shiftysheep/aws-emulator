// SPDX-License-Identifier: CC0-1.0

//! A REST method guarded by an authorizer a STACK minted, enforced on the deployed stage.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > The `Authorizer` a method's `authorizerId` names is the api's own record whichever call
//! > minted it — a client's `CreateAuthorizer` or the `AWS::ApiGateway::Authorizer` a stack
//! > declares, which CloudFormation creates by making that very call — so a method whose
//! > `authorizationType` is `CUSTOM` is gated by it from the moment a deployment holding that
//! > method is released to a stage, and EVERY call on that stage is answered with a terminal
//! > status rather than left pending: a request carrying nothing at the authorizer's OWN declared
//! > `identitySource` is refused `401` with `{"message":"Unauthorized"}` without the function
//! > running, one whose returned policy explicitly denies the invoked method is refused `403`
//! > with `{"Message":"User is not authorized to access this resource with an explicit deny in
//! > an identity-based policy"}`, and one whose returned policy allows it reaches the method's
//! > integration and is answered `200` with the body that integration's response renders —
//! > while `TestInvokeMethod`, which simulates the method request instead of going through a
//! > stage, BYPASSES that authorizer and answers `200` with the same integration body whether
//! > or not the identity source is presented.
//!
//! Where the rule comes from: CloudFormation creates an `AWS::ApiGateway::Authorizer` by
//! calling API Gateway's own `CreateAuthorizer`
//! (`state::provisioning::apigateway_rest_api::access_control`), so the record a stack minted
//! differs from a client-minted one in nothing but which call made it, and "Ref returns the
//! authorizer ID" is the very id a `PutMethod` then names. `Method$authorizationType` gives
//! `CUSTOM` "for using a custom authorizer"; `Authorizer$authorizerUri` is "the authorizer's
//! Uniform Resource Identifier (URI) … For `TOKEN` or `REQUEST` authorizers, this must be a
//! well-formed Lambda function URI", so the decision is that function's RETURN VALUE;
//! `Authorizer$identitySource` is "the identity source for which authorization is requested",
//! so a request carrying nothing there presents no identity to decide; and
//! `Authorizer$authorizerResultTtlInSeconds` — "if it equals 0, authorization caching is
//! disabled" — is what makes every call below reach the function with its own value.
//! `TestInvokeMethod` is modelled as `POST
//! /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}` answering
//! `status`/`body`/`headers`/`log`/`latency` at HTTP `200`
//! (`smithy_query(query="operation", operation="TestInvokeMethod")`) and takes no authorizer
//! input at all, so the gate a stage applies is not applied to it.
//!
//! Why it matters: a client that guards a REST method with a Lambda authorizer its stack
//! created waits on the stage for an authorization decision. A leg that answers nothing, or
//! answers a status outside the three the decision can take, blocks that client until its own
//! timeout and makes the wiring unobservable.
//!
//! The rows differ along what the rule generalises over: the verb the gated method is attached
//! under, the path part it sits on, the stage name the stack's own `AWS::ApiGateway::Stage`
//! declares, the request header the stack declares as that authorizer's identity source, the
//! token the row's own authorizer function accepts and the content that row's integration
//! response renders — so no row's gate can stand in for another's. Each row drives four classes
//! of call on the stage, the third of which presents the ACCEPTED token at a header the stack
//! declared NOTHING about: refused `401` like any other call carrying nothing at the declared
//! source, which is what makes the gate's reading of that declaration observable rather than a
//! fixed `Authorization` lookup.
//!
//! Each call is made under a generous deadline, so a leg that answers NOTHING fails its own
//! case with the status it never reached instead of holding the suite open. The deadline bounds
//! an answer arriving, never how fast this host runs.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_vpc_link_resources::apigateway_with_body;
use crate::hotswapped_function_code::lambda;
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, output_value, router, settled_stack, xml_text, ACCOUNT_ID,
    REGION,
};

/// The `StackStatus` a deployed template must settle on for the stage to exist at all.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The `location` every row's declared identity source is bound to: `Authorizer$identitySource`
/// is "the request header mapping expression for the custom header holding the authorization
/// token … For example, `method.request.header.Auth`", so a declaration is this prefix followed
/// by the header NAME the row chooses.
const HEADER_SOURCE_PREFIX: &str = "method.request.header.";

/// The runtime the declared authorizer function names, and the handler it is declared under:
/// the inline source a template states is packaged under the file the handler names with that
/// runtime's own extension, so these two together are what makes `index.py` run.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "index.lambda_handler";

/// The envelope a call presenting nothing at the identity source is refused with. Entirely
/// fixed text — no part of it is taken from the request or from stored state — and the
/// lower-case member name is part of it.
const UNAUTHORIZED: (u16, &str) = (401, r#"{"message":"Unauthorized"}"#);

/// The envelope a call the returned policy explicitly DENIES is refused with: fixed text too,
/// under the capitalised member name that refusal carries.
const EXPLICIT_DENY: (u16, &str) = (
    403,
    concat!(
        r#"{"Message":"User is not authorized to access this resource with an explicit deny "#,
        r#"in an identity-based policy"}"#
    ),
);

/// How long ONE call of this suite is given to come back with an answer at all. Generous: what
/// is pinned is that an answer arrives, never the speed of the host.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// How long to keep looking for something a service's own clock owes, and how often to look
/// again. Every wait below looks for the CONDITION rather than sleeping a span of this suite's
/// choosing.
const LOOK_FOR: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The request template a `MOCK` integration needs to produce a result at all: it names the
/// status the integration responses are selected by.
const MOCK_REQUEST_TEMPLATE: &str = r#"{"statusCode": 200}"#;

/// The body the root method the stack declares renders, so the api is deployable before the
/// gated method exists.
const PLACEHOLDER_BODY: &str = r#"{"placeholder":true}"#;

/// The logical ids the template declares.
const ROLE: &str = "AuthorizerRole";
const FUNCTION: &str = "AuthorizerFunction";
const API: &str = "Api";
const ECHO: &str = "GatedResource";
const AUTHORIZER: &str = "Gate";
const PERMISSION: &str = "GateInvokePermission";
const ROOT_METHOD: &str = "RootMethod";
const DEPLOYMENT: &str = "FirstDeployment";
const STAGE: &str = "Stage";

/// The authorizer handler a row deploys: it allows exactly the token that row accepts, on the
/// very method the call addressed, and explicitly denies every other token — so each leg a
/// client sees below is this function's own answer rather than a decision taken here.
fn authorizer_source(accepted_token: &str) -> String {
    format!(
        r#"
def lambda_handler(event, context):
    token = event.get("authorizationToken") or ""
    effect = "Allow" if token == {accepted_token:?} else "Deny"
    return {{
        "principalId": "caller-" + token,
        "policyDocument": {{
            "Version": "2012-10-17",
            "Statement": [
                {{
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }}
            ],
        }},
    }}
"#
    )
}

/// One row of the class: a stack-minted gate differing from every other in the verb and path
/// part of the method it guards, the stage the stack declares, the token its function accepts
/// and what the guarded method's integration renders.
struct Row {
    /// What a failed assertion names this row by.
    case: &'static str,
    /// The stack the row deploys.
    stack: &'static str,
    /// The HTTP method the gated method is attached under.
    verb: &'static str,
    /// The path part the gated method sits on, under the api's root resource.
    path_part: &'static str,
    /// The stage name the stack's own `AWS::ApiGateway::Stage` declares.
    stage: &'static str,
    /// The request header the stack declares as this authorizer's identity source — the only
    /// place a call on the guarded method can present an identity.
    identity_header: &'static str,
    /// A header the stack declares NOTHING about, which one call below presents the accepted
    /// token at: an identity the gate must not read.
    decoy_header: &'static str,
    /// The one token this row's authorizer function returns an `Allow` for.
    accepted_token: &'static str,
    /// A token it returns an explicit `Deny` for.
    denied_token: &'static str,
    /// What the gated method's integration response renders, which is the body every admitted
    /// call carries.
    body: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a GET on echo, gated by the stack's authorizer, served on prod",
        stack: "stack-gate-echo",
        verb: "GET",
        path_part: "echo",
        stage: "prod",
        identity_header: "Authorization",
        decoy_header: "X-Gate-Token",
        accepted_token: "the-accepted-token",
        denied_token: "not-the-right-token",
        body: r#"{"message":"authorized"}"#,
    },
    Row {
        case: "a POST on items, gated by the stack's authorizer, served on live",
        stack: "stack-gate-items",
        verb: "POST",
        path_part: "items",
        stage: "live",
        // A header of the row's own choosing rather than the conventional one: the gate reads
        // what the stack declared.
        identity_header: "X-Gate-Token",
        decoy_header: "Authorization",
        accepted_token: "Bearer second-caller",
        denied_token: "Bearer someone-else",
        body: r#"{"items":[1,2,3],"where":"items"}"#,
    },
];

/// The template one row deploys: the execution role, the authorizer function with its inline
/// source, the api, the resource the gated method will sit on, the `AWS::ApiGateway::Authorizer`
/// that guards it, the grant API Gateway invokes that function under, a deployable root method,
/// the deployment of it and the stage that serves it.
fn template(row: &Row) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            FUNCTION: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": RUNTIME,
                    "Handler": HANDLER,
                    "Role": { "Fn::GetAtt": [ROLE, "Arn"] },
                    "Timeout": 30,
                    "Code": { "ZipFile": authorizer_source(row.accepted_token) },
                },
            },
            API: {
                "Type": "AWS::ApiGateway::RestApi",
                "Properties": { "Name": format!("{}-api", row.stack) },
            },
            ECHO: {
                "Type": "AWS::ApiGateway::Resource",
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "ParentId": { "Fn::GetAtt": [API, "RootResourceId"] },
                    "PathPart": row.path_part,
                },
            },
            AUTHORIZER: {
                "Type": "AWS::ApiGateway::Authorizer",
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "Name": format!("{}-gate", row.stack),
                    "Type": "TOKEN",
                    "IdentitySource": format!(
                        "{HEADER_SOURCE_PREFIX}{}", row.identity_header
                    ),
                    // "If it equals 0, authorization caching is disabled", so every call below
                    // reaches the function with its own value and no leg is decided by
                    // another's held result.
                    "AuthorizerResultTtlInSeconds": 0,
                    "AuthorizerUri": {
                        "Fn::Sub": format!(
                            "arn:aws:apigateway:${{AWS::Region}}:lambda:path/2015-03-31/\
                             functions/${{{FUNCTION}.Arn}}/invocations"
                        ),
                    },
                },
            },
            PERMISSION: {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": { "Fn::GetAtt": [FUNCTION, "Arn"] },
                    "Action": "lambda:InvokeFunction",
                    "Principal": "apigateway.amazonaws.com",
                    "SourceArn": {
                        "Fn::Sub": format!(
                            "arn:aws:execute-api:${{AWS::Region}}:${{AWS::AccountId}}:\
                             ${{{API}}}/authorizers/${{{AUTHORIZER}}}"
                        ),
                    },
                },
            },
            ROOT_METHOD: {
                "Type": "AWS::ApiGateway::Method",
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "ResourceId": { "Fn::GetAtt": [API, "RootResourceId"] },
                    "HttpMethod": "GET",
                    "AuthorizationType": "NONE",
                    "MethodResponses": [{ "StatusCode": "200" }],
                    "Integration": {
                        "Type": "MOCK",
                        "RequestTemplates": { "application/json": MOCK_REQUEST_TEMPLATE },
                        "IntegrationResponses": [{
                            "StatusCode": "200",
                            "ResponseTemplates": { "application/json": PLACEHOLDER_BODY },
                        }],
                    },
                },
            },
            DEPLOYMENT: {
                "Type": "AWS::ApiGateway::Deployment",
                "DependsOn": ROOT_METHOD,
                "Properties": { "RestApiId": { "Ref": API } },
            },
            STAGE: {
                "Type": "AWS::ApiGateway::Stage",
                "Properties": {
                    "RestApiId": { "Ref": API },
                    "DeploymentId": { "Ref": DEPLOYMENT },
                    "StageName": row.stage,
                },
            },
        },
        "Outputs": {
            "RestApiId": { "Value": { "Ref": API } },
            "ResourceId": { "Value": { "Ref": ECHO } },
            "AuthorizerId": { "Value": { "Ref": AUTHORIZER } },
            "FunctionName": { "Value": { "Ref": FUNCTION } },
            "StageName": { "Value": { "Ref": STAGE } },
        },
    })
    .to_string()
}

/// One output of the settled stack, or a panic naming what it published instead.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key} output: {described}"))
}

/// What the completed stack published: every handle the legs below are driven through.
struct Deployed {
    api: String,
    resource: String,
    /// The authorizer id the STACK minted — "Ref returns the authorizer ID".
    authorizer: String,
    function: String,
    stage: String,
}

/// Deploy the row's stack and answer the `Outputs` the completed stack published.
async fn deployed(router: &MultiServiceRouter, row: &Row) -> Deployed {
    let case = row.case;
    let (status, created) =
        create_stack(router, row.stack, &template(row), &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} {created}"
    );
    let described = settled_stack(router, case, row.stack).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: expected the declared api, authorizer, grant and stage to provision, got \
         {reported:?} with {described}"
    );
    Deployed {
        api: published(case, &described, "RestApiId"),
        resource: published(case, &described, "ResourceId"),
        authorizer: published(case, &described, "AuthorizerId"),
        function: published(case, &described, "FunctionName"),
        stage: published(case, &described, "StageName"),
    }
}

/// Wait until AWS Lambda reports `function` `Active` — "you cannot invoke … while the function
/// is in the Pending state" — looking for that CONDITION rather than sleeping a span.
async fn wait_until_active(router: &MultiServiceRouter, case: &str, function: &str) {
    let giving_up = std::time::Instant::now() + LOOK_FOR;
    let mut last = String::new();
    while std::time::Instant::now() < giving_up {
        let answered = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{function}/configuration"),
            &[],
            &[],
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected AWS Lambda to hold the declared function {function:?}, got \
             {} with {}",
            answered.status, answered.body
        );
        last = answered
            .body
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if last == "Active" {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: expected {function:?} to reach Active, it reported {last:?}");
}

/// One API Gateway control-plane call that must be ACCEPTED, answered with its document.
async fn accepted(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
    expected: u16,
) -> Value {
    let (status, answered) = apigateway_with_body(router, method, uri, body).await;
    assert_eq!(
        status, expected,
        "case {case:?}: expected HTTP {expected} from {method} {uri}, got {status} with \
         {answered}"
    );
    answered
}

/// Give the method at `method_path` a `MOCK` integration answering `body` at `200`, through API
/// Gateway's own wire.
async fn mock_integration(router: &MultiServiceRouter, case: &str, method_path: &str, body: &str) {
    accepted(
        router,
        &format!("{case} / PutIntegration"),
        "PUT",
        &format!("{method_path}/integration"),
        Some(&json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": MOCK_REQUEST_TEMPLATE },
        })),
        201,
    )
    .await;
    accepted(
        router,
        &format!("{case} / PutMethodResponse"),
        "PUT",
        &format!("{method_path}/responses/200"),
        Some(&json!({})),
        201,
    )
    .await;
    accepted(
        router,
        &format!("{case} / PutIntegrationResponse"),
        "PUT",
        &format!("{method_path}/integration/responses/200"),
        Some(&json!({ "responseTemplates": { "application/json": body } })),
        201,
    )
    .await;
}

/// One request to the api's own invoke endpoint, carrying `headers` — the row's token at the
/// header the stack declared, the same token at one it did not, or nothing at all — and no
/// credential, as a client of a custom-authorized method sends none.
async fn stage_call(
    router: &MultiServiceRouter,
    api: &str,
    row: &Row,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(row.verb)
        .uri(format!(
            "https://{host}/{}/{}",
            row.stage, row.path_part
        ))
        .header("host", host.as_str())
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(bytes::Bytes::new()).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&body).to_string(),
    )
}

/// The compact JSON of an answer, so a body is compared by its CONTENT rather than by the
/// whitespace one renderer happened to use. A body that is not JSON is its own text.
fn compact(body: &str) -> String {
    serde_json::from_str::<Value>(body).map_or_else(|_| body.to_string(), |value| value.to_string())
}

/// The `headers` member of a simulated request presenting `token` at `header`.
fn presented(header: &str, token: &str) -> Value {
    json!({ header: token })
}

/// RULE: see the module docs — the authorizer a stack minted gates the method that names it on
/// the deployed stage, every leg is answered terminally, and `TestInvokeMethod` bypasses it.
#[tokio::test]
async fn a_stack_minted_authorizer_gates_the_method_that_names_it_on_the_deployed_stage() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so a row's api, authorizer and function cannot decide another's.
        let router = router();
        let Deployed {
            api,
            resource,
            authorizer,
            function,
            stage,
        } = deployed(&router, row).await;
        assert_eq!(
            stage, row.stage,
            "case {case:?}: expected the stack to publish the stage it declared, got {stage:?}"
        );
        wait_until_active(&router, case, &function).await;

        // The grant the stack declared is the one API Gateway invokes an authorizer's function
        // under: the authorizer's own ARN, which the template composed from the api and the
        // authorizer the stack minted.
        let granted = lambda(
            &router,
            "GET",
            &format!("/2015-03-31/functions/{function}/policy"),
            &[],
            &[],
        )
        .await;
        let source_arn =
            format!("arn:aws:execute-api:{REGION}:{ACCOUNT_ID}:{api}/authorizers/{authorizer}");
        let policy = granted
            .body
            .get("Policy")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            policy.contains(&source_arn),
            "case {case:?}: expected the declared grant to name {source_arn:?}, got {policy:?}"
        );

        // The gated method, attached to the stack's own resource through API Gateway's own wire
        // and naming the authorizer the STACK minted...
        let method_path = format!(
            "/restapis/{api}/resources/{resource}/methods/{verb}",
            verb = row.verb
        );
        accepted(
            &router,
            &format!("{case} / PutMethod"),
            "PUT",
            &method_path,
            Some(&json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
            201,
        )
        .await;
        mock_integration(&router, case, &method_path, row.body).await;
        // ...and the redeploy that is what makes the stack's stage serve it.
        accepted(
            &router,
            &format!("{case} / CreateDeployment"),
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(&json!({ "stageName": row.stage })),
            201,
        )
        .await;

        // `TestInvokeMethod` addresses the method directly, so the gate is not applied to it —
        // with the identity source presented and without it alike.
        for (which, headers) in [
            ("no headers at all", json!({})),
            (
                "the accepted token",
                presented(row.identity_header, row.accepted_token),
            ),
        ] {
            let simulated = tokio::time::timeout(
                ANSWERED_WITHIN,
                accepted(
                    &router,
                    &format!("{case} / TestInvokeMethod with {which}"),
                    "POST",
                    &method_path,
                    Some(&json!({ "headers": headers })),
                    200,
                ),
            )
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "case {case:?} / TestInvokeMethod with {which}: expected the modelled \
                     envelope, got no answer at all"
                )
            });
            assert_eq!(
                simulated.get("status").and_then(Value::as_i64),
                Some(200),
                "case {case:?} / TestInvokeMethod with {which}: expected the simulation to \
                 report status 200, got {simulated}"
            );
            let reported = simulated
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                compact(reported),
                compact(row.body),
                "case {case:?} / TestInvokeMethod with {which}: expected the integration body \
                 {:?}, got {reported:?}",
                row.body
            );
        }

        // The deployed stage applies the gate: each value a client can present at the identity
        // source is answered with its own terminal status and envelope, and a token presented
        // anywhere else is no identity at all.
        let nothing: &[(&str, &str)] = &[];
        for (which, headers, expected) in [
            ("no identity source", nothing, UNAUTHORIZED),
            (
                "a denied token",
                &[(row.identity_header, row.denied_token)][..],
                EXPLICIT_DENY,
            ),
            (
                "the accepted token at a header the stack did not declare",
                &[(row.decoy_header, row.accepted_token)][..],
                UNAUTHORIZED,
            ),
            (
                "the accepted token",
                &[(row.identity_header, row.accepted_token)][..],
                (200, row.body),
            ),
        ] {
            let (expected_status, expected_body) = expected;
            let (status, answered) =
                tokio::time::timeout(ANSWERED_WITHIN, stage_call(&router, &api, row, headers))
                    .await
                    .unwrap_or_else(|_| {
                        panic!(
                            "case {case:?} / the stage with {which}: expected HTTP \
                             {expected_status}, got no answer at all"
                        )
                    });
            assert_eq!(
                status, expected_status,
                "case {case:?} / the stage with {which}: expected HTTP {expected_status}, got \
                 {status} with body {answered:?}"
            );
            assert_eq!(
                compact(&answered),
                compact(expected_body),
                "case {case:?} / the stage with {which}: expected {expected_body:?}, got \
                 {answered:?}"
            );
        }
    }
}
