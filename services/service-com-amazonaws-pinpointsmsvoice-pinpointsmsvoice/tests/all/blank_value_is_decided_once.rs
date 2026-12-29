// SPDX-License-Identifier: CC0-1.0

//! Whether a value carries content at all, decided the same way wherever this crate asks.
//!
//! RULE: a value a `NonEmptyString` member carries is usable only when it carries content —
//! whitespace alone is as empty as the empty value — and that form belongs to the SHAPE, so the
//! one predicate decides it on both sides of the store: a request binding such a value is refused
//! as a parameter this service's validation cannot use (`SendVoiceMessage$DestinationPhoneNumber`,
//! `CreateConfigurationSetEventDestination$EventDestinationName` — both target `NonEmptyString`,
//! `smithy_query(query="shape",shape="NonEmptyString",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`),
//! and a stored event destination whose ARN-bearing member carries one names no resource for the
//! publication to hand its records to. The reading side asks that question of its own account:
//! the five ARN-bearing members of the three destination shapes target `String`, which states no
//! form, so a blank value bound to one of them is refused nothing on the way in — it is stored and
//! reported back as sent, and only the publication's target resolution reads it as naming no
//! topic, stream or log group (`crate::destination_arn_members_take_any_string` states that half).
//!
//! The rows span what the rule generalises over: the FORM blankness arrives in (the empty value,
//! a space, a tab, a newline, a carriage return, several kinds of whitespace together, a run of
//! spaces), the form CONTENT arrives in (bare, padded with whitespace, carrying whitespace
//! inside it), and — on the reading side — all three destination kinds, so the decision is the
//! same whichever member of whichever shape carries the value.
//!
//! The suite drives the real `restJson1` router, so the requests here are the bytes an AWS SDK
//! `pinpoint-sms-voice` client sends. The account holds the entitlement this API's
//! resource-scoped actions need, which `legacy_surface_authorization.rs` owns.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::{
    voice_events, EventDestinationRecord,
};
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The Region every request of this suite is signed for, and the one its set lives in.
const REGION: &str = "us-east-1";

/// The configuration set every destination of this suite is attached to.
const SET: &str = "blank-decision-set";

/// The sentence a send carrying a destination number outside the non-empty form earns.
const INVALID_DESTINATION_PHONE_NUMBER: &str =
    "The following parameter is null, empty or invalid: ['destinationPhoneNumber']";

/// The forms a BLANK value arrives in: the empty value, and whitespace alone in each of the
/// shapes whitespace takes.
const BLANK_VALUES: &[(&str, &str)] = &[
    ("the empty value", ""),
    ("one space", " "),
    ("one tab", "\t"),
    ("a newline", "\n"),
    ("a carriage return", "\r"),
    ("several kinds of whitespace", " \t\r\n "),
    ("a run of spaces", "     "),
];

/// The forms a value CARRYING CONTENT arrives in, as a destination phone number.
const CONTENT_NUMBERS: &[(&str, &str)] = &[
    ("a number", "+12065550100"),
    ("a number with padding", "  +12065550111  "),
    ("a number with whitespace inside it", "+1 206 555 0122"),
];

/// The emulator under test, over the one shared engine the suite also reads state from.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite drives unsigned requests; signature verification is the framework's own
        // concern and is covered where it lives.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// One HTTP call: the status and the parsed JSON body (`Value::Null` when empty).
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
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
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// `CreateConfigurationSet` for [`SET`].
    async fn create_set(&self) -> (u16, Value) {
        self.call(
            "POST",
            "/v1/sms-voice/configuration-sets",
            Some(json!({ "ConfigurationSetName": SET })),
        )
        .await
    }

    /// `CreateConfigurationSetEventDestination` filing `definition` under `name`.
    async fn create_destination(&self, name: &str, definition: Value) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/v1/sms-voice/configuration-sets/{SET}/event-destinations"),
            Some(json!({ "EventDestinationName": name, "EventDestination": definition })),
        )
        .await
    }

    /// `SendVoiceMessage` naming `destination` as the number the call goes to.
    async fn send_voice(&self, destination: &str) -> (u16, Value) {
        self.call(
            "POST",
            "/v1/sms-voice/voice/message",
            Some(json!({
                "DestinationPhoneNumber": destination,
                "Content": { "PlainTextMessage": { "Text": "a call" } },
            })),
        )
        .await
    }

    /// The destination stored under `name`, as the publication reads it out of this service's
    /// own state.
    fn stored_destination(&self, case: &str, name: &str) -> EventDestinationRecord {
        let state = self
            .engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>();
        let store = state.lock();
        store
            .region(REGION)
            .configuration_sets
            .get(SET)
            .and_then(|set| set.event_destinations.get(name))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the destination {name:?} must be stored"))
    }

    /// The `DestinationPhoneNumber` of the most recently recorded send.
    fn last_destination_number(&self, case: &str) -> Option<String> {
        let state = self
            .engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>();
        let store = state.lock();
        store
            .sent_messages
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: an accepted send must be recorded"))
            .destination_phone_number
            .clone()
    }

    /// How many sends the store holds.
    fn recorded_count(&self) -> usize {
        self.engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .sent_messages
            .len()
    }
}

