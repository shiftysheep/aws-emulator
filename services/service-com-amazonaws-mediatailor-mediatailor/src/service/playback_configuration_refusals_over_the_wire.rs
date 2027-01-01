// SPDX-License-Identifier: CC0-1.0

//! What the playback-configuration write answers a member whose value the model refuses,
//! end to end over HTTP.
//!
//! Every assertion here goes through the production router with THIS service mounted on it:
//! a signed request is built, dispatched and the JSON response read back — so what is
//! checked is the emulator's wire behaviour rather than a function's return value. It mounts
//! this service alone, so it lives in this crate rather than in the router's own test target,
//! which links every service crate at once.
//!
//! The rule under test is the one [`super::playback_configuration_refusals`] implements:
//! `PutPlaybackConfiguration` refuses a member whose value lies outside its enum's value set
//! by naming that member, as the model spells it, and the values the enum admits in the order
//! it declares them; and refuses a string longer than its `@length` maximum by naming the
//! member, that maximum, the characters the request sent and the value cut to the maximum —
//! while a value WITHIN those bounds is stored whole and read back.
//!
//! The tables span the class the rule generalises over: every enum-valued member of this
//! operation's input, at every depth the input nests one (a top-level member, a member of a
//! nested structure, a member two structures down, an element of a list), each with its own
//! value set and arity; both members that declare a `@length` maximum, at the maximum
//! (accepted) and one character past it (refused), over an ASCII and a multi-byte value, so
//! the length the sentence states is the CHARACTERS `@length` counts rather than the bytes
//! they encode to; and the constraint classes this layer states nothing for, which keep the
//! framework's own wording.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region this suite signs for, so the request routes to this service.
const REGION: &str = "us-east-1";

/// The signature a request of this suite carries. It is never verified here (this router
/// runs with request authentication off); the `Authorization` header's CREDENTIAL SCOPE is
/// what routes the request to this service.
const SIGNATURE: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The refusal class every one of these answers travels under: the one client-input error
/// this service's model declares, at its modelled `@httpError`.
const BAD_REQUEST_STATUS: u16 = 400;

/// `PutPlaybackConfiguration`'s success status (`@http` code 200).
const SUCCESS_STATUS: u16 = 200;

/// `OpenRtbTemplateString`'s declared `@length` maximum
/// (`smithy_query(query="shape",shape="OpenRtbTemplateString")`: min 1, max 102400).
const OPEN_RTB_TEMPLATE_MAX: usize = 102_400;

/// `ApsPublisherId`'s declared `@length` maximum
/// (`smithy_query(query="shape",shape="ApsPublisherId")`: min 1, max 36, pattern
/// `^[a-z0-9-]+$`).
const PUBLISHER_ID_MAX: usize = 36;

/// One dispatched request's answer.
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header restJson1 resolves an error shape from.
    error_code: String,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    body: Value,
}

impl Reply {
    fn get(&self, pointer: &str) -> &Value {
        self.body.pointer(pointer).unwrap_or(&Value::Null)
    }

