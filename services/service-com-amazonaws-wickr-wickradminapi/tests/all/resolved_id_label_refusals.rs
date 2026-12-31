// SPDX-License-Identifier: CC0-1.0

//! How this API turns down the resource id a request names in its PATH, driven over HTTP
//! against one running emulator.
//!
//! The rules under test:
//!
//! * The ids this API addresses a bot and a user by are modelled as digits with a length
//!   bound (`BotId` and `UserId`: `@length` 1..10, `@pattern ^[0-9]+$`, both `@httpLabel` —
//!   `smithy_query(query="operation",operation="GetUser,DeleteBot")`), and the service, not
//!   the model's constraint boundary, decides what to answer for a label outside it:
//!   - a label of DIGITS is an id, so it is resolved like any other id. No resource of any
//!     network carries an id outside the modelled bound, so such a label is answered with that
//!     resource's own not-found class — `ResourceNotFoundError` at HTTP 404, with this API's
//!     fixed sentence for the resource the request addressed.
//!   - a label that is NOT digits is no id at all, so it is refused as `BadRequestError` at
//!     HTTP 400 with the fixed sentence `Invalid <member>`, naming the member and nothing of
//!     the value.
//! * The rule is the operation's, not one path's: every operation whose path label is one of
//!   those ids answers the same way, and the resource named in the not-found sentence is the
//!   one that operation addresses (a bot for `botId`, a user for `userId`).
//! * It reaches ONLY the id label: a request refused for another member keeps the framework's
//!   own aggregate refusal, and a request the model accepts is served by the handler — so an
//!   id inside the bound that names no resource is still the handler's 404, with the same
//!   sentence.
//! * A refused request writes nothing: the bot a delete named is still there afterwards.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response serialization —
//! so what it asserts is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{
    BOT_GONE_MESSAGE, DEFAULT_SECURITY_GROUP_ID, USER_GONE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The status the model declares for `BadRequestError` (`@httpError(400)`).
const BAD_REQUEST_STATUS: u16 = 400;

/// The status the model declares for `ResourceNotFoundError` (`@httpError(404)`).
const NOT_FOUND_STATUS: u16 = 404;

/// The error shape a restJson1 client resolves for a label that is no id at all.
const BAD_REQUEST_SHAPE: &str = "BadRequestError";

/// The error shape a restJson1 client resolves for a resource that is not there.
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundError";

/// A bot password long enough for the policy a security group imposes on a new account.
const CHALLENGE: &str = "longenoughpassword1";

/// One answer as a client sees it: the status, the `x-amzn-errortype` header and the body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The `message` member of the body, or `""` when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

/// A fresh emulator holding only this service, over its own engine, so one test's networks
/// are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; the refusal of a path label is.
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

/// Create a network and return its minted id.
async fn create_network(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "CreateNetwork {name:?}: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    answer.body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {}", answer.body))
        .to_string()
}

