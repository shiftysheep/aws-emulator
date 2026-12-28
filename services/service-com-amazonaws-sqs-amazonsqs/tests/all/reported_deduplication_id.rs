// SPDX-License-Identifier: CC0-1.0

//! What a receive reports under `MessageDeduplicationId`, driven over the wire (`POST /` with
//! `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in [`super::support`].
//!
//! THE RULE: a message is reported under the deduplication id its SEND RESOLVED — the value the
//! producer provided, or, where the producer provided none and the queue has
//! `ContentBasedDeduplication` enabled, the token the queue derives from the body, which is a
//! SHA-256 hash of it ("Amazon SQS uses a SHA-256 hash to generate the MessageDeduplicationId
//! using the body of the message (but not the attributes of the message)",
//! `smithy_query(query="doc", shape="SendMessageRequest", member="MessageDeduplicationId")`),
//! as lower-case hex. Whichever resolved it, that token is the identity the send was admitted
//! under and "is available to the consumer of the message"
//! (`smithy_query(query="doc", shape="ReceiveMessageRequest", member="MessageSystemAttributeNames")`),
//! so a receive that selects the attribute — by name or through `All` — reports it unchanged for
//! as long as the queue holds the message. A message held under no token at all, which is every
//! message of a standard queue, reports none.
//!
//! A dead-letter move ENQUEUES the message in another queue, identity and all, so the token it is
//! held under travels with it; a FIFO dead-letter queue taking in a message held under none
//! records the identity it took the message in under, because no message of a FIFO queue is held
//! without a deduplication id.
//!
//! Why that matters to a client: a consumer proves exactly-once handling of a repeated event with
//! the deduplication id the send collapsed on — a constant-input delivery, a retried publication,
//! a replay — and correlates the envelope it reads with that id, so a message reporting nothing
//! leaves a content-deduplicated send unidentifiable and SDK code indexing the attribute raising
//! instead of reading a value.
//!
//! The rows span what the rule generalises over: whether the producer provided a value, the FORM
//! of the value it provided (a plain token, punctuation, the published maximum length), whether
//! the queue derives tokens from the body, which operation sent the message (`SendMessage` and
//! `SendMessageBatch`), which names the receive selects the attribute under, and whether the
//! message was read from the queue it was sent to or from a dead-letter queue a `RedrivePolicy`
//! moved it to.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    as_map, attribute_count, create_ok, emulator, expected_arn, fifo_attributes, messages, ok,
};

/// The token `ContentBasedDeduplication` derives for a body, re-derived here from the rule the
/// member documents — "Amazon SQS uses a SHA-256 hash to generate the MessageDeduplicationId
/// using the body of the message (but not the attributes of the message)" — rather than from
/// the emulator's own helper, so a row cannot pass because both sides share a mistake.
fn content_token(body: &str) -> String {
    hex::encode(Sha256::digest(body.as_bytes()))
}

/// The attribute under test.
const REPORTED: &str = "MessageDeduplicationId";

/// "The maximum length of MessageDeduplicationId is 128 characters"
/// (`SendMessageRequest$MessageDeduplicationId`), so a value at that bound is one a producer
/// may provide and one a receive must report back whole.
const MAX_TOKEN_LENGTH: usize = 128;

/// How long a row waits for the state the clock and a redrive owe. Far longer than any row's
/// own schedule, so a slow machine cannot fail a row the emulator is still working through.
const DEADLINE: Duration = Duration::from_secs(20);

/// Receive one message from the queue at `url`, selecting the system attributes `selecting`
/// names.
async fn received_message_selecting(
    router: &MultiServiceRouter,
    url: &str,
    selecting: &[&str],
) -> Option<Value> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 1,
            "VisibilityTimeout": 0,
            "MessageSystemAttributeNames": selecting,
        }),
    )
    .await;
    messages(&reply).first().cloned()
}

/// Receive one message from the queue at `url`, asking for every system attribute.
async fn received_message(router: &MultiServiceRouter, url: &str) -> Option<Value> {
    received_message_selecting(router, url, &["All"]).await
}

/// The same, as the `Attributes` map of the message handed over.
async fn received_attributes(
    router: &MultiServiceRouter,
    url: &str,
) -> Option<BTreeMap<String, String>> {
    received_message(router, url)
        .await
        .map(|message| as_map(message.get("Attributes").unwrap_or(&Value::Null)))
}

