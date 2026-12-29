// SPDX-License-Identifier: CC0-1.0

//! How a submitted `Target` becomes a stored target, driven through this service's own
//! dispatch.
//!
//! The RULE: every path that stores a target normalizes it through ONE function
//! ([`super::rule_target_from`]), whether the request carried a single target
//! (`Subscribe`) or a list of them (`CreateNotificationRule`, `UpdateNotificationRule`), so
//! a target that did not carry both of its members earns the one text the class is declared
//! with ([`super::incomplete_target`]) whichever operation took it, and a complete target
//! reaches the store as the same pair whichever operation carried it.
//!
//! The rows cross the operation that stored the target — the single-target path and the two
//! list paths — with which member the target omits, the form of the address, the published
//! type it is subscribed with and, for the list paths, where in the list the incomplete
//! target sits.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every call here is signed for.
const REGION: &str = "us-east-1";

/// This service mounted behind the router that serves it, exactly as the production front
/// door assembles it: one shared engine, one registered service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's, not this service's.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// POST one restJson1 request and return its status, its wire error code and its body.
async fn post(router: &MultiServiceRouter, path: &str, body: &Value) -> (u16, String, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTFIXTURE/20260101/{REGION}/codestar-notifications/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    );
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://codestar-notifications.{REGION}.amazonaws.com{path}"
        ))
        .header("content-type", "application/json")
        .header("authorization", authorization)
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<none>")
        .to_string();
    let parsed: Value = if response.body().is_empty() {
        Value::Object(::serde_json::Map::new())
    } else {
        ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, code, parsed)
}

/// POST one request that must succeed, and return its body.
async fn ok(router: &MultiServiceRouter, case: &str, path: &str, body: &Value) -> Value {
    let (status, code, parsed) = post(router, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {path}, got {status} ({code}) with {parsed}"
    );
    parsed
}

/// The `Message` member of an error body.
fn message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A well-formed `CreateNotificationRule` body carrying `targets`, which a row then breaks
/// in ONE place.
fn create_body(name: &str, targets: Value) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": targets,
    })
}

