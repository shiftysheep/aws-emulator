// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request it refuses, end to end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service mounted on it:
//! a signed request is built, dispatched and the JSON response read back — so what is checked
//! is the emulator's wire behaviour rather than a function's return value. It mounts this
//! service alone, so it lives in this crate rather than in the router's own test target,
//! which links every service crate at once.
//!
//! Two rules are under test, each the one its operations really follow:
//!
//! * a request refused for a value the model does not admit is stated in the words of the
//!   OPERATION that refused it — the channel create names the member alone, the log write
//!   names the member and the API reference, the prefetch-schedule create names the member
//!   path with each list element addressed by its index and the value the member has to carry,
//!   and an operation with no words of its own keeps the sentence this service states for a
//!   refused enum ([`super::refused_enum_value_message`]);
//! * a read of a resource this account does not hold is stated in the words of the RESOURCE
//!   KIND that was addressed, which name the identifier, the account, both or neither.
//!
//! The tables span what each rule generalises over — every enum-valued member of the refusing
//! operation's input, at the depths the input nests one, and every resource kind a read
//! addresses by its own identifier — rather than the one member and the one resource the
//! recordings happen to carry.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region this suite signs for, so the request routes to this service.
const REGION: &str = "us-east-1";

/// The signature a request of this suite carries. It is never verified here (this router
/// runs with request authentication off); the `Authorization` header's CREDENTIAL SCOPE is
/// what routes the request to this service.
const SIGNATURE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The refusal class a value the model does not admit travels under: the one client-input
/// error this service's model declares, at its modelled `@httpError`.
const BAD_REQUEST_STATUS: u16 = 400;

/// The status a read of a resource this account does not hold answers
/// (`crate::scaffolded::Scaffolded::not_found`).
const NOT_FOUND_STATUS: u16 = 404;

/// An instant far enough ahead that no consumption window this suite states is in the past,
/// in the epoch seconds the model's timestamps are read as. Nothing asserts on it.
const FUTURE_EPOCH_SECONDS: i64 = 1_900_000_000;

/// One dispatched request's answer.
struct Reply {
    status: u16,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    body: Value,
}