    /// The refusal's text, under the lowercase `message` key every refusal this crate words
    /// itself travels under (`crate::scaffolded::ERROR_MESSAGE_WIRE_KEY`).
    fn message(&self) -> String {
        self.get("/message").as_str().unwrap_or_default().to_string()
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
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `PutPlaybackConfiguration`: every member travels in the body
    /// (`PUT /playbackConfiguration`).
    async fn put(&self, configuration: &Value) -> Reply {
        self.request("PUT", "/playbackConfiguration", Some(configuration.clone()))
            .await
    }

    async fn get(&self, name: &str) -> Reply {
        self.request("GET", &format!("/playbackConfiguration/{name}"), None)
            .await
    }
}

/// The error code this service answers a request it refuses as unexpected data with, read
/// from the one place it is stated.
fn bad_request_code() -> String {
    super::BAD_REQUEST_EXCEPTION.to_string()
}

/// A `YieldOptimizationConfiguration` whose every required member is valid, so a row that
/// refuses one of them refuses that one alone (`MinimumUnfilledDuration` `@range` 6..3600,
/// `PublisherId` `@length` 1..36 `^[a-z0-9-]+$`, `Region` the `ApsRegion` enum,
/// `OpenRtbTemplate` `@length` 1..102400).
fn yield_optimization(publisher_id: &str, region: &str, template: &str) -> Value {
    json!({
        "MinimumUnfilledDuration": 6,
        "PublisherId": publisher_id,
        "Region": region,
        "OpenRtbTemplate": template,
    })
}

/// Every enum-valued member this operation's input reaches, with the value set the model
/// declares for it — the sentence names the member and that set, whatever depth the member
/// sits at.
///
/// The rows are the enum members of `PutPlaybackConfigurationRequest`'s closure
/// (`smithy_query(query="closure",operation="PutPlaybackConfiguration")`), each with a value
/// outside its set.
#[tokio::test]
async fn an_enum_member_is_refused_by_name_with_its_accepted_values() {
    // (case, the body, the member the sentence names, the values it lists)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "InsertionMode, a top-level member",
            json!({ "Name": "insertion-mode", "InsertionMode": "GUIDED_ONLY" }),
            "InsertionMode",
            "'STITCHED_ONLY', 'PLAYER_SELECT'",
        ),
        (
            "ReportingMode, two structures down",
            json!({
                "Name": "reporting-mode",
                "BeaconingConfiguration": { "ClientSide": { "ReportingMode": "ENABLED" } },
            }),
            "ReportingMode",
            "'DISABLED', 'INSIGHTS', 'PROXY'",
        ),
        (
            "Mode, one structure down",
            json!({
                "Name": "avail-suppression-mode",
                "AvailSuppression": { "Mode": "SOMETIMES", "Value": "00:00:00" },
            }),
            "Mode",
            "'OFF', 'BEHIND_LIVE_EDGE', 'AFTER_LIVE_EDGE'",
        ),
        (
            "FillPolicy, beside a sibling enum that is valid",
            json!({
                "Name": "fill-policy",
                "AvailSuppression": { "Mode": "OFF", "FillPolicy": "SOME_AVAIL" },
            }),
            "FillPolicy",
            "'FULL_AVAIL_ONLY', 'PARTIAL_AVAIL'",
        ),
        (
            "OriginManifestType, in the DASH configuration",
            json!({
                "Name": "origin-manifest-type",
                "DashConfiguration": { "OriginManifestType": "DUAL_PERIOD" },
            }),
            "OriginManifestType",
            "'SINGLE_PERIOD', 'MULTI_PERIOD'",
        ),
        (
            "StreamingMediaFileConditioning, a required member of its structure",
            json!({
                "Name": "ad-conditioning",
                "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "REWRITE" },
            }),
            "StreamingMediaFileConditioning",
            "'TRANSCODE', 'NONE'",
        ),
        (
            "Method, two structures down in the ADS configuration",
            json!({
                "Name": "ads-method",
                "AdDecisionServerConfiguration": { "HttpRequest": { "Method": "PATCH" } },
            }),
            "Method",
            "'GET', 'POST'",
        ),
        (
            "Region, beside the yield-optimization members that are valid",
            json!({
                "Name": "aps-region",
                "YieldOptimizationConfiguration": yield_optimization("pub-1", "ANTARCTICA", "{}"),
            }),
            "Region",
            "'AMERICAS', 'EUROPE', 'ASIA_PACIFIC'",
        ),
        (
            "AdditionalEventTypes, an element of a list",
            json!({
                "Name": "additional-event-types",
                "BeaconingConfiguration": {
                    "ClientSide": {
                        "ReportingMode": "INSIGHTS",
                        "AdditionalEventTypes": ["MUTE", "SHOUT"],
                    },
                },
            }),
            "AdditionalEventTypes",
            "'MUTE', 'UNMUTE', 'PAUSE', 'SKIP'",
        ),
    ];

    let emulator = Emulator::new();
    for (case, body, member, accepted) in rows {
        let reply = emulator.put(&body).await;
        let expected = format!("{member} has an invalid value. Accepted values are: [{accepted}]");
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected {BAD_REQUEST_STATUS}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code,
            bad_request_code(),
            "case {case:?}: expected {}, got {:?}",
            bad_request_code(),
            reply.error_code
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// One row of the length table: the member a sentence names, the `@length` maximum its
/// target shape declares, a value of exactly that many CHARACTERS, and how a configuration
/// carrying such a value is built.
struct LengthRow {
    case: &'static str,
    member: &'static str,
    max: usize,
    at_maximum: String,
    configuration: fn(&str) -> Value,
}

/// A string one character past the `@length` maximum its target shape declares is refused
/// with that maximum, the characters the request sent and the value cut to the maximum — and
/// one AT the maximum is stored whole and read back.
#[tokio::test]
async fn a_string_over_its_length_maximum_is_refused_with_the_prefix_it_admits() {
    let rows: Vec<LengthRow> = vec![
        LengthRow {
            case: "OpenRtbTemplate, ASCII",
            member: "OpenRtbTemplate",
            max: OPEN_RTB_TEMPLATE_MAX,
            at_maximum: open_rtb_template(OPEN_RTB_TEMPLATE_MAX, 'x'),
            configuration: |template| yield_optimization("pub-1", "AMERICAS", template),
        },
        LengthRow {
            case: "OpenRtbTemplate, multi-byte characters",
            member: "OpenRtbTemplate",
            max: OPEN_RTB_TEMPLATE_MAX,
            at_maximum: open_rtb_template(OPEN_RTB_TEMPLATE_MAX, 'é'),
            configuration: |template| yield_optimization("pub-1", "AMERICAS", template),
        },
        LengthRow {
            case: "PublisherId",
            member: "PublisherId",
            max: PUBLISHER_ID_MAX,
            at_maximum: "p".repeat(PUBLISHER_ID_MAX),
            configuration: |publisher| yield_optimization(publisher, "AMERICAS", "{}"),
        },
    ];

    for LengthRow {
        case,
        member,
        max,
        at_maximum,
        configuration,
    } in rows
    {
        let emulator = Emulator::new();
        let name = "length-bound";

        // At the maximum: accepted, and the configuration a later read reports carries the
        // value whole.
        let accepted = emulator
            .put(&json!({
                "Name": name,
                "YieldOptimizationConfiguration": configuration(&at_maximum),
            }))
            .await;
        assert_eq!(
            accepted.status, SUCCESS_STATUS,
            "case {case:?}: a value at the maximum is accepted, got {} with message {:?}",
            accepted.status,
            accepted.message()
        );
        let pointer = format!("/YieldOptimizationConfiguration/{member}");
        let read = emulator.get(name).await;
        let stored = read.get(&pointer).as_str().unwrap_or_default().to_string();
        assert!(
            stored == at_maximum,
            "case {case:?}: the stored value is the one that was written, expected {}, got {}",
            excerpt(&at_maximum),
            excerpt(&stored)
        );

        // One character past it: refused, naming the maximum, the characters sent and the
        // value cut to the maximum.
        let mut over = at_maximum.clone();
        over.push(at_maximum.chars().next().expect("a non-empty value"));
        let length = over.chars().count();
        let cut: String = over.chars().take(max).collect();
        let reply = emulator
            .put(&json!({
                "Name": name,
                "YieldOptimizationConfiguration": configuration(&over),
            }))
            .await;
        let expected =
            format!("{member} length cannot exceed {max}. length: {length}, valueToMaxLength: {cut}");
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected {BAD_REQUEST_STATUS}, got {}",
            reply.status
        );
        assert_eq!(
            reply.error_code,
            bad_request_code(),
            "case {case:?}: expected {}, got {:?}",
            bad_request_code(),
            reply.error_code
        );
        let stated = reply.message();
        assert!(
            stated == expected,
            "case {case:?}: expected {}, got {}",
            excerpt(&expected),
            excerpt(&stated)
        );

        // The refused write left the stored configuration where it was.
        let after = emulator.get(name).await;
        let unchanged = after.get(&pointer).as_str().unwrap_or_default().to_string();
        assert!(
            unchanged == at_maximum,
            "case {case:?}: the refused write stored nothing, expected {}, got {}",
            excerpt(&at_maximum),
            excerpt(&unchanged)
        );
    }
}