/// The stored target a rule reports, as the pair a caller submitted it as.
fn reported_targets(described: &Value) -> Vec<(String, String)> {
    described
        .get("Targets")
        .and_then(Value::as_array)
        .map(|targets| {
            targets
                .iter()
                .map(|target| {
                    (
                        target
                            .get("TargetAddress")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        target
                            .get("TargetType")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a target that did not carry both of its members is refused with the ONE text the
/// class is declared with, naming the member that is missing, from every path that stores a
/// target — the single-target path and the two list paths alike, because one function
/// normalizes a target whatever the number of them a request carried.
///
/// The rows differ along which member the target omits (either, and both at once), the form
/// of the submitted address, the published type it names, which of the three operations
/// carried it, and — for the list paths — whether the incomplete target is the only one or
/// sits behind a complete one.
#[tokio::test]
async fn every_path_that_stores_a_target_states_one_text_for_an_incomplete_target() {
    let router = emulator();

    // A rule the single-target and update paths address; its own target is complete, so a
    // refused request can be shown to have stored nothing.
    let kept = "arn:aws:sns:us-east-1:123456789012:kept-topic";
    let host = ok(
        &router,
        "the host rule",
        "/createNotificationRule",
        &create_body(
            "incomplete-target-host",
            json!([{ "TargetType": "SNS", "TargetAddress": kept }]),
        ),
    )
    .await;
    let host_arn = host
        .get("Arn")
        .and_then(Value::as_str)
        .expect("the created rule reports its ARN")
        .to_string();

    // (case, the address a complete half of the target would carry, the published type)
    let values: [(&str, &str, &str); 3] = [
        (
            "a topic address",
            "arn:aws:sns:us-east-1:123456789012:a-topic",
            "SNS",
        ),
        (
            "a Slack chat-client address",
            "arn:aws:chatbot::123456789012:chat-configuration/slack-channel/confidential",
            "AWSChatbotSlack",
        ),
        (
            "a Teams chat-client address",
            "arn:aws:chatbot::123456789012:chat-configuration/teams-channel/confidential",
            "AWSChatbotMicrosoftTeams",
        ),
    ];

    let mut rule = 0usize;
    for (value_case, address, target_type) in values {
        // (case, the target a request submits, the member the refusal must name)
        let incomplete: [(&str, Value, &str); 3] = [
            (
                "no TargetType",
                json!({ "TargetAddress": address }),
                "TargetType",
            ),
            (
                "no TargetAddress",
                json!({ "TargetType": target_type }),
                "TargetAddress",
            ),
            ("neither member", json!({}), "TargetAddress"),
        ];

        for (target_case, target, member) in incomplete {
            // The one text `crate::state` declares for the class, written out here rather
            // than read back off the code under test.
            let expected = format!("Target.{member} is required for every target");
            let complete = json!({ "TargetType": target_type, "TargetAddress": address });

            // (the operation, its path, its request)
            let calls: [(&str, &str, Value); 4] = [
                (
                    "CreateNotificationRule",
                    "/createNotificationRule",
                    create_body(
                        &format!("incomplete-target-{rule}"),
                        json!([target.clone()]),
                    ),
                ),
                (
                    "Subscribe",
                    "/subscribe",
                    json!({ "Arn": host_arn, "Target": target.clone() }),
                ),
                (
                    "UpdateNotificationRule",
                    "/updateNotificationRule",
                    json!({ "Arn": host_arn, "Targets": [target.clone()] }),
                ),
                (
                    // The incomplete target behind a complete one: the list path refuses
                    // at the target, not at the request's first entry.
                    "CreateNotificationRule behind a complete target",
                    "/createNotificationRule",
                    create_body(
                        &format!("incomplete-target-{rule}-trailing"),
                        json!([complete, target.clone()]),
                    ),
                ),
            ];
            rule += 1;

            for (operation, path, request) in calls {
                let case = format!("{value_case} / {target_case} on {operation}");
                let (status, code, body) = post(&router, path, &request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: an incomplete target is a 400, got {status} ({code}) \
                     with {body}"
                );
                assert_eq!(
                    code, "ConfigurationException",
                    "case {case:?}: expected ConfigurationException, got {code} with {body}"
                );
                let stated = message(&body);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing a refused request carried reached the store: the host rule still holds the
    // one target it was created with.
    let described = ok(
        &router,
        "the host rule after the refusals",
        "/describeNotificationRule",
        &json!({ "Arn": host_arn }),
    )
    .await;
    assert_eq!(
        reported_targets(&described),
        vec![(kept.to_string(), "SNS".to_string())],
        "case \"the host rule after the refusals\": a refused target stores nothing, got \
         {described}"
    );
}

/// RULE: a complete target reaches the store as the same (address, type) pair whichever
/// path carried it, and an address appears once on a rule — the single-target path upserts
/// the subscription the list paths normalize to.
///
/// The rows differ along the published type the target names and the form of its address;
/// each row is stored through the single-target path and through both list paths and read
/// back through `DescribeNotificationRule`.
#[tokio::test]
async fn a_complete_target_is_stored_as_the_same_pair_whichever_path_carried_it() {
    let router = emulator();

    // (case, the address, the published type, the type a later call re-states it with)
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "a topic address",
            "arn:aws:sns:us-east-1:123456789012:stored-topic",
            "SNS",
            "AWSChatbotSlack",
        ),
        (
            "a Slack chat-client address",
            "arn:aws:chatbot::123456789012:chat-configuration/slack-channel/team",
            "AWSChatbotSlack",
            "AWSChatbotMicrosoftTeams",
        ),
        (
            "a Teams chat-client address",
            "arn:aws:chatbot::123456789012:chat-configuration/teams-channel/team",
            "AWSChatbotMicrosoftTeams",
            "SNS",
        ),
    ];

    for (index, (case, address, target_type, restated)) in rows.iter().enumerate() {
        let expected = vec![(address.to_string(), target_type.to_string())];

        // The LIST path: the same address twice is ONE subscription, with the type last
        // given for it.
        let created = ok(
            &router,
            case,
            "/createNotificationRule",
            &create_body(
                &format!("stored-target-create-{index}"),
                json!([
                    { "TargetType": restated, "TargetAddress": address },
                    { "TargetType": target_type, "TargetAddress": address },
                ]),
            ),
        )
        .await;
        let create_arn = created
            .get("Arn")
            .and_then(Value::as_str)
            .expect("the created rule reports its ARN")
            .to_string();
        let described = ok(
            &router,
            case,
            "/describeNotificationRule",
            &json!({ "Arn": create_arn }),
        )
        .await;
        let through_create = reported_targets(&described);
        assert_eq!(
            through_create, expected,
            "case {case:?}: the create path stores one subscription with the type last \
             given, expected {expected:?}, got {described}"
        );

        // The SINGLE-TARGET path: a rule created with no targets, subscribed once.
        let host = ok(
            &router,
            case,
            "/createNotificationRule",
            &create_body(&format!("stored-target-subscribe-{index}"), json!([])),
        )
        .await;
        let host_arn = host
            .get("Arn")
            .and_then(Value::as_str)
            .expect("the created rule reports its ARN")
            .to_string();
        ok(
            &router,
            case,
            "/subscribe",
            &json!({
                "Arn": host_arn,
                "Target": { "TargetType": target_type, "TargetAddress": address },
            }),
        )
        .await;
        let described = ok(
            &router,
            case,
            "/describeNotificationRule",
            &json!({ "Arn": host_arn }),
        )
        .await;
        let through_subscribe = reported_targets(&described);
        assert_eq!(
            through_subscribe, through_create,
            "case {case:?}: the single-target path stores what the list path stores, \
             expected {through_create:?}, got {through_subscribe:?}"
        );

        // Subscribing the same address again re-states its type on the ONE subscription
        // the rule holds for it.
        ok(
            &router,
            case,
            "/subscribe",
            &json!({
                "Arn": host_arn,
                "Target": { "TargetType": restated, "TargetAddress": address },
            }),
        )
        .await;
        let described = ok(
            &router,
            case,
            "/describeNotificationRule",
            &json!({ "Arn": host_arn }),
        )
        .await;
        let after_restating = reported_targets(&described);
        let restated_pair = vec![(address.to_string(), restated.to_string())];
        assert_eq!(
            after_restating, restated_pair,
            "case {case:?}: one address is one subscription, expected {restated_pair:?}, \
             got {described}"
        );

        // The UPDATE path normalizes the same submitted list to the same stored target.
        ok(
            &router,
            case,
            "/updateNotificationRule",
            &json!({
                "Arn": host_arn,
                "Targets": [
                    { "TargetType": restated, "TargetAddress": address },
                    { "TargetType": target_type, "TargetAddress": address },
                ],
            }),
        )
        .await;
        let described = ok(
            &router,
            case,
            "/describeNotificationRule",
            &json!({ "Arn": host_arn }),
        )
        .await;
        let through_update = reported_targets(&described);
        assert_eq!(
            through_update, through_create,
            "case {case:?}: the update path stores what the create path stores, expected \
             {through_create:?}, got {through_update:?}"
        );
    }
}
