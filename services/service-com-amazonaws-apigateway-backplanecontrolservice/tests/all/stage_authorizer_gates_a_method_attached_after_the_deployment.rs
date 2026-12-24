// SPDX-License-Identifier: CC0-1.0

//! A `CUSTOM`-authorized method ATTACHED to an api whose stage was already deployed, reached
//! through a redeploy of that same stage — and every call on it answered terminally.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A method whose `authorizationType` is `CUSTOM` is gated by the `Authorizer` its
//! > `authorizerId` names from the moment the deployment holding that method is released,
//! > however late the method itself was attached to the api, and EVERY call on it is answered
//! > with a terminal status rather than left pending: a request to the deployed stage carrying
//! > nothing at the authorizer's OWN declared `identitySource` is refused `401` with `{"message":
//! > "Unauthorized"}` without the function running, one carrying a value whose returned policy
//! > explicitly denies the invoked method is refused `403` with `{"Message": "User is not
//! > authorized to access this resource with an explicit deny in an identity-based policy"}`,
//! > and one whose returned policy allows it reaches the method's integration and is answered
//! > `200` with the body that integration's response renders — while `TestInvokeMethod`, which
//! > simulates the method request instead of going through a stage, BYPASSES that authorizer
//! > and answers `200` with the same integration body whether or not the identity source is
//! > presented.
//!
//! Where the rule comes from: `Method$authorizationType` gives `CUSTOM` "for using a custom
//! authorizer"; `Authorizer$authorizerUri` is "the authorizer's Uniform Resource Identifier
//! (URI) … For `TOKEN` or `REQUEST` authorizers, this must be a well-formed Lambda function
//! URI", so the decision is that function's RETURN VALUE; `Authorizer$identitySource` is "the
//! identity source for which authorization is requested", so a request carrying nothing there
//! presents no identity for the authorizer to decide; and
//! `Authorizer$authorizerResultTtlInSeconds` — "if it equals 0, authorization caching is
//! disabled" — is what makes every call below reach the function with its own value.
//! `TestInvokeMethod` is modelled as `POST
//! /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}` answering
//! `status`/`body`/`headers`/`multiValueHeaders`/`log`/`latency` at HTTP `200`
//! (`smithy_query(query="operation", operation="TestInvokeMethod")`) and takes no authorizer
//! input at all: it simulates the method request, so the gate a stage applies is not applied to
//! it.
//!
//! The rows differ along what the rule generalises over: the HTTP method the gated method is
//! attached under, the path part it sits on, the stage the api is redeployed to, the request
//! header the row's own authorizer declares as its identity source, the token that authorizer
//! accepts, and the content the method's integration response renders — so no row's gate can
//! stand in for another's, and the answers cannot come from anything but that row's own records.
//! Each row drives all six classes of call: the two simulated ones and the four the deployed
//! stage answers, the last of which presents the ACCEPTED token at a header the row's authorizer
//! does NOT declare — refused `401` like any other call carrying nothing at the declared source,
//! which is what makes the gate's reading of that declaration observable rather than a fixed
//! `Authorization` lookup.
//!
//! Each call is made under a generous deadline, so a leg that answers NOTHING fails its own case
//! with the status it never reached instead of holding the suite open. The deadline bounds an
//! answer arriving, never how fast this host runs.
//!
//! Two services have to agree for the rule to hold, so the wiring is the shared one this crate's
//! Lambda-backed suites already stand up ([`crate::test_invoke_method_lambda_permission`]'s
//! emulator and wire helpers, reused rather than written again): API Gateway holds the api, the
//! authorizer, the late-attached method and the stage, and AWS Lambda holds and RUNS the
//! function whose returned policy is the decision.

use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::test_invoke_method_lambda_permission::{
    accepted, emulator, lambda, member, package, wait_until_active, REGION,
};

/// The `location` an identity source is bound to: `Authorizer$identitySource` is "the request
/// header mapping expression for the custom header holding the authorization token … For example,
/// `method.request.header.Auth`", so a declaration is this prefix followed by the header NAME the
/// authorizer chooses.
pub(crate) const HEADER_SOURCE_PREFIX: &str = "method.request.header.";

