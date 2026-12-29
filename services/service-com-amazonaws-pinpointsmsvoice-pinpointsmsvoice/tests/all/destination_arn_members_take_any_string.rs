// SPDX-License-Identifier: CC0-1.0

//! What this service does with the value a request binds to an ARN-bearing member of a nested
//! event-destination shape, on the way IN and on the way OUT.
//!
//! RULE: the five ARN-bearing members of `SnsDestination`, `CloudWatchLogsDestination` and
//! `KinesisFirehoseDestination` target `String`
//! (`smithy_query(query="shape",shape="SnsDestination,CloudWatchLogsDestination,KinesisFirehoseDestination,String",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`),
//! a shape that states no FORM at all — so no blankness, length or pattern predicate is applied
//! to a value bound to one of them on the way in: the create stores it, the update merges it,
//! and `GetConfigurationSetEventDestinations` reports it back EXACTLY as sent, a value carrying
//! no content included. Whether a stored value names a resource is decided on the other side of
//! the store, where the publication resolves a destination's target: there a value carrying no
//! content names no topic, stream or log group, and that is the only place the question is
//! asked.
//!
//! The one value decision the create and the update DO make is about whose role a value names
//! rather than what form it takes — a definition handing this service a role of another account
//! is refused, whichever of the five members carries it — and that decision is
//! `passed_role_arn_scan.rs`'s, so no row here hands one over.
//!
//! The rows span what the rule generalises over: WHICH of the five members carries the value
//! (so all three destination kinds, and both members of each two-member kind), and the FORM of
//! the value (an ARN, an ARN padded with whitespace, a value that is no ARN, the empty value,
//! whitespace alone in several shapes, a value outside ASCII, and a value far longer than any
//! ARN — the shape carries no `@length`), through the create and through the update alike.
//!
//! The suite drives the real `restJson1` router, so the requests here are the bytes an AWS SDK
//! `pinpoint-sms-voice` client sends. The account holds the entitlement this API's
//! resource-scoped actions need, which `legacy_surface_authorization.rs` owns.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::EventDestinationRecord;
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

use super::blank_value_is_decided_once::named_targets;

/// The Region every request of this suite is signed for, and the one its set lives in.
const REGION: &str = "us-east-1";

/// The configuration set every destination of this suite is attached to.
const SET: &str = "arn-member-set";