/// Create one bot of `network_id` and return its minted id.
async fn create_bot(router: &MultiServiceRouter, network_id: &str, username: &str) -> String {
    let answer = call(
        router,
        "POST",
        &format!("/networks/{network_id}/bots"),
        Some(json!({
            "username": username,
            "groupId": DEFAULT_SECURITY_GROUP_ID,
            "challenge": CHALLENGE,
        })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "CreateBot {username:?}: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    answer.body["botId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateBot {username:?}: no botId in {}", answer.body))
        .to_string()
}

/// Create one user of `network_id` and return its minted id.
async fn create_user(router: &MultiServiceRouter, network_id: &str, username: &str) -> String {
    let answer = call(
        router,
        "POST",
        &format!("/networks/{network_id}/users"),
        Some(json!({ "users": [{ "username": username, "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID] }] })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "BatchCreateUser {username:?}: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    answer.body["successful"][0]["userId"]
        .as_str()
        .unwrap_or_else(|| panic!("BatchCreateUser {username:?}: no userId in {}", answer.body))
        .to_string()
}

/// The labels this API answers as an id naming no resource, and the ones it answers as no id
/// at all.
///
/// The rows differ along what the rule generalises over: how far past the modelled length
/// bound the digits run, and which character class makes a label no id — a letter, a mix of
/// letters and digits, a sign, a separator, padding and a digit of another script. Every row
/// is outside the modelled `BotId`/`UserId` (`@length` 1..10, `^[0-9]+$`), so the framework's
/// own walk would refuse all of them the same way; what the rows pin is that this service
/// does not.
///
/// (case, the submitted label, whether it is an id naming no resource)
fn labels_outside_the_modelled_shape() -> Vec<(&'static str, String, bool)> {
    vec![
        ("one digit past the bound", "12345678901".to_string(), true),
        ("far past the bound", "9".repeat(40), true),
        (
            "past the bound with a leading zero",
            format!("0{}", "1".repeat(12)),
            true,
        ),
        ("letters", "engineering".to_string(), false),
        ("digits and letters", "12ab34".to_string(), false),
        ("a negative number", "-1".to_string(), false),
        ("a decimal", "1.5".to_string(), false),
        ("a separator", "1-2".to_string(), false),
        ("padding around digits", "%201%20".to_string(), false),
        ("digits of another script", "١٢٣٤".to_string(), false),
        (
            "letters past the length bound",
            "n".repeat(24),
            false,
        ),
    ]
}

/// One operation whose path label is a resource id, as the table below states it: how it is
/// called, where the label goes, the member it arrives on, the sentence its resource states
/// for an id naming none, whether its refusals name their error shape, and the body the
/// request carries.
struct LabelledOperation {
    operation: &'static str,
    method: &'static str,
    template: String,
    member: &'static str,
    gone_sentence: &'static str,
    names_its_shape: bool,
    body: Option<Value>,
}

/// RULE: for every operation whose path label is one of this API's resource ids, a label of
/// digits is answered with that resource's not-found class and sentence, and a label that is
/// no id at all with `BadRequestError` 400 `Invalid <member>`.
#[tokio::test]
async fn an_id_label_outside_the_modelled_shape_is_the_services_own_refusal() {
    let router = emulator();
    let network_id = create_network(&router, "label-net").await;

    let operations: Vec<LabelledOperation> = vec![
        LabelledOperation {
            operation: "GetBot",
            method: "GET",
            template: format!("/networks/{network_id}/bots/{{label}}"),
            member: "botId",
            gone_sentence: BOT_GONE_MESSAGE,
            // A bot READ states the refusal of a bot it cannot report with no error shape at
            // all, which is this API's own wire fact for that one refusal and is asserted by
            // its own suite; the seam's answer carries the same form as the handler's.
            names_its_shape: false,
            body: None,
        },
        LabelledOperation {
            operation: "DeleteBot",
            method: "DELETE",
            template: format!("/networks/{network_id}/bots/{{label}}"),
            member: "botId",
            gone_sentence: BOT_GONE_MESSAGE,
            // A bot DELETE states that refusal the same way a bot read does: the resource
            // both name is the bot, so both answer the one untyped gone-bot refusal
            // `tests/all/bot_read_refusals.rs` pins.
            names_its_shape: false,
            body: None,
        },
        LabelledOperation {
            operation: "UpdateBot",
            method: "PATCH",
            template: format!("/networks/{network_id}/bots/{{label}}"),
            member: "botId",
            gone_sentence: BOT_GONE_MESSAGE,
            names_its_shape: true,
            body: Some(json!({ "groupId": DEFAULT_SECURITY_GROUP_ID })),
        },
        LabelledOperation {
            operation: "GetUser",
            method: "GET",
            template: format!("/networks/{network_id}/users/{{label}}"),
            member: "userId",
            gone_sentence: USER_GONE_MESSAGE,
            names_its_shape: true,
            body: None,
        },
        LabelledOperation {
            operation: "ListDevicesForUser",
            method: "GET",
            template: format!("/networks/{network_id}/users/{{label}}/devices"),
            member: "userId",
            gone_sentence: USER_GONE_MESSAGE,
            names_its_shape: true,
            body: None,
        },
        LabelledOperation {
            operation: "BatchResetDevicesForUser",
            method: "PATCH",
            template: format!("/networks/{network_id}/users/{{label}}/devices"),
            member: "userId",
            gone_sentence: USER_GONE_MESSAGE,
            names_its_shape: true,
            // `appIds` is `@required`, so the body has to satisfy the model for the label to
            // be the ONLY reason the request would be refused.
            body: Some(json!({ "appIds": ["app-1"] })),
        },
    ];

    for row in operations {
        let LabelledOperation {
            operation,
            method,
            template,
            member,
            gone_sentence,
            names_its_shape,
            body,
        } = row;
        for (case, label, names_a_resource) in labels_outside_the_modelled_shape() {
            let uri = template.replace("{label}", &label);
            let answer = call(&router, method, &uri, body.clone()).await;
            let (expected_status, expected_shape, expected_message) = if names_a_resource {
                (
                    NOT_FOUND_STATUS,
                    if names_its_shape { NOT_FOUND_SHAPE } else { "" },
                    gone_sentence.to_string(),
                )
            } else {
                (
                    BAD_REQUEST_STATUS,
                    BAD_REQUEST_SHAPE,
                    format!("Invalid {member}"),
                )
            };
            assert_eq!(
                answer.status, expected_status,
                "case {operation} {case:?}: expected status {expected_status}, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.message(),
                expected_message,
                "case {operation} {case:?}: expected the sentence {expected_message:?}, got {}",
                answer.body
            );
            assert_eq!(
                answer.error_type, expected_shape,
                "case {operation} {case:?}: expected x-amzn-errortype {expected_shape}, got {:?}",
                answer.error_type
            );
            // The sentence is entirely fixed text: no refusal carries the value it refused,
            // and none reports a field-level `reasons` list.
            assert!(
                !answer.message().contains(label.trim_matches('%')),
                "case {operation} {case:?}: the refusal must not echo the label, got {}",
                answer.body
            );
            assert!(
                answer.body["reasons"].is_null(),
                "case {operation} {case:?}: this class states no reasons list, got {}",
                answer.body
            );
        }
    }
}

/// RULE: the seam reaches the id label alone. A request whose OTHER member the model refuses
/// keeps the framework's aggregate refusal, and a label the model accepts is served by the
/// handler — which answers the same not-found sentence for an id no resource carries, and the
/// resource itself when one does.
#[tokio::test]
async fn only_the_id_label_is_answered_by_the_service_and_the_handler_keeps_the_rest() {
    let router = emulator();
    let network_id = create_network(&router, "handler-net").await;
    let bot_id = create_bot(&router, &network_id, "probe-bot").await;
    let user_id = create_user(&router, &network_id, "probe@example.com").await;

    // A `networkId` outside its own modelled shape is refused by the framework, whatever the
    // id label beside it is: the seam takes over only when the id label is the ONLY reason.
    for (case, uri) in [
        ("a short networkId with a valid botId", format!("/networks/123/bots/{bot_id}")),
        ("a short networkId with a letter botId", "/networks/123/bots/nope".to_string()),
        (
            "a short networkId with a letter userId",
            "/networks/123/users/nope".to_string(),
        ),
    ] {
        let answer = call(&router, "GET", &uri, None).await;
        assert_eq!(
            answer.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected the framework's refusal status {BAD_REQUEST_STATUS}, got {} \
             with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_type, "ValidationError",
            "case {case:?}: expected the boundary's own shape, got {:?}",
            answer.error_type
        );
    }

    // An id INSIDE the modelled bound that names no resource is the handler's own refusal,
    // and it states the same sentence — so the seam and the handler cannot disagree.
    for (case, uri, sentence) in [
        (
            "an unknown bot inside the bound",
            format!("/networks/{network_id}/bots/4242"),
            BOT_GONE_MESSAGE,
        ),
        (
            "an unknown user inside the bound",
            format!("/networks/{network_id}/users/4242"),
            USER_GONE_MESSAGE,
        ),
    ] {
        let answer = call(&router, "GET", &uri, None).await;
        assert_eq!(
            answer.status, NOT_FOUND_STATUS,
            "case {case:?}: expected {NOT_FOUND_STATUS}, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.message(),
            sentence,
            "case {case:?}: expected {sentence:?}, got {}",
            answer.body
        );
    }

    // And the resources themselves are still reported, so no refusal reaches a request the
    // model accepts and the store can serve.
    let answer = call(
        &router,
        "GET",
        &format!("/networks/{network_id}/bots/{bot_id}"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"the bot that is there\": expected 200, got {} with {}",
        answer.status, answer.body
    );
    let answer = call(
        &router,
        "GET",
        &format!("/networks/{network_id}/users/{user_id}"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"the user that is there\": expected 200, got {} with {}",
        answer.status, answer.body
    );
}

/// RULE: a refused label changes nothing. A delete the service turned down leaves the bot it
/// named — and every other bot of the network — exactly where it was.
#[tokio::test]
async fn a_refused_id_label_writes_nothing() {
    let router = emulator();
    let network_id = create_network(&router, "untouched-net").await;
    let bot_id = create_bot(&router, &network_id, "kept-bot").await;

    for (case, label, _) in labels_outside_the_modelled_shape() {
        let answer = call(
            &router,
            "DELETE",
            &format!("/networks/{network_id}/bots/{label}"),
            None,
        )
        .await;
        assert!(
            (400..500).contains(&answer.status),
            "case {case:?}: expected a refusal, got {} with {}",
            answer.status,
            answer.body
        );
        let read = call(
            &router,
            "GET",
            &format!("/networks/{network_id}/bots/{bot_id}"),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the bot must still be there, got {} with {}",
            read.status, read.body
        );
    }
}
