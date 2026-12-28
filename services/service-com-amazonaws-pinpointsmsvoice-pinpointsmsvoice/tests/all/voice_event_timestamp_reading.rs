// SPDX-License-Identifier: CC0-1.0

//! WHEN a published voice-event record says its event happened, and that this is the one reading
//! of an instant this workspace holds rather than a second one this crate keeps.
//!
//! RULE: the `eventTimestamp` a record carries is the event's instant in milliseconds since the
//! Unix epoch, read with the single epoch-millisecond reading this workspace states
//! (`service_common::cloudwatch_logs::epoch_millis`) — the same reading the log event the very
//! same record is ingested as carries, so the two halves of ONE publication can never stamp it
//! differently. That reading drops the sub-millisecond part of an instant, clamps an instant
//! before the epoch to the epoch rather than wrapping, and saturates an instant whose
//! milliseconds no longer fit the signed 64-bit stamp a record carries.
//!
//! The rows span what the rule generalises over: the epoch itself, instants on either side of
//! it, an instant carrying a sub-millisecond part, an instant of the era a send is placed in,
//! and one far enough out that its milliseconds overflow the stamp.
//!
//! The WIRE half drives a real `SendVoiceMessage` — the operation whose records carry this stamp
//! — against a configuration set whose event destination is a CloudWatch Logs log group, which
//! is the ingest path those records travel and the path that stamps them on the other side;
//! what reaches the group itself is a cross-service reading and is pinned in
//! `core/router/tests/all/pinpoint_sms_voice_event_destination_delivery.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::{
    voice_events, SentVoiceMessage, VoiceContentRecord, VoiceTextRecord,
};
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// One instant a send reports, and the stamp a record of it therefore carries.
struct StampRow {
    case: &'static str,
    at: SystemTime,
    expected: i64,
}

/// The instants below, with the stamp each one is read as, stated here rather than computed the
/// way the code under test computes it.
fn stamp_rows() -> Vec<StampRow> {
    let mut rows = vec![
        StampRow {
            case: "the Unix epoch itself",
            at: SystemTime::UNIX_EPOCH,
            expected: 0,
        },
        StampRow {
            case: "an instant a second and a half before the epoch",
            at: SystemTime::UNIX_EPOCH - Duration::from_millis(1_500),
            expected: 0,
        },
        StampRow {
            case: "an instant one nanosecond before the epoch",
            at: SystemTime::UNIX_EPOCH - Duration::from_nanos(1),
            expected: 0,
        },
        StampRow {
            case: "the first whole millisecond after the epoch",
            at: SystemTime::UNIX_EPOCH + Duration::from_millis(1),
            expected: 1,
        },
        StampRow {
            case: "an instant of the era a send is placed in",
            at: SystemTime::UNIX_EPOCH + Duration::from_millis(1_764_285_333_456),
            expected: 1_764_285_333_456,
        },
        StampRow {
            case: "an instant carrying a sub-millisecond part",
            at: SystemTime::UNIX_EPOCH
                + Duration::from_millis(1_764_285_333_456)
                + Duration::from_nanos(999_999),
            expected: 1_764_285_333_456,
        },
    ];
    // Ten quadrillion seconds past the epoch is ten quintillion milliseconds, which is past
    // `i64::MAX`, so the stamp saturates there. Added fallibly because how far past the epoch a
    // `SystemTime` reaches is the platform's own business.
    if let Some(at) = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(10_000_000_000_000_000))
    {
        rows.push(StampRow {
            case: "an instant whose milliseconds overflow the stamp",
            at,
            expected: i64::MAX,
        });
    }
    rows
}

/// A send as the handler records one, reporting `at` as the instant it happened.
fn sent(message_id: &str, at: SystemTime) -> SentVoiceMessage {
    SentVoiceMessage {
        message_id: message_id.to_string(),
        region: REGION.to_string(),
        configuration_set_name: Some("voice-events".to_string()),
        caller_id: None,
        destination_phone_number: Some("+14255550182".to_string()),
        origination_phone_number: Some("+12065550100".to_string()),
        content: VoiceContentRecord {
            call_instructions: None,
            plain_text: Some(VoiceTextRecord {
                text: Some("a call".to_string()),
                language_code: Some("en-US".to_string()),
                voice_id: Some("Matthew".to_string()),
            }),
            ssml: None,
        },
        sent_at: at,
    }
}

/// The `eventTimestamp` the record of `event` carries.
fn stamp_of(case: &str, record: &str) -> i64 {
    let parsed: Value = serde_json::from_str(record)
        .unwrap_or_else(|error| panic!("case {case:?}: every record is JSON, got {error}"));
    parsed["eventTimestamp"].as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: a record stamps its event with a number, got {parsed}")
    })
}

