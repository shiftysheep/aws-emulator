// SPDX-License-Identifier: CC0-1.0

//! How a paginated read of this service words the refusal of a `nextToken` it cannot
//! resume from.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: an opaque pagination token is not judged as a value of its input
//! member. The member's published constraints — for `nextToken` a length bound and nothing
//! else (`smithy_query(query="operation",operation="ListInvestigationGroups")`) — are
//! applied by the boundary walk, and a token that satisfies them reaches the PAGINATION
//! layer, which refuses one it cannot read a resume position out of as a token-decoding
//! failure: the modelled 400 `ValidationException` whose message names the operation the
//! token was presented to and the WRAPPING SCHEMA the token's own payload states, and
//! which carries no clause about the member and nothing of the token's own text (it is
//! `@sensitive`).
//!
//! The rows differ along what the layer can read out of the token, which is what the rule
//! generalises over: a payload of zero sextets, a payload of printable ASCII, one whose
//! leading bit is set (the negative half of the 16-bit range), a group of the other base64
//! alphabet, the hex form this service's own tokens take, a token of zero sextets at the
//! member's published length maximum, and — the payloads no wrapping can be read out of at
//! all — a token shorter than one base64 group, a group spelling a single octet, and text
//! that is not base64. Each row's expected schema number is worked out from the token's
//! leading base64 group independently of the code under test and written in the table, so a
//! refusal that states a constant — or that reads the number out of anything but the
//! presented token — fails here. The boundary of the rule is the two tokens the listing
//! SERVES: none at all, and the token a page mints.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_aiops_aiops::state;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// A role ARN that satisfies the modelled `RoleArn` (len 20..2048, `^arn:.*$`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AIOpsAssistantRole";

/// The error code every refused row answers with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The published maximum length of the `nextToken` member, from its modelled target
/// (`smithy_query(query="operation",operation="ListInvestigationGroups")`: `nextToken`
/// targets `SensitiveStringWithLengthLimits`, `@length` 0..2048).
const NEXT_TOKEN_MAX_LEN: usize = 2048;

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_aiops_aiops::EmulatedService::new(
        engine,
    ));
    router
}

