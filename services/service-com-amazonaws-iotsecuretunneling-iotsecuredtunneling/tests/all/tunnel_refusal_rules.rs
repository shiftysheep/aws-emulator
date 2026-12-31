// SPDX-License-Identifier: CC0-1.0

//! The refusal rules of the tunnel API, each asserted over a class of inputs
//! rather than over one request:
//!
//! 1. `RotateTunnelAccessToken` reissues the credentials of a LIVE tunnel, so it
//!    is refused — `ValidationException`, HTTP 400 — whenever the resolved
//!    tunnel is not `OPEN`, however it stopped being open, and mints nothing.
//! 2. A `destinationConfig` configures the destination end of the tunnel, so
//!    `RotateTunnelAccessToken` refuses it whenever the requested `clientMode`
//!    does not rotate that end.
//! 3. `ResourceNotFoundException` names the TUNNEL by its id in one sentence
//!    form, identical across the read, the mutating and the ARN-addressed tag
//!    paths.
//! 4. A value outside a constraint the model declares is refused in AWS's
//!    constraint envelope, whose clauses quote the `@pattern` this service
//!    PUBLISHES for the member's shape, list an enumerated type's admissible
//!    values sorted, state a member's own expression ahead of its other
//!    requirements, and \u2014 for a COLLECTION \u2014 quote the collection the request
//!    carried, once, at the collection member, over the element shape's whole
//!    declared constraint set.
//! 5. Four request faults are reported in sentences of this service's own,
//!    ahead of that envelope: a destination naming no addressable thing or no
//!    service at all, and a tag collection that is empty or carries a half
//!    holding nothing but whitespace.
//!
//! Driven over the wire through the `MultiServiceRouter` exactly as a client
//! reaches the service (`awsJson1_1`, `POST /` with `X-Amz-Target`).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_iotsecuretunneling_iotsecuredtunneling::{
    ComAmazonawsIotsecuretunnelingIotsecuredtunnelingState as TunnelState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for, so an ARN's region segment is observable.
const REGION: &str = "eu-west-1";

/// The canonical emulator account id every ARN carries.
const ACCOUNT: &str = "000000000000";

/// `ClientMode`'s modelled values, from
/// `smithy_query(query="shape", shape="com.amazonaws.iotsecuretunneling#ClientMode")`:
/// `["SOURCE", "DESTINATION", "ALL"]`.
const CLIENT_MODES: [&str; 3] = ["SOURCE", "DESTINATION", "ALL"];