/// RULE: every record of an event stamps it with the instant the event happened, in epoch
/// milliseconds, read with the ONE reading of an instant this workspace states — so a record's
/// stamp and that reading of the same instant are the same value for every instant, the
/// pre-epoch clamp and the overflow saturation included.
#[test]
fn a_record_stamps_its_event_with_the_shared_epoch_millisecond_reading() {
    for row in stamp_rows() {
        let shared = service_common::cloudwatch_logs::epoch_millis(row.at);
        assert_eq!(
            shared, row.expected,
            "case {:?}: the shared reading of this instant is {}, got {shared}",
            row.case, row.expected
        );
        let events = voice_events::call_events(&sent("m-1", row.at));
        assert!(
            !events.is_empty(),
            "case {:?}: an accepted call reports events, got none",
            row.case
        );
        for event in events {
            let actual = stamp_of(row.case, &event.record());
            assert_eq!(
                actual, row.expected,
                "case {:?}: the {} record stamps the event {}, got {actual}",
                row.case, event.event_type, row.expected
            );
        }
    }
}

/// RULE: the stamp is the event's instant and nothing else — reading it back as milliseconds
/// since the epoch names the very instant the event happened, down to the millisecond.
#[test]
fn a_stamp_read_back_as_milliseconds_names_the_instant_it_was_taken_from() {
    for row in stamp_rows() {
        if row.expected == i64::MAX {
            // A saturated stamp names the furthest instant the stamp can carry, not the one it
            // was taken from: there is no instant to read it back to.
            continue;
        }
        let event = voice_events::call_events(&sent("m-2", row.at))
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {:?}: an accepted call reports events", row.case));
        let actual = stamp_of(row.case, &event.record());
        let millis = u64::try_from(actual).unwrap_or_else(|error| {
            panic!("case {:?}: a stamp is never negative, got {actual} ({error})", row.case)
        });
        let read_back = SystemTime::UNIX_EPOCH + Duration::from_millis(millis);
        let expected = SystemTime::UNIX_EPOCH
            + Duration::from_millis(u64::try_from(row.expected).unwrap_or_default());
        assert_eq!(
            read_back, expected,
            "case {:?}: the stamp reads back to the instant it was taken from, got {actual}",
            row.case
        );
    }
}

/// The emulator for the wire half of this suite: only this service, over the one shared engine
/// the suite also grants the entitlement on.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The emulator verifies signatures itself; a service never checks them.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// One request that must be served, as its parsed body.
    async fn ok(&self, case: &str, method: &str, path: &str, body: Option<Value>) -> Value {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://sms-voice.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request must build");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {method} {path}, got {status} with {parsed}"
        );
        parsed
    }

    /// The sends this store recorded, oldest first.
    fn recorded_sends(&self) -> Vec<SentVoiceMessage> {
        self.engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .sent_messages
            .clone()
    }
}

/// RULE over the wire: a send this service accepts stamps every record of the call it placed
/// with the shared epoch-millisecond reading of the instant the send was recorded at — one stamp
/// for the whole call, whatever kind of destination the records travel to.
#[tokio::test]
async fn an_accepted_send_stamps_its_records_with_the_shared_reading_of_its_own_instant() {
    let harness = Harness::new();
    let case = "a set whose destination is a CloudWatch Logs log group";
    let account = engine::emulator_account_id();
    harness
        .ok(
            case,
            "POST",
            "/v1/sms-voice/configuration-sets",
            Some(json!({ "ConfigurationSetName": "voice-events" })),
        )
        .await;
    harness
        .ok(
            case,
            "POST",
            "/v1/sms-voice/configuration-sets/voice-events/event-destinations",
            Some(json!({
                "EventDestinationName": "to-logs",
                "EventDestination": {
                    "Enabled": true,
                    "MatchingEventTypes": ["INITIATED_CALL", "RINGING", "ANSWERED", "COMPLETED_CALL"],
                    "CloudWatchLogsDestination": {
                        "IamRoleArn": format!("arn:aws:iam::{account}:role/voice-events"),
                        "LogGroupArn": format!(
                            "arn:aws:logs:{REGION}:{account}:log-group:/aws/voice-events"
                        ),
                    },
                },
            })),
        )
        .await;
    let answered = harness
        .ok(
            case,
            "POST",
            "/v1/sms-voice/voice/message",
            Some(json!({
                "ConfigurationSetName": "voice-events",
                "DestinationPhoneNumber": "+14255550182",
                "OriginationPhoneNumber": "+12065550100",
                "Content": { "PlainTextMessage": { "Text": "a call" } },
            })),
        )
        .await;
    assert!(
        answered["MessageId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: the send answers a MessageId, got {answered}"
    );

    let recorded = harness.recorded_sends();
    let message = recorded
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the accepted send is recorded, got none"));
    let expected = i64::try_from(
        message
            .sent_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("a send is recorded at an instant after the Unix epoch")
            .as_millis(),
    )
    .expect("the instant a send is recorded at fits the stamp a record carries");
    let events = voice_events::call_events(message);
    assert_eq!(
        events.len(),
        voice_events::COMPLETED_CALL_EVENT_TYPES.len(),
        "case {case:?}: the call reports every event of a call that completes"
    );
    for event in events {
        let actual = stamp_of(case, &event.record());
        assert_eq!(
            actual, expected,
            "case {case:?}: the {} record stamps the send's own instant as {expected}, got \
             {actual}",
            event.event_type
        );
    }
}