/// The identity source the sibling suite that varies the RETURNED POLICY declares, and the request
/// header it names. Shared with it
/// ([`crate::stage_authorizer_answers_every_returned_policy_form`]) rather than written twice; the
/// rows below each declare a header of their own ([`Row::identity_header`]).
pub(crate) const IDENTITY_SOURCE: &str = "method.request.header.Authorization";
pub(crate) const IDENTITY_HEADER: &str = "Authorization";

/// The role a created function names: a role of ANOTHER account, which this emulator's IAM is
/// not the one to answer about, so Lambda's own create serves it rather than a record this suite
/// would have to provision.
const ROLE: &str = "arn:aws:iam::123456789012:role/lambda-exec";

/// The handler each deployment package declares.
const HANDLER: &str = "lambda_function.lambda_handler";

/// The envelope a call presenting nothing at the identity source is refused with. Entirely fixed
/// text — no part of it is taken from the request or from stored state — and the lower-case
/// member name is part of it.
pub(crate) const UNAUTHORIZED: (u16, &str) = (401, r#"{"message":"Unauthorized"}"#);

/// The envelope a call the returned policy explicitly DENIES is refused with: fixed text too,
/// under the capitalised member name that refusal carries.
pub(crate) const EXPLICIT_DENY: (u16, &str) = (
    403,
    concat!(
        r#"{"Message":"User is not authorized to access this resource with an explicit deny "#,
        r#"in an identity-based policy"}"#
    ),
);

/// How long ONE call of this suite is given to come back with an answer at all. Generous: what is
/// pinned is that an answer arrives, never the speed of the host.
pub(crate) const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// The placeholder method the api carries so it can be deployed before the gated method exists:
/// an unauthenticated `GET` on the root resource behind a `MOCK` integration.
const PLACEHOLDER_BODY: &str = r#"{"placeholder":true}"#;

/// The request template a `MOCK` integration needs to produce a result at all: it names the
/// status the integration responses below are selected by.
pub(crate) const MOCK_REQUEST_TEMPLATE: &str = r#"{"statusCode": 200}"#;

/// The authorizer handler a row deploys: it allows exactly the token that row accepts, on the
/// very method the call addressed, and explicitly denies every other token. So each leg a client
/// sees below is this function's own answer rather than a decision taken here.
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

/// One row of the class: a gated method differing from every other in its verb, its path part,
/// the stage it is redeployed to, the token its authorizer accepts and what its integration
/// response renders.
struct Row {
    /// What a failed assertion names this row by.
    case: &'static str,
    /// The function the row's authorizer names.
    function: &'static str,
    /// The HTTP method the gated method is attached under.
    verb: &'static str,
    /// The path part the gated method sits on, under the api's root resource.
    path_part: &'static str,
    /// The stage the api is deployed to, and redeployed to once the method is attached.
    stage: &'static str,
    /// The request header this row's authorizer declares as its identity source — the only place
    /// a call on this row's method can present an identity.
    identity_header: &'static str,
    /// A header this row's authorizer declares NOTHING about, which a call below presents the
    /// accepted token at: an identity the gate must not read.
    decoy_header: &'static str,
    /// The one token this row's authorizer returns an `Allow` for.
    accepted_token: &'static str,
    /// A token it returns an explicit `Deny` for.
    denied_token: &'static str,
    /// What the method's integration response renders, which is the body every answered call
    /// carries.
    body: &'static str,
}

/// The rows. Each differs from the others along every axis the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "a GET on echo redeployed to prod",
        function: "echo-token-authorizer",
        verb: "GET",
        path_part: "echo",
        stage: "prod",
        identity_header: "Authorization",
        decoy_header: "X-Gate-Token",
        accepted_token: "allow-me",
        denied_token: "not-the-token",
        body: r#"{"message":"authorized"}"#,
    },
    Row {
        case: "a POST on items redeployed to staging",
        function: "items-token-authorizer",
        verb: "POST",
        path_part: "items",
        stage: "staging",
        // A header of the row's own choosing rather than the conventional one: the gate reads
        // what the authorizer declares.
        identity_header: "X-Gate-Token",
        decoy_header: "Authorization",
        accepted_token: "Bearer second-caller",
        denied_token: "Bearer someone-else",
        body: r#"{"items":[1,2,3],"where":"items"}"#,
    },
    Row {
        case: "a DELETE on records redeployed to v1",
        function: "records-token-authorizer",
        verb: "DELETE",
        path_part: "records",
        stage: "v1",
        // A third header name again, declared in lower case: the declaration is a header FIELD
        // name, so nothing about it is this suite's convention.
        identity_header: "x-records-auth",
        decoy_header: "Authorization",
        accepted_token: "third-token",
        denied_token: "a-stale-token",
        body: r#"{"removed":"records"}"#,
    },
];

