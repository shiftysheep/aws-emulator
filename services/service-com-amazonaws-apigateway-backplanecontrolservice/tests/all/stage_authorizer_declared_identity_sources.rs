// SPDX-License-Identifier: CC0-1.0

//! Which parts of a request a `CUSTOM`-authorized method's authorizer is asked about, and what
//! the deployed stage answers when the request does not carry one of them.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > An `Authorizer`'s `identitySource` is a comma-separated list of request-parameter mapping
//! > expressions, and a deployed stage asks that authorizer about a `CUSTOM`-authorized method
//! > only once the request carries a present, non-empty value for EVERY source the list
//! > declares, whichever `location` each one binds to — a request header for
//! > `method.request.header.<name>`, a query-string parameter for
//! > `method.request.querystring.<name>`. A request leaving any declared source out, or
//! > carrying it empty, is refused `401` with `{"message":"Unauthorized"}` without the
//! > authorizer's function running, however acceptable a value it carries somewhere the
//! > authorizer declares nothing about; and once every declared source is carried, the stage
//! > answers that function's own decision about the invoked method — `403` with `{"Message":
//! > "User is not authorized to access this resource with an explicit deny in an
//! > identity-based policy"}` for a returned document that denies it, `200` with the body the
//! > method's integration response renders for one that allows it. `TestInvokeMethod`
//! > simulates the method request instead of going through a stage, so it BYPASSES that gate
//! > and answers `200` with the same integration body whatever the call presents.
//!
//! Where the rule comes from: `Authorizer$identitySource` is "the identity source for which
//! authorization is requested. For a `TOKEN` or `COGNITO_USER_POOLS` authorizer, this is
//! required and specifies the request header mapping expression for the custom header holding
//! the authorization token … For the `REQUEST` authorizer … The value is a comma-separated
//! string of one or more mapping expressions of the specified request parameters. For example,
//! if an `Auth` header, a `Name` query string parameter are defined as identity sources, this
//! value is `method.request.header.Auth`, `method.request.querystring.Name`. These parameters
//! will be used to derive the authorization caching key and to perform runtime validation of
//! the `REQUEST` authorizer by verifying all of the identity-related request parameters are
//! present, not null and non-empty. Only when this is true does the authorizer invoke the
//! authorizer Lambda function, otherwise, it returns a 401 Unauthorized response without
//! calling the Lambda function"
//! (`smithy_query(query="doc", shape="Authorizer", member="identitySource")`).
//! `Method$authorizationType` gives `CUSTOM` "for using a custom authorizer", and
//! `Authorizer$authorizerResultTtlInSeconds` — "if it equals 0, authorization caching is
//! disabled" — is what makes every row below reach the function with its own values rather
//! than be decided by a result held for another. `TestInvokeMethod` is modelled as `POST
//! /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}` answering
//! `status`/`body`/`headers`/`multiValueHeaders`/`log`/`latency` at HTTP `200`
//! (`smithy_query(query="operation", operation="TestInvokeMethod")`) and takes no authorizer
//! input at all.
//!
//! The rows differ along what the rule generalises over: the `location` each declared source
//! binds to (a header, a query-string parameter), HOW MANY sources the authorizer declares (one,
//! two bound to two different locations), the authorizer `type` reading them (`TOKEN`,
//! `REQUEST`), and what the request carries at each of them (a value the function allows, one it
//! denies, nothing at all, a value present but empty, and a value the function WOULD allow
//! carried at a source the authorizer declares nothing about). That last shape is what makes the
//! declaration's reading observable rather than a fixed lookup: the refusal cannot be the
//! function's decision, because the function allows the very value the request carried.
//!
//! One function decides every row — it allows exactly one value and explicitly denies every
//! other — so each answered leg below is that function's own return value rather than a decision
//! taken here, and each method's integration renders a body of its OWN, so no method's answer can
//! stand in for another's.
//!
//! Each call is made under a generous deadline, so a leg that answers NOTHING fails its own case
//! with the status it never reached instead of holding the suite open. The deadline bounds an
//! answer arriving, never how fast this host runs.
//!
//! Beside this suite, [`crate::stage_authorizer_gates_a_method_attached_after_the_deployment`]
//! drives the same gate over WHEN the gated method was attached, and
//! [`crate::stage_authorizer_answers_every_returned_policy_form`] over the FORM of the document
//! the authorizer returns; this one reuses their wiring (the emulator, the authorizer function and
//! the `MOCK` integration) rather than standing up a third copy of it.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_authorizer_gates_a_method_attached_after_the_deployment::{
    authorizer_function, compact, mock_integration, ANSWERED_WITHIN, EXPLICIT_DENY,
    HEADER_SOURCE_PREFIX, UNAUTHORIZED,
};
use crate::test_invoke_method_lambda_permission::{accepted, emulator, lambda, member, REGION};

