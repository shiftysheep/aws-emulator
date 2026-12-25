// SPDX-License-Identifier: CC0-1.0

//! A reference that is an Amazon Resource Name where the resource type's primary identifier is
//! a NAME.
//!
//! The rule every case here holds the service to: **a resource-level operation that cannot use
//! the reference it was handed reports the OWNING service's own refusal of the call its handler
//! made with it, at the member that call carried it on, inside its client's account of the
//! relayed call: which service answered, with what status, that call's own request id and the
//! attempts its SDK made. `AWS::Logs::LogGroup` is identified by the group's name, so for a
//! reference that is already an ARN the two handler paths differ in the call they make with it.
//! The READ handler builds the group's own `resourceArn` from the reference for the tag read it
//! makes, and such a reference yields no `resourceArn` the owning service will take, which is
//! what that service refuses it as. The UPDATE handler names the group to read by the reference
//! at the member that takes "the names and ARNs of the log groups" (`logGroupIdentifiers`), so a
//! reference outside THAT member's element shape — the group's own `Arn`, which ends in the
//! wildcard scoping its events, a character the shape's class excludes — is refused on that
//! member with the constraint set CloudWatch Logs states for its elements, while one the member
//! admits reaches the same `resourceArn` the read could not build. Either way the name filter of
//! the downstream read is never built, so no refusal names a member the caller did not send.**
//!
//! A caller that passed an ARN where the name belongs has to be told WHICH member of WHICH call
//! would not take it: a message blaming `logGroupNamePrefix` names a member the request never
//! carried, and a two-word phrase naming no member or constraint leaves nothing to match on or
//! to fix.
//!
//! The rows differ along which ARN the reference is and whether the identifier member admits it:
//! the group's own `Arn` (ending `:*`, outside the class), the ARN of a group nothing created
//! with that same suffix, the same ARN WITHOUT it (the spelling the owning service's own reader
//! answers beside it, inside the class), and the ARN of another service's resource entirely (also
//! inside it). The controls are the references that are not ARNs: the group's NAME, which reads,
//! and a name outside the owning service's own class, which keeps the refusal the name filter
//! states (`unreadable_identifier_refusal` is the suite that states it).

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The type whose primary identifier is the log group's name.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The status this service answers a refusal with.
const REFUSAL_STATUS: u16 = 400;

/// The fixed text a handler verdict is bracketed by, around the diagnostic it carries.
const WRAPPER_OPENING: &str = " Handler returned status FAILED: ";

/// The owning service's own refusal of a `resourceArn` it will not take, as that service words
/// it (`service_com_amazonaws_cloudwatchlogs_logs_20140328::service`).
const INVALID_RESOURCE_ARN: &str = "Invalid resourceArn";

/// The member the UPDATE handler names the group to read on, and the whole refusal CloudWatch
/// Logs states for a value outside its elements' shape: the clause at the collection member,
/// carrying the element shape's whole declared set.
///
/// Source: the model — `LogGroupIdentifier` (`@length` 1..2048, `@pattern ^[\w#+=/:,.@-]*$`),
/// whose expression a clause states unanchored, as the element set of
/// `DescribeLogGroups$logGroupIdentifiers`.
const IDENTIFIER_MEMBER: &str = "logGroupIdentifiers";
fn identifier_member_refusal() -> String {
    format!(
        "1 validation error detected: Value at '{IDENTIFIER_MEMBER}' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must have length less than or equal \
         to 2048, Member must have length greater than or equal to 1, Member must satisfy \
         regular expression pattern: {}]",
        r"[\w#+=/:,.@-]*"
    )
}

/// The service the relayed call was made to, as its SDK client's rendering of an exception names
/// it.
const RELAYED_SERVICE: &str = "CloudWatchLogs";

/// A patch that changes nothing: every case here is about the reference, not the patch.
fn inert_patch() -> Value {
    json!([{ "op": "add", "path": "/Tags", "value": [] }])
}

/// The fixed text between the relayed call's request id and the handler invocation's token: the
/// attempt count of a call that was made once — a refusal of the caller's own input is not
/// retried — and then the handler verdict.
const RELAYED_TAIL: &str = ") (SDK Attempt Count: 1) (HandlerErrorCode: InvalidRequest, RequestToken: ";