/// The `headers` member of a simulated request presenting `token` at `header`.
fn presented(header: &str, token: &str) -> Value {
    let mut headers = serde_json::Map::new();
    headers.insert(header.to_string(), Value::String(token.to_string()));
    Value::Object(headers)
}

/// The compact JSON of an answer, so a body is compared by its CONTENT rather than by the
/// whitespace one renderer happened to use. A body that is not JSON is its own text.
pub(crate) fn compact(body: &str) -> String {
    serde_json::from_str::<Value>(body).map_or_else(|_| body.to_string(), |value| value.to_string())
}

/// One request to the api's own invoke endpoint, carrying `headers` — a token at the header the
/// authorizer declares, the same token at one it does not, or nothing at all — and no credential,
/// as a client of a custom-authorized method sends none. An EMPTY slice is the request that
/// presents no identity source.
pub(crate) async fn stage_call(
    router: &MultiServiceRouter,
    api: &str,
    stage: &str,
    verb: &str,
    path_part: &str,
    headers: &[(&str, &str)],
) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(verb)
        .uri(format!("https://{host}/{stage}/{path_part}"))
        .header("host", host.as_str())
        .header("content-type", "application/json");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(Bytes::new()).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&body).to_string(),
    )
}

/// Create the authorizer function `function` from `source` and answer its ARN, once Lambda
/// reports it `Active`. Shared with the sibling suite that deploys an authorizer handler of its
/// own ([`crate::stage_authorizer_answers_every_returned_policy_form`]) rather than written
/// twice, so it is named the function and the source rather than assuming this suite's rows.
pub(crate) async fn authorizer_function(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    source: &str,
) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": function,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(source)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from CreateFunction({function}), got {status} with \
         {created}"
    );
    wait_until_active(router, function).await;
    member("CreateFunction", &created, "FunctionArn")
}

/// Grant `apigateway.amazonaws.com` the invocation of `function`, scoped to `source_arn` — the
/// `aws:SourceArn` API Gateway invokes an authorizer's function under. Shared with the sibling
/// suite that grants the same invocation
/// ([`crate::stage_authorizer_answers_every_returned_policy_form`]) rather than written twice.
pub(crate) async fn grant_authorizer_invocation(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    source_arn: &str,
) {
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{function}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke-authorizer",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": source_arn,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from AddPermission, got {status} with {granted}"
    );
}