/// RULE: the value reported is the token the send resolved — the producer's own, or the one the
/// queue derived from the body — and a message held under none reports none.
#[tokio::test]
async fn a_receive_reports_the_deduplication_id_the_send_resolved() {
    let at_the_bound = "d".repeat(MAX_TOKEN_LENGTH);
    // (case, whether the queue is FIFO, whether it derives tokens from the body, the value the
    // producer provides)
    #[derive(Clone)]
    struct Row {
        case: &'static str,
        fifo: bool,
        content_based: bool,
        provided: Option<String>,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "a plain token the producer provided",
            fifo: true,
            content_based: false,
            provided: Some("idempotency-key-1".to_string()),
        },
        Row {
            case: "a token of punctuation the producer provided",
            fifo: true,
            content_based: false,
            provided: Some("!-_.".to_string()),
        },
        Row {
            case: "a token at the published maximum length",
            fifo: true,
            content_based: false,
            provided: Some(at_the_bound.clone()),
        },
        Row {
            case: "a token the producer provided to a content-deduplicating queue",
            fifo: true,
            content_based: true,
            provided: Some("upstream-event-7".to_string()),
        },
        Row {
            case: "a send whose producer provided none, deduplicated by content",
            fifo: true,
            content_based: true,
            provided: None,
        },
        Row {
            case: "a standard queue's message, held under no token at all",
            fifo: false,
            content_based: false,
            provided: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let (name, attributes) = if row.fifo {
            let attributes = if row.content_based {
                fifo_attributes(&[("ContentBasedDeduplication", "true")])
            } else {
                fifo_attributes(&[])
            };
            (format!("reported-token-{index}.fifo"), attributes)
        } else {
            (format!("reported-token-{index}"), json!({}))
        };
        let url = create_ok(&router, &name, &attributes).await;

        let body = format!("body for {}", row.case);
        let mut request = json!({
            "QueueUrl": url,
            "MessageBody": &body,
        });
        if row.fifo {
            request["MessageGroupId"] = json!("group");
        }
        if let Some(provided) = &row.provided {
            request[REPORTED] = json!(provided);
        }
        ok(&router, "SendMessage", request).await;

        // What the send resolved: the producer's own value, the body's digest where a
        // content-deduplicating queue derived one, and nothing where neither applies.
        let derived = content_token(&body);
        let expected: Option<&str> = match (row.provided.as_deref(), row.fifo && row.content_based)
        {
            (Some(provided), _) => Some(provided),
            (None, true) => Some(derived.as_str()),
            (None, false) => None,
        };

        let reported = received_attributes(&router, &url)
            .await
            .unwrap_or_else(|| panic!("case {}: the queue handed no message over", row.case));
        assert_eq!(
            reported.get(REPORTED).map(String::as_str),
            expected,
            "case {}: {REPORTED} must report {expected:?}, got {reported:?}",
            row.case
        );
    }
}

/// RULE: the attribute comes back under every name a request can select it by — on its own, in a
/// subset, and through `All` — and the `Attributes` map is handed over for the attributes the
/// message DOES have, so a request selecting only this one is still answered with a map carrying
/// it.
#[tokio::test]
async fn a_receive_reports_the_derived_token_under_every_selection() {
    let router = emulator();
    let url = create_ok(
        &router,
        "reported-token-selection.fifo",
        &fifo_attributes(&[("ContentBasedDeduplication", "true")]),
    )
    .await;
    let body = "the body the queue derives this message's token from";
    ok(
        &router,
        "SendMessage",
        json!({
            "QueueUrl": &url,
            "MessageBody": body,
            "MessageGroupId": "ledger-7",
        }),
    )
    .await;
    let derived = content_token(body);

    // (case, the names the receive selects)
    let selections: &[(&str, &[&str])] = &[
        ("the attribute on its own", &[REPORTED]),
        (
            "the attribute beside the group it was sent under",
            &[REPORTED, "MessageGroupId"],
        ),
        ("every system attribute", &["All"]),
    ];
    for (case, selecting) in selections.iter().copied() {
        let message = received_message_selecting(&router, &url, selecting)
            .await
            .unwrap_or_else(|| panic!("case {case}: the queue handed no message over"));
        let attributes = message.get("Attributes").unwrap_or_else(|| {
            panic!("case {case}: the message carries no Attributes map at all: {message}")
        });
        let reported = as_map(attributes);
        assert_eq!(
            reported.get(REPORTED).map(String::as_str),
            Some(derived.as_str()),
            "case {case}: {REPORTED} must report the body's digest {derived}, got {reported:?}"
        );
    }
}

