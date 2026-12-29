// SPDX-License-Identifier: CC0-1.0

//! Which `IdentitySource` an api of each `ProtocolType` admits for a Lambda (`REQUEST`)
//! authorizer, end to end.
//!
//! The rule these cases assert, one level above the recorded case (a WebSocket api's
//! authorizer created with a selection expression):
//!
//! > **An identity source is a mapping expression spelled the way the PARENT API's protocol
//! > spells one.** `Authorizer$IdentitySource` documents both spellings — "this value is
//! > route.request.header.Auth, route.request.querystring.Name for WebSocket APIs. For HTTP
//! > APIs, use selection expressions prefixed with $, for example, $request.header.Auth" —
//! > and each api admits ITS own: an api whose authorizers read the CONNECTION REQUEST takes
//! > `route.request.header.…`, `route.request.querystring.…`, `context.…` and
//! > `stageVariables.…`, and an api whose authorizers read each request through a selection
//! > expression takes the four `$`-prefixed forms. An entry of any other form — the other
//! > protocol's spelling, no namespace at all, a prefix with no name after it — names nothing
//! > the authorization step could read an identity from, so the write is refused 400
//! > `BadRequestException` in that protocol's own sentence and nothing is stored. A list with
//! > no entry at all names no identity to verify, which "For a REQUEST authorizer, this is
//! > optional" permits.
//!
//! The rows span what the rule generalises over: both protocols, every form each one admits,
//! several entries, the empty list, and the forms that name nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::request_identity_source::invalid_request_identity_source_message;
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::websocket_identity_source::invalid_websocket_identity_source_message;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The error this service refuses a request its own input is wrong in with.
const BAD_REQUEST: &str = "BadRequestException";

/// A well-formed Lambda authorizer URI, the form `AuthorizerUri` documents.
fn lambda_uri() -> String {
    "arn:aws:apigateway:eu-west-1:lambda:path/2015-03-31/functions/\
     arn:aws:lambda:eu-west-1:123456789012:function:identity-source/invocations"
        .to_string()
}

/// Create one api of `protocol` and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str, protocol: &str) -> String {
    let mut request = json!({ "name": name, "protocolType": protocol });
    if protocol == "WEBSOCKET" {
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Ask for one `REQUEST` authorizer carrying `identity_source` and answer `(status, body)`.
async fn create_authorizer(
    emulator: &MultiServiceRouter,
    api_id: &str,
    protocol: &str,
    name: &str,
    identity_source: &[&str],
) -> (u16, Value) {
    let mut request = json!({
        "name": name,
        "authorizerType": "REQUEST",
        "authorizerUri": lambda_uri(),
        "identitySource": identity_source
    });
    if protocol != "WEBSOCKET" {
        // "Required for HTTP API Lambda authorizers"
        // (`CreateAuthorizer$AuthorizerPayloadFormatVersion`).
        request["authorizerPayloadFormatVersion"] = json!("2.0");
    }
    call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/authorizers"),
        Some(request),
    )
    .await
}

/// How many authorizers an api holds, read back through `GetAuthorizers`.
async fn authorizer_count(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> usize {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/authorizers"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetAuthorizers, got {status} {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// One row: the identity source a request carries and whether the api admits it.
struct Row {
    case: &'static str,
    identity_source: &'static [&'static str],
    admitted: bool,
}

/// The rows an api whose authorizers read the CONNECTION REQUEST is driven over.
fn websocket_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a header of the connection request",
            identity_source: &["route.request.header.Auth"],
            admitted: true,
        },
        Row {
            case: "a query-string parameter of the connection request",
            identity_source: &["route.request.querystring.token"],
            admitted: true,
        },
        Row {
            case: "the documented pair",
            identity_source: &["route.request.header.Auth", "route.request.querystring.Name"],
            admitted: true,
        },
        Row {
            case: "a stage variable",
            identity_source: &["stagevariables.tenant"],
            admitted: true,
        },
        Row {
            case: "a context variable",
            identity_source: &["context.identity.sourceIp"],
            admitted: true,
        },
        Row {
            case: "no entry at all",
            identity_source: &[],
            admitted: true,
        },
        Row {
            case: "the other protocol's selection-expression spelling",
            identity_source: &["$request.header.Authorization"],
            admitted: false,
        },
        Row {
            case: "the other protocol's spelling of a query-string parameter",
            identity_source: &["$request.querystring.token"],
            admitted: false,
        },
        Row {
            case: "one of the other protocol's entries among well-formed ones",
            identity_source: &["route.request.header.Auth", "$request.querystring.token"],
            admitted: false,
        },
        Row {
            case: "no namespace at all",
            identity_source: &["header.Authorization"],
            admitted: false,
        },
        Row {
            case: "a prefix naming nothing",
            identity_source: &["route.request.header."],
            admitted: false,
        },
    ]
}