/// A router carrying only this service, over the engine the test also inspects.
fn mount(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Call one operation the way an SDK does and return `(status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, input: &Value) -> (u16, Value) {
    let body = serde_json::to_vec(input).expect("serialize the request body");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("IoTSecuredTunneling.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/IoTSecuredTunneling/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The wire error code (`__type` on awsJson) of a refusal body.
fn error_code(body: &Value) -> &str {
    body["__type"].as_str().unwrap_or_default()
}

/// The `message` member of a refusal body.
fn message(body: &Value) -> &str {
    body["message"].as_str().unwrap_or_default()
}

/// Open one tunnel and return `(tunnelId, tunnelArn)`. `minutes` is the
/// `maxLifetimeTimeoutMinutes` to configure, or `None` for the modelled default.
async fn open_tunnel(
    router: &MultiServiceRouter,
    case: &str,
    minutes: Option<i64>,
) -> (String, String) {
    let mut input = json!({
        "description": case,
        "destinationConfig": {"thingName": "thing-refusal", "services": ["SSH"]},
    });
    if let Some(minutes) = minutes {
        input["timeoutConfig"] = json!({"maxLifetimeTimeoutMinutes": minutes});
    }
    let (status, opened) = call(router, "OpenTunnel", &input).await;
    assert_eq!(status, 200, "case {case:?}: OpenTunnel answered {opened:?}");
    (
        opened["tunnelId"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        opened["tunnelArn"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// The stored access-token pair of `tunnel_id`.
fn stored_tokens(engine: &Arc<engine::InMemoryEngine>, tunnel_id: &str) -> (String, String) {
    engine
        .state::<TunnelState>()
        .lock()
        .tunnel(REGION, tunnel_id)
        .map(|tunnel| {
            (
                tunnel.source_access_token.clone(),
                tunnel.destination_access_token.clone(),
            )
        })
        .unwrap_or_else(|| panic!("tunnel {tunnel_id} is not in the store"))
}

/// How a tunnel can stop being `OPEN`: the explicit close in either of its
/// record-preserving forms, and the close the clock owes once
/// `maxLifetimeTimeoutMinutes` has run out.
#[derive(Debug, Clone, Copy)]
enum HowItClosed {
    /// `CloseTunnel` with the `delete` member absent.
    CloseDeleteOmitted,
    /// `CloseTunnel` with `delete=false`.
    CloseDeleteFalse,
    /// The expiry sweep, after the tunnel's lifetime of `minutes` ran out.
    LifetimeElapsed { minutes: i64 },
}

/// Bring `tunnel_id` to `CLOSED` the way `how` says, leaving the record readable.
async fn close_tunnel(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    tunnel_id: &str,
    how: HowItClosed,
    case: &str,
) {
    match how {
        HowItClosed::CloseDeleteOmitted | HowItClosed::CloseDeleteFalse => {
            let mut input = json!({"tunnelId": tunnel_id});
            if matches!(how, HowItClosed::CloseDeleteFalse) {
                input["delete"] = Value::Bool(false);
            }
            let (status, closed) = call(router, "CloseTunnel", &input).await;
            assert_eq!(status, 200, "case {case:?}: CloseTunnel answered {closed:?}");
        }
        HowItClosed::LifetimeElapsed { minutes } => {
            // Move the tunnel's whole timeline into the past, so its lifetime
            // ran out a second ago exactly as the clock would have done.
            let shift = Duration::from_secs(u64::try_from(minutes).unwrap_or(1) * 60 + 1);
            let state = engine.state::<TunnelState>();
            let mut store = state.lock();
            let tunnel = store
                .tunnel_mut(REGION, tunnel_id)
                .unwrap_or_else(|| panic!("case {case:?}: the opened tunnel was not persisted"));
            tunnel.created_at -= shift;
            tunnel.last_updated_at -= shift;
            tunnel.expires_at -= shift;
            let expires_at = tunnel.expires_at;
            store.note_open_expiry(expires_at);
        }
    }

    let (status, described) = call(router, "DescribeTunnel", &json!({"tunnelId": tunnel_id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a closed tunnel stays describable, answered {described:?}"
    );
    assert_eq!(
        described["tunnel"]["status"].as_str(),
        Some("CLOSED"),
        "case {case:?}: status before rotate was {:?}",
        described["tunnel"]["status"]
    );
}

#[tokio::test]
async fn rotate_is_refused_once_the_tunnel_is_no_longer_open() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);

    // Every way a tunnel stops being OPEN while staying describable, crossed
    // with every modelled clientMode: the refusal is about the tunnel's status,
    // not about which end was asked for or about how it closed.
    let closings = [
        HowItClosed::CloseDeleteOmitted,
        HowItClosed::CloseDeleteFalse,
        // Each published bound of `maxLifetimeTimeoutMinutes` (`range(min: 1,
        // max: 720)`) and an interior value.
        HowItClosed::LifetimeElapsed { minutes: 1 },
        HowItClosed::LifetimeElapsed { minutes: 60 },
        HowItClosed::LifetimeElapsed { minutes: 720 },
    ];

    for how in closings {
        for mode in CLIENT_MODES {
            let case = format!("{how:?} + clientMode {mode}");
            let lifetime = match how {
                HowItClosed::LifetimeElapsed { minutes } => Some(minutes),
                _ => None,
            };
            let (tunnel_id, _) = open_tunnel(&router, &case, lifetime).await;
            close_tunnel(&router, &engine, &tunnel_id, how, &case).await;
            let before = stored_tokens(&engine, &tunnel_id);

            let (status, refused) = call(
                &router,
                "RotateTunnelAccessToken",
                &json!({"tunnelId": tunnel_id, "clientMode": mode}),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: rotating a closed tunnel must be refused, answered {status} {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case:?}: answered {refused:?}"
            );
            assert!(
                message(&refused).contains(&tunnel_id),
                "case {case:?}: the refusal must name the tunnel, got {:?}",
                message(&refused)
            );
            assert!(
                refused.get("sourceAccessToken").is_none()
                    && refused.get("destinationAccessToken").is_none(),
                "case {case:?}: a refusal must carry no access token, got {refused:?}"
            );
            assert_eq!(
                stored_tokens(&engine, &tunnel_id),
                before,
                "case {case:?}: a refused rotate must mint and store nothing"
            );
        }
    }
}