/// The `location` a query-bound identity source is declared with: "a `Name` query string
/// parameter … is `method.request.querystring.Name`".
const QUERY_SOURCE_PREFIX: &str = "method.request.querystring.";

/// The one function every authorizer below names.
const FUNCTION: &str = "declared-sources-authorizer";

/// The verb each gated method is attached under, and the stage the api is deployed to.
const VERB: &str = "GET";
const STAGE: &str = "prod";

/// The one value the function returns an `Allow` for, and one it explicitly denies.
const ACCEPTED_TOKEN: &str = "open-sesame";
const DENIED_TOKEN: &str = "not-the-token";

/// A value that is neither, carried at a declared source beside an accepted one so the row
/// presents every source without deciding anything by itself.
const FILLER_TOKEN: &str = "filler";

/// The header the `REQUEST` authorizers below declare, and the one the `TOKEN` authorizer does —
/// two different names, so neither is this suite's convention.
const GATE_HEADER: &str = "X-Gate-Token";
const TOKEN_HEADER: &str = "Authorization";

/// The query-string parameter the query-bound authorizers declare.
const GATE_PARAMETER: &str = "gate";

/// The handler every row is decided by: it allows exactly [`ACCEPTED_TOKEN`] and explicitly denies
/// every other value, on the very method the call addressed. A `TOKEN` authorizer is handed its
/// identity source's value as `authorizationToken`; a `REQUEST` authorizer is handed the whole
/// method request, so the value is read back out of the request's own headers and query-string
/// parameters — under the names THE REQUEST carried them, which is why the header lookup folds
/// case as an HTTP field name does.
const AUTHORIZER_SOURCE: &str = r#"
ACCEPTED = "open-sesame"
HEADER = "x-gate-token"
PARAMETER = "gate"


def presented(event):
    token = event.get("authorizationToken")
    if token:
        return token
    for name, value in (event.get("headers") or {}).items():
        if name.lower() == HEADER and value:
            return value
    for name, value in (event.get("queryStringParameters") or {}).items():
        if name == PARAMETER and value:
            return value
    return ""


def lambda_handler(event, context):
    token = presented(event)
    return {
        "principalId": "caller-" + token,
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": "Allow" if token == ACCEPTED else "Deny",
                    "Resource": event["methodArn"],
                }
            ],
        },
    }
"#;

/// One gated method of the api: the authorizer deciding it and what its integration renders.
struct Gated {
    /// The path part the method sits on, which also names its authorizer and its body.
    part: &'static str,
    /// `Authorizer$type`.
    kind: &'static str,
    /// The request header this method's authorizer declares as an identity source, if any.
    declared_header: Option<&'static str>,
    /// The query-string parameter it declares, if any.
    declared_parameter: Option<&'static str>,
    /// What this method's integration response renders, which is the body an ALLOWED call
    /// carries. Its own, so no method's answer can stand in for another's.
    body: &'static str,
}