impl Reply {
    /// The refusal's text, under the lowercase `message` key every refusal this crate words
    /// itself travels under (`crate::scaffolded::ERROR_MESSAGE_WIRE_KEY`).
    fn message(&self) -> String {
        self.body
            .pointer("/message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: the MediaTailor service mounted on the real router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        Self { router }
    }

    async fn request(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let payload = match body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("api.mediatailor.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/mediatailor/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature={SIGNATURE}"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    async fn get(&self, uri: &str) -> Reply {
        self.request("GET", uri, None).await
    }
}

/// A channel create whose required members are all valid, so a row that refuses one member
/// refuses that one alone: `Outputs` carries the two members an output requires.
fn channel_body(playback_mode: &str) -> Value {
    json!({
        "PlaybackMode": playback_mode,
        "Outputs": [{ "ManifestName": "index", "SourceGroup": "default" }],
    })
}

/// Every enum-valued member of the channel create's input is refused by naming THAT MEMBER and
/// nothing else — no path, no submitted value, no accepted set.
///
/// The rows are the enum members of `CreateChannelRequest`'s closure
/// (`smithy_query(query="closure",operation="CreateChannel")`): the required `PlaybackMode`,
/// the optional `Tier`, and the `AdMarkupType` elements of an output's HLS playlist settings.
#[tokio::test]
async fn a_channel_create_states_a_refused_enum_as_the_member_alone() {
    // (case, the channel name, the body, the member the sentence names, the value sent)
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "PlaybackMode, a required top-level member",
            "playback-mode",
            channel_body("SHUFFLE"),
            "PlaybackMode",
            "SHUFFLE",
        ),
        (
            "PlaybackMode, lower-cased rather than unknown",
            "playback-mode-case",
            channel_body("loop"),
            "PlaybackMode",
            "loop",
        ),
        (
            "Tier, an optional top-level member beside a valid PlaybackMode",
            "tier",
            json!({
                "PlaybackMode": "LOOP",
                "Tier": "PREMIUM",
                "Outputs": [{ "ManifestName": "index", "SourceGroup": "default" }],
            }),
            "Tier",
            "PREMIUM",
        ),
        (
            "AdMarkupType, an element of a list two structures down",
            "ad-markup-type",
            json!({
                "PlaybackMode": "LINEAR",
                "Outputs": [{
                    "ManifestName": "index",
                    "SourceGroup": "default",
                    "HlsPlaylistSettings": { "AdMarkupType": ["DATERANGE", "SCTE35"] },
                }],
            }),
            "AdMarkupType",
            "SCTE35",
        ),
    ];

    let emulator = Emulator::new();
    for (case, name, body, member, submitted) in rows {
        let reply = emulator
            .request("POST", &format!("/channel/{name}"), Some(body))
            .await;
        let expected = format!("Value for {member} is not valid.");
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected {BAD_REQUEST_STATUS}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
        assert!(
            !reply.message().contains(submitted),
            "case {case:?}: the submitted value is not echoed, got {:?}",
            reply.message()
        );
    }
}

/// A channel whose enum members are all within their sets is created, so the sentence above
/// is stated for a refused value and never for an accepted one.
#[tokio::test]
async fn a_channel_whose_enums_are_accepted_is_created() {
    let emulator = Emulator::new();
    let created = emulator
        .request(
            "POST",
            "/channel/accepted",
            Some(json!({
                "PlaybackMode": "LOOP",
                "Tier": "STANDARD",
                "Outputs": [{
                    "ManifestName": "index",
                    "SourceGroup": "default",
                    "HlsPlaylistSettings": { "AdMarkupType": ["DATERANGE", "SCTE35_ENHANCED"] },
                }],
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected the create accepted, got {} with body {}",
        created.status, created.body
    );
    let described = emulator.get("/channel/accepted").await;
    assert_eq!(
        described.body.pointer("/PlaybackMode").and_then(Value::as_str),
        Some("LOOP"),
        "expected the stored playback mode read back, got body {}",
        described.body
    );
}

/// Every enum-valued member of the log write's input is refused by naming the LIST member that
/// holds the value and pointing the caller at the API reference — never by listing the set.
///
/// The rows are the enum members of this operation's closure
/// (`smithy_query(query="closure",operation="ConfigureLogsForPlaybackConfiguration")`), each
/// of them an element of a list.
#[tokio::test]
async fn a_log_write_states_a_refused_enum_as_the_member_and_the_reference() {
    // (case, the body, the member the sentence names, the value sent)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "an ADS-interaction opt-in event type, after a valid element",
            json!({
                "PlaybackConfigurationName": "logs",
                "PercentEnabled": 10,
                "AdsInteractionLog": {
                    "PublishOptInEventTypes": ["RAW_ADS_REQUEST", "RAW_TRACKING_EVENT"],
                },
            }),
            "PublishOptInEventTypes",
            "RAW_TRACKING_EVENT",
        ),
        (
            "an ADS-interaction excluded event type",
            json!({
                "PlaybackConfigurationName": "logs",
                "PercentEnabled": 10,
                "AdsInteractionLog": { "ExcludeEventTypes": ["BEACON_SKIPPED"] },
            }),
            "ExcludeEventTypes",
            "BEACON_SKIPPED",
        ),
        (
            "a manifest-service opt-in event type",
            json!({
                "PlaybackConfigurationName": "logs",
                "PercentEnabled": 10,
                "ManifestServiceInteractionLog": {
                    "PublishOptInEventTypes": ["PRE_SESSION_INIT_SUMMARY"],
                },
            }),
            "PublishOptInEventTypes",
            "PRE_SESSION_INIT_SUMMARY",
        ),
        (
            "a manifest-service excluded event type",
            json!({
                "PlaybackConfigurationName": "logs",
                "PercentEnabled": 10,
                "ManifestServiceInteractionLog": { "ExcludeEventTypes": ["MANIFEST_WARNING"] },
            }),
            "ExcludeEventTypes",
            "MANIFEST_WARNING",
        ),
        (
            "a logging strategy, a top-level list",
            json!({
                "PlaybackConfigurationName": "logs",
                "PercentEnabled": 10,
                "EnabledLoggingStrategies": ["CLOUDWATCH"],
            }),
            "EnabledLoggingStrategies",
            "CLOUDWATCH",
        ),
    ];

    let emulator = Emulator::new();
    for (case, body, member, submitted) in rows {
        let reply = emulator
            .request("PUT", "/configureLogs/playbackConfiguration", Some(body))
            .await;
        let expected = format!(
            "You are using an invalid value for {member} More information on valid values can \
             be found here: https://docs.aws.amazon.com/mediatailor/latest/apireference/\
             API_Operations.html"
        );
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected {BAD_REQUEST_STATUS}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
        assert!(
            !reply.message().contains(submitted),
            "case {case:?}: the submitted value is not echoed, got {:?}",
            reply.message()
        );
    }
}

/// An avail-matching criterion whose operator is outside the one value the model admits is
/// refused by naming the criterion's INDEX on the list that holds it, the value the member has
/// to carry and the value the request sent.
///
/// The rows span both places the input reaches that member
/// (`smithy_query(query="closure",operation="CreatePrefetchSchedule")`) and more than one
/// element of the list, so the index the sentence states is the element's own.
#[tokio::test]
async fn a_prefetch_schedule_create_states_a_criterion_by_its_index() {
    // (case, the body, the sentence expected)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the first criterion of the recurring configuration",
            json!({
                "ScheduleType": "RECURRING",
                "RecurringPrefetchConfiguration": {
                    "EndTime": FUTURE_EPOCH_SECONDS,
                    "RecurringConsumption": {
                        "AvailMatchingCriteria": [
                            { "DynamicVariable": "scte.event_id", "Operator": "NOT_EQUALS" },
                        ],
                    },
                    "RecurringRetrieval": {},
                },
            }),
            "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[0]\
             .operator must be EQUALS, not NOT_EQUALS",
        ),
        (
            "the second criterion of the recurring configuration, after a valid one",
            json!({
                "ScheduleType": "RECURRING",
                "RecurringPrefetchConfiguration": {
                    "EndTime": FUTURE_EPOCH_SECONDS,
                    "RecurringConsumption": {
                        "AvailMatchingCriteria": [
                            { "DynamicVariable": "scte.event_id", "Operator": "EQUALS" },
                            { "DynamicVariable": "scte.avail_num", "Operator": "CONTAINS" },
                        ],
                    },
                    "RecurringRetrieval": {},
                },
            }),
            "recurringPrefetchConfiguration.recurringConsumption.availMatchingCriteria[1]\
             .operator must be EQUALS, not CONTAINS",
        ),
        (
            "a criterion of the single consumption window",
            json!({
                "ScheduleType": "SINGLE",
                "Consumption": {
                    "EndTime": FUTURE_EPOCH_SECONDS,
                    "AvailMatchingCriteria": [
                        { "DynamicVariable": "scte.event_id", "Operator": "equals" },
                    ],
                },
            }),
            "consumption.availMatchingCriteria[0].operator must be EQUALS, not equals",
        ),
    ];

