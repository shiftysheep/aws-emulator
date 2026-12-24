// SPDX-License-Identifier: CC0-1.0

//! Every FORM the policy a `TOKEN` authorizer returns can take is answered TERMINALLY by the
//! deployed stage, and the simulation of the same method is answered without asking the
//! authorizer at all.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A call to a deployed stage's `CUSTOM`-authorized method is answered with a terminal status
//! > taken from the authorizer's own answer about THAT method — never left pending and never a
//! > server fault: a request carrying nothing the authorizer's `identitySource` names is refused
//! > `401` with `{"message": "Unauthorized"}` without the function running; a request whose
//! > returned document allows `execute-api:Invoke` on the invoked method, in ANY of the forms an
//! > IAM resource element takes, reaches the method's integration and is answered `200` with the
//! > body that integration's response renders; and a request whose returned document matches a
//! > `Deny` for it, in any of those same forms, is refused `403` with `{"Message": "User is not
//! > authorized to access this resource with an explicit deny in an identity-based policy"}` —
//! > while `TestInvokeMethod` simulates the method request rather than going through a stage, so
//! > it BYPASSES that authorizer and answers `200` with the integration body even for a value the
//! > authorizer would have denied.
//!
//! Where the rule comes from: `Method$authorizationType` gives `CUSTOM` "for using a custom
//! authorizer"; `Authorizer$authorizerUri` is "the authorizer's Uniform Resource Identifier (URI)
//! … For `TOKEN` or `REQUEST` authorizers, this must be a well-formed Lambda function URI", so
//! the decision is that function's RETURN VALUE, which is an IAM policy document and is therefore
//! evaluated as one — an allow or a deny of the invoked method's own ARN, of a wildcard covering
//! it, or of everything, all decide the same call. `Authorizer$identitySource` is "the identity
//! source for which authorization is requested", so a request carrying nothing there — a header
//! left out, or one present but empty — presents no identity for the authorizer to decide and the
//! function is not invoked. `Authorizer$authorizerResultTtlInSeconds` — "if it equals 0,
//! authorization caching is disabled" — is what makes each call below reach the function with its
//! own value instead of being decided by a result held for an earlier one. `TestInvokeMethod` is
//! modelled as `POST /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}` answering
//! `status`/`body`/`headers`/`multiValueHeaders`/`log`/`latency` at HTTP `200`
//! (`smithy_query(query="operation", operation="TestInvokeMethod")`) and takes no authorizer
//! input at all.
//!
//! The rows differ along what the rule generalises over: the FORM of the statement the authorizer
//! returns — its effect, the resource element it names (the method's own ARN, the stage's
//! wildcard, every resource), and whether a deny stands beside an allow of the very same method —
//! and, for the refusals of the identity itself, whether the declared source is absent from the
//! request or present carrying nothing. One handler answers them all: the token a call presents
//! names which document the function returns, so each answer below is that function's own return
//! value rather than a decision taken here, and no row's document can decide another's call.
//!
//! Each call is made under a generous deadline, so a leg that answers NOTHING fails its own case
//! with the status it never reached instead of holding the suite open. The deadline bounds an
//! answer arriving, never how fast this host runs.
//!
//! Beside this suite, [`crate::stage_authorizer_gates_a_method_attached_after_the_deployment`]
//! drives the same gate over the other dimension — WHEN the gated method was attached to the api
//! and which verb, path and stage it sits on — and this one reuses its wiring (the emulator, the
//! stage call, the authorizer function and the `MOCK` integration) rather than standing up a
//! second copy of it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_authorizer_gates_a_method_attached_after_the_deployment::{
    authorizer_function, compact, grant_authorizer_invocation, mock_integration, stage_call,
    ANSWERED_WITHIN, EXPLICIT_DENY, IDENTITY_HEADER, IDENTITY_SOURCE, UNAUTHORIZED,
};
use crate::test_invoke_method_lambda_permission::{accepted, emulator, member, REGION};