/// The methods the api carries, each on its own path so one deployment serves every row. They
/// differ along the locations their authorizer declares, how many it declares, and the
/// authorizer type reading them.
const GATED: &[Gated] = &[
    Gated {
        part: "token-header",
        kind: "TOKEN",
        declared_header: Some(TOKEN_HEADER),
        declared_parameter: None,
        body: r#"{"gate":"token-header"}"#,
    },
    Gated {
        part: "request-header",
        kind: "REQUEST",
        declared_header: Some(GATE_HEADER),
        declared_parameter: None,
        body: r#"{"gate":"request-header"}"#,
    },
    Gated {
        part: "request-query",
        kind: "REQUEST",
        declared_header: None,
        declared_parameter: Some(GATE_PARAMETER),
        body: r#"{"gate":"request-query"}"#,
    },
    Gated {
        part: "request-pair",
        kind: "REQUEST",
        declared_header: Some(GATE_HEADER),
        declared_parameter: Some(GATE_PARAMETER),
        body: r#"{"gate":"request-pair","sources":2}"#,
    },
];

/// The method of `part`, so a row names the method it addresses by its path.
fn gated(part: &str) -> &'static Gated {
    GATED
        .iter()
        .find(|method| method.part == part)
        .expect("a row addressing a method this api carries")
}

/// The header name a row presents its header value at: the one this method's authorizer declares,
/// or — for a method whose authorizer declares no header at all — [`GATE_HEADER`], which that
/// authorizer then declares nothing about.
fn header_name(method: &Gated) -> &'static str {
    method.declared_header.unwrap_or(GATE_HEADER)
}

/// The `identitySource` declaration of one method's authorizer: every location it declares, in
/// order, comma-separated as the model spells a list of them.
fn identity_source(method: &Gated) -> String {
    let mut declared = Vec::new();
    if let Some(header) = method.declared_header {
        declared.push(format!("{HEADER_SOURCE_PREFIX}{header}"));
    }
    if let Some(parameter) = method.declared_parameter {
        declared.push(format!("{QUERY_SOURCE_PREFIX}{parameter}"));
    }
    declared.join(",")
}

/// What the stage owes one row.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The method's integration body, which only a call the authorizer ALLOWED reaches.
    Served,
    /// The explicit-deny refusal, which is the function's own decision about this method.
    ExplicitDeny,
    /// The refusal of a request that presented no identity at every source the authorizer
    /// declares, which the function is not asked about at all.
    Unauthorized,
}

/// One row: the method it addresses and what it carries at each of the two locations.
struct Row {
    /// What a failed assertion names this row by.
    case: &'static str,
    /// The method's path part.
    part: &'static str,
    /// The value presented at [`header_name`], or `None` for a request leaving that header out.
    header: Option<&'static str>,
    /// The value presented at [`GATE_PARAMETER`], or `None` for a request carrying no query
    /// string at all.
    parameter: Option<&'static str>,
    /// What the stage owes it.
    expected: Expected,
}

