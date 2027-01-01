// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHERE a WebSocket api may be left selecting the API key a metered
//! call presents from.
//!
//! The rule, one level above the recorded case (one WebSocket api created with an expression
//! naming a header of the caller's own choosing):
//!
//! > An `ApiKeySelectionExpression` a WebSocket api is left carrying names one of the two
//! > places API Gateway looks for an api key — the request header it documents a key being
//! > presented in (`$request.header.x-api-key`, which is also the value an api that names none
//! > is created with) or the key the `REQUEST` authorizer in front of the call published
//! > (`$context.authorizer.usageIdentifierKey`). Any other expression is refused `400
//! > BadRequestException` with the sentence that lists the two permitted values, by `CreateApi`
//! > and by `UpdateApi` alike: a refused create leaves no api behind, and a refused patch
//! > applies none of its other members.
//!
//! The rows span what the rule generalises over: WHICH part of a call an off-list expression
//! names (another request header, a query-string parameter, another member of the authorizer's
//! own answer, a value that is no expression at all, the empty one), the CASE it is spelled in
//! — a mapping expression names its source exactly, so a permitted value in another case is
//! not that value — and the operation that carries it.
//!
//! WHETHER the member configures anything on an api at all is the protocol gate's question and
//! is asked first (`api_capability_protocol_refusals`): an HTTP api selects no key, so it is
//! never held to this catalog. The data plane's reading of a STORED expression is
//! `websocket_connect_api_key`'s and `websocket_connect_authorizer_metered_key`'s.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The modelled error every refusal below carries, and its status.
const BAD_REQUEST: &str = "BadRequestException";
const REFUSED: u16 = 400;

/// The statuses this service answers a create and a patch of an api with.
const CREATED: u16 = 201;
const PATCHED: u16 = 201;

/// The route selection expression every api below is created with ("This property is required
/// for WebSocket APIs", `CreateApi$RouteSelectionExpression`).
const SOCKET_ROUTE_SELECTION: &str = "$request.body.action";

/// The two expressions a WebSocket api may select an api key by, as the service's own catalog
/// lists them (`crate::state::api_key_selection_expression`, whose constants these mirror on
/// the wire).
const REQUEST_HEADER_EXPRESSION: &str = "$request.header.x-api-key";
const AUTHORIZER_KEY_EXPRESSION: &str = "$context.authorizer.usageIdentifierKey";

/// The sentence an expression naming anywhere else is refused with: fixed text, and the two
/// permitted expressions it lists.
fn invalid_expression() -> String {
    format!(
        "Invalid api key selection expression. Valid values are {REQUEST_HEADER_EXPRESSION} and \
         {AUTHORIZER_KEY_EXPRESSION}"
    )
}

/// One row: the expression a request carries and whether an api may be left carrying it.
struct Row {
    case: &'static str,
    expression: &'static str,
    admitted: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the request header AWS documents an api key in",
            expression: REQUEST_HEADER_EXPRESSION,
            admitted: true,
        },
        Row {
            case: "the key the connection request's authorizer published",
            expression: AUTHORIZER_KEY_EXPRESSION,
            admitted: true,
        },
        Row {
            // The recorded case.
            case: "another header of the request",
            expression: "$request.header.x-client-key",
            admitted: false,
        },
        Row {
            case: "a query-string parameter of the request",
            expression: "$request.querystring.apiKey",
            admitted: false,
        },
        Row {
            case: "another member of the authorizer's own answer",
            expression: "$context.authorizer.meterKey",
            admitted: false,
        },
        Row {
            case: "a context variable that is no key at all",
            expression: "$context.requestId",
            admitted: false,
        },
        Row {
            case: "a header name carrying no expression",
            expression: "x-api-key",
            admitted: false,
        },
        Row {
            case: "the permitted header expression spelled in another case",
            expression: "$Request.Header.X-Api-Key",
            admitted: false,
        },
        Row {
            case: "the empty expression",
            expression: "",
            admitted: false,
        },
    ]
}

/// Create one api and answer `(status, body)`.
async fn create(emulator: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(emulator, "POST", "/v2/apis", Some(body)).await
}