/// The function every row's authorizer names, the path part the gated method sits on, the verb it
/// is attached under and the stage it is deployed to.
const FUNCTION: &str = "policy-form-authorizer";
const PATH_PART: &str = "echo";
const VERB: &str = "GET";
const STAGE: &str = "prod";

/// What the gated method's integration response renders, which is the body every ALLOWED call
/// carries. Taken from the request (it is the integration response's own template), unlike the two
/// refusal envelopes, which are fixed text.
const INTEGRATION_BODY: &str = r#"{"message":"authorized"}"#;

/// The authorizer handler: the token a call presents names which policy document the function
/// returns for the method the call addressed, so every answer below is this function's own return
/// value. A token it does not know is denied outright, so no row can be answered by accident.
///
/// The resource elements are built from `event["methodArn"]` rather than written out, which is
/// what makes each of them a form OF the invoked method's ARN: the ARN itself, and the wildcard
/// standing for every verb and path of the stage it names.
const AUTHORIZER_SOURCE: &str = r#"
INVOKE = "execute-api:Invoke"


def statement(effect, resource):
    return {"Action": INVOKE, "Effect": effect, "Resource": resource}


def lambda_handler(event, context):
    arn = event["methodArn"]
    parts = arn.split("/")
    stage_wildcard = "/".join([parts[0], parts[1], "*", "*"])
    documents = {
        "allow-this-method": [statement("Allow", arn)],
        "allow-the-stage": [statement("Allow", stage_wildcard)],
        "allow-everything": [statement("Allow", "*")],
        "deny-this-method": [statement("Deny", arn)],
        "deny-the-stage": [statement("Deny", stage_wildcard)],
        "deny-everything": [statement("Deny", "*")],
        "deny-beside-an-allow": [statement("Allow", arn), statement("Deny", "*")],
    }
    token = event.get("authorizationToken") or ""
    statements = documents.get(token)
    if statements is None:
        statements = [statement("Deny", "*")]
    return {
        "principalId": "caller-" + token,
        "policyDocument": {"Version": "2012-10-17", "Statement": statements},
    }
"#;

