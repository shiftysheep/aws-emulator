// SPDX-License-Identifier: CC0-1.0

//! What a user listing does with the name filters it is given, driven over HTTP against one
//! running emulator.
//!
//! The rules under test:
//!
//! * `ListUsers$firstName` and `$lastName` are `@httpQuery` filters whose target's
//!   `@pattern ^[\S\s]*$` matches every string
//!   (`smithy_query(query="operation",operation="ListUsers")`), so no modelled constraint can
//!   refuse one and the operation owns the whole rule. A filter value that is not a NAME —
//!   the one rule this API applies to every member it calls a name — cannot select an account,
//!   so the listing is refused rather than answered from it.
//! * That refusal is the modelled `ValidationError` (`@error client`, `@httpError 422`)
//!   carrying exactly one `ErrorDetail` in `reasons`: `field` names the member in the
//!   snake_case spelling this API's wire names it by, `reason` is the one fixed sentence
//!   `<member> is not a valid name` with the member as the model spells it, and
//!   `ValidationError$message` stays unset.
//! * A filter value that IS a name is applied: the listing comes back narrowed to the accounts
//!   whose stored name matches, and a refused listing reports no users at all.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response serialization —
//! so what it asserts is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::DEFAULT_SECURITY_GROUP_ID;
use smithy_server_runtime::MultiServiceRouter;

/// The status the model declares for `ValidationError` (`@httpError 422`).
const VALIDATION_ERROR_STATUS: u16 = 422;

/// The error shape a restJson1 client resolves such a refusal to.
const VALIDATION_ERROR_SHAPE: &str = "ValidationError";

/// One answer as a client sees it: the status, the `x-amzn-errortype` header and the body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

