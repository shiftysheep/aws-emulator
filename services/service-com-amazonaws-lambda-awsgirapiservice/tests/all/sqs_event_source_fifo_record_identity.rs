// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY a FIFO queue admitted a message under, as the `aws:sqs` record an event source
//! mapping hands its function reports it — asserted through the function's own run: the handler
//! of a real deployment package forwards every record it is given to a second queue, so what
//! this suite reads back is a record that really reached a running handler.
//!
//! RULE: every message of a FIFO source is held under a deduplication id — the one its send
//! supplied, or, when the send supplied none and the queue deduplicates on content, the
//! lowercase hex SHA-256 of the message body ("Amazon SQS uses a SHA-256 hash to generate the
//! MessageDeduplicationId using the body of the message (but not the attributes of the
//! message)") — and that id "is available to the consumer of the message", which in a record
//! Lambda hands a function is the `MessageDeduplicationId` entry of the record's `attributes`
//! map, beside the `MessageGroupId` the send named and the `SequenceNumber` the queue assigned
//! (`smithy_query(query = "doc", shape = "SendMessageRequest",
//! member = "MessageDeduplicationId")`). All three "appl[y] only to FIFO queues", so the record
//! of a standard queue's message carries none of them.
//!
//! The rows differ along what the rule generalises over: where the id comes FROM (derived from
//! the body, or supplied by the producer), what the body it is derived from holds (plain text,
//! text that is not ASCII, one character, a JSON document), the length of a supplied id (a
//! producer's own token and one at the published 128-character bound), whether the source queue
//! deduplicates on content at all, which group the message belongs to, and whether the source is
//! a FIFO queue in the first place.
//!
//! The harness — the router with Lambda and Amazon SQS on one engine, the queue fixture and the
//! function whose package runs — is the shared one in `event_source_mappings.rs`, so this suite
//! drives the same wire as every other over this surface. The poll passes of its mappings are
//! the suite's own (`DrivenPolling`): each pass answers once the batches it took have been handed
//! to the function, so what is read afterwards turns on the passes rather than on how fast the
//! host ran.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    call_sqs, create_queue, create_running_function, driven_router_with_queues, forwarded_so_far,
    given_enabled_mapping, router_with_queues, send_identified_message, RECORD_FORWARDING_HANDLER,
    SINK_VARIABLE,
};

/// The `VisibilityTimeout` each source queue hides a delivered batch for, and the `Timeout` of
/// the function they map onto: a queue only maps onto a function it outlasts, so the two are the
/// same span.
const ATTEMPT_SECONDS: i64 = 10;

/// The longest id a send may carry: "The maximum length of MessageDeduplicationId is 128
/// characters" (`SendMessageRequest$MessageDeduplicationId`), so a value of that length is one a
/// producer may really supply.
const MAX_TOKEN_LENGTH: usize = 128;

/// The three `attributes` entries that "appl[y] only to FIFO queues": the group the send named,
/// the id the queue deduplicated the message under, and the number it sequenced it with.
const GROUP_ID: &str = "MessageGroupId";
/// See [`GROUP_ID`].
const DEDUPLICATION_ID: &str = "MessageDeduplicationId";
/// See [`GROUP_ID`].
const SEQUENCE_NUMBER: &str = "SequenceNumber";

/// How many passes of its mappings this suite makes before it reads what they delivered.
///
/// The passes are the suite's OWN (`DrivenPolling`), so nothing here waits on wall clock: one
/// pass answers once every batch it took has been handed to the function. A FIFO group hands its
/// next message over only once the one before it has been deleted, so a group of N messages takes
/// up to N passes; this is a ceiling over the longest group below, and the loop stops as soon as
/// every record has arrived.
const PASSES: usize = 12;

/// How Amazon SQS words the refusal of a FIFO send that names no deduplication id on a queue
/// deriving none, from the member's own documentation: "If you don't provide a
/// MessageDeduplicationId and the queue doesn't have ContentBasedDeduplication set, the action
/// fails with an error."
const NO_TOKEN_REFUSAL: &str = "The queue should either have ContentBasedDeduplication enabled \
                               or MessageDeduplicationId provided explicitly";

/// Which source a row's message is sent to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The FIFO queue created with `ContentBasedDeduplication` enabled, which derives the id of
    /// a send that supplies none.
    DerivesFromContent,
    /// The FIFO queue created without it, where "if you don't provide a MessageDeduplicationId
    /// and the queue doesn't have ContentBasedDeduplication set, the action fails with an error"
    /// — so every send of this queue carries its producer's own token.
    TakesTheSendersToken,
    /// A standard queue, which holds no group, no deduplication id and no sequence number.
    Standard,
}

/// One row: the message one send puts on one of the sources above.
struct Row {
    case: &'static str,
    source: Source,
    /// The body the send carries, which is also the key a forwarded record is matched to its row
    /// by — so a record is read against the row whose message it is about rather than against
    /// whichever arrived first.
    body: String,
    /// The `MessageGroupId` the send names, which a FIFO send must carry.
    group: Option<&'static str>,
    /// The `MessageDeduplicationId` the send supplies, where it supplies one.
    supplied: Option<String>,
}

