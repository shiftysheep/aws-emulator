// SPDX-License-Identifier: CC0-1.0

//! What an Event API publish does when the channel namespace's `onPublish` handler REPORTS an
//! error of its own through the APPSYNC_JS runtime's `util.error` helper.
//!
//! RULE: `ChannelNamespace$codeHandlers` is "the event handler functions that run custom
//! business logic to process published events and subscribe requests"
//! (`smithy_query(query="shape", shape="ChannelNamespace")`), and an error the handler reports
//! through that helper is its decision about the WHOLE call rather than about one event of it:
//! the publish is refused, no event of the batch is broadcast to any subscription, and the
//! request is answered HTTP 403 carrying only the top-level handler-error envelope
//! `{"errors": [{"errorType": "CustomErrorException", "message": <the sentence the handler
//! passed the helper, verbatim>}]}` — no `successful` or `failed` member at all, because the
//! request was refused rather than partly applied. A publish made over the real-time socket is
//! refused the same way, in that protocol's own error frame. The per-event disposition
//! (`successful`/`failed` at 200) is reserved for a batch the handler RETURNED
//! ([`crate::event_api_publish_handler_errors`]), and `InternalFailureException` for a run that
//! produced no answer at all.
//!
//! The rows span what the rule generalises over: WHAT the handler gates on (the caller's group
//! membership, a member of the event payload, the channel the publish addressed), how the
//! sentence is worded (fixed text, one computed from the call, one the handler passed nothing
//! for), how many events the refused batch carries (one, two, a full batch of five), which way
//! the handler reaches the helper (the module import, the bare name the runtime binds, the
//! `appendError` helper beside it), which endpoint the publish was made on, and the answers that
//! are NOT a veto — a handler that returns the batch, and one that answers a single event with
//! an `error` of its own.
//!
//! The group-membership case is driven with tokens an Amazon Cognito user pool of this emulator
//! really minted, through that service's own operations: nothing of the identity the handler
//! gates on is a value filled in for the assertion's sake.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::{
    auth_subprotocols, connected, create_configured_event_api, create_event_api, create_namespace,
    create_namespace_body, delivered, exchange, handshake, post_with_fields, publish, quiet,
    EventApi,
};
use crate::graphql_api_user_pool_authorization::{
    emulator as pool_emulator, id_token, pool_with_client, sign_in, user_in_groups,
};

/// The class a refusal a DEPLOYED HANDLER authored carries; the service's own copy is
/// `service::event_api::publish::HANDLER_VETO_ERROR_TYPE`.
const CUSTOM_ERROR_EXCEPTION: &str = "CustomErrorException";

/// The status a publish the application itself refused is answered with: the call was
/// authorized and understood, and the namespace's handler refused it all the same.
const FORBIDDEN: u16 = 403;

/// The class reserved for a run that produced no answer at all, which a handler-authored
/// refusal is never reported under; the service's own copy is
/// `service::event_api::publish::INTERNAL_FAILURE_ERROR_TYPE`.
const INTERNAL_FAILURE: &str = "InternalFailureException";

/// The Region the pool and the API of the group-membership case are created in.
const REGION: &str = "us-west-2";

/// The group the group-membership case gates publishing on.
const PUBLISHERS: &str = "publishers";

/// The sentence that case's handler passes `util.error` for a caller outside that group.
const OUTSIDE_THE_GROUP: &str = "publisher is not in the publishers group";

