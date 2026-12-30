// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ONE judgement every mutating operation of this service owes
//! an idempotency token it has already served: whether the request repeating it is the SAME
//! request.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised.
//!
//! THE RULE UNDER TEST: `clientToken` is `@idempotencyToken` and "If this token matches a
//! previous request, the service ignores the request, but doesn't return an error"
//! (`smithy_query(query="operation", operation="CreateBrowser")` and every other mutating
//! operation of this service). A token therefore binds to the request it was first served
//! for: repeating THAT request performs no second mutation and is answered from what the
//! first call left behind, while repeating the token with ANY other parameters asks for a
//! mutation this service never performed under it and is refused with the operation's
//! modelled conflict error — rather than silently applying one request under another's
//! token.
//!
//! The rows span what the rule generalises over: which operation carries the token (a
//! create, an update and a delete), where the model binds it (a JSON body member and an
//! `@httpQuery` parameter), and what the repeat changes (a member's value, a member added, a
//! member dropped, the order the body wrote its members in, the resource the route
//! addresses, and nothing at all).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "us-west-2";

/// The error code a repeat under one token with other parameters is refused with, and the
/// status the protocol gives it.
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

/// Send `body` exactly as written — the TEXT, not a re-serialized value — so a row that
/// differs from another only in the order its members were written really reaches the
/// service that way.
async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&str>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |text| Bytes::from(text.to_string()));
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
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The error code `restJson1` puts in the body's `__type`.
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

/// A `clientToken` inside `ClientToken`'s `@length` 33..256 and its pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}$`.
fn client_token(seed: &str) -> String {
    format!("{seed}{}", "0".repeat(40_usize.saturating_sub(seed.len())))
}

/// One repeat of a served request: what it changes, the body it sends, and the status it is
/// answered with.
struct Repeat {
    case: &'static str,
    body: String,
    expected: u16,
}