/// Give the method at `method_path` a `MOCK` integration answering `body` at `200`. Shared with
/// the sibling suite that wires the same integration
/// ([`crate::stage_authorizer_answers_every_returned_policy_form`]) rather than written twice.
pub(crate) async fn mock_integration(
    router: &MultiServiceRouter,
    case: &str,
    method_path: &str,
    body: &str,
) {
    accepted(
        router,
        &format!("{case} / PutIntegration"),
        "PUT",
        &format!("{method_path}/integration"),
        Some(json!({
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
        Some(json!({})),
        201,
    )
    .await;
    accepted(
        router,
        &format!("{case} / PutIntegrationResponse"),
        "PUT",
        &format!("{method_path}/integration/responses/200"),
        Some(json!({ "responseTemplates": { "application/json": body } })),
        201,
    )
    .await;
}

/// Stand the row's api up the way the recorded trajectory does: the authorizer and a deployable
/// placeholder method first, the stage DEPLOYED, and only then the gated method attached and the
/// stage redeployed. Answers the api id and the id of the resource the gated method sits on.
async fn deployed_with_a_late_method(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let case = row.case;
    let function_arn = authorizer_function(
        router,
        case,
        row.function,
        &authorizer_source(row.accepted_token),
    )
    .await;

    let api = accepted(
        router,
        &format!("{case} / CreateRestApi"),
        "POST",
        "/restapis",
        Some(json!({ "name": format!("late-method-{}", row.path_part) })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api, "id");
    let resources = accepted(
        router,
        &format!("{case} / GetResources"),
        "GET",
        &format!("/restapis/{api}/resources"),
        None,
        200,
    )
    .await;
    let root = resources
        .get("item")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .map(|item| member("GetResources", item, "id"))
        .expect("the api's root resource");

    let authorizer = accepted(
        router,
        &format!("{case} / CreateAuthorizer"),
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": format!("{}-authorizer", row.path_part),
            "type": "TOKEN",
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
            "identitySource": format!("{HEADER_SOURCE_PREFIX}{}", row.identity_header),
            // "If it equals 0, authorization caching is disabled", so every call below reaches
            // the function with its own value and no leg is decided by another's held result.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");
    grant_authorizer_invocation(
        router,
        case,
        row.function,
        &format!(
            "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
            account = engine::emulator_account_id()
        ),
    )
    .await;

    // The placeholder the api is deployable by, so the stage below exists BEFORE the gated
    // method does.
    let placeholder = format!("/restapis/{api}/resources/{root}/methods/GET");
    accepted(
        router,
        &format!("{case} / PutMethod(placeholder)"),
        "PUT",
        &placeholder,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    mock_integration(
        router,
        &format!("{case} / placeholder"),
        &placeholder,
        PLACEHOLDER_BODY,
    )
    .await;
    accepted(
        router,
        &format!("{case} / CreateDeployment"),
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": row.stage })),
        201,
    )
    .await;

    // Only now the gated method, attached to a resource of an api whose stage is already serving
    // — and the redeploy that is what makes the stage serve it.
    let resource = accepted(
        router,
        &format!("{case} / CreateResource"),
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": row.path_part })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    let method_path = format!(
        "/restapis/{api}/resources/{resource}/methods/{verb}",
        verb = row.verb
    );
    accepted(
        router,
        &format!("{case} / PutMethod(gated)"),
        "PUT",
        &method_path,
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    mock_integration(router, &format!("{case} / gated"), &method_path, row.body).await;
    accepted(
        router,
        &format!("{case} / CreateDeployment(redeploy)"),
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": row.stage })),
        201,
    )
    .await;

    (api, resource)
}

/// Every class of call on a `CUSTOM`-authorized method the api gained after its stage was
/// deployed is ANSWERED: the two simulated ones bypass the gate, and the three the stage answers
/// are the authorizer function's own decision.
#[tokio::test]
async fn a_late_attached_custom_method_answers_every_call_once_the_stage_is_redeployed() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so a row's api, authorizer and function cannot decide another's.
        let router = emulator();
        let (api, resource) = deployed_with_a_late_method(&router, row).await;

        // `TestInvokeMethod` addresses the method directly, so the gate is not applied to it —
        // with the identity source presented and without it alike.
        for (which, headers) in [
            ("no headers at all", Value::Object(serde_json::Map::new())),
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
                    &format!(
                        "/restapis/{api}/resources/{resource}/methods/{verb}",
                        verb = row.verb
                    ),
                    Some(json!({ "headers": headers })),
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
                "the accepted token at a header the authorizer does not declare",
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
            let (status, answered) = tokio::time::timeout(
                ANSWERED_WITHIN,
                stage_call(&router, &api, row.stage, row.verb, row.path_part, headers),
            )
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "case {case:?} / the stage with {which}: expected HTTP {expected_status}, \
                     got no answer at all"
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