#[tokio::test]
async fn rotate_refuses_a_destination_config_its_client_mode_does_not_cover() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);

    // `DestinationConfig` as the model shapes it: `services` is required
    // (`length(min: 1)`), `thingName` optional — so the rows differ in the
    // optional member's presence and in the number of services, which is what
    // the rule generalises over. The rule itself is about the MEMBER's presence
    // against the clientMode, so every form must be refused with SOURCE and
    // accepted with the two modes that rotate the destination end.
    let configs = [
        ("services only", json!({"services": ["SSH"]})),
        (
            "thingName and one service",
            json!({"thingName": "thing-pairing", "services": ["SSH"]}),
        ),
        (
            "several services",
            json!({"thingName": "thing-pairing", "services": ["SSH", "HTTP", "DB"]}),
        ),
    ];

    for (config_label, config) in configs {
        for mode in CLIENT_MODES {
            // A destinationConfig rides along only on a rotation that covers the
            // destination end.
            let allowed = mode != "SOURCE";
            let case = format!("{config_label} + clientMode {mode}");
            let (tunnel_id, _) = open_tunnel(&router, &case, None).await;
            let before = stored_tokens(&engine, &tunnel_id);

            let (status, body) = call(
                &router,
                "RotateTunnelAccessToken",
                &json!({
                    "tunnelId": tunnel_id,
                    "clientMode": mode,
                    "destinationConfig": config,
                }),
            )
            .await;

            if allowed {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the pairing is legal, answered {status} {body:?}"
                );
                let (_, described) =
                    call(&router, "DescribeTunnel", &json!({"tunnelId": tunnel_id})).await;
                let expected: Vec<&str> = config["services"]
                    .as_array()
                    .map(|entries| entries.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let services: Vec<&str> = described["tunnel"]["destinationConfig"]["services"]
                    .as_array()
                    .map(|entries| entries.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                assert_eq!(
                    services, expected,
                    "case {case:?}: a legal pairing must apply the config, got {services:?}"
                );
            } else {
                assert_eq!(
                    status, 400,
                    "case {case:?}: destinationConfig with a source-only rotation must be \
                     refused, answered {status} {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case:?}: answered {body:?}"
                );
                assert!(
                    body.get("sourceAccessToken").is_none(),
                    "case {case:?}: a refusal must carry no access token, got {body:?}"
                );
                assert_eq!(
                    stored_tokens(&engine, &tunnel_id),
                    before,
                    "case {case:?}: a refused rotate must mint and store nothing"
                );
                let (_, described) =
                    call(&router, "DescribeTunnel", &json!({"tunnelId": tunnel_id})).await;
                let services: Vec<&str> = described["tunnel"]["destinationConfig"]["services"]
                    .as_array()
                    .map(|entries| entries.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                assert_eq!(
                    services,
                    vec!["SSH"],
                    "case {case:?}: a refused rotate must not apply the config, got {services:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_source_only_rotation_without_a_destination_config_is_accepted() {
    // The companion of the rule above: it is the MEMBER that SOURCE refuses, so
    // the same mode on the same tunnel succeeds when the request sends none.
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);

    let (tunnel_id, _) = open_tunnel(&router, "source without a config", None).await;
    let before = stored_tokens(&engine, &tunnel_id);
    let (status, rotated) = call(
        &router,
        "RotateTunnelAccessToken",
        &json!({"tunnelId": tunnel_id, "clientMode": "SOURCE"}),
    )
    .await;
    assert_eq!(status, 200, "SOURCE alone answered {status} {rotated:?}");
    let after = stored_tokens(&engine, &tunnel_id);
    assert_ne!(
        after.0, before.0,
        "SOURCE alone must replace the stored source token"
    );
    assert_eq!(
        rotated["sourceAccessToken"].as_str(),
        Some(after.0.as_str()),
        "SOURCE alone returned {:?}",
        rotated.get("sourceAccessToken")
    );
    assert_eq!(
        after.1, before.1,
        "SOURCE alone must leave the destination token alone"
    );
}

#[tokio::test]
async fn every_not_found_refusal_names_the_tunnel_by_its_id() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);

    // A real tunnel exists throughout, so each refusal below is about the id or
    // ARN named and not about an empty store.
    let (live_id, live_arn) = open_tunnel(&router, "the live tunnel", None).await;

    // One tunnel is opened and then deleted, so a deleted id is covered beside
    // never-created ones.
    let (deleted_id, _) = open_tunnel(&router, "the deleted tunnel", None).await;
    let (status, closed) = call(
        &router,
        "CloseTunnel",
        &json!({"tunnelId": deleted_id, "delete": true}),
    )
    .await;
    assert_eq!(status, 200, "CloseTunnel(delete) answered {closed:?}");

    // Ids that satisfy `TunnelId`'s modelled pattern `^[a-zA-Z0-9_\-+=:]{1,128}$`
    // but name no tunnel: the UUID form AWS mints, a name-like id, one using the
    // pattern's punctuation (`:` included, which an ARN's resource segment must
    // therefore not split on), the shortest the pattern admits and the longest.
    let long_id = "z".repeat(128);
    let unknown_ids: Vec<String> = vec![
        "0f1e2d3c-4b5a-4987-8765-432112345678".to_string(),
        "nonexistent-tunnel-661c815074cb".to_string(),
        "weird_id+with=every:char-class".to_string(),
        "a".to_string(),
        long_id,
        deleted_id.clone(),
    ];

    for tunnel_id in &unknown_ids {
        let arn = format!("arn:aws:iot:{REGION}:{ACCOUNT}:tunnel/{tunnel_id}");
        // Every operation that models ResourceNotFoundException, by both of the
        // ways a request addresses a tunnel: by id, and by resource ARN.
        let calls: Vec<(&str, Value)> = vec![
            ("DescribeTunnel", json!({"tunnelId": tunnel_id})),
            ("CloseTunnel", json!({"tunnelId": tunnel_id})),
            (
                "CloseTunnel",
                json!({"tunnelId": tunnel_id, "delete": true}),
            ),
            (
                "RotateTunnelAccessToken",
                json!({"tunnelId": tunnel_id, "clientMode": "SOURCE"}),
            ),
            (
                "RotateTunnelAccessToken",
                json!({"tunnelId": tunnel_id, "clientMode": "ALL"}),
            ),
            (
                "TagResource",
                json!({"resourceArn": arn, "tags": [{"key": "env", "value": "test"}]}),
            ),
            (
                "UntagResource",
                json!({"resourceArn": arn, "tagKeys": ["env"]}),
            ),
            ("ListTagsForResource", json!({"resourceArn": arn})),
        ];

        // The one message form every path must produce: the tunnel named by its
        // id, whichever member the request used to address it.
        let expected = format!("Tunnel {tunnel_id} does not exist.");
        for (operation, input) in calls {
            let case = format!("{operation} {input}");
            let (status, body) = call(&router, operation, &input).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, answered {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: answered {body:?}"
            );
            assert_eq!(
                message(&body),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                message(&body)
            );
        }
    }

    // The live tunnel is untouched by all of that: the refusals resolved nothing
    // into existence and removed nothing.
    let (status, described) = call(&router, "DescribeTunnel", &json!({"tunnelId": live_id})).await;
    assert_eq!(
        status, 200,
        "the live tunnel must still be readable, answered {described:?}"
    );
    let (status, listed) = call(
        &router,
        "ListTagsForResource",
        &json!({"resourceArn": live_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the live tunnel's ARN must still resolve, answered {listed:?}"
    );
}

#[tokio::test]
async fn a_not_found_refusal_on_an_arn_that_names_no_tunnel_still_refuses() {
    // An ARN the tag paths cannot resolve to a tunnel is still refused with the
    // modelled code: the message names the only identifier the request offered.
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);
    let _ = open_tunnel(&router, "the live tunnel", None).await;

    let arns = [
        // A different resource type in the same namespace.
        format!("arn:aws:iot:{REGION}:{ACCOUNT}:thing/thing-1"),
        // The tunnel's namespace but another account's.
        "arn:aws:iot:us-west-2:111111111111:tunnel/0f1e2d3c-4b5a".to_string(),
        // Not an ARN at all.
        "just-a-string".to_string(),
    ];

    for arn in arns {
        for (operation, input) in [
            (
                "TagResource",
                json!({"resourceArn": arn, "tags": [{"key": "env", "value": "test"}]}),
            ),
            ("ListTagsForResource", json!({"resourceArn": arn})),
            (
                "UntagResource",
                json!({"resourceArn": arn, "tagKeys": ["env"]}),
            ),
        ] {
            let case = format!("{operation} {arn}");
            let (status, body) = call(&router, operation, &input).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, answered {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: answered {body:?}"
            );
            assert!(
                message(&body).starts_with("Tunnel ") && message(&body).ends_with("does not exist."),
                "case {case:?}: every not-found message takes the tunnel-scoped form, got {:?}",
                message(&body)
            );
        }
    }
}

/// `TunnelId`'s modelled expression, from `smithy_query(query="shape",
/// shape="com.amazonaws.iotsecuretunneling#TunnelId")`, as a clause of this service quotes
/// it: the character grammar without the whole-value anchors the model writes around it.
const TUNNEL_ID_EXPRESSION: &str = r"[a-zA-Z0-9_\-+=:]{1,128}";

/// `NextToken`'s modelled expression (`…#NextToken`), quoted the same way.
const NEXT_TOKEN_EXPRESSION: &str = "[a-zA-Z0-9_=-]{1,4096}";

/// The expression `ThingName` and `Service` share (`…#ThingName`, `…#Service`), quoted the
/// same way.
const THING_NAME_EXPRESSION: &str = "[a-zA-Z0-9:_-]+";

/// The expression `TagKey` and `TagValue` share (`…#TagKey`, `…#TagValue`) — the AWS tagging
/// surface's own, which that surface publishes exactly as the model declares it, anchors and
/// wrapping group included.
const TAG_EXPRESSION: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// The constraint set `ServiceList`'s element shape declares, as a clause stated at the
/// collection member nests it (`…#ServiceList`: `@length` 1..128 and the expression above).
fn service_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to 128, \
         Member must have length greater than or equal to 1, Member must satisfy regular \
         expression pattern: {THING_NAME_EXPRESSION}]"
    )
}