/// The same rule through the batch form: each entry is a send of its own, so what that entry
/// resolved is what the message it enqueued reports.
#[tokio::test]
async fn a_batch_entry_reports_the_deduplication_id_the_entry_resolved() {
    let case = "a batch of a provided token beside one deduplicated by content";
    let router = emulator();
    let url = create_ok(
        &router,
        "reported-token-batch.fifo",
        &fifo_attributes(&[("ContentBasedDeduplication", "true")]),
    )
    .await;

    let derived_body = "the entry that provided none";
    ok(
        &router,
        "SendMessageBatch",
        json!({
            "QueueUrl": url,
            "Entries": [
                {
                    "Id": "provided",
                    "MessageBody": "the entry that provided one",
                    "MessageGroupId": "provided",
                    "MessageDeduplicationId": "batch-key-1",
                },
                {
                    "Id": "derived",
                    "MessageBody": derived_body,
                    "MessageGroupId": "derived",
                },
            ],
        }),
    )
    .await;

    // Each group holds one message, and each is read under the token its own entry resolved.
    let mut reported: BTreeMap<String, Option<String>> = BTreeMap::new();
    for _ in 0..2 {
        let Some(attributes) = received_attributes(&router, &url).await else {
            break;
        };
        reported.insert(
            attributes
                .get("MessageGroupId")
                .cloned()
                .unwrap_or_default(),
            attributes.get(REPORTED).cloned(),
        );
    }
    assert_eq!(
        reported.get("provided").cloned().flatten().as_deref(),
        Some("batch-key-1"),
        "case {case}: the entry that provided a token must report it, got {reported:?}"
    );
    assert_eq!(
        reported.get("derived").cloned().flatten().as_deref(),
        Some(content_token(derived_body).as_str()),
        "case {case}: the entry that provided none must report the digest of its own body, got \
         {reported:?}"
    );
}

/// A dead-letter move ENQUEUES the message in the dead-letter queue, identity and all, so the
/// token it is held under travels with it and is what a consumer of that queue reads.
///
/// The rows span how the producer's own send stood: one that provided a token of its own, and
/// one a content-deduplicating queue derived a token for.
#[tokio::test]
async fn a_dead_lettered_message_reports_the_token_it_is_held_under() {
    // (case, whether the queues derive tokens from the body, the token the producer provided)
    let rows: &[(&str, bool, Option<&str>)] = &[
        (
            "a producer that provided a token of its own",
            false,
            Some("poison-key-1"),
        ),
        ("a send deduplicated by content", true, None),
    ];

    for (index, (case, content_based, provided)) in rows.iter().copied().enumerate() {
        let router = emulator();
        let dead_letter_name = format!("reported-token-dlq-{index}.fifo");
        let dead_letter_arn = expected_arn(&dead_letter_name);
        let mut dead_letter_attributes = fifo_attributes(&[]);
        let mut source_attributes = fifo_attributes(&[
            ("VisibilityTimeout", "0"),
            (
                "RedrivePolicy",
                &json!({
                    "deadLetterTargetArn": &dead_letter_arn,
                    "maxReceiveCount": "1",
                })
                .to_string(),
            ),
        ]);
        if content_based {
            dead_letter_attributes["ContentBasedDeduplication"] = json!("true");
            source_attributes["ContentBasedDeduplication"] = json!("true");
        }
        let dead_letter_url = create_ok(&router, &dead_letter_name, &dead_letter_attributes).await;
        let source_url = create_ok(
            &router,
            &format!("reported-token-source-{index}.fifo"),
            &source_attributes,
        )
        .await;

        let body = format!("the poison message for {case}");
        let mut request = json!({
            "QueueUrl": &source_url,
            "MessageBody": &body,
            "MessageGroupId": "group",
        });
        if let Some(provided) = provided {
            request[REPORTED] = json!(provided);
        }
        ok(&router, "SendMessage", request).await;

        // Spend the one delivery the source queue allows, then keep polling until the redrive
        // the next receive owes has moved the message across.
        let deadline = Instant::now() + DEADLINE;
        while attribute_count(&router, &dead_letter_url, "ApproximateNumberOfMessages").await < 1 {
            assert!(
                Instant::now() < deadline,
                "case {case}: expected the message to reach the dead-letter queue within \
                 {DEADLINE:?}"
            );
            received_attributes(&router, &source_url).await;
        }

        let message = received_message(&router, &dead_letter_url)
            .await
            .unwrap_or_else(|| panic!("case {case}: the dead-letter queue handed no message over"));
        let reported = as_map(message.get("Attributes").unwrap_or(&Value::Null));
        let derived = content_token(&body);
        let expected = provided.unwrap_or(derived.as_str());
        assert_eq!(
            reported.get(REPORTED).map(String::as_str),
            Some(expected),
            "case {case}: the dead-lettered message must report {expected:?} — the token the send \
             it was made from was held under — got {reported:?}"
        );
    }
}
