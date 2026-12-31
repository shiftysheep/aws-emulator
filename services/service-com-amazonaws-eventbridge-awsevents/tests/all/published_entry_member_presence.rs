// SPDX-License-Identifier: CC0-1.0

//! When a published event entry PROVIDES each of `Source`, `DetailType` and
//! `Detail`, driven over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target:
//! AWSEvents.<Operation>`) through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: each of the three members targets a plain `String`
//! shape carrying neither a `@length` nor a `@pattern` constraint
//! (`smithy_query(query="shape", shape="PutEventsRequestEntry")`), and the note
//! on each says they are "required for EventBridge to successfully send an event
//! to an event bus" — so a member is PROVIDED when the entry carries text for it
//! and the only text that provides nothing is the EMPTY string. Three readings
//! of that one rule:
//!
//! 1. Text made of whitespace is text: the entry is published, its `source` and
//!    `detail-type` are carried verbatim, and a pattern naming that very
//!    spelling matches it while one naming another spelling does not.
//! 2. The empty string is the absent member, whichever of the three carries it:
//!    the entry fails with `InvalidArgument` and `Parameter <Member> is not
//!    valid. Reason: <Member> is a required argument.`, and an empty `Detail` is
//!    that absence rather than a malformed document.
//! 3. Exactly ONE failure is reported per entry, naming the first member the
//!    entry does not provide in the precedence `Source`, `DetailType`, `Detail`
//!    — the order the entry's own members are declared in — and that absence
//!    outranks every verdict about the content of a member the entry did
//!    provide (a `Detail` that is no JSON object included).
//!
//! The rows differ along which member is absent, how it is absent (omitted or
//! empty), how many members are absent at once, what the members that ARE
//! carried hold, and how much whitespace a blank member carries.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::ComAmazonawsEventbridgeAwseventsState;
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-east-2";