/// RULE: a repeat of the very same request under one token is served from what the first
/// call left behind, and a repeat that changes ANYTHING about the request is refused.
///
/// `CreateBrowserProfile` carries its token as a BODY member; the rows change a member's
/// value, add one, drop one, and re-order the body without changing it at all.
#[tokio::test]
async fn a_body_token_is_served_again_only_for_the_very_same_request() {
    let router = router();
    let token = client_token("bodyToken");
    let first_body =
        format!(r#"{{"name":"tokenProfile","description":"the first","clientToken":"{token}"}}"#);

    let first = send(&router, "PUT", "/browser-profiles", Some(&first_body)).await;
    assert_eq!(
        first.status, 200,
        "setup: the first create must be served, got {} ({})",
        first.status, first.body
    );
    let minted = text(&first.body, "profileId");

    let repeats = [
        Repeat {
            case: "the very same body",
            body: first_body.clone(),
            expected: 200,
        },
        Repeat {
            case: "the same members written in another order, with whitespace",
            body: format!(
                "{{ \"clientToken\" : \"{token}\" , \"description\" : \"the first\" , \
                 \"name\" : \"tokenProfile\" }}"
            ),
            expected: 200,
        },
        Repeat {
            case: "one member's value changed",
            body: format!(
                r#"{{"name":"tokenProfile","description":"the second","clientToken":"{token}"}}"#
            ),
            expected: CONFLICT_STATUS,
        },
        Repeat {
            case: "a member dropped",
            body: format!(r#"{{"name":"tokenProfile","clientToken":"{token}"}}"#),
            expected: CONFLICT_STATUS,
        },
        Repeat {
            case: "a member added",
            body: format!(
                r#"{{"name":"tokenProfile","description":"the first","tags":{{"owner":"retail"}},"clientToken":"{token}"}}"#
            ),
            expected: CONFLICT_STATUS,
        },
        Repeat {
            case: "another name entirely",
            body: format!(
                r#"{{"name":"otherProfile","description":"the first","clientToken":"{token}"}}"#
            ),
            expected: CONFLICT_STATUS,
        },
    ];

    for repeat in repeats {
        let case = repeat.case;
        let answered = send(&router, "PUT", "/browser-profiles", Some(&repeat.body)).await;
        assert_eq!(
            answered.status, repeat.expected,
            "case {case:?}: expected HTTP {}, got {} ({})",
            repeat.expected, answered.status, answered.body
        );
        if repeat.expected == CONFLICT_STATUS {
            assert_eq!(
                error_code(&answered.body),
                CONFLICT,
                "case {case:?}: expected the modelled {CONFLICT}, got {}",
                answered.body
            );
            // The refusal names the resource the token already stands for — the profile its
            // FIRST call produced, read out of this service's own state — so a client that
            // catches the conflict knows which resource to resolve it against.
            assert_eq!(
                text(&answered.body, "message"),
                format!(
                    "Same client token used with different request parameters for resource \
                     id: {minted}"
                ),
                "case {case:?}: the refusal names the profile the token first produced, got {}",
                answered.body
            );
        } else {
            assert_eq!(
                text(&answered.body, "profileId"),
                minted,
                "case {case:?}: a replay answers with the profile the token first produced, \
                 got {}",
                answered.body
            );
        }
    }

    // Nothing of any repeat reached the store: the one profile the token produced still
    // carries what the FIRST request asked for, and no second profile was minted.
    let read = send(
        &router,
        "GET",
        &format!("/browser-profiles/{minted}"),
        None,
    )
    .await;
    assert_eq!(
        (read.status, text(&read.body, "name")),
        (200, "tokenProfile".to_string()),
        "the profile the token produced is unchanged, got {} ({})",
        read.status,
        read.body
    );
    let listed = send(&router, "POST", "/browser-profiles", Some("{}")).await;
    let count = listed
        .body
        .get("profileSummaries")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    assert_eq!(
        count, 1,
        "the repeats minted no second profile, got {}",
        listed.body
    );
}

/// RULE: the same judgement for a token the model binds as an `@httpQuery` parameter, on a
/// DELETE — which is where the resource the route addresses is the whole of what the request
/// asks for, so a repeat aimed at another resource is refused and that resource survives.
#[tokio::test]
async fn a_query_token_is_served_again_only_for_the_resource_it_deleted() {
    let router = router();
    let token = client_token("queryToken");

    let mut minted = Vec::new();
    for name in ["deletedProfile", "survivingProfile"] {
        let created = send(
            &router,
            "PUT",
            "/browser-profiles",
            Some(&format!(r#"{{"name":"{name}"}}"#)),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "setup {name:?}: the create must be served, got {} ({})",
            created.status, created.body
        );
        minted.push(text(&created.body, "profileId"));
    }

    let deleted = &minted[0];
    let surviving = &minted[1];
    let first = send(
        &router,
        "DELETE",
        &format!("/browser-profiles/{deleted}?clientToken={token}"),
        None,
    )
    .await;
    assert_eq!(
        first.status, 200,
        "the first delete must be served, got {} ({})",
        first.status, first.body
    );

    // The same delete again IS the replay, and reports the first call's own answer.
    let replay = send(
        &router,
        "DELETE",
        &format!("/browser-profiles/{deleted}?clientToken={token}"),
        None,
    )
    .await;
    assert_eq!(
        (replay.status, replay.body.clone()),
        (200, first.body.clone()),
        "a replayed delete reports the first call's result, got {} ({})",
        replay.status,
        replay.body
    );

    // The same token aimed at ANOTHER profile is another request under one token.
    let crossed = send(
        &router,
        "DELETE",
        &format!("/browser-profiles/{surviving}?clientToken={token}"),
        None,
    )
    .await;
    assert_eq!(
        (crossed.status, error_code(&crossed.body)),
        (CONFLICT_STATUS, CONFLICT.to_string()),
        "a token already served for another resource is refused, got {} ({})",
        crossed.status,
        crossed.body
    );
    assert_eq!(
        text(&crossed.body, "message"),
        format!(
            "Same client token used with different request parameters for resource id: {deleted}"
        ),
        "the refusal names the resource the token's own delete took away, got {}",
        crossed.body
    );
    let read = send(
        &router,
        "GET",
        &format!("/browser-profiles/{surviving}"),
        None,
    )
    .await;
    assert_eq!(
        (read.status, text(&read.body, "status")),
        (200, "READY".to_string()),
        "the refused delete left the other profile alone, got {} ({})",
        read.status,
        read.body
    );
}

/// RULE: the record is the TOKEN's, not the account's — a request carrying no token at all is
/// never a repeat of anything, and a token no served call used is served fresh, so the rule
/// refuses nothing a client did not actually repeat.
#[tokio::test]
async fn a_request_with_no_token_or_a_fresh_one_is_never_a_repeat() {
    let router = router();
    let token = client_token("freshToken");
    let served = send(
        &router,
        "PUT",
        "/browser-profiles",
        Some(&format!(r#"{{"name":"first","clientToken":"{token}"}}"#)),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "setup: the first create must be served, got {} ({})",
        served.status, served.body
    );

    // (case, the body the next create carries)
    let rows = [
        ("no token at all", r#"{"name":"untokened"}"#.to_string()),
        (
            "a token no served call used",
            format!(
                r#"{{"name":"otherTokened","clientToken":"{}"}}"#,
                client_token("neverUsed")
            ),
        ),
    ];
    for (case, body) in rows {
        let answered = send(&router, "PUT", "/browser-profiles", Some(&body)).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected HTTP 200, got {} ({})",
            answered.status, answered.body
        );
        assert_ne!(
            text(&answered.body, "profileId"),
            text(&served.body, "profileId"),
            "case {case:?}: expected a profile of its own, got {}",
            answered.body
        );
    }
}