/// Read one api back through `GetApi`.
async fn stored(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Value {
    let (status, body) = call(emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetApi must answer 200, got {status} {body}"
    );
    body
}

/// How many apis the store holds, through `GetApis`.
async fn stored_api_count(emulator: &MultiServiceRouter) -> usize {
    let (status, body) = call(emulator, "GET", "/v2/apis", None).await;
    assert_eq!(status, 200, "GetApis must answer 200, got {status} {body}");
    body["items"].as_array().map(Vec::len).unwrap_or_default()
}

/// Assert `answered` is the refusal that lists the two permitted expressions.
fn assert_refused(case: &str, status: u16, answered: &Value) {
    assert_eq!(
        status, REFUSED,
        "case {case:?}: expected {REFUSED}, got {status} {answered}"
    );
    assert_eq!(
        error_code(answered),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {answered}"
    );
    assert_eq!(
        answered.get("message").and_then(Value::as_str),
        Some(invalid_expression().as_str()),
        "case {case:?}: expected the refusal naming both permitted expressions, got {answered}"
    );
}

/// RULE: a create is served only for an expression naming one of the two places the gateway
/// looks for a key, and a refused create leaves no api behind.
#[tokio::test]
async fn a_websocket_api_is_created_only_with_a_permitted_key_selection_expression() {
    let emulator = emulator();
    for row in rows() {
        let case = row.case;
        let before = stored_api_count(&emulator).await;
        let (status, answered) = create(
            &emulator,
            json!({
                "name": "key-selection-create",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION,
                "apiKeySelectionExpression": row.expression
            }),
        )
        .await;
        if !row.admitted {
            assert_refused(case, status, &answered);
            assert_eq!(
                stored_api_count(&emulator).await,
                before,
                "case {case:?}: a refused create must leave no api behind"
            );
            continue;
        }
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateApi must answer {CREATED}, got {status} {answered}"
        );
        let api_id = as_str(&answered, "apiId");
        let read = stored(&emulator, case, &api_id).await;
        assert_eq!(
            read.get("apiKeySelectionExpression").and_then(Value::as_str),
            Some(row.expression),
            "case {case:?}: GetApi must report the expression the api was created with"
        );
    }
}

/// RULE: a patch is served only for a permitted expression, and a refused one applies none of
/// its members — the stored expression and the description are both left as they were.
#[tokio::test]
async fn a_patch_leaves_a_websocket_api_selecting_only_where_the_gateway_looks() {
    let emulator = emulator();
    for row in rows() {
        let case = row.case;
        let (status, created) = create(
            &emulator,
            json!({
                "name": "key-selection-patch",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": SOCKET_ROUTE_SELECTION,
                "description": "before"
            }),
        )
        .await;
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateApi must answer {CREATED}, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");
        let before = stored(&emulator, case, &api_id).await;

        let (status, answered) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(json!({
                "apiKeySelectionExpression": row.expression,
                "description": "after"
            })),
        )
        .await;
        if !row.admitted {
            assert_refused(case, status, &answered);
            assert_eq!(
                stored(&emulator, case, &api_id).await,
                before,
                "case {case:?}: a refused patch must apply neither the expression nor the \
                 description"
            );
            continue;
        }
        assert_eq!(
            status, PATCHED,
            "case {case:?}: UpdateApi must answer {PATCHED}, got {status} {answered}"
        );
        let after = stored(&emulator, case, &api_id).await;
        assert_eq!(
            after.get("apiKeySelectionExpression").and_then(Value::as_str),
            Some(row.expression),
            "case {case:?}: an accepted patch applies the expression, got {after}"
        );
        assert_eq!(
            after.get("description").and_then(Value::as_str),
            Some("after"),
            "case {case:?}: an accepted patch applies its other members too, got {after}"
        );
    }
}

/// RULE: an api that names no expression at all is created selecting by the request header AWS
/// documents, which is one of the two permitted values — so the default is itself admitted.
#[tokio::test]
async fn the_default_expression_is_one_of_the_two_permitted_values() {
    let emulator = emulator();
    let case = "a WebSocket api that names no api key selection expression";
    let (status, created) = create(
        &emulator,
        json!({
            "name": "key-selection-default",
            "protocolType": "WEBSOCKET",
            "routeSelectionExpression": SOCKET_ROUTE_SELECTION
        }),
    )
    .await;
    assert_eq!(
        status, CREATED,
        "case {case:?}: CreateApi must answer {CREATED}, got {status} {created}"
    );
    assert_eq!(
        created
            .get("apiKeySelectionExpression")
            .and_then(Value::as_str),
        Some(REQUEST_HEADER_EXPRESSION),
        "case {case:?}: the default is the request header AWS documents, got {created}"
    );
    // And a patch naming nothing leaves that value in place rather than re-deciding it.
    let api_id = as_str(&created, "apiId");
    let (status, patched) = call(
        &emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}"),
        Some(json!({ "description": "after" })),
    )
    .await;
    assert_eq!(
        status, PATCHED,
        "case {case:?}: UpdateApi must answer {PATCHED}, got {status} {patched}"
    );
    assert_eq!(
        patched
            .get("apiKeySelectionExpression")
            .and_then(Value::as_str),
        Some(REQUEST_HEADER_EXPRESSION),
        "case {case:?}: a patch naming no expression keeps the stored one, got {patched}"
    );
}