/// A fresh emulator holding only this service, over its own engine, so one test's networks
/// are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; what a filter value does is.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// Create a network holding two accounts, and return its minted id.
async fn network_with_users(router: &MultiServiceRouter) -> String {
    let answer = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": "filter-net", "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "CreateNetwork: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    let network_id = answer.body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork: no networkId in {}", answer.body))
        .to_string();

    let answer = call(
        router,
        "POST",
        &format!("/networks/{network_id}/users"),
        Some(json!({
            "users": [
                {
                    "username": "ada@example.com",
                    "firstName": "Ada",
                    "lastName": "Lovelace",
                    "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID],
                },
                {
                    "username": "grace@example.com",
                    "firstName": "Grace",
                    "lastName": "Hopper",
                    "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID],
                },
            ],
        })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "BatchCreateUser: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    network_id
}

/// The filter values that are not names, one row per way the name rule can be broken.
///
/// The rows differ along what the rule generalises over: the class of a character the value is
/// built from (a symbol, punctuation outside the separators a name carries, a control
/// character, a pictograph), where a space sits, and the empty value. `^[\S\s]*$` refuses none
/// of them, so every row reaches the handler and is decided by the name rule alone.
fn values_that_are_not_names() -> Vec<(&'static str, String)> {
    vec![
        ("empty", String::new()),
        ("an exclamation mark", "Ada!".to_string()),
        ("an at sign", "ada@example.com".to_string()),
        ("a slash", "Ada/Lovelace".to_string()),
        ("a quote", "O\"Hara".to_string()),
        ("a percent sign", "%".to_string()),
        ("a currency symbol", "Ada€".to_string()),
        ("a control character", "Ada\u{7}".to_string()),
        ("a line break", "Ada\nLovelace".to_string()),
        ("a leading space", " Ada".to_string()),
        ("a trailing space", "Ada ".to_string()),
        ("spaces only", "   ".to_string()),
        ("a pictograph", "Ada\u{1f6e1}".to_string()),
    ]
}

/// The filter values that ARE names, which must be applied rather than refused.
///
/// The rows span the characters a name is built from — letters, digits, the separators, a
/// period, and a letter outside ASCII — and a value no account carries, which narrows the
/// listing to nothing instead of being refused.
fn values_that_are_names() -> Vec<(&'static str, String)> {
    vec![
        ("a stored first name", "Ada".to_string()),
        ("a single letter", "A".to_string()),
        ("a hyphenated name", "Ada-Mae".to_string()),
        ("a name with an underscore", "Ada_Mae".to_string()),
        ("a name with an internal space", "Ada Mae".to_string()),
        ("a name with a period", "Ada M.".to_string()),
        ("digits", "2024".to_string()),
        ("a letter outside ASCII", "Áda".to_string()),
    ]
}

/// RULE: a name filter that is not a name is refused 422 with one detail naming the member and
/// the fixed sentence, for EITHER filter member, and the listing reports nothing.
#[tokio::test]
async fn a_name_filter_that_is_not_a_name_is_refused_with_one_detail() {
    let router = emulator();
    let network_id = network_with_users(&router).await;

    // (the query parameter, the `field` its detail names, the member its `reason` names)
    let members = [
        ("firstName", "first_name", "firstName"),
        ("lastName", "last_name", "lastName"),
    ];

    for (parameter, field, member) in members {
        for (case, value) in values_that_are_not_names() {
            let encoded: String = value
                .bytes()
                .map(|byte| match byte {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                        (byte as char).to_string()
                    }
                    other => format!("%{other:02X}"),
                })
                .collect();
            let answer = call(
                &router,
                "GET",
                &format!("/networks/{network_id}/users?{parameter}={encoded}"),
                None,
            )
            .await;
            assert_eq!(
                answer.status, VALIDATION_ERROR_STATUS,
                "case {parameter} {case:?}: expected status {VALIDATION_ERROR_STATUS}, got {} \
                 with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_type, VALIDATION_ERROR_SHAPE,
                "case {parameter} {case:?}: expected x-amzn-errortype {VALIDATION_ERROR_SHAPE}, \
                 got {:?}",
                answer.error_type
            );
            let reasons = answer.body["reasons"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {parameter} {case:?}: expected a reasons list, got {}",
                        answer.body
                    )
                });
            assert_eq!(
                reasons.len(),
                1,
                "case {parameter} {case:?}: one refused member is one detail, got {}",
                answer.body
            );
            assert_eq!(
                reasons[0]["field"],
                json!(field),
                "case {parameter} {case:?}: expected the detail to name {field}, got {}",
                answer.body
            );
            assert_eq!(
                reasons[0]["reason"],
                json!(format!("{member} is not a valid name")),
                "case {parameter} {case:?}: expected the fixed sentence, got {}",
                reasons[0]["reason"]
            );
            assert!(
                answer.body["message"].is_null(),
                "case {parameter} {case:?}: this class states no envelope sentence, got {}",
                answer.body
            );
            assert!(
                answer.body["users"].is_null(),
                "case {parameter} {case:?}: a refused listing reports no users, got {}",
                answer.body
            );
        }
    }
}

/// RULE: a filter value that IS a name is applied — the listing is answered, narrowed to the
/// accounts whose stored name matches, and a name no account carries narrows it to none.
#[tokio::test]
async fn a_name_filter_that_is_a_name_is_applied() {
    let router = emulator();
    let network_id = network_with_users(&router).await;

    for (parameter, matching) in [("firstName", "Ada"), ("lastName", "Lovelace")] {
        for (case, value) in values_that_are_names() {
            let encoded = value.replace(' ', "%20");
            let answer = call(
                &router,
                "GET",
                &format!("/networks/{network_id}/users?{parameter}={encoded}"),
                None,
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {parameter} {case:?}: expected 200, got {} with {}",
                answer.status, answer.body
            );
            let users = answer.body["users"].as_array().cloned().unwrap_or_default();
            let expected = usize::from(value == matching);
            assert_eq!(
                users.len(),
                expected,
                "case {parameter} {case:?}: expected {expected} user(s), got {}",
                answer.body
            );
        }
    }

    // A listing with no name filter at all still reports every account, so the rule reaches
    // only the filters a request carries.
    let answer = call(
        &router,
        "GET",
        &format!("/networks/{network_id}/users"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"no name filter\": expected 200, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["users"].as_array().map(Vec::len),
        Some(2),
        "case \"no name filter\": expected both accounts, got {}",
        answer.body
    );
}
