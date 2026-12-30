// SPDX-License-Identifier: CC0-1.0

//! How a replayed `ClientRequestToken` is judged, driven through this service's own
//! dispatch.
//!
//! The RULE: every path that keeps an idempotency ledger judges a replay through ONE
//! condition ([`super::ComAmazonawsCodestarnotificationsCodestarnotifications20191015State::replayed_request`]),
//! so a token restated with any changed parameter earns the one text the class is declared
//! with ([`super::token_reused_with_different_parameters`]) whichever operation took it,
//! while a token restated with the parameters it bought still answers with what it bought.
//!
//! The rows cross the operation that holds the ledger — the resource-creating path and the
//! single-target subscribing path — with which parameter the replay changed: a scalar, a
//! member the request may leave out, an ordered collection, a keyed collection, and the ARN
//! the subscribing path names its rule by.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::service_dispatch::{emulator, message, ok, post, REGION};
use super::ComAmazonawsCodestarnotificationsCodestarnotifications20191015State as Store;

/// POST one request that must succeed, and return the `Arn` it reports.
async fn succeeds(router: &MultiServiceRouter, case: &str, path: &str, body: &Value) -> String {
    let parsed = ok(router, case, path, body).await;
    parsed
        .get("Arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the answer reports an Arn, got {parsed}"))
        .to_string()
}

/// The same request, carrying `token`.
fn with_token(body: &Value, token: &str) -> Value {
    let mut body = body.clone();
    body["ClientRequestToken"] = json!(token);
    body
}

/// A well-formed `CreateNotificationRule` body, which a row then changes in ONE place.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [],
    })
}

/// A `Subscribe` body naming `arn`.
fn subscribe_body(arn: &str, target_type: &str, address: &str) -> Value {
    json!({
        "Arn": arn,
        "Target": { "TargetType": target_type, "TargetAddress": address },
    })
}

/// The one text the class is declared with, written out here rather than read back off the
/// code under test.
fn reused_token_text(token: &str) -> String {
    format!("ClientRequestToken {token} was already used with different parameters")
}

/// RULE: a `ClientRequestToken` the ledger already holds, restated on the same operation in
/// the same region with any changed parameter, is refused `ValidationException` with the ONE
/// text the class is declared with, from every path that keeps a ledger; restated with the
/// parameters it bought, the same token still answers with what it bought.
///
/// The rows differ along the operation that holds the ledger and the KIND of parameter the
/// replay changed: a scalar the request must carry, a member it may leave out (so the
/// default the first call took part in is what the token stands for), an ordered collection,
/// a keyed collection, and — on the subscribing path — the address, the type and the ARN of
/// the rule the token subscribed on.
#[tokio::test]
async fn one_text_refuses_a_token_reused_with_a_changed_parameter_on_every_ledger_path() {
    let router = emulator();

    // Two rules for the subscribing rows: one the token subscribes on, and a second so a row
    // can change the rule the replay names.
    let host_arn = succeeds(
        &router,
        "the host rule",
        "/createNotificationRule",
        &create_body("replay-host"),
    )
    .await;
    let other_arn = succeeds(
        &router,
        "the second rule",
        "/createNotificationRule",
        &create_body("replay-host-second"),
    )
    .await;

    let topic = "arn:aws:sns:us-east-1:123456789012:replay-topic";
    let slack = "arn:aws:chatbot::123456789012:chat-configuration/slack-channel/replay";

    // (case, the operation's path, the request the token first buys, the replay that changed
    // exactly one parameter)
    let rows: Vec<(&str, &str, Value, Value)> = vec![
        (
            "CreateNotificationRule / a changed Name",
            "/createNotificationRule",
            create_body("replay-name-first"),
            create_body("replay-name-second"),
        ),
        (
            "CreateNotificationRule / a changed Resource",
            "/createNotificationRule",
            create_body("replay-resource"),
            {
                let mut changed = create_body("replay-resource");
                changed["Resource"] =
                    json!("arn:aws:codebuild:us-east-1:123456789012:project/widget");
                changed["EventTypeIds"] = json!(["codebuild-project-build-state-failed"]);
                changed
            },
        ),
        (
            "CreateNotificationRule / a changed DetailType",
            "/createNotificationRule",
            create_body("replay-detail-type"),
            {
                let mut changed = create_body("replay-detail-type");
                changed["DetailType"] = json!("FULL");
                changed
            },
        ),
        (
            // A member the first request left out, so what the token stands for includes the
            // default that request took.
            "CreateNotificationRule / a Status the first request left out",
            "/createNotificationRule",
            create_body("replay-status"),
            {
                let mut changed = create_body("replay-status");
                changed["Status"] = json!("DISABLED");
                changed
            },
        ),
        (
            "CreateNotificationRule / a changed EventTypeIds",
            "/createNotificationRule",
            create_body("replay-event-types"),
            {
                let mut changed = create_body("replay-event-types");
                changed["EventTypeIds"] = json!([
                    "codecommit-repository-comments-on-commits",
                    "codecommit-repository-comments-on-pull-requests",
                ]);
                changed
            },
        ),
        (
            "CreateNotificationRule / a changed Targets",
            "/createNotificationRule",
            create_body("replay-targets"),
            {
                let mut changed = create_body("replay-targets");
                changed["Targets"] = json!([{ "TargetType": "SNS", "TargetAddress": topic }]);
                changed
            },
        ),
        (
            "CreateNotificationRule / a changed Tags",
            "/createNotificationRule",
            create_body("replay-tags"),
            {
                let mut changed = create_body("replay-tags");
                changed["Tags"] = json!({ "Team": "dev" });
                changed
            },
        ),
        (
            "Subscribe / a changed TargetAddress",
            "/subscribe",
            subscribe_body(
                &host_arn,
                "SNS",
                "arn:aws:sns:us-east-1:123456789012:replay-address-first",
            ),
            subscribe_body(
                &host_arn,
                "SNS",
                "arn:aws:sns:us-east-1:123456789012:replay-address-second",
            ),
        ),
        (
            "Subscribe / a changed TargetType",
            "/subscribe",
            subscribe_body(&host_arn, "AWSChatbotSlack", slack),
            subscribe_body(&host_arn, "AWSChatbotMicrosoftTeams", slack),
        ),
        (
            "Subscribe / a changed Arn",
            "/subscribe",
            subscribe_body(&host_arn, "SNS", topic),
            subscribe_body(&other_arn, "SNS", topic),
        ),
    ];

    for (index, (case, path, first, replay)) in rows.iter().enumerate() {
        let token = format!("replay-token-{index}");
        let expected = reused_token_text(&token);
        // The text the ledger declares is the text this suite writes out: one class, one
        // sentence, wherever it is stated from.
        assert_eq!(
            super::token_reused_with_different_parameters(&token),
            expected,
            "case {case:?}: the declared text is the one text for the class"
        );

        let bought = succeeds(&router, case, path, &with_token(first, &token)).await;

        let (status, code, body) = post(&router, path, &with_token(replay, &token)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a token reused with a changed parameter is a 400, got {status} \
             ({code}) with {body}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code} with {body}"
        );
        let stated = message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );

        // And the same token restated with the parameters it bought still answers with what
        // it bought, so the condition above refuses a CHANGED parameter and nothing else.
        let replayed = succeeds(&router, case, path, &with_token(first, &token)).await;
        assert_eq!(
            replayed, bought,
            "case {case:?}: an equal replay reports what the token bought, expected \
             {bought:?}, got {replayed:?}"
        );
    }
}