/// The five ARN-bearing members, as `(case, the destination shape's member of the definition,
/// the member inside it)`.
///
/// Source: the three nested destination shapes' complete member lists
/// (`smithy_query(query="shape",shape="SnsDestination,CloudWatchLogsDestination,KinesisFirehoseDestination",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`),
/// so a member added to one of them is the only thing that can change this table.
const ARN_MEMBERS: &[(&str, &str, &str)] = &[
    ("the Amazon SNS topic member", "SnsDestination", "TopicArn"),
    (
        "the CloudWatch Logs group member",
        "CloudWatchLogsDestination",
        "LogGroupArn",
    ),
    (
        "the CloudWatch Logs role member",
        "CloudWatchLogsDestination",
        "IamRoleArn",
    ),
    (
        "the Firehose stream member",
        "KinesisFirehoseDestination",
        "DeliveryStreamArn",
    ),
    (
        "the Firehose role member",
        "KinesisFirehoseDestination",
        "IamRoleArn",
    ),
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

    /// `UpdateConfigurationSetEventDestination` merging `definition` into `name`.
    async fn update_destination(&self, name: &str, definition: Value) -> (u16, Value) {
        self.call(
            "PUT",
            &format!("/v1/sms-voice/configuration-sets/{SET}/event-destinations/{name}"),
            Some(json!({ "EventDestination": definition })),
        )
        .await
    }

    /// The destination `name` as `GetConfigurationSetEventDestinations` reports it, or
    /// `Value::Null` when the answer does not carry it.
    async fn reported_destination(&self, name: &str) -> Value {
        let (status, body) = self
            .call(
                "GET",
                &format!("/v1/sms-voice/configuration-sets/{SET}/event-destinations"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "the read-back must answer 200, got {status} {body}"
        );
        body.get("EventDestinations")
            .and_then(Value::as_array)
            .and_then(|destinations| {
                destinations
                    .iter()
                    .find(|destination| destination.get("Name") == Some(&json!(name)))
                    .cloned()
            })
            .unwrap_or(Value::Null)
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
}

/// The account this emulator serves, which every ARN below names — so no row hands this
/// service a role another account holds, which is a decision of its own
/// (`passed_role_arn_scan.rs`).
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// The forms the value bound to an ARN-bearing member arrives in: `(case, value)`.
///
/// `String` states no form, so these span the classes a value can fall in rather than the ones
/// one shape admits: an ARN, an ARN with padding, a value that is no ARN, the empty value,
/// whitespace alone in several shapes, a value outside ASCII, and one far longer than an ARN.
fn value_forms() -> Vec<(&'static str, String)> {
    vec![
        (
            "an ARN of this account",
            format!("arn:aws:logs:{REGION}:{}:log-group:/aws/voice-events", account()),
        ),
        (
            "an ARN padded with whitespace",
            format!("  arn:aws:sns:{REGION}:{}:voice-events  ", account()),
        ),
        ("a value that is no ARN at all", "/aws/voice-events".to_string()),
        ("the empty value", String::new()),
        ("one space", " ".to_string()),
        ("one tab", "\t".to_string()),
        ("several kinds of whitespace", " \t\r\n ".to_string()),
        ("a value outside ASCII", "événements-vocaux".to_string()),
        ("a value far longer than any ARN", "v".repeat(512)),
    ]
}

/// RULE: no FORM is required of the value a request binds to one of the five ARN-bearing
/// members — the shape they target states none — so the create is served and
/// `GetConfigurationSetEventDestinations` reports the stored destination with that value
/// exactly as sent, neither trimmed nor dropped.
#[tokio::test]
async fn every_arn_bearing_member_is_stored_and_reported_exactly_as_sent() {
    let harness = Harness::new();
    let (status, body) = harness.create_set().await;
    assert_eq!(
        status, 200,
        "the suite's configuration set must be created, got {status} {body}"
    );

    let value_forms = value_forms();
    for (member_index, (member_case, shape, member)) in ARN_MEMBERS.iter().copied().enumerate() {
        for (value_index, (value_case, value)) in value_forms.iter().enumerate() {
            let case = format!("{member_case} carrying {value_case}");
            let name = format!("created-{member_index}-{value_index}");
            let definition = json!({
                "Enabled": true,
                "MatchingEventTypes": ["COMPLETED_CALL"],
                shape: { member: value.clone() },
            });
            let (status, body) = harness.create_destination(&name, definition).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the create must be served, got {status} {body}"
            );

            let expected = json!({
                "Name": name,
                "Enabled": true,
                "MatchingEventTypes": ["COMPLETED_CALL"],
                shape: { member: value.clone() },
            });
            let reported = harness.reported_destination(&name).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the destination reported as {expected}, got {reported}"
            );
        }
    }
}