/// Check `body` is the handler's verdict carrying `detail`, and answer the request id and request
/// token it reported, so a case can assert they belong to THIS call.
fn relayed_parts(status: u16, body: &Value, case: &str, detail: &str) -> (String, String) {
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body:?}"
    );
    assert!(
        code(body).contains("InvalidRequestException"),
        "case {case:?}: expected InvalidRequestException, got {:?}",
        code(body)
    );
    let stated = message(body);
    let opening = format!(
        "{LOG_GROUP}{WRAPPER_OPENING}{detail} (Service: {RELAYED_SERVICE}, Status Code: \
         {REFUSAL_STATUS}, Request ID: "
    );
    let rest = stated.strip_prefix(&opening).unwrap_or_else(|| {
        panic!("case {case:?}: expected a message opening {opening:?}, got {stated:?}")
    });
    let (request_id, rest) = rest.split_once(RELAYED_TAIL).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the relayed call's attempt count and the handler verdict, \
             got {stated:?}"
        )
    });
    let request_token = rest.strip_suffix(')').unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to close on the failing token, got {stated:?}")
    });
    assert!(
        !request_id.is_empty() && !request_token.is_empty(),
        "case {case:?}: expected the relayed call and the handler invocation to be identified, \
         got {stated:?}"
    );
    // Nothing of the downstream name filter is in it: the member the caller never sent must not
    // be blamed.
    assert!(
        !stated.contains("logGroupNamePrefix"),
        "case {case:?}: expected no member the caller did not send, got {stated:?}"
    );
    (request_id.to_string(), request_token.to_string())
}

#[tokio::test]
async fn an_arn_where_the_name_belongs_is_refused_by_the_member_that_carried_it() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = "orders-v1";
    let identifier = emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    let model = emulator.properties(LOG_GROUP, &identifier).await;
    let arn = model["Arn"].as_str().unwrap_or_default().to_string();
    // The same ARN without the suffix the owning service scopes a group's events with, which is
    // the other spelling that service's own reader answers for the group. The type's schema
    // declares no property for it, so the row builds it from the ARN the model reports.
    let log_group_arn = arn.strip_suffix(":*").unwrap_or_default().to_string();
    assert!(
        arn.starts_with("arn:") && log_group_arn.starts_with("arn:"),
        "the group the rows are about must report its ARN, got {model:?}"
    );
    assert!(
        arn.ends_with(":*") && !log_group_arn.ends_with(":*"),
        "the rows turn on the wildcard the owning service scopes a group's events with, got \
         {arn:?} and {log_group_arn:?}"
    );

    // (case, the reference, what the READ is refused with, what the UPDATE is refused with)
    let rows: Vec<(&str, String, String, String)> = vec![
        (
            "the group's own Arn, scoping its events",
            arn.clone(),
            INVALID_RESOURCE_ARN.to_string(),
            identifier_member_refusal(),
        ),
        (
            "the ARN of a group nothing created, scoped the same way",
            arn.replace(group, "absent-orders-v9"),
            INVALID_RESOURCE_ARN.to_string(),
            identifier_member_refusal(),
        ),
        (
            "the same ARN without that suffix",
            log_group_arn,
            INVALID_RESOURCE_ARN.to_string(),
            INVALID_RESOURCE_ARN.to_string(),
        ),
        (
            "the ARN of another service's resource",
            "arn:aws:sqs:us-east-1:000000000000:orders-v1".to_string(),
            INVALID_RESOURCE_ARN.to_string(),
            INVALID_RESOURCE_ARN.to_string(),
        ),
    ];

    let mut seen: Vec<(String, String)> = Vec::new();
    for (row, reference, read_detail, update_detail) in rows {
        // Both operations that resolve a reference through the owning service answer the refusal
        // inline, each in the words of the member the call IT makes carried the reference on.
        let answers = [
            (
                "GetResource",
                emulator.get(LOG_GROUP, &reference).await,
                read_detail,
            ),
            (
                "UpdateResource",
                emulator
                    .update(LOG_GROUP, &reference, &inert_patch(), None)
                    .await,
                update_detail,
            ),
        ];
        for (operation, (status, body), detail) in answers {
            let case = format!("{row} ({operation})");
            let parts = relayed_parts(status, &body, &case, &detail);
            // The request id belongs to the relayed CALL and the token to the handler
            // invocation this refusal reports, so no two refusals report either.
            assert!(
                !seen.contains(&parts),
                "case {case:?}: expected each refusal its own relayed call and invocation, got \
                 {parts:?} twice"
            );
            seen.push(parts);
        }
    }

    // The controls: the NAME still reads the group it names, and a reference that is no ARN but
    // outside the owning service's own class keeps that call's own refusal, which names the
    // member the read submitted it on.
    let reported = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        reported["LogGroupName"].as_str(),
        Some(group),
        "case \"the group's name\": expected the read to report the group, got {reported:?}"
    );
    for (operation, (status, body)) in [
        ("GetResource", emulator.get(LOG_GROUP, "orders v1").await),
        (
            "UpdateResource",
            emulator
                .update(LOG_GROUP, "orders v1", &inert_patch(), None)
                .await,
        ),
    ] {
        let case = format!("a name outside the class ({operation})");
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body:?}"
        );
        let stated = message(&body);
        assert!(
            stated.contains("logGroupNamePrefix")
                && !stated.contains(INVALID_RESOURCE_ARN)
                && !stated.contains(IDENTIFIER_MEMBER),
            "case {case:?}: expected the refusal of the call the handler made, got {stated:?}"
        );
    }
}