/// The constraint set `TagKeyList`'s element shape declares, nested the same way
/// (`…#TagKeyList`: `@length` 1..128 and the tag expression).
fn tag_key_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to 128, \
         Member must have length greater than or equal to 1, Member must satisfy regular \
         expression pattern: {TAG_EXPRESSION}]"
    )
}

/// One clause of AWS's constraint envelope: the value the request carried, the member path it
/// sat at, and the requirement it failed.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// AWS's envelope over the clauses of one refusal.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// A well-formed tunnel ARN of this Region, for the request forms that have to carry one.
fn some_tunnel_arn() -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT}:tunnel/0f1e2d3c-4b5a-4987-8765-432112345678")
}

#[tokio::test]
async fn every_constraint_clause_quotes_the_published_expression_the_sorted_set_and_the_collection()
{
    // RULE 4, over the whole class of modelled constraints this service declares rather than
    // over the members one report cited: the rows differ along the constraint class
    // (expression, length floor and ceiling, numeric range, enumerated set, collection length,
    // element constraint), along the SHAPE the value sat in (a top-level member, a member of a
    // nested structure, an element of a collection of scalars, a collection of structures), and
    // along how many requirements one value broke.
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);

    let over_long = "z".repeat(129);
    let over_long_tag_key = "k".repeat(129);
    // One element past `TagList`/`TagKeyList`'s modelled maximum of 200.
    let keys: Vec<String> = (0..201).map(|n| format!("k{n:03}")).collect();
    let tags: Vec<Value> = keys
        .iter()
        .map(|key| json!({"key": key, "value": key.replace('k', "v")}))
        .collect();
    let quoted_keys = keys.join(", ");
    let quoted_tags = keys
        .iter()
        .map(|key| format!("Tag(key={key}, value={})", key.replace('k', "v")))
        .collect::<Vec<_>>()
        .join(", ");

    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an id outside its expression",
            "CloseTunnel",
            json!({"tunnelId": "sim2real/bad"}),
            envelope(&[clause(
                "sim2real/bad",
                "tunnelId",
                &format!("Member must satisfy regular expression pattern: {TUNNEL_ID_EXPRESSION}"),
            )]),
        ),
        (
            "a page token outside its expression",
            "ListTunnels",
            json!({"nextToken": "abc.def"}),
            envelope(&[clause(
                "abc.def",
                "nextToken",
                &format!("Member must satisfy regular expression pattern: {NEXT_TOKEN_EXPRESSION}"),
            )]),
        ),
        (
            "a filter past its length ceiling",
            "ListTunnels",
            json!({"thingName": over_long}),
            envelope(&[clause(
                &over_long,
                "thingName",
                "Member must have length less than or equal to 128",
            )]),
        ),
        (
            "a filter breaking its expression AND its length floor, the expression first",
            "ListTunnels",
            json!({"thingName": ""}),
            envelope(&[
                clause(
                    "",
                    "thingName",
                    &format!(
                        "Member must satisfy regular expression pattern: {THING_NAME_EXPRESSION}"
                    ),
                ),
                clause(
                    "",
                    "thingName",
                    "Member must have length greater than or equal to 1",
                ),
            ]),
        ),
        (
            "a page size under its range floor",
            "ListTunnels",
            json!({"maxResults": 0}),
            envelope(&[clause(
                "0",
                "maxResults",
                "Member must have value greater than or equal to 1",
            )]),
        ),
        (
            "a value outside an enumerated type, whose set is listed sorted",
            "RotateTunnelAccessToken",
            json!({"tunnelId": "a-tunnel", "clientMode": "BOTH"}),
            envelope(&[clause(
                "BOTH",
                "clientMode",
                "Member must satisfy enum value set: [ALL, DESTINATION, SOURCE]",
            )]),
        ),
        (
            "one element of a nested collection past its length ceiling",
            "OpenTunnel",
            json!({
                "destinationConfig": {"thingName": "thing-1", "services": ["SSH", over_long]},
            }),
            envelope(&[clause(
                &format!("[SSH, {over_long}]"),
                "destinationConfig.services",
                &service_element_set(),
            )]),
        ),
        (
            "one element of a nested collection outside its expression",
            "OpenTunnel",
            json!({
                "destinationConfig": {"thingName": "thing-1", "services": ["SSH", "bad name"]},
            }),
            envelope(&[clause(
                "[SSH, bad name]",
                "destinationConfig.services",
                &service_element_set(),
            )]),
        ),
        (
            "TWO elements of one collection, which is one validation error",
            "OpenTunnel",
            json!({
                "destinationConfig": {
                    "thingName": "thing-1",
                    "services": ["bad name", "worse name"],
                },
            }),
            envelope(&[clause(
                "[bad name, worse name]",
                "destinationConfig.services",
                &service_element_set(),
            )]),
        ),
        (
            "a collection of scalars past its own length ceiling",
            "UntagResource",
            json!({"resourceArn": some_tunnel_arn(), "tagKeys": keys}),
            envelope(&[clause(
                &format!("[{quoted_keys}]"),
                "tagKeys",
                "Member must have length less than or equal to 200",
            )]),
        ),
        (
            "one element of a collection of scalars past its length ceiling",
            "UntagResource",
            json!({"resourceArn": some_tunnel_arn(), "tagKeys": ["env", over_long_tag_key]}),
            envelope(&[clause(
                &format!("[env, {over_long_tag_key}]"),
                "tagKeys",
                &tag_key_element_set(),
            )]),
        ),
        (
            "one element of a collection of scalars outside its expression",
            "UntagResource",
            json!({"resourceArn": some_tunnel_arn(), "tagKeys": ["env", "no\u{0007}bell"]}),
            envelope(&[clause(
                "[env, no\u{0007}bell]",
                "tagKeys",
                &tag_key_element_set(),
            )]),
        ),
        (
            "a collection of STRUCTURES past its own length ceiling",
            "OpenTunnel",
            json!({
                "destinationConfig": {"thingName": "thing-1", "services": ["SSH"]},
                "tags": tags,
            }),
            envelope(&[clause(
                &format!("[{quoted_tags}]"),
                "tags",
                "Member must have length less than or equal to 200",
            )]),
        ),
    ];

    for (label, operation, input, expected) in rows {
        let case = format!("{operation}: {label}");
        let (status, body) = call(&router, operation, &input).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, answered {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: answered {body:?}"
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
    }
}