/// RULE, on the update path: merging a definition writes the value its member carries exactly
/// as sent too, whatever form that value takes — including over a member that already carried
/// an ARN.
#[tokio::test]
async fn an_update_writes_an_arn_member_exactly_as_sent() {
    let value_forms = value_forms();
    let harness = Harness::new();
    let (status, body) = harness.create_set().await;
    assert_eq!(
        status, 200,
        "the suite's configuration set must be created, got {status} {body}"
    );

    for (member_index, (member_case, shape, member)) in ARN_MEMBERS.iter().copied().enumerate() {
        let name = format!("updated-{member_index}");
        let stored = format!("arn:aws:logs:{REGION}:{}:log-group:/aws/stored", account());
        let (status, body) = harness
            .create_destination(
                &name,
                json!({
                    "Enabled": true,
                    "MatchingEventTypes": ["COMPLETED_CALL"],
                    shape: { member: stored },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {member_case:?}: the destination must be created, got {status} {body}"
        );

        for (value_case, value) in &value_forms {
            let case = format!("{member_case} updated to {value_case}");
            let (status, body) = harness
                .update_destination(&name, json!({ shape: { member: value.clone() } }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the update must be served, got {status} {body}"
            );

            let expected = json!({
                "Name": name,
                "Enabled": true,
                "MatchingEventTypes": ["COMPLETED_CALL"],
                shape: { member: value.clone() },
            });
            let reported = harness.reported_destination(&name).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the destination reported as {expected}, got {reported}"
            );
        }
    }
}

/// RULE: the store is the only side that accepts such a value unexamined — whether it NAMES a
/// resource is decided where the publication resolves the destination's target, so a stored
/// value carrying no content names no topic, stream or log group while one carrying an ARN of
/// the kind that destination publishes into names it.
#[tokio::test]
async fn only_the_publication_decides_whether_a_stored_value_names_a_resource() {
    let harness = Harness::new();
    let (status, body) = harness.create_set().await;
    assert_eq!(
        status, 200,
        "the suite's configuration set must be created, got {status} {body}"
    );

    let topic = format!("arn:aws:sns:{REGION}:{}:voice-events", account());
    let stream = format!(
        "arn:aws:firehose:{REGION}:{}:deliverystream/voice-events",
        account()
    );
    let group = format!("arn:aws:logs:{REGION}:{}:log-group:/aws/voice-events", account());

    // (case, the value each ARN-bearing member carries, what the three kinds then name)
    let rows: Vec<(&str, Value, [Option<String>; 3])> = vec![
        (
            "an ARN of the kind each destination publishes into",
            json!({
                "SnsDestination": { "TopicArn": topic.clone() },
                "KinesisFirehoseDestination": { "DeliveryStreamArn": stream.clone() },
                "CloudWatchLogsDestination": { "LogGroupArn": group.clone() },
            }),
            [
                Some(topic.clone()),
                Some("voice-events".to_string()),
                Some("/aws/voice-events".to_string()),
            ],
        ),
        (
            "the empty value, stored and reported but naming nothing",
            json!({
                "SnsDestination": { "TopicArn": "" },
                "KinesisFirehoseDestination": { "DeliveryStreamArn": "" },
                "CloudWatchLogsDestination": { "LogGroupArn": "" },
            }),
            [None, None, None],
        ),
        (
            "whitespace alone, stored and reported but naming nothing",
            json!({
                "SnsDestination": { "TopicArn": " \t " },
                "KinesisFirehoseDestination": { "DeliveryStreamArn": " \t " },
                "CloudWatchLogsDestination": { "LogGroupArn": " \t " },
            }),
            [None, None, None],
        ),
        (
            "a value that is no ARN, stored and reported but naming no stream or group",
            json!({
                "SnsDestination": { "TopicArn": "voice-events" },
                "KinesisFirehoseDestination": { "DeliveryStreamArn": "voice-events" },
                "CloudWatchLogsDestination": { "LogGroupArn": "voice-events" },
            }),
            [Some("voice-events".to_string()), None, None],
        ),
    ];

    for (index, (case, targets, expected)) in rows.into_iter().enumerate() {
        let name = format!("resolved-{index}");
        let mut definition = json!({ "Enabled": true, "MatchingEventTypes": ["COMPLETED_CALL"] });
        let members = definition
            .as_object_mut()
            .expect("the definition is a JSON object");
        for (member, value) in targets
            .as_object()
            .expect("a row's targets are a JSON object")
        {
            members.insert(member.clone(), value.clone());
        }
        let (status, body) = harness.create_destination(&name, definition.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must be served, got {status} {body}"
        );

        // The stored value is reported back whatever it names.
        let reported = harness.reported_destination(&name).await;
        let mut reported_definition = definition;
        reported_definition
            .as_object_mut()
            .expect("the definition is a JSON object")
            .insert("Name".to_string(), json!(name));
        assert_eq!(
            reported, reported_definition,
            "case {case:?}: expected the destination reported as {reported_definition}, got \
             {reported}"
        );

        // The three resources a stored destination names, as the publication asks for them:
        // the one reading of that, stated by `blank_value_is_decided_once.rs`.
        let named = named_targets(&harness.stored_destination(case, &name));
        assert_eq!(
            named, expected,
            "case {case:?}: expected the destination to name {expected:?}, got {named:?}"
        );
    }
}