    let emulator = Emulator::new();
    for (case, body, expected) in rows {
        let reply = emulator
            .request("POST", "/prefetchSchedule/config/schedule", Some(body))
            .await;
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected {BAD_REQUEST_STATUS}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// A member of the prefetch-schedule create whose enum admits SEVERAL values keeps the
/// sentence this service states wherever an operation has no words of its own: the member
/// path, the values the member accepts and the value the request sent.
#[tokio::test]
async fn a_prefetch_schedule_enum_with_several_values_keeps_the_service_sentence() {
    let emulator = Emulator::new();
    let reply = emulator
        .request(
            "POST",
            "/prefetchSchedule/config/schedule",
            Some(json!({ "ScheduleType": "WEEKLY" })),
        )
        .await;
    let expected = "scheduleType must be one of [SINGLE, RECURRING], got 'WEEKLY'";
    assert_eq!(
        reply.status, BAD_REQUEST_STATUS,
        "expected {BAD_REQUEST_STATUS}, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.message(),
        expected,
        "expected {expected:?}, got {:?}",
        reply.message()
    );
}

/// The reporting mode a client-side beaconing session runs in is accepted over the whole set
/// the service admits, and a value outside it is refused with that same set advertised.
///
/// The accepted values are `crate::ops::types::CLIENT_SIDE_BEACONING_MODE_VALUES`, declared
/// from the crate's overlay model (`smithy-model/LOCAL-ADDITIONS.md`), so a write naming any
/// of them is stored and read back.
#[tokio::test]
async fn every_beaconing_mode_the_service_admits_is_stored_and_the_rest_refused() {
    let emulator = Emulator::new();
    for mode in crate::ops::types::CLIENT_SIDE_BEACONING_MODE_VALUES {
        let name = format!("beaconing-{}", mode.to_lowercase());
        let written = emulator
            .request(
                "PUT",
                "/playbackConfiguration",
                Some(json!({
                    "Name": name,
                    "BeaconingConfiguration": { "ClientSide": { "ReportingMode": mode } },
                })),
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {mode:?}: expected the write accepted, got {} with body {}",
            written.status, written.body
        );
        let read = emulator.get(&format!("/playbackConfiguration/{name}")).await;
        assert_eq!(
            read.body
                .pointer("/BeaconingConfiguration/ClientSide/ReportingMode")
                .and_then(Value::as_str),
            Some(*mode),
            "case {mode:?}: expected the stored mode read back, got body {}",
            read.body
        );
    }

    let accepted: Vec<String> = crate::ops::types::CLIENT_SIDE_BEACONING_MODE_VALUES
        .iter()
        .map(|value| format!("'{value}'"))
        .collect();
    let expected = format!(
        "ReportingMode has an invalid value. Accepted values are: [{}]",
        accepted.join(", ")
    );
    for submitted in ["ENABLED", "proxy", ""] {
        let refused = emulator
            .request(
                "PUT",
                "/playbackConfiguration",
                Some(json!({
                    "Name": "beaconing-refused",
                    "BeaconingConfiguration": { "ClientSide": { "ReportingMode": submitted } },
                })),
            )
            .await;
        assert_eq!(
            refused.status, BAD_REQUEST_STATUS,
            "case {submitted:?}: expected {BAD_REQUEST_STATUS}, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.message(),
            expected,
            "case {submitted:?}: expected {expected:?}, got {:?}",
            refused.message()
        );
    }
}

/// The same absent configuration name is stated DIFFERENTLY by the read and by the log
/// write, because MediaTailor words each operation's miss itself: the read names the name and
/// the account, the write names the name alone.
///
/// Both sentences are recorded, which is what makes the per-operation wording the rule rather
/// than one sentence per resource kind.
#[tokio::test]
async fn the_read_and_the_log_write_state_the_same_miss_in_their_own_words() {
    let emulator = Emulator::new();
    let name = "absent-configuration";

    let read = emulator.get(&format!("/playbackConfiguration/{name}")).await;
    let expected_read = format!(
        "configuration {name} not found for awsAccountId: {}",
        ::engine::EMULATOR_ACCOUNT_ID
    );
    assert_eq!(
        read.message(),
        expected_read,
        "case the read: expected {expected_read:?}, got {:?}",
        read.message()
    );

    let configured = emulator
        .request(
            "PUT",
            "/configureLogs/playbackConfiguration",
            Some(json!({ "PlaybackConfigurationName": name, "PercentEnabled": 10 })),
        )
        .await;
    let expected_write = format!("PlaybackConfiguration {name} not found");
    assert_eq!(
        configured.status, NOT_FOUND_STATUS,
        "case the log write: expected {NOT_FOUND_STATUS}, got {} with body {}",
        configured.status, configured.body
    );
    assert_eq!(
        configured.message(),
        expected_write,
        "case the log write: expected {expected_write:?}, got {:?}",
        configured.message()
    );
}

/// A read of a resource this account does not hold is stated in the words of the resource kind
/// the request addressed: the configuration sentence names the name and the account, the
/// function sentence names the function and the account, and the channel and source-location
/// sentences name no identifier at all.
///
/// One row per resource kind a read addresses by its own identifier, so every kind's sentence
/// is pinned rather than the one the recording carries.
#[tokio::test]
async fn a_read_of_a_resource_this_account_does_not_hold_states_its_own_sentence() {
    // (case, the URI read, the sentence expected)
    let account = ::engine::EMULATOR_ACCOUNT_ID;
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a playback configuration",
            "/playbackConfiguration/absent-configuration".to_string(),
            format!("configuration absent-configuration not found for awsAccountId: {account}"),
        ),
        (
            "a playback configuration whose name is a long identifier",
            "/playbackConfiguration/sim-probe-configuration-0123456789".to_string(),
            format!(
                "configuration sim-probe-configuration-0123456789 not found for awsAccountId: \
                 {account}"
            ),
        ),
        (
            "a function",
            "/function/absent_function".to_string(),
            format!("Function absent_function for customer {account} not found"),
        ),
        (
            "a source location",
            "/sourceLocation/absent-location".to_string(),
            "The specified source-location doesn't exist.".to_string(),
        ),
        (
            "a channel",
            "/channel/absent-channel".to_string(),
            "The specified channel doesn't exist.".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    for (case, uri, expected) in rows {
        let reply = emulator.get(&uri).await;
        assert_eq!(
            reply.status, NOT_FOUND_STATUS,
            "case {case:?}: expected {NOT_FOUND_STATUS}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}
