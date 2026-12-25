// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of the Region a send was SIGNED FOR, as both halves of a publication read it.
//!
//! RULE: a publication reads the Region its send was signed for in exactly one way — held to the
//! `[a-z0-9-]` label grammar `service_common::arn::region_label` states (non-empty, at most
//! `service_common::arn::MAX_REGION_LENGTH` characters), falling back to this service's own
//! default Region where the value is no label at all — whichever half of the publication reads
//! it: the Region a destination's client is ADDRESSED in where the destination's ARN names none
//! (`voice_events::endpoint_region`) and the Region a record's stream name REPORTS the
//! publication was made in (`voice_events::log_stream`). So one send can never be addressed in
//! one Region while its records say they were made in another.
//!
//! The rows span what the rule generalises over: the FORM of the signing Region (a well-formed
//! label, this service's own default, each character class an endpoint URL's authority is
//! delimited by, upper case, the empty value, a label of exactly the published length bound and
//! one character past it) and, for the addressed half, the destination KIND (all three) and the
//! way its ARN can name no Region of its own (a partition-global ARN, an ARN of another vendor,
//! a value that is no ARN).
//!
//! The second test drives the same reading through the operation that reaches it:
//! `SendVoiceMessage` over the real `restJson1` router, on a configuration set holding a
//! destination of every kind, so the value both halves are asked about is the one the live
//! handler hands the publication rather than one this suite made up.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::{voice_events, DEFAULT_REGION};
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The configuration set every publication of this suite belongs to, and the destination it
/// holds. Neither name carries the `/` a stream name joins its parts with, so the leading part
/// of a stream name is exactly the Region half of the reading under test.
const SET: &str = "voice-events";
const DESTINATION: &str = "to-logs";

/// One signing Region, and the Region a publication of a send signed for it is made in.
struct Row {
    case: &'static str,
    signed_for: String,
    expected: String,
}

impl Row {
    fn new(case: &'static str, signed_for: &str, expected: &str) -> Self {
        Self {
            case,
            signed_for: signed_for.to_string(),
            expected: expected.to_string(),
        }
    }
}

/// Every form a signing Region can take, with the Region each one is read as.
///
/// The bound rows are built from `service_common::arn::MAX_REGION_LENGTH`, the published bound
/// of the label grammar, so this suite states the figure nowhere.
fn rows() -> Vec<Row> {
    let longest = "a".repeat(service_common::arn::MAX_REGION_LENGTH);
    let too_long = "a".repeat(service_common::arn::MAX_REGION_LENGTH + 1);
    let mut rows = vec![
        Row::new("a well-formed label", "eu-west-1", "eu-west-1"),
        Row::new("another partition's naming style", "ap-southeast-4", "ap-southeast-4"),
        Row::new("this service's own default Region", DEFAULT_REGION, DEFAULT_REGION),
        Row::new("a value that would truncate an authority", "a:b", DEFAULT_REGION),
        Row::new("a value carrying a port", "eu-west-1:9297", DEFAULT_REGION),
        Row::new("a value that would re-point a path", "eu-west-1/../sms", DEFAULT_REGION),
        Row::new("a value carrying a userinfo marker", "host@elsewhere", DEFAULT_REGION),
        Row::new("a value carrying a query", "eu-west-1?x=1", DEFAULT_REGION),
        Row::new("a value carrying a fragment", "eu-west-1#fragment", DEFAULT_REGION),
        Row::new("a value written with dots", "eu.west.1", DEFAULT_REGION),
        Row::new("a value written with a space", "eu west 1", DEFAULT_REGION),
        Row::new("a value in upper case", "EU-WEST-1", DEFAULT_REGION),
        Row::new("a value written with underscores", "eu_west_1", DEFAULT_REGION),
        Row::new("the empty value", "", DEFAULT_REGION),
    ];
    rows.push(Row::new("a label of exactly the length bound", &longest, &longest));
    rows.push(Row::new("a label one character past the bound", &too_long, DEFAULT_REGION));
    rows
}

/// One destination kind, and an ARN of it that names NO Region of its own, so the publication
/// falls back to the Region the send was signed for.
struct Kind {
    case: &'static str,
    vendor: &'static str,
    /// Every way an ARN of this kind can name no Region at all.
    arns: fn(&str) -> Vec<String>,
}

/// All three kinds a stored event destination can name.
const KINDS: &[Kind] = &[
    Kind {
        case: "an Amazon SNS topic",
        vendor: voice_events::SNS_VENDOR,
        arns: |account| {
            vec![
                format!("arn:aws:sns::{account}:voice-events"),
                format!("arn:aws:states:eu-central-1:{account}:stateMachine:voice-events"),
                "voice-events".to_string(),
            ]
        },
    },
    Kind {
        case: "an Amazon Data Firehose delivery stream",
        vendor: voice_events::FIREHOSE_VENDOR,
        arns: |account| {
            vec![
                format!("arn:aws:firehose::{account}:deliverystream/voice-events"),
                format!("arn:aws:states:eu-central-1:{account}:stateMachine:voice-events"),
                "voice-events".to_string(),
            ]
        },
    },
    Kind {
        case: "a CloudWatch Logs log group",
        vendor: voice_events::LOGS_VENDOR,
        arns: |account| {
            vec![
                format!("arn:aws:logs::{account}:log-group:/aws/voice-events"),
                format!("arn:aws:states:eu-central-1:{account}:stateMachine:voice-events"),
                "voice-events".to_string(),
            ]
        },
    },
];

/// The Region part of the stream a destination's records are written into.
fn reported_region(stream: &str) -> &str {
    stream.split('/').next().unwrap_or_default()
}