/// The rows an api whose authorizers read each request through a selection expression is
/// driven over.
fn http_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a request header",
            identity_source: &["$request.header.Authorization"],
            admitted: true,
        },
        Row {
            case: "a request query-string parameter",
            identity_source: &["$request.querystring.token"],
            admitted: true,
        },
        Row {
            case: "a header and a query-string parameter",
            identity_source: &["$request.header.Authorization", "$request.querystring.name"],
            admitted: true,
        },
        Row {
            case: "a stage variable",
            identity_source: &["$stageVariables.tenant"],
            admitted: true,
        },
        Row {
            case: "a context parameter",
            identity_source: &["$context.identity.sourceIp"],
            admitted: true,
        },
        Row {
            case: "no entry at all",
            identity_source: &[],
            admitted: true,
        },
        Row {
            case: "the other protocol's spelling of a header",
            identity_source: &["route.request.header.Auth"],
            admitted: false,
        },
        Row {
            case: "no namespace at all",
            identity_source: &["header.Authorization"],
            admitted: false,
        },
        Row {
            case: "a prefix naming nothing",
            identity_source: &["$request.header."],
            admitted: false,
        },
        Row {
            case: "one unprefixed entry among well-formed ones",
            identity_source: &["$request.header.Authorization", "querystring.token"],
            admitted: false,
        },
    ]
}

/// Drive one protocol's rows: an admitted row is stored and reported back, a refused one is
/// answered that protocol's own sentence and stores nothing.
async fn assert_rows(protocol: &str, rows: Vec<Row>) {
    let emulator = emulator();
    let api_id = create_api(
        &emulator,
        "identity source grammar",
        &format!("identity-source-{}", protocol.to_lowercase()),
        protocol,
    )
    .await;

    let mut minted = 0;
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let (status, body) = create_authorizer(
            &emulator,
            &api_id,
            protocol,
            &format!("grammar-{index}"),
            row.identity_source,
        )
        .await;
        if row.admitted {
            minted += 1;
            assert_eq!(
                status, 201,
                "case {protocol} {case:?}: expected 201 from CreateAuthorizer, got {status} \
                 {body}"
            );
            // The round trip: the store is what answers a later reader.
            let authorizer_id = as_str(&body, "authorizerId");
            let (status, fetched) = call(
                &emulator,
                "GET",
                &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {protocol} {case:?}: expected 200 from GetAuthorizer, got {status} \
                 {fetched}"
            );
            assert_eq!(
                fetched.get("identitySource").cloned(),
                Some(json!(row.identity_source)),
                "case {protocol} {case:?}: GetAuthorizer must report the stored identity \
                 source, got {fetched}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {protocol} {case:?}: an expression this api cannot read must be refused \
                 400, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                BAD_REQUEST,
                "case {protocol} {case:?}: expected {BAD_REQUEST}, got {body}"
            );
            let sources: Vec<String> = row
                .identity_source
                .iter()
                .map(|source| (*source).to_string())
                .collect();
            let expected = if protocol == "WEBSOCKET" {
                invalid_websocket_identity_source_message(&sources)
            } else {
                invalid_request_identity_source_message(&sources)
            };
            assert_eq!(
                body.get("message").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {protocol} {case:?}: expected this protocol's own sentence, got {body}"
            );
        }
        // A refused create mints nothing, so the api holds exactly the admitted rows.
        let held = authorizer_count(&emulator, case, &api_id).await;
        assert_eq!(
            held, minted,
            "case {protocol} {case:?}: expected the api to hold {minted} authorizer(s), got \
             {held}"
        );
    }
}

/// RULE, over an api whose authorizers read the connection request.
#[tokio::test]
async fn a_connection_request_authorizer_names_its_sources_in_its_own_spelling() {
    assert_rows("WEBSOCKET", websocket_rows()).await;
}

/// RULE, over an api whose authorizers read each request through a selection expression.
#[tokio::test]
async fn a_selection_expression_authorizer_names_its_sources_in_its_own_spelling() {
    assert_rows("HTTP", http_rows()).await;
}

/// The two refusals are DIFFERENT sentences about the same member: each names the forms its
/// own api admits, so a caller reads the forms it may actually choose from.
#[tokio::test]
async fn each_protocol_states_the_forms_it_admits() {
    let sources = vec!["header.Authorization".to_string()];
    let websocket = invalid_websocket_identity_source_message(&sources);
    let http = invalid_request_identity_source_message(&sources);
    assert_ne!(
        websocket, http,
        "expected each protocol's refusal to state its own forms, got {websocket:?} for both"
    );
    for (protocol, message, expected) in [
        ("WEBSOCKET", &websocket, "route.request."),
        ("HTTP", &http, "request header"),
    ] {
        assert!(
            message.contains(expected),
            "case {protocol:?}: expected the sentence to name {expected:?}, got {message:?}"
        );
        assert!(
            message.contains("header.Authorization"),
            "case {protocol:?}: expected the sentence to state the expression the request \
             sent, got {message:?}"
        );
    }
}