/// One row: what the request presents at the declared identity source, and the answer the stage
/// owes it.
struct Row {
    /// What a failed assertion names this row by.
    case: &'static str,
    /// The value presented at the identity source: `None` for a request that leaves the declared
    /// header out altogether.
    presented: Option<&'static str>,
    /// The status and body the stage answers with.
    expected: (u16, &'static str),
}

/// The rows. Each differs from the others along the form of the document the authorizer returns
/// for it, or along the way the request fails to present an identity at all.
const ROWS: &[Row] = &[
    Row {
        case: "an allow of the invoked method's own ARN",
        presented: Some("allow-this-method"),
        expected: (200, INTEGRATION_BODY),
    },
    Row {
        case: "an allow under the stage's own wildcard",
        presented: Some("allow-the-stage"),
        expected: (200, INTEGRATION_BODY),
    },
    Row {
        case: "an allow of every resource",
        presented: Some("allow-everything"),
        expected: (200, INTEGRATION_BODY),
    },
    Row {
        case: "a deny of the invoked method's own ARN",
        presented: Some("deny-this-method"),
        expected: EXPLICIT_DENY,
    },
    Row {
        case: "a deny under the stage's own wildcard",
        presented: Some("deny-the-stage"),
        expected: EXPLICIT_DENY,
    },
    Row {
        case: "a deny of every resource",
        presented: Some("deny-everything"),
        expected: EXPLICIT_DENY,
    },
    Row {
        case: "a deny standing beside an allow of the same method",
        presented: Some("deny-beside-an-allow"),
        expected: EXPLICIT_DENY,
    },
    Row {
        case: "no identity source at all",
        presented: None,
        expected: UNAUTHORIZED,
    },
    Row {
        case: "the identity source present but carrying nothing",
        presented: Some(""),
        expected: UNAUTHORIZED,
    },
];

/// Stand up the api the rows are answered by: the authorizer's function, a `TOKEN` authorizer over
/// it with caching disabled, one `CUSTOM`-authorized method behind a `MOCK` integration, and the
/// stage that serves it. Answers the api id and the id of the resource the gated method sits on.
async fn deployed_api(router: &MultiServiceRouter) -> (String, String) {
    let case = "the policy-form api";
    let function_arn = authorizer_function(router, case, FUNCTION, AUTHORIZER_SOURCE).await;

    let api = accepted(
        router,
        &format!("{case} / CreateRestApi"),
        "POST",
        "/restapis",
        Some(json!({ "name": "returned-policy-forms" })),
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
            "name": "returned-policy-forms-authorizer",
            "type": "TOKEN",
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
            "identitySource": IDENTITY_SOURCE,
            // "If it equals 0, authorization caching is disabled", so each row's own value
            // reaches the function and no row is decided by a result held for another.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");
    grant_authorizer_invocation(
        router,
        case,
        FUNCTION,
        &format!(
            "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
            account = engine::emulator_account_id()
        ),
    )
    .await;

    let resource = accepted(
        router,
        &format!("{case} / CreateResource"),
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": PATH_PART })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    let method_path = format!("/restapis/{api}/resources/{resource}/methods/{VERB}");
    accepted(
        router,
        &format!("{case} / PutMethod"),
        "PUT",
        &method_path,
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    )
    .await;
    mock_integration(router, case, &method_path, INTEGRATION_BODY).await;
    accepted(
        router,
        &format!("{case} / CreateDeployment"),
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    (api, resource)
}

/// Each form the returned document takes is answered terminally by the deployed stage, and the
/// simulated request is answered without the authorizer being applied to it at all.
#[tokio::test]
async fn each_returned_policy_form_is_answered_terminally_by_the_deployed_stage() {
    let router = emulator();
    let (api, resource) = deployed_api(&router).await;

    for row in ROWS {
        let case = row.case;
        let (expected_status, expected_body) = row.expected;
        // What this row presents at the declared identity source, as the wire headers the call
        // carries: nothing at all for the row that leaves the header out.
        let presented: Vec<(&str, &str)> = row
            .presented
            .map(|value| vec![(IDENTITY_HEADER, value)])
            .unwrap_or_default();
        let (status, answered) = tokio::time::timeout(
            ANSWERED_WITHIN,
            stage_call(&router, &api, STAGE, VERB, PATH_PART, &presented),
        )
        .await
        .unwrap_or_else(|_| {
            panic!(
                "case {case:?}: expected HTTP {expected_status} from the deployed stage, got no \
                 answer at all"
            )
        });
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} from the deployed stage, got {status} \
             with body {answered:?}"
        );
        assert_eq!(
            compact(&answered),
            compact(expected_body),
            "case {case:?}: expected {expected_body:?}, got {answered:?}"
        );
    }

    // The sharpest form of the bypass: `TestInvokeMethod` addresses the method directly, so even
    // the value whose returned document DENIES the invoke on the stage is answered with the
    // integration's own body.
    let case = "TestInvokeMethod presenting a value the authorizer denies";
    let mut headers = serde_json::Map::new();
    headers.insert(
        IDENTITY_HEADER.to_string(),
        Value::String("deny-everything".to_string()),
    );
    let simulated = tokio::time::timeout(
        ANSWERED_WITHIN,
        accepted(
            &router,
            case,
            "POST",
            &format!("/restapis/{api}/resources/{resource}/methods/{VERB}"),
            Some(json!({ "headers": Value::Object(headers) })),
            200,
        ),
    )
    .await
    .unwrap_or_else(|_| {
        panic!("case {case:?}: expected the modelled envelope, got no answer at all")
    });
    assert_eq!(
        simulated.get("status").and_then(Value::as_i64),
        Some(200),
        "case {case:?}: expected the simulation to report status 200, got {simulated}"
    );
    let reported = simulated
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        compact(reported),
        compact(INTEGRATION_BODY),
        "case {case:?}: expected the integration body {INTEGRATION_BODY:?}, got {reported:?}"
    );
}