impl Row {
    /// The id the queue must hold this message under, and so the one its record must report: the
    /// supplied token verbatim, or the hex SHA-256 digest of the body's bytes.
    fn deduplication_id(&self) -> Option<String> {
        match (self.source, &self.supplied) {
            (Source::Standard, _) => None,
            (_, Some(token)) => Some(token.clone()),
            (_, None) => Some(hex::encode(Sha256::digest(self.body.as_bytes()))),
        }
    }
}

/// The catalog of sends.
fn rows() -> Vec<Row> {
    let row = |case: &'static str,
               source: Source,
               body: &str,
               group: Option<&'static str>,
               supplied: Option<String>| Row {
        case,
        source,
        body: body.to_string(),
        group,
        supplied,
    };
    vec![
        row(
            "a plain body on a queue that derives the id from it",
            Source::DerivesFromContent,
            "fifo record for a plain body",
            Some("orders"),
            None,
        ),
        row(
            "a body that is not ASCII, so the digest covers its UTF-8 bytes",
            Source::DerivesFromContent,
            "fifo record for a café ⚑ münchen body",
            Some("orders"),
            None,
        ),
        row(
            "a body of one character",
            Source::DerivesFromContent,
            "x",
            Some("shipments"),
            None,
        ),
        row(
            "a body that is a JSON document",
            Source::DerivesFromContent,
            r#"{"order":"a-1","units":3}"#,
            Some("shipments"),
            None,
        ),
        row(
            "a deduplication id supplied on the queue that would derive one",
            Source::DerivesFromContent,
            "fifo record for an explicit token",
            Some("orders"),
            Some("producer-token-7".to_string()),
        ),
        row(
            "the producer's own token on a queue that derives none",
            Source::TakesTheSendersToken,
            "fifo record for a sender token",
            Some("orders"),
            Some("order-intake-9".to_string()),
        ),
        row(
            "a supplied deduplication id at the published bound",
            Source::TakesTheSendersToken,
            "fifo record at the token bound",
            Some("bulk"),
            Some("d".repeat(MAX_TOKEN_LENGTH)),
        ),
        row(
            "a standard queue's message, which carries none of the three",
            Source::Standard,
            "standard record for a plain body",
            None,
            None,
        ),
    ]
}

/// One `attributes` entry of a record, where the record carries it.
fn attribute(record: &Value, name: &str) -> Option<String> {
    record["attributes"][name].as_str().map(str::to_string)
}