/// What a row expects the publish to come to.
enum Expected {
    /// The handler refused the whole call, with this sentence.
    Refused(&'static str),
    /// The handler served it: every event of the batch is accepted, and these payloads reach a
    /// subscriber on the channel.
    Served(Vec<Value>),
    /// The handler answered one event with an error of its own: the publish is served, and
    /// these many events are reported under `failed`.
    PartlyFailed(usize),
}

/// One row: the namespace's handler and the batch published to it.
struct Row {
    case: &'static str,
    namespace: &'static str,
    code_handlers: &'static str,
    /// The events the publish carries, in order.
    events: Vec<Value>,
    expected: Expected,
}

/// A handler that refuses every call, through the module import AppSync's own handlers use.
const IMPORTED_REFUSAL: &str = "import { util } from '@aws-appsync/utils';\n\
     export function onPublish(ctx) { util.error('this namespace takes no publishes') }";

/// The same decision through the bare `util` the runtime binds, gating on a payload member and
/// naming a class of its own beside the sentence.
const PAYLOAD_GATE: &str = "export function onPublish(ctx) {\n  \
     if (ctx.events.some((e) => e.payload.ok !== true)) {\n    \
     util.error('every event must carry ok: true', 'Refused')\n  }\n  \
     return ctx.events\n}";

/// A gate on the CHANNEL the publish addressed, whose sentence is computed from the call.
const CHANNEL_GATE: &str = "export function onPublish(ctx) {\n  \
     if (ctx.info.channel.path.endsWith('/locked')) {\n    \
     util.error('channel ' + ctx.info.channel.path + ' is closed to ' + ctx.events.length \
     + ' events')\n  }\n  \
     return ctx.events\n}";

/// The other helper that reports an error the same way.
const APPEND_ERROR_REFUSAL: &str =
    "export function onPublish(ctx) { util.appendError('refused by appendError') }";

/// A refusal the handler passed no sentence for at all.
const WORDLESS_REFUSAL: &str = "export function onPublish(ctx) { util.error() }";

/// A handler that RETURNS the batch: the control for a call nothing refused.
const KEEPING_HANDLER: &str = "export function onPublish(ctx) { return ctx.events }";

/// A handler that answers ONE event with an error of its own: the control for the per-event
/// disposition, which a top-level refusal is not.
const PER_EVENT_ERROR: &str = "export function onPublish(ctx) { return ctx.events.map((e) => \
     e.payload.ok === true ? e : ({ id: e.id, error: 'this one event is refused' })) }";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the module import, refusing a batch of two",
            namespace: "imported",
            code_handlers: IMPORTED_REFUSAL,
            events: vec![json!({"m": "a"}), json!({"m": "b"})],
            expected: Expected::Refused("this namespace takes no publishes"),
        },
        Row {
            case: "the bare name, gating on a payload member of a single event",
            namespace: "payload-gate",
            code_handlers: PAYLOAD_GATE,
            events: vec![json!({"ok": false})],
            expected: Expected::Refused("every event must carry ok: true"),
        },
        Row {
            case: "the same gate over a full batch, refused on its last event",
            namespace: "payload-gate-full",
            code_handlers: PAYLOAD_GATE,
            events: vec![
                json!({"ok": true, "turn": 1}),
                json!({"ok": true, "turn": 2}),
                json!({"ok": true, "turn": 3}),
                json!({"ok": true, "turn": 4}),
                json!({"ok": false, "turn": 5}),
            ],
            expected: Expected::Refused("every event must carry ok: true"),
        },
        Row {
            case: "the same gate over a batch it keeps entirely",
            namespace: "payload-gate-kept",
            code_handlers: PAYLOAD_GATE,
            events: vec![json!({"ok": true, "turn": 1}), json!({"ok": true, "turn": 2})],
            expected: Expected::Served(vec![
                json!({"ok": true, "turn": 1}),
                json!({"ok": true, "turn": 2}),
            ]),
        },
        Row {
            case: "a sentence the handler computed from the channel and the batch",
            namespace: "channel-gate",
            code_handlers: CHANNEL_GATE,
            events: vec![json!({"m": "a"}), json!({"m": "b"}), json!({"m": "c"})],
            expected: Expected::Refused("channel /channel-gate/locked is closed to 3 events"),
        },
        Row {
            case: "the appendError helper beside it",
            namespace: "appended",
            code_handlers: APPEND_ERROR_REFUSAL,
            events: vec![json!({"m": "a"})],
            expected: Expected::Refused("refused by appendError"),
        },
        Row {
            case: "a refusal the handler passed no sentence for",
            namespace: "wordless",
            code_handlers: WORDLESS_REFUSAL,
            events: vec![json!({"m": "a"})],
            expected: Expected::Refused(""),
        },
        Row {
            case: "a handler that returns the batch it was given",
            namespace: "keeping",
            code_handlers: KEEPING_HANDLER,
            events: vec![json!({"m": "a"})],
            expected: Expected::Served(vec![json!({"m": "a"})]),
        },
        Row {
            case: "a handler that errors on one event rather than refusing the call",
            namespace: "per-event",
            code_handlers: PER_EVENT_ERROR,
            events: vec![json!({"ok": true}), json!({"ok": false})],
            expected: Expected::PartlyFailed(1),
        },
    ]
}