/// The emulator: one router carrying only this service over one shared engine,
/// plus that engine, so a test can read the routing log the handler wrote.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// One `awsJson1_1` call to this service.
async fn call(emulator: &Emulator, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// What a refusal of one absent member states, as the service words it: the
/// fixed frame with the member name taken from the request.
fn required_member(member: &str) -> String {
    format!("Parameter {member} is not valid. Reason: {member} is a required argument.")
}

/// The one published event the routing log holds: its `source`, its
/// `detail-type` and the rules its bus matched.
fn only_published(emulator: &Emulator) -> (Option<String>, Option<String>, Vec<String>) {
    let state = emulator
        .engine
        .state::<ComAmazonawsEventbridgeAwseventsState>();
    let store = state.lock();
    assert_eq!(
        store.delivered.len(),
        1,
        "exactly one event must have been published, got {}",
        store.delivered.len()
    );
    let event = store.delivered.back().expect("one published event");
    (
        event.source.clone(),
        event.detail_type.clone(),
        event.matched_rules.clone(),
    )
}

/// One row of the blank-member table: the case, the `Source` and the
/// `DetailType` the entry carries, and the (source, detail-type) spellings a rule
/// must NOT match it by.
type BlankRow = (
    &'static str,
    &'static str,
    &'static str,
    Vec<(&'static str, &'static str)>,
);

/// READING 1: whitespace is text the entry carries, so the entry is published,
/// carried verbatim, and matched only by a pattern naming that very spelling.
#[tokio::test]
async fn a_blank_member_is_carried_verbatim_and_matched_only_by_its_own_spelling() {
    // (case, the Source, the DetailType, the spellings a pattern must NOT match)
    let rows: Vec<BlankRow> = vec![
        (
            "one space and two spaces",
            " ",
            "  ",
            vec![("", ""), ("  ", " "), (" ", "   ")],
        ),
        (
            "a tab and a newline",
            "\t",
            "\n",
            vec![(" ", " "), ("\t\t", "\n")],
        ),
        (
            "text padded with spaces",
            " com.demo.orders ",
            " Order Placed ",
            vec![("com.demo.orders", "Order Placed")],
        ),
    ];

    for (case, source, detail_type, mismatches) in rows {
        let emulator = emulator();
        // The rule that names the entry's own spelling, and one per spelling it
        // must not be matched by.
        let (status, body) = call(
            &emulator,
            "PutRule",
            &json!({
                "Name": "exact-spelling",
                "EventPattern": json!({ "source": [source], "detail-type": [detail_type] })
                    .to_string(),
            }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: PutRule answered {status} {body}");
        for (index, (other_source, other_detail_type)) in mismatches.iter().enumerate() {
            let (status, body) = call(
                &emulator,
                "PutRule",
                &json!({
                    "Name": format!("other-spelling-{index}"),
                    "EventPattern": json!({
                        "source": [other_source],
                        "detail-type": [other_detail_type],
                    })
                    .to_string(),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: PutRule for spelling {index} answered {status} {body}"
            );
        }

        let (status, body) = call(
            &emulator,
            "PutEvents",
            &json!({
                "Entries": [{
                    "Source": source,
                    "DetailType": detail_type,
                    // Padded on both sides: the document is read whatever
                    // whitespace surrounds it.
                    "Detail": "  {\"amount\": 1}  ",
                }],
            }),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: PutEvents answered {status} {body}");
        assert_eq!(
            body["FailedEntryCount"],
            json!(0),
            "case {case:?}: expected the entry to be published, got {body}"
        );
        assert!(
            body["Entries"][0]
                .get("EventId")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected an EventId, got {body}"
        );

        let (published_source, published_detail_type, matched) = only_published(&emulator);
        assert_eq!(
            published_source.as_deref(),
            Some(source),
            "case {case:?}: expected the source carried verbatim, got {published_source:?}"
        );
        assert_eq!(
            published_detail_type.as_deref(),
            Some(detail_type),
            "case {case:?}: expected the detail-type carried verbatim, got \
             {published_detail_type:?}"
        );
        assert_eq!(
            matched,
            vec!["exact-spelling".to_string()],
            "case {case:?}: only the rule naming this spelling matches, got {matched:?}"
        );
    }
}

/// READINGS 2 and 3: which member one entry's single failure names, over the
/// ways a member can be absent and the precedence between them.
#[tokio::test]
async fn one_failure_names_the_first_member_the_entry_does_not_provide() {
    let emulator = emulator();

    // (case, the entry, the member the one failure must name — None when the
    //  entry provides all three and is published)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "every member carried",
            json!({ "Source": "com.demo.orders", "DetailType": "Order Placed", "Detail": "{}" }),
            None,
        ),
        (
            "an empty Source beside carried members",
            json!({ "Source": "", "DetailType": "Order Placed", "Detail": "{}" }),
            Some("Source"),
        ),
        (
            "an empty DetailType beside carried members",
            json!({ "Source": "com.demo.orders", "DetailType": "", "Detail": "{}" }),
            Some("DetailType"),
        ),
        (
            // The empty string is the absent member and NOT a malformed
            // document, which is the verdict about a `Detail` that was carried.
            "an empty Detail beside carried members",
            json!({ "Source": "com.demo.orders", "DetailType": "Order Placed", "Detail": "" }),
            Some("Detail"),
        ),
        (
            // Carried, so it is read as a document — and it is not one.
            "a blank Detail beside carried members",
            json!({ "Source": "com.demo.orders", "DetailType": "Order Placed", "Detail": "  \t " }),
            Some("MalformedDetail"),
        ),
        (
            "nothing but the bus",
            json!({ "EventBusName": "default" }),
            Some("Source"),
        ),
        (
            "nothing but a Detail",
            json!({ "Detail": "{}" }),
            Some("Source"),
        ),
        (
            "nothing but a DetailType",
            json!({ "DetailType": "Order Placed" }),
            Some("Source"),
        ),
        (
            "nothing but a Source",
            json!({ "Source": "com.demo.orders" }),
            Some("DetailType"),
        ),
        (
            "a Source and a DetailType",
            json!({ "Source": "com.demo.orders", "DetailType": "Order Placed" }),
            Some("Detail"),
        ),
        (
            // Both absent and the carried `Detail` malformed: the absence
            // outranks the document's own verdict.
            "no Source and no DetailType beside a malformed Detail",
            json!({ "Detail": "not json" }),
            Some("Source"),
        ),
        (
            "an empty Source and an empty DetailType",
            json!({ "Source": "", "DetailType": "", "Detail": "{}" }),
            Some("Source"),
        ),
        (
            "a carried Source, an empty DetailType and an empty Detail",
            json!({ "Source": "com.demo.orders", "DetailType": "", "Detail": "" }),
            Some("DetailType"),
        ),
        (
            "an entry carrying only Resources and Time",
            json!({ "Resources": ["arn:aws:s3:::bucket"], "Time": 1_772_618_400_i64 }),
            Some("Source"),
        ),
    ];

    for (case, entry, expected) in rows {
        let (status, body) = call(&emulator, "PutEvents", &json!({ "Entries": [entry] })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a per-entry outcome, got {status} {body}"
        );
        let answered = &body["Entries"][0];
        let (expected_code, expected_message) = match expected {
            None => (None, None),
            Some("MalformedDetail") => (
                Some("MalformedDetail"),
                Some("Detail is malformed.".to_string()),
            ),
            Some(member) => (Some("InvalidArgument"), Some(required_member(member))),
        };
        assert_eq!(
            body["FailedEntryCount"],
            json!(usize::from(expected_code.is_some())),
            "case {case:?}: expected one row {}, got {body}",
            if expected_code.is_some() {
                "failed"
            } else {
                "published"
            }
        );
        assert_eq!(
            answered.get("ErrorCode").and_then(Value::as_str),
            expected_code,
            "case {case:?}: expected ErrorCode {expected_code:?}, got {answered}"
        );
        assert_eq!(
            answered.get("ErrorMessage").and_then(Value::as_str),
            expected_message.as_deref(),
            "case {case:?}: expected {expected_message:?}, got {answered}"
        );
        assert_eq!(
            answered.get("EventId").is_some(),
            expected_code.is_none(),
            "case {case:?}: an EventId is carried exactly by a published row, got {answered}"
        );
    }
}
