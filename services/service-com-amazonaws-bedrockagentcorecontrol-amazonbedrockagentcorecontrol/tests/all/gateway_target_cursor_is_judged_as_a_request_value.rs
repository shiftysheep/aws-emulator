// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for which fault `ListGatewayTargets` reports when its request
//! carries BOTH an unusable continuation cursor and a `gatewayIdentifier` this account
//! holds no gateway under.
//!
//! The rule under test: this listing judges its `nextToken` as a value of the REQUEST —
//! a cursor outside the codec the service's own pages are issued in resumes nothing, so it
//! is refused with the modelled `ValidationException` (HTTP 400) carrying the gateway
//! plane's one fixed sentence, whether or not the gateway the path names resolves. The
//! modelled `ResourceNotFoundException` (HTTP 404) is what the same listing answers once
//! the request itself is in order: with no cursor at all, or with a cursor the codec CAN
//! read, the gateway is looked for and an identifier naming none is reported absent. The
//! two refusals are different client contracts — a stale cursor says "start the listing
//! again", a missing gateway says "the resource is gone" — so a caller walking pages must
//! not be told its gateway was deleted because its cursor went bad.
//!
//! The rows span what the rule generalises over: every form a cursor outside the codec can
//! take (a sentence, no hex digit at all, an odd number of hex digits, hex that decodes to
//! no text, and the longest string the member's `@length` admits), both states of the
//! gateway the path names (one this account created and one it never did), and both
//! readable cursors — one this listing itself issued and one issued by another listing of
//! the same service — against each of those gateways.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised. The store is the one shared
//! engine, so what a create writes is what the listing reads.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// A `gatewayIdentifier` no create of this account minted, inside the member's modelled
/// pattern `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$` (`smithy_query(query="operation",
/// operation="ListGatewayTargets")`).
const ABSENT_GATEWAY: &str = "absentgateway-0123456789";

/// The sentence the gateway plane's listings answer a cursor they did not issue with.
const CURSOR_SENTENCE: &str = "The nextToken value that you provided is invalid or has \
                               expired. Get a new nextToken value and retry your request \
                               with it.";

/// The sentence this service answers for a gateway it does not hold.
const ABSENT_GATEWAY_SENTENCE: &str = "Failed to retrieve gateway because it doesn't exist. \
                                       Retry the request with a different resource \
                                       identifier.";

/// The longest `nextToken` the model admits: `TargetNextToken` is `@length` 1..2048 with
/// `@pattern ^\S*$` (`smithy_query(query="operation", operation="ListGatewayTargets")`), so
/// a token OF that length still reaches the handler rather than the boundary walk.
const MODELLED_TOKEN_MAX: usize = 2048;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Create a gateway and hand back the `gatewayId` it minted.
async fn create_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "authorizerType": "AWS_IAM",
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    text(&created, "gatewayId")
}

/// `ListGatewayTargets`: `GET /gateways/{gatewayIdentifier}/targets/`, optionally with a
/// page size and a cursor.
async fn list_targets(
    router: &MultiServiceRouter,
    gateway: &str,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("maxResults={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("nextToken={token}"));
    }
    let uri = if query.is_empty() {
        format!("/gateways/{gateway}/targets/")
    } else {
        format!("/gateways/{gateway}/targets/?{}", query.join("&"))
    };
    send(router, "GET", &uri, None).await
}

/// Every form of `nextToken` outside the codec this service issues, each inside the
/// member's modelled `@length` 1..2048 and `@pattern ^\S*$` so each one reaches the
/// handler.
fn foreign_cursors() -> Vec<(String, String)> {
    vec![
        (
            "a sentence of a cursor".to_string(),
            "not-a-token-this-service-issued".to_string(),
        ),
        ("no hex digit at all".to_string(), "zzzz".to_string()),
        ("an odd number of hex digits".to_string(), "0".to_string()),
        (
            "hex that decodes to no text".to_string(),
            "ffff".to_string(),
        ),
        (
            format!("the modelled maximum of {MODELLED_TOKEN_MAX} characters"),
            "z".repeat(MODELLED_TOKEN_MAX),
        ),
    ]
}

/// RULE: a cursor outside the codec the service's pages are issued in is a fault of the
/// REQUEST, so `ListGatewayTargets` answers the modelled 400 `ValidationException` with the
/// gateway plane's fixed sentence — naming `nextToken` as the member at fault — whether the
/// gateway the path names is one this account created or one it never did.
#[tokio::test]
async fn a_cursor_outside_the_codec_is_refused_whether_or_not_the_gateway_resolves() {
    let router = router();
    let held = create_gateway(&router, "cursorgateway").await;

    for (gateway_case, gateway) in [
        ("a gateway this account created", held.as_str()),
        ("a gateway this account never created", ABSENT_GATEWAY),
    ] {
        for (form, cursor) in foreign_cursors() {
            let case = format!("{gateway_case} with {form}");
            let (status, answered) = list_targets(&router, gateway, None, Some(&cursor)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 — a cursor this service never issued is a \
                 fault of the request — got {status} ({answered})"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {}",
                error_code(&answered)
            );
            assert_eq!(
                text(&answered, "message"),
                CURSOR_SENTENCE,
                "case {case:?}: expected the plane's fixed cursor sentence, got {}",
                text(&answered, "message")
            );
            assert_eq!(
                answered
                    .get("fieldList")
                    .and_then(Value::as_array)
                    .and_then(|fields| fields.first())
                    .map(|field| text(field, "name")),
                Some("nextToken".to_string()),
                "case {case:?}: expected the refusal to name nextToken, got {answered}"
            );
        }
    }
}

