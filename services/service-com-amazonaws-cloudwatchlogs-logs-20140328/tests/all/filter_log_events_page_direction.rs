// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DIRECTION a `FilterLogEvents` continuation walks in.
//!
//! The rule under test: a `nextToken` is a position in ONE walk over the events a search
//! selected — "You can return these additional log events by providing the nextToken in a
//! subsequent FilterLogEvents operation" — so the follow-up call is accepted and keeps the
//! direction of the page that minted the token, whatever `startFromHead` that follow-up
//! carries. A search that mints a token takes its direction from `startFromHead`, which
//! documents "If the value is true, the earliest log events are returned first. If the value
//! is false, the latest log events are returned first. The default value is true."
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a
//! response a handler does not actually compute cannot pass.
//!
//! The table spans what the rule generalises over: the direction the first page took, and
//! what the follow-up says about the direction (nothing, the same value, the other one).

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, Logs};

/// The operation under test.
const OP: &str = "FilterLogEvents";

/// The log group and stream the searches below read.
const GROUP: &str = "/aws/filter-log-events/direction";
const STREAM: &str = "direction-one";

/// How many events one page carries, so a search over the stored events always mints a token.
const PAGE: i64 = 2;

/// The messages the stream holds, in the order they are ingested — which, every timestamp
/// being distinct and rising, is also their chronological order.
const MESSAGES: [&str; 5] = ["one", "two", "three", "four", "five"];

/// The messages one page carries.
fn messages_of(case: &str, page: &Value) -> Vec<String> {
    page["events"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: {OP} reports an events list, got {page}"))
        .iter()
        .map(|event| {
            event["message"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: an event carries a message, got {event}"))
                .to_string()
        })
        .collect()
}

/// One group holding [`MESSAGES`], one event per millisecond from the suite's base instant.
async fn given_events(logs: &Logs) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    let at = base_ms();
    let events: Vec<(i64, &str)> = MESSAGES
        .iter()
        .enumerate()
        .map(|(index, message)| {
            (
                at + i64::try_from(index).expect("five offsets fit in an i64"),
                *message,
            )
        })
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;
}

/// One row of the direction table: the case, the `startFromHead` the first page names, what
/// the follow-up pages name, and the order the walk must report.
type DirectionRow = (&'static str, Option<bool>, Option<bool>, Vec<String>);

/// A continuation keeps the direction of the page that minted its token, and walks the
/// selected events once each in that direction — whatever the follow-up says about the
/// direction itself.
#[tokio::test]
async fn a_continuation_keeps_the_direction_of_its_first_page() {
    let logs = Logs::new();
    given_events(&logs).await;

    let oldest_first: Vec<String> = MESSAGES.iter().map(|m| (*m).to_string()).collect();
    let newest_first: Vec<String> = oldest_first.iter().rev().cloned().collect();

    // Each row: the case, the `startFromHead` the FIRST page names, what the follow-up pages
    // name, and the order the walk must report.
    let rows: Vec<DirectionRow> = vec![
        (
            "head-first-then-silent",
            Some(true),
            None,
            oldest_first.clone(),
        ),
        (
            "head-first-then-the-same",
            Some(true),
            Some(true),
            oldest_first.clone(),
        ),
        (
            // The follow-up asks for the other direction; the token's own direction is what
            // the walk keeps, and the call is answered rather than refused.
            "head-first-then-the-other-direction",
            Some(true),
            Some(false),
            oldest_first.clone(),
        ),
        (
            "tail-first-then-silent",
            Some(false),
            None,
            newest_first.clone(),
        ),
        (
            "tail-first-then-the-same",
            Some(false),
            Some(false),
            newest_first.clone(),
        ),
        (
            "tail-first-then-the-other-direction",
            Some(false),
            Some(true),
            newest_first.clone(),
        ),
        (
            // "The default value is true", so a first page naming no direction walks oldest
            // first and its continuations keep that.
            "defaulted-then-silent",
            None,
            None,
            oldest_first.clone(),
        ),
        (
            "defaulted-then-the-other-direction",
            None,
            Some(false),
            oldest_first.clone(),
        ),
    ];

    for (case, first_direction, follow_up_direction, expected) in rows {
        let mut body = json!({"logGroupName": GROUP, "limit": PAGE});
        if let Some(direction) = first_direction {
            body["startFromHead"] = json!(direction);
        }
        let mut walked: Vec<String> = Vec::new();
        let mut page = logs.ok(OP, &body).await;
        loop {
            walked.extend(messages_of(case, &page));
            let Some(token) = page["nextToken"].as_str().map(str::to_string) else {
                break;
            };
            assert!(
                walked.len() <= MESSAGES.len(),
                "case {case}: pagination must end, walked {walked:?}"
            );
            let mut follow_up = json!({
                "logGroupName": GROUP,
                "limit": PAGE,
                "nextToken": token,
            });
            if let Some(direction) = follow_up_direction {
                follow_up["startFromHead"] = json!(direction);
            }
            page = logs.ok(OP, &follow_up).await;
        }
        assert_eq!(
            walked, expected,
            "case {case}: expected the walk to keep its first page's direction, got {walked:?}"
        );
    }
}

/// A token this operation never minted is still refused: what the rule above accepts is the
/// token a page of the SAME search handed back, not any opaque string.
#[tokio::test]
async fn a_token_this_search_never_minted_is_refused() {
    const INVALID_NEXT_TOKEN: &str = "The specified nextToken is invalid.";

    let logs = Logs::new();
    given_events(&logs).await;

    for token in ["not-a-token", "6e6f742d612d746f6b656e"] {
        let (code, message) = logs
            .refusal(
                OP,
                &json!({"logGroupName": GROUP, "limit": PAGE, "nextToken": token}),
            )
            .await;
        assert_eq!(
            code, "InvalidParameterException",
            "case {token}: a token this operation never minted is an invalid parameter, got \
             {code}: {message}"
        );
        assert_eq!(
            message, INVALID_NEXT_TOKEN,
            "case {token}: expected the invalid-token sentence, got {message}"
        );
    }
}