/// The channel each row publishes to: a channel of the row's own namespace, named so the
/// channel gate's own row addresses the path it refuses.
fn channel_of(row: &Row) -> String {
    let leaf = match row.namespace {
        "channel-gate" => "locked",
        _ => "room",
    };
    format!("/{}/{leaf}", row.namespace)
}

#[tokio::test]
async fn a_publish_its_namespaces_handler_reports_an_error_for_is_refused_whole() {
    let router = crate::event_api_data_plane::emulator();
    let api = create_event_api(&router, "Events").await;

    for row in rows() {
        let case = row.case;
        create_namespace(&router, &api.api_id, row.namespace, Some(row.code_handlers)).await;
        let channel = channel_of(&row);
        let mut socket = connected(case, &api).await;
        let subscribed = exchange(
            case,
            &mut socket,
            &json!({"type": "subscribe", "id": "sub-1", "channel": channel}),
        )
        .await;
        assert_eq!(
            subscribed.as_ref().map(|frame| frame["type"].clone()),
            Some(json!("subscribe_success")),
            "case {case:?}: subscribe must be answered subscribe_success, got {subscribed:?}"
        );

        let (status, body) = publish(case, &api, &channel, &row.events, Some(&api.api_key)).await;
        match &row.expected {
            Expected::Refused(sentence) => {
                assert_eq!(
                    (status, &body),
                    (
                        FORBIDDEN,
                        &json!({"errors": [{
                            "errorType": CUSTOM_ERROR_EXCEPTION,
                            "message": sentence,
                        }]})
                    ),
                    "case {case:?}: a publish the handler refused is answered {FORBIDDEN} with \
                     the handler-error envelope alone, got {status} {body}"
                );
                quiet(case, "no event of a refused publish", &mut socket).await;
            }
            Expected::Served(published) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a publish nothing refused is answered 200, got {status} {body}"
                );
                assert_eq!(
                    body["successful"].as_array().map(Vec::len),
                    Some(row.events.len()),
                    "case {case:?}: every event of an accepted batch is reported successful, got \
                     {body}"
                );
                assert_eq!(
                    body.get("errors"),
                    None,
                    "case {case:?}: a served publish carries no errors member, got {body}"
                );
                let received = delivered(case, &mut socket, published.len()).await;
                assert_eq!(
                    &received, published,
                    "case {case:?}: expected {published:?} delivered, got {received:?}"
                );
            }
            Expected::PartlyFailed(failed) => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a publish whose events the handler judged is answered 200, \
                     got {status} {body}"
                );
                assert_eq!(
                    body["failed"].as_array().map(Vec::len),
                    Some(*failed),
                    "case {case:?}: expected {failed} events reported failed, got {body}"
                );
                assert!(
                    body["failed"]
                        .as_array()
                        .is_some_and(|entries| entries.iter().all(|entry| entry["code"]
                            != json!(INTERNAL_FAILURE))),
                    "case {case:?}: an error the handler authored is no internal failure, got \
                     {body}"
                );
            }
        }
        let _ = socket.close(None).await;
    }
}