/// RULE, the other half: once the request itself is in order the gateway IS looked for, so
/// a listing of a gateway this account never created is the modelled 404
/// `ResourceNotFoundException` in that family's own words — with no cursor at all, and with
/// a cursor the codec can read (one this listing issued, and one another listing of the
/// same service issued).
#[tokio::test]
async fn a_readable_cursor_leaves_the_absent_gateway_to_be_reported() {
    let router = router();

    // Two gateways, so the gateway listing has a second page and hands back a cursor of
    // this service's own codec.
    let held = create_gateway(&router, "readablecursorone").await;
    create_gateway(&router, "readablecursortwo").await;
    let (status, first_page) = send(&router, "GET", "/gateways/?maxResults=1", None).await;
    assert_eq!(
        status, 200,
        "setup \"the first page of gateways\": expected HTTP 200, got {status} ({first_page})"
    );
    let issued = text(&first_page, "nextToken");
    assert!(
        !issued.is_empty(),
        "setup \"the first page of gateways\": expected a cursor while a gateway is left, got \
         {first_page}"
    );

    // And a cursor this very listing issued, off a gateway that holds two targets.
    let targets = create_gateway(&router, "cursorsourcegateway").await;
    let issued_by_this_listing = cursor_of_the_first_target_page(&router, &targets).await;

    for (form, cursor) in [
        ("no cursor at all".to_string(), None),
        (
            "a cursor another listing of this service issued".to_string(),
            Some(issued),
        ),
        (
            "a cursor this listing itself issued".to_string(),
            Some(issued_by_this_listing),
        ),
    ] {
        let case = format!("a gateway this account never created with {form}");
        let (status, answered) =
            list_targets(&router, ABSENT_GATEWAY, Some(1), cursor.as_deref()).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 — nothing about the request is at fault, so the \
             absent gateway is what the listing reports — got {status} ({answered})"
        );
        assert_eq!(
            error_code(&answered),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled ResourceNotFoundException, got {}",
            error_code(&answered)
        );
        assert_eq!(
            text(&answered, "message"),
            ABSENT_GATEWAY_SENTENCE,
            "case {case:?}: expected the missing gateway's fixed sentence, got {}",
            text(&answered, "message")
        );

        // The same cursors against a gateway this account DOES hold are served, so what the
        // rows above report is the gateway and not the cursor.
        let case = format!("a gateway this account created with {form}");
        let (status, listed) = list_targets(&router, &held, Some(1), cursor.as_deref()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the modelled success, got {status} ({listed})"
        );
        assert!(
            listed["items"].is_array(),
            "case {case:?}: items is required of every page, got {listed}"
        );
    }
}

/// The `nextToken` `ListGatewayTargets` itself issues: `gateway` is given two targets and
/// paged one at a time, so the first page leaves one over and carries a cursor.
///
/// A gateway takes a target only once the clock-owed transition out of `CREATING` has come
/// due, so the create is retried until the gateway is ready for it rather than waited out
/// for a fixed time.
async fn cursor_of_the_first_target_page(router: &MultiServiceRouter, gateway: &str) -> String {
    for name in ["cursorone", "cursortwo"] {
        create_target(router, gateway, name).await;
    }
    let (status, page) = list_targets(router, gateway, Some(1), None).await;
    assert_eq!(
        status, 200,
        "setup \"the first page of targets\": expected HTTP 200, got {status} ({page})"
    );
    let cursor = text(&page, "nextToken");
    assert!(
        !cursor.is_empty(),
        "setup \"the first page of targets\": expected a cursor while a target is left, got \
         {page}"
    );
    cursor
}

/// How long the poll below waits for a gateway to become ready to take a target: far longer
/// than the span the clock owes that transition, so a loaded host cannot fail the setup.
const READY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long the poll pauses between attempts.
const READY_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// Create one target on `gateway`, waiting for the gateway to be ready to take it.
async fn create_target(router: &MultiServiceRouter, gateway: &str, name: &str) {
    let body = json!({
        "name": name,
        "targetConfiguration": {"mcp": {"mcpServer": {"endpoint": "https://tools.example.com/mcp"}}},
    });
    let deadline = std::time::Instant::now() + READY_DEADLINE;
    loop {
        let (status, created) = send(
            router,
            "POST",
            &format!("/gateways/{gateway}/targets/"),
            Some(&body),
        )
        .await;
        if status == 202 {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "setup {name:?}: the gateway never became ready to take a target, last answer \
             {status} ({created})"
        );
        tokio::time::sleep(READY_PAUSE).await;
    }
}