/// A request signed for `aiops` in [`REGION`], the signal the router routes on and the
/// handlers read the request's Region from.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aiops.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDAIOPSTEST/20260101/{REGION}/aiops/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one call, with the error code folded into `__type`.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The error code a failed call reported.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        // An error `__type` may be namespaced (`com.amazonaws.aiops#Foo`).
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` a call answered with.
fn message_of(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Percent-encode everything a URI query value may not carry literally — what an SDK does
/// for an `@httpQuery`-bound member.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Create one group in [`REGION`] and answer its ARN.
async fn create_group(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/investigationGroups",
        Some(&json!({ "name": name, "roleArn": ROLE_ARN })),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating {name:?}: expected 201, got {status} / {body:?}"
    );
    body.get("arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("creating {name:?}: no arn in {body:?}"))
        .to_string()
}

/// The message a refusal of a token has to carry, assembled from the fixed text of the
/// error class with the operation and the decoder's `reason` filled in. The reason is the
/// row's own, NOT a value read back out of the service.
fn expected_message(reason: &str) -> String {
    format!("Pagination token exception in operation 'ListInvestigationGroups': {reason}")
}

/// The reason a token whose payload states the wrapping schema `schema` is refused with.
fn wrapping_schema(schema: i16) -> String {
    format!("invalid payload wrapping schema {schema}")
}

/// The reason a token carrying no wrapping at all is refused with.
const NO_WRAPPING: &str = "invalid payload (no encryption schema version)";

/// Rows: `(case, the token the request carries, the reason its payload states)`.
///
/// A schema number is the first two octets of the payload the token's leading base64 group
/// spells, read as a big-endian signed 16-bit integer, worked out here by hand; a token
/// whose leading group yields fewer octets than that — because it is shorter than one
/// group, because the group spells a single octet, or because it is not base64 at all —
/// carries no wrapping for a schema to be read out of.
fn rows() -> Vec<(&'static str, String, String)> {
    vec![
        // "AAAA" spells three zero octets.
        (
            "a group of zero sextets",
            "AAAA".to_string(),
            wrapping_schema(0),
        ),
        (
            "a token of zero sextets at the member's published length maximum",
            "A".repeat(NEXT_TOKEN_MAX_LEN),
            wrapping_schema(0),
        ),
        // "c2lt" spells 0x73 0x69 0x6D.
        (
            "a payload of printable ASCII",
            "c2ltMnJlYWwtbmV2ZXItaXNzdWVk".to_string(),
            wrapping_schema(0x7369),
        ),
        // "zzzz" spells 0xCF 0x3C 0xF3; 0xCF3C read signed is -12484.
        (
            "a payload whose leading bit is set",
            "zzzz".to_string(),
            wrapping_schema(-12484),
        ),
        // "not-" belongs to the URL-safe alphabet ('-' is 62) and spells 0x9E 0x8B 0x7E.
        (
            "a group of the URL-safe alphabet",
            "not-a-token".to_string(),
            wrapping_schema(-24949),
        ),
        // Hex of two octets: "6162" spells 0xEB 0x5E 0xB6.
        (
            "the hex form this service's own tokens take",
            ::hex::encode("ab"),
            wrapping_schema(-5282),
        ),
        // Hex of an id-shaped value no group carries: "7a7a" spells 0xED 0xAE 0xDA.
        (
            "hex of an id-shaped value no group carries",
            ::hex::encode("z".repeat(state::GROUP_ID_LEN)),
            wrapping_schema(-4690),
        ),
        (
            "a token shorter than one base64 group",
            "abc".to_string(),
            NO_WRAPPING.to_string(),
        ),
        // "AA==" spells one octet, fewer than a wrapping schema occupies.
        (
            "a group spelling a single octet",
            "AA==".to_string(),
            NO_WRAPPING.to_string(),
        ),
        (
            "text whose leading characters are not base64 at all",
            "!!!!-not-base64".to_string(),
            NO_WRAPPING.to_string(),
        ),
    ]
}

#[tokio::test]
async fn an_unresumable_page_token_is_refused_in_the_pagination_layers_own_words() {
    let router = emulator();
    let arn = create_group(&router, "pagination-token-wording").await;
    let stored_id = arn
        .rsplit('/')
        .next()
        .expect("an investigation-group ARN names its id")
        .to_string();

    for (case, token, reason) in rows() {
        let (status, body) = call(
            &router,
            "GET",
            &format!("/investigationGroups?nextToken={}", encode(&token)),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token no page issued is refused, got {status} / {body:?}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {code} / {body:?}"
        );
        let message = message_of(&body);
        let expected = expected_message(&reason);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // Nothing of a `@sensitive` token travels in the refusal, and no clause about the
        // member does either: the token satisfied every constraint the member publishes.
        assert!(
            !message.contains(&token),
            "case {case:?}: the refusal must not echo the token, got {message:?}"
        );
        assert!(
            !message.contains("failed to satisfy constraint"),
            "case {case:?}: an unresumable token is not a member-constraint violation, got \
             {message:?}"
        );
    }

    // The boundary of the rule: the tokens the listing SERVES are not refused — none at
    // all, and the token a page mints for a stored position.
    for (case, query) in [
        ("no token at all", String::new()),
        (
            "the token form a page mints",
            format!("?nextToken={}", ::hex::encode(&stored_id)),
        ),
    ] {
        let (status, body) = call(
            &router,
            "GET",
            &format!("/investigationGroups{query}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to be served, got {status} / {body:?}"
        );
        let arns: Vec<&str> = body
            .get("investigationGroups")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no investigationGroups in {body:?}"))
            .iter()
            .filter_map(|group| group.get("arn").and_then(Value::as_str))
            .collect();
        assert_eq!(
            arns,
            vec![arn.as_str()],
            "case {case:?}: the Region's one group must be reported, got {body:?}"
        );
    }
}