#[tokio::test]
async fn a_publish_over_the_realtime_socket_is_refused_the_same_way() {
    // The two endpoints take ONE publish path, so a publish made over the socket carries the
    // handler's own refusal in this protocol's error frame rather than a publish_success.
    let router = crate::event_api_data_plane::emulator();
    let api = create_event_api(&router, "Events").await;
    let case = "a publish made over the subscriber's own socket";
    create_namespace(&router, &api.api_id, "socket", Some(PAYLOAD_GATE)).await;
    let channel = "/socket/room";
    let mut socket = connected(case, &api).await;
    let subscribed = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": "sub-1", "channel": channel}),
    )
    .await;
    assert_eq!(
        subscribed.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("subscribe_success")),
        "case {case:?}: subscribe must be answered subscribe_success, got {subscribed:?}"
    );

    let refused = exchange(
        case,
        &mut socket,
        &json!({
            "type": "publish",
            "id": "pub-1",
            "channel": channel,
            "events": [json!({"ok": false}).to_string()],
        }),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: a publish must be answered"));
    assert_eq!(
        refused,
        json!({
            "type": "error",
            "id": "pub-1",
            "errors": [{
                "errorType": CUSTOM_ERROR_EXCEPTION,
                "message": "every event must carry ok: true",
            }],
        }),
        "case {case:?}: expected the handler's own refusal frame, got {refused}"
    );
    quiet(case, "no event of a refused publish", &mut socket).await;

    // And the same socket still serves a publish the handler keeps, so the refusal ended the
    // publish rather than the conversation.
    let served = exchange(
        case,
        &mut socket,
        &json!({
            "type": "publish",
            "id": "pub-2",
            "channel": channel,
            "events": [json!({"ok": true}).to_string()],
        }),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: a publish must be answered"));
    assert_eq!(
        served["type"], json!("publish_success"),
        "case {case:?}: expected publish_success, got {served}"
    );
    assert_eq!(
        delivered(case, &mut socket, 1).await,
        vec![json!({"ok": true})],
        "case {case:?}: the event the handler kept reaches the subscriber"
    );
}

/// The `eventConfig` of an API every one of whose calls is decided by a token of `user_pool_id`.
fn pool_event_config(user_pool_id: &str) -> Value {
    let modes = json!([{"authType": "AMAZON_COGNITO_USER_POOLS"}]);
    json!({
        "authProviders": [{
            "authType": "AMAZON_COGNITO_USER_POOLS",
            "cognitoConfig": {"userPoolId": user_pool_id, "awsRegion": REGION},
        }],
        "connectionAuthModes": modes,
        "defaultPublishAuthModes": modes,
        "defaultSubscribeAuthModes": modes,
    })
}

/// The namespace's `onPublish`: it publishes the batch for a caller the pool says is in
/// [`PUBLISHERS`], and reports an error of its own for every other caller.
fn group_gate() -> String {
    format!(
        "import {{ util }} from '@aws-appsync/utils';\n\
         export function onPublish(ctx) {{\n  \
           const groups = ctx.identity.groups || []\n  \
           if (groups.indexOf('{PUBLISHERS}') < 0) {{\n    \
             util.error('{OUTSIDE_THE_GROUP}')\n  }}\n  \
           return ctx.events\n}}"
    )
}

/// Publish `events` to `channel` presenting `token`, as the publisher of this case does.
async fn publish_as(
    case: &str,
    api: &EventApi,
    channel: &str,
    token: &str,
    events: &[Value],
) -> (u16, Value) {
    let events: Vec<Value> = events.iter().map(|event| json!(event.to_string())).collect();
    post_with_fields(
        case,
        api,
        "/event",
        "POST",
        &json!({"channel": channel, "events": events}),
        &[("authorization", token)],
    )
    .await
}

/// Subscribe to `channel` over a connection presenting `token`.
async fn subscriber(
    case: &str,
    api: &EventApi,
    token: &str,
    channel: &str,
) -> crate::event_api_data_plane::ClientSocket {
    let mut socket = handshake(
        case,
        api,
        "/event/realtime",
        &auth_subprotocols(&json!({"host": api.http, "authorization": token})),
    )
    .await
    .unwrap_or_else(|status| panic!("case {case:?}: the handshake must complete, got {status}"));
    let acked = exchange(case, &mut socket, &json!({"type": "connection_init"})).await;
    assert_eq!(
        acked.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("connection_ack")),
        "case {case:?}: the connection must be acked, got {acked:?}"
    );
    let subscribed = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": "sub-1", "channel": channel}),
    )
    .await;
    assert_eq!(
        subscribed.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("subscribe_success")),
        "case {case:?}: subscribe must be answered subscribe_success, got {subscribed:?}"
    );
    socket
}