#[tokio::test]
async fn a_fifo_record_reports_the_identity_its_queue_admitted_the_message_under() {
    // This suite RUNS handlers, so it takes the target's one invocation stream for as long as
    // it does: the process serves a bounded number of runs at once, and three mappings polling
    // at once would otherwise starve every other suite's invocations.
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "two FIFO sources and a standard one mapped onto one function";
    // The poll passes of this store are this suite's own to make, so what it reads below is the
    // state the passes it made left behind rather than whatever a background loop had got to by
    // an instant of this suite's choosing.
    let (router, mut driven) = driven_router_with_queues();
    let rows = rows();

    let (sink_url, _) = create_queue(&router, case, "esm-fifo-identity-sink", &json!({})).await;
    // A FIFO queue is created as one ("If you create a FIFO queue, your queue name must end
    // with the .fifo suffix"), one of the two deduplicating on content
    // ("ContentBasedDeduplication — enables content-based deduplication").
    let (content_url, content_arn) = create_queue(
        &router,
        case,
        "esm-fifo-identity-content.fifo",
        &json!({
            "FifoQueue": "true",
            "ContentBasedDeduplication": "true",
            "VisibilityTimeout": ATTEMPT_SECONDS.to_string(),
        }),
    )
    .await;
    let (token_url, token_arn) = create_queue(
        &router,
        case,
        "esm-fifo-identity-token.fifo",
        &json!({
            "FifoQueue": "true",
            "VisibilityTimeout": ATTEMPT_SECONDS.to_string(),
        }),
    )
    .await;
    let (standard_url, standard_arn) = create_queue(
        &router,
        case,
        "esm-fifo-identity-standard",
        &json!({ "VisibilityTimeout": ATTEMPT_SECONDS.to_string() }),
    )
    .await;
    create_running_function(
        &router,
        case,
        "esm-fifo-identity-fn",
        RECORD_FORWARDING_HANDLER,
        ATTEMPT_SECONDS,
        &json!({ SINK_VARIABLE: sink_url }),
    )
    .await;
    for source in [&content_arn, &token_arn, &standard_arn] {
        given_enabled_mapping(
            &router,
            case,
            &json!({
                "FunctionName": "esm-fifo-identity-fn",
                "EventSourceArn": source,
                "BatchSize": 10,
                "Enabled": true,
            }),
        )
        .await;
    }

    let url_of = |source: Source| match source {
        Source::DerivesFromContent => content_url.clone(),
        Source::TakesTheSendersToken => token_url.clone(),
        Source::Standard => standard_url.clone(),
    };
    for row in &rows {
        send_identified_message(
            &router,
            row.case,
            &url_of(row.source),
            &row.body,
            row.group,
            row.supplied.as_deref(),
        )
        .await;
    }

    // One pass per batch, each awaited: by the time a pass answers, every batch it took has been
    // handed to the function and the handler's own forwarding send has landed, so the sink is
    // read right after it rather than watched for.
    let mut records: BTreeMap<String, Value> = BTreeMap::new();
    for _ in 0..PASSES {
        driven.poll_once().await;
        records.extend(forwarded_so_far(&router, &sink_url).await);
        if rows.iter().all(|row| records.contains_key(&row.body)) {
            break;
        }
    }
    assert_eq!(
        records.len(),
        rows.len(),
        "case {case:?}: every message sent must reach the handler as a record, got {} of {} \
         ({:?})",
        records.len(),
        rows.len(),
        records.keys().collect::<Vec<_>>()
    );

    for row in &rows {
        let case = row.case;
        let record = records
            .get(&row.body)
            .unwrap_or_else(|| panic!("case {case:?}: no record for the body {:?}", row.body));

        let expected = row.deduplication_id();
        assert_eq!(
            attribute(record, DEDUPLICATION_ID),
            expected,
            "case {case:?}: expected the record to report {DEDUPLICATION_ID} \
             {expected:?}, got {record}"
        );
        assert_eq!(
            attribute(record, GROUP_ID),
            row.group.map(str::to_string),
            "case {case:?}: expected the record to report the group the send named, got {record}"
        );
        let sequence_number = attribute(record, SEQUENCE_NUMBER);
        if row.source == Source::Standard {
            assert!(
                sequence_number.is_none(),
                "case {case:?}: a standard queue sequences nothing, got {record}"
            );
            continue;
        }
        assert!(
            sequence_number
                .as_ref()
                .is_some_and(|number| !number.is_empty()
                    && number.bytes().all(|byte| byte.is_ascii_digit())),
            "case {case:?}: expected the record to report the number the queue sequenced the \
             message with, got {sequence_number:?} in {record}"
        );
    }

    // A derived id is the digest OF the body: it is 64 lowercase hex characters, and two
    // different bodies are deduplicated under different ids — the property a consumer keying
    // idempotency off the entry depends on.
    let derived: Vec<String> = rows
        .iter()
        .filter(|row| row.source != Source::Standard && row.supplied.is_none())
        .filter_map(|row| attribute(records.get(&row.body)?, DEDUPLICATION_ID))
        .collect();
    for id in &derived {
        assert!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "case {case:?}: expected a derived id to be a lowercase hex SHA-256 digest, got {id:?}"
        );
    }
    let distinct: std::collections::BTreeSet<&String> = derived.iter().collect();
    assert_eq!(
        distinct.len(),
        derived.len(),
        "case {case:?}: bodies that differ must be deduplicated under different ids, got \
         {derived:?}"
    );
}

/// The other half of the same rule, which needs no mapping and no run: where NEITHER half can
/// name an id — a FIFO send carrying no `MessageDeduplicationId` to a queue that derives none —
/// there is no message to deliver at all, because "if you don't provide a
/// MessageDeduplicationId and the queue doesn't have ContentBasedDeduplication set, the action
/// fails with an error" (`SendMessageRequest$MessageDeduplicationId`). So every message a
/// consumer is ever handed from a FIFO queue carries one of the two.
#[tokio::test]
async fn a_fifo_send_naming_no_token_to_a_queue_that_derives_none_is_refused() {
    let case = "a FIFO queue that neither derives a deduplication id nor was given one";
    let router: MultiServiceRouter = router_with_queues();
    let (url, _) = create_queue(
        &router,
        case,
        "esm-fifo-identity-refusal.fifo",
        &json!({ "FifoQueue": "true" }),
    )
    .await;

    let (status, refused) = call_sqs(
        &router,
        "SendMessage",
        &json!({
            "QueueUrl": url,
            "MessageBody": "a body no token covers",
            GROUP_ID: "orders",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the send to be refused, got {status} {refused}"
    );
    assert_eq!(
        refused["message"].as_str().or_else(|| refused["Message"].as_str()),
        Some(NO_TOKEN_REFUSAL),
        "case {case:?}: expected the refusal to say the queue names neither, got {refused}"
    );

    // And the same send WITH a token is accepted by that queue, so what the refusal turns on is
    // the missing member rather than anything else about the queue.
    let (status, sent) = call_sqs(
        &router,
        "SendMessage",
        &json!({
            "QueueUrl": url,
            "MessageBody": "a body a token covers",
            GROUP_ID: "orders",
            DEDUPLICATION_ID: "order-intake-1",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a send carrying a token to be accepted, got {status} {sent}"
    );
}