/// What the ledger answers one request with.
#[derive(Debug, Clone, Copy)]
enum Answer {
    /// Nothing to replay: the ledger holds no record for this request.
    Nothing,
    /// The record the token bought.
    TheRecordItBought,
    /// The replay changed a parameter, so it is refused with the declared text.
    Refused,
}

/// One row of the ledger table: what a request carries, and what the ledger answers it with.
struct LedgerCase {
    case: &'static str,
    operation: &'static str,
    /// The `ClientRequestToken` the request carries, if it carries one.
    token: Option<&'static str>,
    /// The fingerprint the request's parameters hash to.
    fingerprint: &'static str,
    answers: Answer,
}

/// RULE: the ledger's own judgement, taken directly — a token it does not hold replays
/// nothing, a token it holds against an equal fingerprint replays its record, and a token it
/// holds against any other fingerprint is refused with the one declared text. A request that
/// carries no token buys no memory, so it replays nothing whatever the ledger holds.
#[test]
fn the_ledger_judges_a_replay_by_the_fingerprint_alone() {
    let mut state = Store::default();
    let arn = super::notification_rule_arn(REGION, "11111111-1111-4111-8111-111111111111");
    state.remember_idempotent_request(
        REGION,
        "CreateNotificationRule",
        "held-token",
        super::IdempotentRequest {
            arn: arn.clone(),
            fingerprint: "bought".to_string(),
            subscribed_target: None,
        },
    );

    let rows: &[LedgerCase] = &[
        LedgerCase {
            case: "no token at all",
            operation: "CreateNotificationRule",
            token: None,
            fingerprint: "anything",
            answers: Answer::Nothing,
        },
        LedgerCase {
            case: "a token the ledger does not hold",
            operation: "CreateNotificationRule",
            token: Some("unheld-token"),
            fingerprint: "bought",
            answers: Answer::Nothing,
        },
        LedgerCase {
            case: "the token on another operation",
            operation: "Subscribe",
            token: Some("held-token"),
            fingerprint: "bought",
            answers: Answer::Nothing,
        },
        LedgerCase {
            case: "the token with the parameters it bought",
            operation: "CreateNotificationRule",
            token: Some("held-token"),
            fingerprint: "bought",
            answers: Answer::TheRecordItBought,
        },
        LedgerCase {
            case: "the token with a changed parameter",
            operation: "CreateNotificationRule",
            token: Some("held-token"),
            fingerprint: "changed",
            answers: Answer::Refused,
        },
    ];

    for row in rows {
        let case = row.case;
        // The ARN a record carries, so a row's answer compares as plain values.
        let answered: Result<Option<String>, String> = state
            .replayed_request(REGION, row.operation, row.token, row.fingerprint)
            .map(|previous| previous.map(|held| held.arn.clone()));
        let expected: Result<Option<String>, String> = match row.answers {
            Answer::Nothing => Ok(None),
            Answer::TheRecordItBought => Ok(Some(arn.clone())),
            Answer::Refused => Err(super::token_reused_with_different_parameters(
                row.token.expect("a refused replay carries a token"),
            )),
        };
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
    }
}