#[tokio::test]
async fn the_destination_and_tag_faults_are_stated_in_this_services_own_sentences() {
    // RULE 5, over every way each of the four faults can arise rather than over the one a
    // report cited: the destination fault whether the member is absent, empty or outside any
    // of its constraints, and the tag fault whether the whitespace sits in a key or a value,
    // whether the request WRITES tags or removes them, and whether the model's own walk
    // reports the half at all (the empty key breaks `TagKey`'s length floor; a key of spaces
    // is inside the modelled grammar and reaches the handler).
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = mount(&engine);
    let (_, live_arn) = open_tunnel(&router, "the tagged tunnel", None).await;

    let over_long = "z".repeat(129);
    let destination = json!({"thingName": "thing-1", "services": ["SSH"]});

    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a destination whose service list is empty",
            "OpenTunnel",
            json!({"destinationConfig": {"thingName": "thing-1", "services": []}}),
            "Services is required for Destination Config".to_string(),
        ),
        (
            "a destination that names no service list at all",
            "OpenTunnel",
            json!({"destinationConfig": {"thingName": "thing-1"}}),
            "Services is required for Destination Config".to_string(),
        ),
        (
            "a destination thing past its length ceiling",
            "OpenTunnel",
            json!({"destinationConfig": {"thingName": over_long, "services": ["SSH"]}}),
            "Thing Name is not valid".to_string(),
        ),
        (
            "a destination thing outside its expression",
            "OpenTunnel",
            json!({"destinationConfig": {"thingName": "bad name", "services": ["SSH"]}}),
            "Thing Name is not valid".to_string(),
        ),
        (
            "a destination thing under its length floor",
            "OpenTunnel",
            json!({"destinationConfig": {"thingName": "", "services": ["SSH"]}}),
            "Thing Name is not valid".to_string(),
        ),
        (
            // The sentence REPLACES the envelope rather than joining it: the layer that
            // reports this fault runs ahead of the model's own constraint walk, so a request
            // carrying one never reaches that walk at all — whatever else it also broke.
            "a destination thing outside its expression beside an unrelated member violation",
            "OpenTunnel",
            json!({
                "description": "\u{0007}",
                "destinationConfig": {"thingName": "bad name", "services": ["SSH"]},
            }),
            "Thing Name is not valid".to_string(),
        ),
        (
            "a write naming an empty tag collection",
            "OpenTunnel",
            json!({"destinationConfig": destination, "tags": []}),
            "Tags cannot be empty list".to_string(),
        ),
        (
            "a write naming an empty tag collection, on the other tagging entry point",
            "TagResource",
            json!({"resourceArn": live_arn, "tags": []}),
            "Tags cannot be empty list".to_string(),
        ),
        (
            "a written tag whose key is empty, which the model's own walk reports",
            "OpenTunnel",
            json!({
                "destinationConfig": destination,
                "tags": [{"key": "", "value": "empty"}],
            }),
            "Whitespace-only tag keys and values are not allowed: {, empty}".to_string(),
        ),
        (
            "a written tag whose key is spaces, which the modelled grammar admits",
            "OpenTunnel",
            json!({
                "destinationConfig": destination,
                "tags": [{"key": " ", "value": "v"}],
            }),
            "Whitespace-only tag keys and values are not allowed: { , v}".to_string(),
        ),
        (
            "a written tag whose VALUE is spaces",
            "OpenTunnel",
            json!({
                "destinationConfig": destination,
                "tags": [{"key": "k", "value": "  "}],
            }),
            "Whitespace-only tag keys and values are not allowed: {k,   }".to_string(),
        ),
        (
            "a written tag whose key is spaces, on the other tagging entry point",
            "TagResource",
            json!({"resourceArn": live_arn, "tags": [{"key": " ", "value": "v"}]}),
            "Whitespace-only tag keys and values are not allowed: { , v}".to_string(),
        ),
        (
            "a removal naming an empty key, which the model's own walk reports",
            "UntagResource",
            json!({"resourceArn": live_arn, "tagKeys": [""]}),
            "Whitespace-only tag keys are not allowed: {}".to_string(),
        ),
        (
            "a removal naming a key of spaces, which the modelled grammar admits",
            "UntagResource",
            json!({"resourceArn": live_arn, "tagKeys": [" "]}),
            "Whitespace-only tag keys are not allowed: { }".to_string(),
        ),
        (
            "a removal naming two keys of whitespace, reported as the set they are",
            "UntagResource",
            json!({"resourceArn": live_arn, "tagKeys": [" ", "\u{00a0}"]}),
            "Whitespace-only tag keys are not allowed: { , \u{00a0}}".to_string(),
        ),
    ];

    for (label, operation, input, expected) in rows {
        let case = format!("{operation}: {label}");
        let (status, body) = call(&router, operation, &input).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, answered {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: answered {body:?}"
        );
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
    }

    // None of those refusals wrote anything: the tunnel still carries no tag.
    let (status, listed) = call(
        &router,
        "ListTagsForResource",
        &json!({"resourceArn": live_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the live tunnel must still be readable, answered {status} {listed:?}"
    );
    assert!(
        listed["tags"]
            .as_array()
            .is_none_or(|tags| tags.is_empty()),
        "a refused tag write must store nothing, got {:?}",
        listed["tags"]
    );

    // And a tag whose halves carry real text is still written and read back.
    let (status, tagged) = call(
        &router,
        "TagResource",
        &json!({"resourceArn": live_arn, "tags": [{"key": "env", "value": "test"}]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "a well-formed tag write must be served, answered {status} {tagged:?}"
    );
    let (status, listed) = call(
        &router,
        "ListTagsForResource",
        &json!({"resourceArn": live_arn}),
    )
    .await;
    assert_eq!(status, 200, "ListTagsForResource answered {listed:?}");
    assert_eq!(
        listed["tags"],
        json!([{"key": "env", "value": "test"}]),
        "expected the stored tag, got {:?}",
        listed["tags"]
    );
}