/// How a long value is REPORTED in a failing assertion: its length and its first characters,
/// so a failure says which value it is without printing a request-sized one.
fn excerpt(value: &str) -> String {
    format!(
        "{} characters starting {:?}",
        value.chars().count(),
        value.chars().take(80).collect::<String>()
    )
}

/// An OpenRTB template of exactly `characters` characters: a bid-request document padded
/// with `filler` to the length the row states.
fn open_rtb_template(characters: usize, filler: char) -> String {
    let opening = r#"{"imp": [{"id": "1", "bidfloor": 0.5}], "pad": ""#;
    let closing = r#""}"#;
    let padding = characters - opening.chars().count() - closing.chars().count();
    format!(
        "{opening}{}{closing}",
        std::iter::repeat_n(filler, padding).collect::<String>()
    )
}

/// A constraint class this layer states no sentence for keeps the framework's own wording, so
/// a request is never answered half in one voice and half in the other — under the same
/// status and error code, which the model fixes.
#[tokio::test]
async fn another_constraint_class_keeps_the_frameworks_wording() {
    // (case, the body, the member path the framework's clause names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "an absent required member",
            json!({ "AdDecisionServerUrl": "https://ads.example.com/vast" }),
            "name",
        ),
        (
            "a value under a @range minimum",
            json!({ "Name": "threshold", "PersonalizationThresholdSeconds": 0 }),
            "personalizationThresholdSeconds",
        ),
        (
            "a value outside a @pattern",
            json!({
                "Name": "publisher-pattern",
                "YieldOptimizationConfiguration": yield_optimization("PUB_1", "AMERICAS", "{}"),
            }),
            "yieldOptimizationConfiguration.publisherId",
        ),
        (
            "a string under a @length minimum",
            json!({
                "Name": "empty-template",
                "YieldOptimizationConfiguration": yield_optimization("pub-1", "AMERICAS", ""),
            }),
            "yieldOptimizationConfiguration.openRtbTemplate",
        ),
    ];

    let emulator = Emulator::new();
    for (case, body, path) in rows {
        let reply = emulator.put(&body).await;
        assert_eq!(
            reply.status, BAD_REQUEST_STATUS,
            "case {case:?}: expected {BAD_REQUEST_STATUS}, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code,
            bad_request_code(),
            "case {case:?}: expected {}, got {:?}",
            bad_request_code(),
            reply.error_code
        );
        let message = reply.message();
        assert!(
            message.contains(&format!("at '{path}'")),
            "case {case:?}: expected the framework's clause naming {path:?}, got {message:?}"
        );
        assert!(
            !message.contains("has an invalid value")
                && !message.contains("length cannot exceed"),
            "case {case:?}: expected none of this operation's own sentences, got {message:?}"
        );
    }
}