/// The rows. Each differs from the others along the sources its method's authorizer declares, or
/// along what it carries at them.
const ROWS: &[Row] = &[
    // One header-bound source, read by a `TOKEN` authorizer: the recorded shape.
    Row {
        case: "a TOKEN authorizer's declared header carrying the accepted value",
        part: "token-header",
        header: Some(ACCEPTED_TOKEN),
        parameter: None,
        expected: Expected::Served,
    },
    Row {
        case: "a TOKEN authorizer's declared header carrying a value its function denies",
        part: "token-header",
        header: Some(DENIED_TOKEN),
        parameter: None,
        expected: Expected::ExplicitDeny,
    },
    Row {
        case: "a TOKEN authorizer's declared header left out",
        part: "token-header",
        header: None,
        parameter: None,
        expected: Expected::Unauthorized,
    },
    Row {
        case: "a TOKEN authorizer's declared header present but carrying nothing",
        part: "token-header",
        header: Some(""),
        parameter: None,
        expected: Expected::Unauthorized,
    },
    Row {
        case: "the accepted value at a query parameter the TOKEN authorizer declares nothing \
               about",
        part: "token-header",
        header: None,
        parameter: Some(ACCEPTED_TOKEN),
        expected: Expected::Unauthorized,
    },
    // One header-bound source, read by a `REQUEST` authorizer.
    Row {
        case: "a REQUEST authorizer's one declared header carrying the accepted value",
        part: "request-header",
        header: Some(ACCEPTED_TOKEN),
        parameter: None,
        expected: Expected::Served,
    },
    Row {
        case: "a REQUEST authorizer's one declared header carrying a denied value",
        part: "request-header",
        header: Some(DENIED_TOKEN),
        parameter: None,
        expected: Expected::ExplicitDeny,
    },
    Row {
        case: "the accepted value at a query parameter this REQUEST authorizer declares nothing \
               about",
        part: "request-header",
        header: None,
        parameter: Some(ACCEPTED_TOKEN),
        expected: Expected::Unauthorized,
    },
    // One query-bound source: the location the list's documented example names beside a header.
    Row {
        case: "a REQUEST authorizer's one declared query parameter carrying the accepted value",
        part: "request-query",
        header: None,
        parameter: Some(ACCEPTED_TOKEN),
        expected: Expected::Served,
    },
    Row {
        case: "a REQUEST authorizer's one declared query parameter carrying a denied value",
        part: "request-query",
        header: None,
        parameter: Some(DENIED_TOKEN),
        expected: Expected::ExplicitDeny,
    },
    Row {
        case: "a declared query parameter left out, with the accepted value at a header this \
               authorizer declares nothing about",
        part: "request-query",
        header: Some(ACCEPTED_TOKEN),
        parameter: None,
        expected: Expected::Unauthorized,
    },
    Row {
        case: "a declared query parameter present but carrying nothing",
        part: "request-query",
        header: None,
        parameter: Some(""),
        expected: Expected::Unauthorized,
    },
    // Two sources bound to two different locations: every one of them has to be carried.
    Row {
        case: "both declared sources carried, the header's value the accepted one",
        part: "request-pair",
        header: Some(ACCEPTED_TOKEN),
        parameter: Some(FILLER_TOKEN),
        expected: Expected::Served,
    },
    Row {
        case: "both declared sources carried, the header's value a denied one",
        part: "request-pair",
        header: Some(DENIED_TOKEN),
        parameter: Some(FILLER_TOKEN),
        expected: Expected::ExplicitDeny,
    },
    Row {
        case: "the accepted value at one declared source and the other left out",
        part: "request-pair",
        header: Some(ACCEPTED_TOKEN),
        parameter: None,
        expected: Expected::Unauthorized,
    },
    Row {
        case: "the accepted value at the other declared source and the first left out",
        part: "request-pair",
        header: None,
        parameter: Some(ACCEPTED_TOKEN),
        expected: Expected::Unauthorized,
    },
    Row {
        case: "both declared sources present but one carrying nothing",
        part: "request-pair",
        header: Some(ACCEPTED_TOKEN),
        parameter: Some(""),
        expected: Expected::Unauthorized,
    },
    Row {
        case: "neither declared source present",
        part: "request-pair",
        header: None,
        parameter: None,
        expected: Expected::Unauthorized,
    },
];

/// One request to the api's own invoke endpoint, carrying `headers` and the query string `query`,
/// and no credential, as a client of a custom-authorized method sends none. The sibling suites'
/// [`crate::stage_authorizer_gates_a_method_attached_after_the_deployment::stage_call`] carries no
/// query string, which is the one thing a query-bound identity source is read from, so the call is
/// made here instead.
async fn stage_call(
    router: &MultiServiceRouter,
    api: &str,
    part: &str,
    headers: &[(&str, &str)],
    query: Option<&str>,
) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let question = query.map(|query| format!("?{query}")).unwrap_or_default();
    let mut builder = http::Request::builder()
        .method(VERB)
        .uri(format!("https://{host}/{STAGE}/{part}{question}"))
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

/// Grant `apigateway.amazonaws.com` the invocation of the one function every authorizer of this
/// api names. It states no `SourceArn`, so ONE statement admits the call from each of them — which
/// is why the sibling suites' per-authorizer grant is not the one used here.
async fn grant(router: &MultiServiceRouter) {
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke-declared-sources",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission: expected HTTP 201, got {status} with {granted}"
    );
}