/// RULE: both halves of a publication read the signing Region the one way — so the Region a
/// destination's client is addressed in and the Region that destination's records report are the
/// same value, for every form a signing Region can take and every kind of destination.
#[test]
fn both_halves_of_a_publication_read_one_signing_region() {
    let account = engine::emulator_account_id();
    for row in rows() {
        let stream = voice_events::log_stream(&row.signed_for, SET, DESTINATION);
        let reported = reported_region(&stream);
        assert_eq!(
            reported, row.expected,
            "case {:?} signed for {:?}: expected the records to report {:?}, got {reported:?} \
             (stream {stream:?})",
            row.case, row.signed_for, row.expected
        );

        for kind in KINDS {
            for arn in (kind.arns)(account) {
                let addressed = voice_events::endpoint_region(&arn, kind.vendor, &row.signed_for);
                assert_eq!(
                    addressed, row.expected,
                    "case {:?} with {:?} signed for {:?}: expected the publication to be \
                     addressed in {:?}, got {addressed:?}",
                    row.case, kind.case, row.signed_for, row.expected
                );
                assert_eq!(
                    addressed, reported,
                    "case {:?} with {:?} signed for {:?}: the Region a publication is addressed \
                     in and the Region its records report must be one reading, got \
                     {addressed:?} against {reported:?}",
                    row.case, kind.case, row.signed_for
                );
            }
        }
    }
}

/// The emulator under test, over the one shared engine the suite reads the recorded send from.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Unsigned requests: signature verification is the framework's own concern. The
        // credential scope each call carries is what names the Region, as a signed request's
        // does.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// Dispatch one request signed for `region`.
    async fn call(&self, region: &str, method: &str, path: &str, body: Option<Value>) -> u16 {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://sms-voice.{DEFAULT_REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{region}/sms-voice/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            );
        self.router
            .dispatch(request.body(payload).expect("the test request must build"))
            .await
            .status()
            .as_u16()
    }

    /// The Region of the one send this harness recorded, which is the value the handler hands
    /// the publication.
    fn recorded_region(&self) -> String {
        self.engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .sent_messages
            .last()
            .map(|message| message.region.clone())
            .unwrap_or_default()
    }
}

/// RULE, driven through the operation that reaches the reading: a `SendVoiceMessage` publishing
/// on a configuration set of every destination kind is answered, and the signing Region the
/// handler hands that publication is read the one way by both of its halves.
#[tokio::test]
async fn a_send_hands_both_halves_of_its_publication_one_signing_region() {
    let account = engine::emulator_account_id();
    for row in rows() {
        let case = format!("{} signed for {:?}", row.case, row.signed_for);
        let harness = Harness::new();
        assert_eq!(
            harness
                .call(
                    &row.signed_for,
                    "POST",
                    "/v1/sms-voice/configuration-sets",
                    Some(json!({ "ConfigurationSetName": SET })),
                )
                .await,
            200,
            "case {case:?}: the create must answer 200"
        );
        // Every member names a target whose ARN carries no Region of its own, so each kind's
        // client is addressed in the Region the send was signed for.
        assert_eq!(
            harness
                .call(
                    &row.signed_for,
                    "POST",
                    &format!("/v1/sms-voice/configuration-sets/{SET}/event-destinations"),
                    Some(json!({
                        "EventDestinationName": DESTINATION,
                        "EventDestination": {
                            "Enabled": true,
                            "MatchingEventTypes": ["INITIATED_CALL", "COMPLETED_CALL"],
                            "SnsDestination": {
                                "TopicArn": format!("arn:aws:sns::{account}:voice-events"),
                            },
                            "KinesisFirehoseDestination": {
                                "DeliveryStreamArn":
                                    format!("arn:aws:firehose::{account}:deliverystream/voice-events"),
                            },
                            "CloudWatchLogsDestination": {
                                "LogGroupArn":
                                    format!("arn:aws:logs::{account}:log-group:/aws/voice-events"),
                            },
                        },
                    })),
                )
                .await,
            200,
            "case {case:?}: the destination create must answer 200"
        );

        let status = harness
            .call(
                &row.signed_for,
                "POST",
                "/v1/sms-voice/voice/message",
                Some(json!({
                    "ConfigurationSetName": SET,
                    "DestinationPhoneNumber": "+14255550182",
                    "Content": { "PlainTextMessage": { "Text": "a call" } },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a served send answers 200 whatever its destinations do, got {status}"
        );

        // The Region the handler passes to the publication. It is the Region the request was
        // signed for, except where the credential scope carries a value the SigV4 scope parser
        // admits no Region from at all — that request names none and is served in this
        // service's own default Region.
        let handed = harness.recorded_region();
        assert!(
            handed == row.signed_for || handed == DEFAULT_REGION,
            "case {case:?}: the send is recorded in the Region it was signed for or, where the \
             scope names none, in {DEFAULT_REGION:?}, got {handed:?}"
        );
        let expected = if handed == row.signed_for {
            row.expected.clone()
        } else {
            DEFAULT_REGION.to_string()
        };
        let reported = voice_events::log_stream(&handed, SET, DESTINATION);
        let reported = reported_region(&reported).to_string();
        for kind in KINDS {
            let arn = (kind.arns)(account)
                .into_iter()
                .next()
                .expect("each kind names an ARN carrying no Region");
            let addressed = voice_events::endpoint_region(&arn, kind.vendor, &handed);
            assert_eq!(
                addressed, expected,
                "case {case:?} with {:?}: expected the publication to be addressed in \
                 {expected:?}, got {addressed:?}",
                kind.case
            );
            assert_eq!(
                addressed, reported,
                "case {case:?} with {:?}: the addressed Region and the Region the records report \
                 must be one reading, got {addressed:?} against {reported:?}",
                kind.case
            );
        }
    }
}