/// The length sentence is stated whatever ELSE the request carries: a configuration that
/// names every container this operation takes, beside the member that broke its maximum, is
/// refused with the same sentence as one that names only that member.
#[tokio::test]
async fn a_long_value_is_quoted_from_a_request_that_carries_every_member() {
    let emulator = Emulator::new();
    let over = open_rtb_template(OPEN_RTB_TEMPLATE_MAX + 1, 'x');
    let cut: String = over.chars().take(OPEN_RTB_TEMPLATE_MAX).collect();
    let mut aliases = serde_json::Map::new();
    for variable in 0..8 {
        let mut values = serde_json::Map::new();
        for alias in 0..8 {
            values.insert(format!("alias{alias}"), json!(format!("value{alias}")));
        }
        aliases.insert(format!("player_params.v{variable}"), Value::Object(values));
    }
    let reply = emulator
        .put(&json!({
            "Name": "every-member",
            "AdDecisionServerUrl": "https://ads.example.com/vast?id=[session.id]",
            "VideoContentSourceUrl": "https://cdn.example.com/out/v1/master.m3u8",
            "SlateAdUrl": "https://cdn.example.com/slate.mp4",
            "TranscodeProfileName": "profile",
            "InsertionMode": "STITCHED_ONLY",
            "PersonalizationThresholdSeconds": 30,
            "AvailSuppression": { "Mode": "BEHIND_LIVE_EDGE", "Value": "00:00:00" },
            "Bumper": {
                "StartUrl": "https://cdn.example.com/start.mp4",
                "EndUrl": "https://cdn.example.com/end.mp4",
            },
            "CdnConfiguration": {
                "AdSegmentUrlPrefix": "https://cdn.example.com/ads",
                "ContentSegmentUrlPrefix": "https://cdn.example.com/content",
            },
            "ConfigurationAliases": Value::Object(aliases),
            "DashConfiguration": { "MpdLocation": "EMT_DEFAULT", "OriginManifestType": "SINGLE_PERIOD" },
            "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": true } },
            "LivePreRollConfiguration": {
                "AdDecisionServerUrl": "https://ads.example.com/preroll",
                "MaxDurationSeconds": 30,
            },
            "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "TRANSCODE" },
            "AdDecisionServerConfiguration": {
                "HttpRequest": { "Method": "POST", "Body": "{}", "CompressRequest": "GZIP" },
                "VastResponse": { "AdSequencingMode": "FOLLOW_AD_SEQUENCE" },
            },
            "AdsPersonalizationTimeouts": { "AdsRequestTimeoutMilliseconds": 3_000 },
            "AdsPersonalizationConcurrency": { "MaxConcurrentAdsRequests": 4 },
            "BeaconingConfiguration": { "ClientSide": { "ReportingMode": "INSIGHTS" } },
            "YieldOptimizationConfiguration": yield_optimization("pub-1", "AMERICAS", &over),
            "tags": { "Env": "dev" },
        }))
        .await;
    let expected = format!(
        "OpenRtbTemplate length cannot exceed {OPEN_RTB_TEMPLATE_MAX}. length: {}, \
         valueToMaxLength: {cut}",
        over.chars().count()
    );
    let stated = reply.message();
    assert_eq!(
        reply.status, BAD_REQUEST_STATUS,
        "expected {BAD_REQUEST_STATUS}, got {} with message {}",
        reply.status,
        excerpt(&stated)
    );
    assert!(
        stated == expected,
        "expected {}, got {}",
        excerpt(&expected),
        excerpt(&stated)
    );
}

/// A request that breaks nothing is served by the operation behind this layer, so the layer
/// costs a valid write nothing but the read of its body.
#[tokio::test]
async fn a_request_within_every_bound_is_served() {
    let emulator = Emulator::new();
    let template = open_rtb_template(1_024, 'x');
    let reply = emulator
        .put(&json!({
            "Name": "within-bounds",
            "InsertionMode": "PLAYER_SELECT",
            "AvailSuppression": { "Mode": "BEHIND_LIVE_EDGE", "FillPolicy": "PARTIAL_AVAIL" },
            "BeaconingConfiguration": {
                "ClientSide": { "ReportingMode": "INSIGHTS", "AdditionalEventTypes": ["MUTE"] },
            },
            "YieldOptimizationConfiguration": yield_optimization("pub-1", "EUROPE", &template),
        }))
        .await;
    assert_eq!(
        reply.status,
        SUCCESS_STATUS,
        "a request within every bound is served, got {} with message {:?}",
        reply.status,
        reply.message()
    );
    assert_eq!(
        reply.get("/InsertionMode").as_str(),
        Some("PLAYER_SELECT"),
        "the write answers the configuration it stored, got {}",
        reply.body
    );
}