/// An event destination definition whose every ARN-bearing member carries `value`, so one row
/// covers all three destination kinds at once. `IamRoleArn` is left out: handing a role is a
/// separate decision (`passed_role_arn_scan.rs`).
fn every_kind_naming(value: &str) -> Value {
    json!({
        "Enabled": true,
        "MatchingEventTypes": ["COMPLETED_CALL"],
        "SnsDestination": { "TopicArn": value },
        "KinesisFirehoseDestination": { "DeliveryStreamArn": value },
        "CloudWatchLogsDestination": { "LogGroupArn": value },
    })
}

/// The three resources a stored destination names, as the publication asks for them: the topic,
/// the delivery stream and the log group, in that order.
pub(crate) fn named_targets(stored: &EventDestinationRecord) -> [Option<String>; 3] {
    [
        stored
            .sns
            .as_ref()
            .and_then(voice_events::topic_named)
            .map(ToString::to_string),
        stored
            .kinesis_firehose
            .as_ref()
            .and_then(voice_events::delivery_stream_named)
            .map(|(_, stream)| stream.to_string()),
        stored
            .cloud_watch_logs
            .as_ref()
            .and_then(voice_events::log_group_named)
            .map(|(_, group)| group.to_string()),
    ]
}

/// RULE: the one predicate for the non-empty form decides blankness on BOTH sides of the store —
/// a request binding a blank value to a `NonEmptyString` member is refused, and a stored event
/// destination whose ARN-bearing member carries one names no resource; a value carrying content
/// is accepted and stored exactly as sent, and is read back as the resource it names.
#[tokio::test]
async fn one_predicate_decides_blankness_on_the_way_in_and_on_the_way_out() {
    let harness = Harness::new();
    let (status, body) = harness.create_set().await;
    assert_eq!(
        status, 200,
        "the suite's configuration set must be created, got {status} {body}"
    );

    // THE WAY IN, blank: every member targeting the non-empty form refuses it.
    for (index, (case, value)) in BLANK_VALUES.iter().enumerate() {
        let (status, body) = harness.send_voice(value).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({value:?}): a blank destination number must be refused, got {status} {body}"
        );
        assert_eq!(
            body.get("__type").and_then(Value::as_str),
            Some("BadRequestException"),
            "case {case:?} ({value:?}): expected the modelled BadRequestException, got {body}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(INVALID_DESTINATION_PHONE_NUMBER),
            "case {case:?} ({value:?}): expected the sentence naming the member, got {body}"
        );

        let (status, body) = harness.create_destination(value, json!({})).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({value:?}): a blank event destination name must be refused too, got \
             {status} {body}"
        );

        // THE WAY OUT, the same blank value: a destination carrying it names nothing.
        let name = format!("blank-{index}");
        let (status, body) = harness
            .create_destination(&name, every_kind_naming(value))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({value:?}): the destination must be stored, got {status} {body}"
        );
        let named = named_targets(&harness.stored_destination(case, &name));
        assert_eq!(
            named,
            [None, None, None],
            "case {case:?} ({value:?}): a blank member names no topic, stream or log group, got \
             {named:?}"
        );
    }
    assert_eq!(
        harness.recorded_count(),
        0,
        "a refused send must record nothing, got {}",
        harness.recorded_count()
    );

    // THE WAY IN, content: accepted and recorded exactly as sent, padding included.
    for (case, value) in CONTENT_NUMBERS {
        let (status, body) = harness.send_voice(value).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({value:?}): a number carrying content must be accepted, got {status} \
             {body}"
        );
        let recorded = harness.last_destination_number(case);
        assert_eq!(
            recorded.as_deref(),
            Some(*value),
            "case {case:?}: the send must record the number exactly as sent, got {recorded:?}"
        );
    }

    // THE WAY OUT, content: the member names the resource, in each form content arrives in. The
    // account the ARNs name is this emulator's own (`engine::emulator_account_id`).
    let account = engine::emulator_account_id();
    for (index, (case, topic, stream, group)) in [
        (
            "bare ARNs",
            format!("arn:aws:sns:{REGION}:{account}:voice-events"),
            format!("arn:aws:firehose:{REGION}:{account}:deliverystream/voice-events"),
            format!("arn:aws:logs:{REGION}:{account}:log-group:/aws/voice-events"),
        ),
        (
            "an ARN padded with whitespace, which is content the member names",
            format!("  arn:aws:sns:{REGION}:{account}:voice-events  "),
            format!("arn:aws:firehose:{REGION}:{account}:deliverystream/voice-events"),
            format!("arn:aws:logs:{REGION}:{account}:log-group:/aws/voice-events"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("content-{index}");
        let definition = json!({
            "Enabled": true,
            "MatchingEventTypes": ["COMPLETED_CALL"],
            "SnsDestination": { "TopicArn": topic },
            "KinesisFirehoseDestination": { "DeliveryStreamArn": stream },
            "CloudWatchLogsDestination": { "LogGroupArn": group },
        });
        let (status, body) = harness.create_destination(&name, definition).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the destination must be stored, got {status} {body}"
        );
        let named = named_targets(&harness.stored_destination(case, &name));
        let expected = [
            Some(topic.clone()),
            Some("voice-events".to_string()),
            Some("/aws/voice-events".to_string()),
        ];
        assert_eq!(
            named, expected,
            "case {case:?}: expected the destination to name {expected:?}, got {named:?}"
        );
    }
}