/// Stand the api up: the one authorizer function, an authorizer per declaration shape, a
/// `CUSTOM`-authorized method behind a `MOCK` integration for each, and the stage that serves
/// them. Answers the api id and each method's resource id, by path part.
async fn deployed(router: &MultiServiceRouter) -> (String, Vec<(&'static str, String)>) {
    let case = "the declared-sources api";
    let function_arn = authorizer_function(router, case, FUNCTION, AUTHORIZER_SOURCE).await;
    grant(router).await;

    let created = accepted(
        router,
        &format!("{case} / CreateRestApi"),
        "POST",
        "/restapis",
        Some(json!({ "name": "declared-identity-sources" })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &created, "id");
    let root = member("CreateRestApi", &created, "rootResourceId");

    let mut resources = Vec::new();
    for method in GATED {
        let authorizer = accepted(
            router,
            &format!("{case} / CreateAuthorizer({})", method.part),
            "POST",
            &format!("/restapis/{api}/authorizers"),
            Some(json!({
                "name": format!("{}-authorizer", method.part),
                "type": method.kind,
                "authorizerUri": format!(
                    "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                     {function_arn}/invocations"
                ),
                "identitySource": identity_source(method),
                // "If it equals 0, authorization caching is disabled", so every row reaches the
                // function with its own values and no row is decided by another's held result.
                "authorizerResultTtlInSeconds": 0,
            })),
            201,
        )
        .await;
        let authorizer = member("CreateAuthorizer", &authorizer, "id");
        let resource = accepted(
            router,
            &format!("{case} / CreateResource({})", method.part),
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": method.part })),
            201,
        )
        .await;
        let resource = member("CreateResource", &resource, "id");
        let method_path = format!("/restapis/{api}/resources/{resource}/methods/{VERB}");
        accepted(
            router,
            &format!("{case} / PutMethod({})", method.part),
            "PUT",
            &method_path,
            Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
            201,
        )
        .await;
        mock_integration(
            router,
            &format!("{case} / {}", method.part),
            &method_path,
            method.body,
        )
        .await;
        resources.push((method.part, resource));
    }

    accepted(
        router,
        &format!("{case} / CreateDeployment"),
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    (api, resources)
}

/// RULE: every source an authorizer declares has to be carried before its function is asked, and
/// once they are, the stage answers that function's own decision.
#[tokio::test]
async fn every_declared_identity_source_must_be_carried_before_the_authorizer_decides() {
    let router = emulator();
    let (api, resources) = deployed(&router).await;

    for row in ROWS {
        let case = row.case;
        let method = gated(row.part);
        let (expected_status, expected_body) = match row.expected {
            Expected::Served => (200, method.body),
            Expected::ExplicitDeny => EXPLICIT_DENY,
            Expected::Unauthorized => UNAUTHORIZED,
        };
        let headers: Vec<(&str, &str)> = row
            .header
            .map(|value| vec![(header_name(method), value)])
            .unwrap_or_default();
        let query = row
            .parameter
            .map(|value| format!("{GATE_PARAMETER}={value}"));
        let (status, answered) = tokio::time::timeout(
            ANSWERED_WITHIN,
            stage_call(&router, &api, row.part, &headers, query.as_deref()),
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

    // `TestInvokeMethod` simulates the method request rather than going through the stage, so no
    // declaration is read for it: a simulation carrying nothing at all is answered with the
    // method's integration body, whichever authorizer gates it.
    for (part, resource) in &resources {
        let method = gated(part);
        let case = format!("TestInvokeMethod on the {part} method with no headers at all");
        let simulated = tokio::time::timeout(
            ANSWERED_WITHIN,
            accepted(
                &router,
                &case,
                "POST",
                &format!("/restapis/{api}/resources/{resource}/methods/{VERB}"),
                Some(json!({ "headers": Value::Object(serde_json::Map::new()) })),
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
            compact(method.body),
            "case {case:?}: expected the integration body {:?}, got {reported:?}",
            method.body
        );
    }
}