/// One publisher's sign-in token.
async fn token_of(router: &MultiServiceRouter, pool: &(String, String), username: &str) -> String {
    id_token(&sign_in(router, &pool.0, &pool.1, username).await)
}

#[tokio::test]
async fn a_handler_gating_on_the_callers_cognito_groups_refuses_the_outsiders_whole_batch() {
    let (router, _engine) = pool_emulator();
    let pool = pool_with_client(&router, "crew-pool").await;
    let api =
        create_configured_event_api(&router, "Crew", pool_event_config(&pool.0)).await;
    create_namespace_body(
        &router,
        &api.api_id,
        json!({"name": "crew", "codeHandlers": group_gate()}),
    )
    .await;
    let channel = "/crew/board";
    let batch = [json!({"from": "a"}), json!({"from": "b"})];

    user_in_groups(&router, &pool.0, "member", &[PUBLISHERS]).await;
    user_in_groups(&router, &pool.0, "outsider", &[]).await;
    let member = token_of(&router, &pool, "member").await;
    let outsider = token_of(&router, &pool, "outsider").await;

    let case = "a publisher the pool puts in the group";
    let mut socket = subscriber(case, &api, &member, channel).await;
    let (status, body) = publish_as(case, &api, channel, &member, &batch).await;
    assert_eq!(
        (status, body["successful"].as_array().map(Vec::len)),
        (200, Some(batch.len())),
        "case {case:?}: a publisher in the group is served, got {status} {body}"
    );
    assert_eq!(
        delivered(case, &mut socket, batch.len()).await,
        batch.to_vec(),
        "case {case:?}: both events of the served batch reach the subscriber"
    );

    let case = "a publisher of the same pool in no group at all";
    let (status, body) = publish_as(case, &api, channel, &outsider, &batch).await;
    assert_eq!(
        (status, &body),
        (
            FORBIDDEN,
            &json!({"errors": [{
                "errorType": CUSTOM_ERROR_EXCEPTION,
                "message": OUTSIDE_THE_GROUP,
            }]})
        ),
        "case {case:?}: the handler's refusal of the whole batch is answered {FORBIDDEN} with \
         its own sentence, got {status} {body}"
    );
    quiet(case, "no event of the refused batch", &mut socket).await;

    // The gate is the caller's own group membership and nothing of the request: once the pool
    // puts that same user in the group, the identical publish is served.
    crate::graphql_api_user_pool_authorization::cognito(
        &router,
        "AdminAddUserToGroup",
        json!({"UserPoolId": pool.0, "Username": "outsider", "GroupName": PUBLISHERS}),
    )
    .await;
    let case = "the same publisher once the pool put it in the group";
    let admitted = token_of(&router, &pool, "outsider").await;
    let (status, body) = publish_as(case, &api, channel, &admitted, &batch).await;
    assert_eq!(
        (status, body["successful"].as_array().map(Vec::len)),
        (200, Some(batch.len())),
        "case {case:?}: the publisher is served now, got {status} {body}"
    );
    assert_eq!(
        delivered(case, &mut socket, batch.len()).await,
        batch.to_vec(),
        "case {case:?}: both events reach the subscriber now"
    );
    let _ = socket.close(None).await;
}
