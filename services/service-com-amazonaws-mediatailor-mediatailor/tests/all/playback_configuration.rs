// SPDX-License-Identifier: CC0-1.0

//! The playback-configuration lifecycle, end to end over HTTP.
//!
//! Every assertion here goes through the router: a request is built, dispatched
//! to the mounted service, and the JSON response read back — so what is checked
//! is the emulator's wire behaviour, not a handler's return value.
//!
//! The rule under test is the one the slice implements: a playback
//! configuration is a resource persisted under its `Name`, so
//! `PutPlaybackConfiguration` creates-or-replaces it and answers with the
//! stored record (every member the request carried, plus the ARN and the
//! endpoint prefixes the service derives), and `GetPlaybackConfiguration`,
//! `ListPlaybackConfigurations` and the tagging reads report that same stored
//! record until `DeletePlaybackConfiguration` removes it. The table spans the
//! class of configurations: which optional members are present, the nested
//! configuration shapes, both `InsertionMode` values, tag counts from none to
//! several, and several forms of `Name`.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::{NOT_FOUND_CODE, NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_MESSAGE};
// The two ad buffet modes, which the write's echo and the read both report and the list
// item declares neither of: named once by the suite that pins which shape declares which
// member.
use crate::playback_configuration_logging::AD_BUFFET_MODE_MEMBERS;
use service_com_amazonaws_mediatailor_mediatailor::state::DEFAULT_AD_BUFFET_MODE;

/// The region this suite signs for, so the ARNs and endpoint hosts it asserts
/// are the ones the request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// The account every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A SigV4 `Authorization` header scoped to `mediatailor` in [`REGION`]: it is
/// what routes the request to this service and what the handler reads the ARN's
/// region from. The signature is never verified here (this router runs with
/// request authentication off).
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/us-east-1/mediatailor/aws4_request, SignedHeaders=host;x-amz-date, Signature=0000000000000000000000000000000000000000000000000000000000000000";

/// One dispatched request's answer.
pub(crate) struct Reply {
    pub(crate) status: u16,
    /// The `x-amzn-errortype` header restJson1 resolves an error shape from.
    pub(crate) error_code: String,
    /// The parsed JSON body, or `Value::Null` for an empty one.
    pub(crate) body: Value,
}

impl Reply {
    pub(crate) fn get(&self, pointer: &str) -> &Value {
        self.body.pointer(pointer).unwrap_or(&Value::Null)
    }

    pub(crate) fn string(&self, pointer: &str) -> String {
        self.get(pointer).as_str().unwrap_or_default().to_string()
    }

    /// The refusal's text, read under whichever member the error shape that
    /// answered declares for it — the sibling suite's
    /// [`crate::channel_lifecycle::Reply::message`] states the rule and the
    /// `error_envelope` suite pins which shape declares which.
    pub(crate) fn message(&self) -> String {
        match self
            .get(&format!(
                "/{}",
                crate::channel_lifecycle::MODELLED_ERROR_MESSAGE_MEMBER
            ))
            .as_str()
        {
            Some(text) => text.to_string(),
            None => self.string(&format!(
                "/{}",
                crate::channel_lifecycle::SYNTHETIC_ERROR_MESSAGE_MEMBER
            )),
        }
    }
}

/// The sentence the playback-configuration READ answers a name the account holds
/// no configuration under with: fixed text around the `Name` the request
/// addressed and the account it was looked for in. The log-configuration WRITE
/// words its own miss differently (`crate::state` states both sentences).
fn configuration_not_found_message(name: &str) -> String {
    format!(
        "configuration {name} not found for awsAccountId: {}",
        ::engine::EMULATOR_ACCOUNT_ID
    )
}

/// The host this suite's requests carry by default: this service's own regional API host,
/// which names a SERVICE and so is never an address of the emulator itself.
pub(crate) const API_HOST: &str = "api.mediatailor.us-east-1.amazonaws.com";

/// The emulator under test: this one service mounted on the real router.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        Self {
            router: Self::router(),
        }
    }

    /// The emulator SERVED at `base`, which is the base URL
    /// [`smithy_server_runtime::OperationContext::endpoint`] reports — the address this
    /// process answers on, for the readings that announce it.
    pub(crate) fn served_at(base: &str) -> Self {
        let mut router = Self::router();
        router.set_url_base(
            smithy_server_runtime::EndpointUrl::parse(base).expect("a parseable served base"),
        );
        Self { router }
    }

    fn router() -> MultiServiceRouter {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_mediatailor_mediatailor::EmulatedService::new(engine),
        );
        router
    }

    pub(crate) async fn request(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        self.request_at(method, uri, body, Some(API_HOST)).await
    }

    /// One request carrying the `Host` header `host_header` — none at all for a request
    /// that states its endpoint on an absolute-form URI, as an SDK-built one does.
    pub(crate) async fn request_at(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        host_header: Option<&str>,
    ) -> Reply {
        let payload = match body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json");
        if let Some(host) = host_header {
            builder = builder.header("host", host);
        }
        let request = builder.body(payload).expect("build request");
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

    pub(crate) async fn put(&self, configuration: &Value) -> Reply {
        self.request("PUT", "/playbackConfiguration", Some(configuration.clone()))
            .await
    }

    pub(crate) async fn get(&self, name: &str) -> Reply {
        self.request(
            "GET",
            &format!("/playbackConfiguration/{}", encode(name)),
            None,
        )
        .await
    }

    async fn delete(&self, name: &str) -> Reply {
        self.request(
            "DELETE",
            &format!("/playbackConfiguration/{}", encode(name)),
            None,
        )
        .await
    }

    pub(crate) async fn list(&self, max_results: Option<u32>, next_token: Option<&str>) -> Reply {
        let mut query: Vec<String> = Vec::new();
        if let Some(max) = max_results {
            query.push(format!("MaxResults={max}"));
        }
        if let Some(token) = next_token {
            query.push(format!("NextToken={}", encode(token)));
        }
        let uri = if query.is_empty() {
            "/playbackConfigurations".to_string()
        } else {
            format!("/playbackConfigurations?{}", query.join("&"))
        };
        self.request("GET", &uri, None).await
    }

    async fn list_tags(&self, arn: &str) -> Reply {
        self.request("GET", &format!("/tags/{}", encode(arn)), None)
            .await
    }

    pub(crate) async fn tag(&self, arn: &str, tags: Value) -> Reply {
        self.request(
            "POST",
            &format!("/tags/{}", encode(arn)),
            Some(json!({ "tags": tags })),
        )
        .await
    }

    async fn untag(&self, arn: &str, keys: &[&str]) -> Reply {
        let query = keys
            .iter()
            .map(|key| format!("tagKeys={}", encode(key)))
            .collect::<Vec<_>>()
            .join("&");
        self.request("DELETE", &format!("/tags/{}?{query}", encode(arn)), None)
            .await
    }
}

/// Percent-encode a value bound to a URI path segment or query parameter, the
/// way an AWS SDK does: everything outside the RFC 3986 unreserved set is
/// escaped, so an ARN's `:` and `/` stay inside one path segment.
fn encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn expected_arn(name: &str) -> String {
    format!("arn:aws:mediatailor:{REGION}:{ACCOUNT}:playbackConfiguration/{name}")
}

/// The configurations the table spans: each row differs from the others in
/// which members it carries, the shape of the values in them, how many tags it
/// has, and the form of its name.
fn table() -> Vec<(&'static str, Value)> {
    vec![
        (
            "only the required member",
            json!({ "Name": "minimal" }),
        ),
        (
            "the urls and tags the CLI example passes",
            json!({
                "Name": "demo",
                "AdDecisionServerUrl": "https://ads.example.com/vast",
                "VideoContentSourceUrl": "https://cdn.example.com/out/v1/master.m3u8",
                "tags": { "Env": "dev" },
            }),
        ),
        (
            "every nested configuration shape, PLAYER_SELECT, three tags",
            json!({
                "Name": "full.configuration-1_0",
                "AdDecisionServerUrl": "https://ads.example.com/vast?pid=[player_id]",
                "VideoContentSourceUrl": "https://cdn.example.com/out/v1/index.m3u8",
                "SlateAdUrl": "https://cdn.example.com/slate.mp4",
                "TranscodeProfileName": "custom-profile",
                "InsertionMode": "PLAYER_SELECT",
                "PersonalizationThresholdSeconds": 3,
                "CdnConfiguration": {
                    "AdSegmentUrlPrefix": "https://ads.cdn.example.com",
                    "ContentSegmentUrlPrefix": "https://content.cdn.example.com",
                },
                "DashConfiguration": {
                    "MpdLocation": "DISABLED",
                    "OriginManifestType": "SINGLE_PERIOD",
                },
                "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": true } },
                "AvailSuppression": {
                    "Mode": "BEHIND_LIVE_EDGE",
                    "Value": "00:00:30",
                    "FillPolicy": "PARTIAL_AVAIL",
                },
                "Bumper": {
                    "StartUrl": "https://cdn.example.com/bumper-start.mp4",
                    "EndUrl": "https://cdn.example.com/bumper-end.mp4",
                },
                "ConfigurationAliases": {
                    "player_params.viewer_group": { "preferred": "1", "trailing": "2" },
                },
                "LivePreRollConfiguration": {
                    "AdDecisionServerUrl": "https://ads.example.com/preroll",
                    "MaxDurationSeconds": 15,
                },
                "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "TRANSCODE" },
                "tags": { "Env": "prod", "Team": "video", "Cost-Center": "1234" },
            }),
        ),
        (
            "the default insertion mode stated explicitly",
            json!({
                "Name": "stitched-only",
                "InsertionMode": "STITCHED_ONLY",
                "AdDecisionServerUrl": "https://ads.example.com/vast",
            }),
        ),
        (
            "a single-character name and a single tag",
            json!({ "Name": "a", "tags": { "k": "v" } }),
        ),
        (
            "a 64-character name",
            json!({ "Name": "c".repeat(64) }),
        ),
    ]
}

/// Members whose response value is NOT the request's own: `Name` is asserted
/// against the ARN, `InsertionMode` carries a modelled default, and
/// `DashConfiguration` gains the generated manifest endpoint prefixes and the
/// documented defaults.
const NOT_ECHOED_VERBATIM: [&str; 3] = ["Name", "InsertionMode", "DashConfiguration"];

/// The body with the two ad buffet modes taken off, so the rest of one projection can be
/// compared with another's — after asserting each mode is the one the configuration
/// holds: the one the request named, or the service default for a request that named
/// none. The write's echo and the read both report them; the list item declares neither.
fn body_beside_the_modes(case: &str, source: &str, request: &Value, body: &Value) -> Value {
    let mut rest = body.clone();
    let object = rest
        .as_object_mut()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {source} body object, got {body:?}"));
    for member in AD_BUFFET_MODE_MEMBERS {
        let expected = request
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_AD_BUFFET_MODE);
        let reported = object.remove(member);
        assert_eq!(
            reported.as_ref().and_then(Value::as_str),
            Some(expected),
            "case {case:?}: expected {source} to report {member} {expected:?}, got \
             {reported:?}"
        );
    }
    rest
}

#[tokio::test]
async fn put_persists_every_member_and_the_reads_report_it() {
    let emulator = Emulator::new();
    let mut arns: BTreeSet<String> = BTreeSet::new();
    let mut playback_prefixes: BTreeSet<String> = BTreeSet::new();

    for (case, request) in table() {
        let name = request["Name"].as_str().expect("the row names it").to_string();
        let put = emulator.put(&request).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected PutPlaybackConfiguration to answer 200, got {} {:?}",
            put.status, put.body
        );

        // The identity of the stored resource.
        assert_eq!(
            put.string("/Name"),
            name,
            "case {case:?}: expected Name {name:?}, got {:?}",
            put.get("/Name")
        );
        assert_eq!(
            put.string("/PlaybackConfigurationArn"),
            expected_arn(&name),
            "case {case:?}: expected the configuration's own ARN, got {:?}",
            put.get("/PlaybackConfigurationArn")
        );

        // The server-derived endpoint prefixes.
        let playback = put.string("/PlaybackEndpointPrefix");
        assert!(
            playback.starts_with("https://")
                && playback.ends_with(&format!(".mediatailor.{REGION}.amazonaws.com")),
            "case {case:?}: expected a regional playback endpoint prefix, got {playback:?}"
        );
        let dual_stack = put.string("/DualStackPlaybackEndpointPrefix");
        assert!(
            dual_stack.ends_with(&format!(".mediatailor.{REGION}.api.aws")),
            "case {case:?}: expected a dual-stack playback endpoint prefix, got {dual_stack:?}"
        );
        for (pointer, segment) in [
            ("/SessionInitializationEndpointPrefix", "/v1/session/"),
            ("/HlsConfiguration/ManifestEndpointPrefix", "/v1/master/"),
            ("/DashConfiguration/ManifestEndpointPrefix", "/v1/dash/"),
        ] {
            let prefix = put.string(pointer);
            assert!(
                prefix.starts_with(&playback)
                    && prefix.contains(segment)
                    && prefix.ends_with(&format!("/{name}/")),
                "case {case:?}: expected {pointer} under {playback:?} to carry {segment:?} and \
                 end in the configuration name, got {prefix:?}"
            );
        }
        assert_eq!(
            put.get("/LogConfiguration/PercentEnabled"),
            &json!(0),
            "case {case:?}: expected logging to start at 0 percent, got {:?}",
            put.get("/LogConfiguration")
        );

        // Every member the request carried is reported as it was sent.
        for (member, sent) in request.as_object().expect("an object row") {
            if NOT_ECHOED_VERBATIM.contains(&member.as_str()) {
                continue;
            }
            assert_eq!(
                put.body.get(member),
                Some(sent),
                "case {case:?}: expected {member} to round-trip as {sent:?}, got {:?}",
                put.body.get(member)
            );
        }

        // `InsertionMode`'s modelled default applies when the request omits it.
        let expected_mode = request
            .get("InsertionMode")
            .and_then(Value::as_str)
            .unwrap_or("STITCHED_ONLY");
        assert_eq!(
            put.string("/InsertionMode"),
            expected_mode,
            "case {case:?}: expected InsertionMode {expected_mode:?}, got {:?}",
            put.get("/InsertionMode")
        );

        // `DashConfiguration`'s own members keep the request's values, or the
        // defaults the model documents for them.
        for (member, default) in [
            ("MpdLocation", "EMT_DEFAULT"),
            ("OriginManifestType", "MULTI_PERIOD"),
        ] {
            let expected = request
                .pointer(&format!("/DashConfiguration/{member}"))
                .and_then(Value::as_str)
                .unwrap_or(default);
            assert_eq!(
                put.string(&format!("/DashConfiguration/{member}")),
                expected,
                "case {case:?}: expected DashConfiguration.{member} {expected:?}, got {:?}",
                put.get(&format!("/DashConfiguration/{member}"))
            );
        }

        // The read reports the stored record, byte for byte what the write
        // answered: both carry the two ad buffet modes, and the rest of the two
        // bodies is the same stored record — not a canned or echoed body.
        let answered = body_beside_the_modes(case, "the write", &request, &put.body);
        let got = emulator.get(&name).await;
        assert_eq!(
            got.status, 200,
            "case {case:?}: expected GetPlaybackConfiguration to answer 200, got {} {:?}",
            got.status, got.body
        );
        assert_eq!(
            body_beside_the_modes(case, "the read", &request, &got.body),
            answered,
            "case {case:?}: expected the read to report the stored record, got {:?}",
            got.body
        );

        // And so does the list item for it.
        let listed = emulator.list(Some(100), None).await;
        let item = listed
            .get("/Items")
            .as_array()
            .expect("Items is a list")
            .iter()
            .find(|item| item.get("Name") == Some(&json!(name)))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            item, answered,
            "case {case:?}: expected the list item to report the stored record, got {item:?}"
        );

        assert!(
            arns.insert(put.string("/PlaybackConfigurationArn")),
            "case {case:?}: two configurations were given the same ARN"
        );
        assert!(
            playback_prefixes.insert(playback.clone()),
            "case {case:?}: two configurations were given the same playback endpoint"
        );
    }
}

#[tokio::test]
async fn a_read_reports_the_ad_buffet_modes_the_configuration_holds() {
    // RULE: a playback configuration holds an ad buffet mode for live and one for VOD
    // content, and every read reports both — the mode the write that stored it named,
    // and the service default for a side the write named nothing for.
    //
    // The two members are declared in this service's own model copy, which gives them
    // no value set, so the tokens below are caller values and not a claim about which
    // modes AWS publishes. The rows differ along which SIDE the write names and along
    // the value it names, so neither member can be answered from a constant.
    let emulator = Emulator::new();
    let rows: [(&str, Option<&str>, Option<&str>); 4] = [
        ("neither side named", None, None),
        ("both sides named", Some("INSERT_ALL"), Some("INSERT_ALL")),
        ("live named only", Some("INSERT_NONE"), None),
        (
            "the two sides named differently",
            Some("INSERT_NONE"),
            Some("INSERT_ALL"),
        ),
    ];

    for (case, live, vod) in rows {
        let name = format!("buffet-{}", case.replace(' ', "-"));
        let mut request = json!({ "Name": &name });
        if let Some(live) = live {
            request["LiveAdBuffetMode"] = json!(live);
        }
        if let Some(vod) = vod {
            request["VodAdBuffetMode"] = json!(vod);
        }
        let put = emulator.put(&request).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected the write to succeed, got {} {:?}",
            put.status, put.body
        );

        let got = emulator.get(&name).await;
        assert_eq!(
            got.status, 200,
            "case {case:?}: expected the read to succeed, got {} {:?}",
            got.status, got.body
        );
        for (member, named) in [("LiveAdBuffetMode", live), ("VodAdBuffetMode", vod)] {
            let expected = named.unwrap_or(DEFAULT_AD_BUFFET_MODE);
            assert_eq!(
                got.get(&format!("/{member}")),
                &json!(expected),
                "case {case:?}: expected the read to report {member} {expected:?}, got {:?}",
                got.get(&format!("/{member}"))
            );
        }

        // A second read reports the same stored modes: nothing about them is minted
        // per call.
        let again = emulator.get(&name).await;
        assert_eq!(
            again.body, got.body,
            "case {case:?}: expected a second read to report the same record, got {:?}",
            again.body
        );
    }
}

/// The members a read reports that the write ALSO declares, so a caller can carry
/// them from one into the other: the subset of `PutPlaybackConfigurationRequest`'s
/// members whose value is a plain string
/// (`smithy_query(query="operation",operation="PutPlaybackConfiguration",\
/// model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/\
/// local-additions.json")`, this service's model copy being where the two modes are
/// declared). Listed sorted; the two modes are in it because the write accepts them.
const WRITABLE_STRING_MEMBERS: [&str; 6] = [
    "AdDecisionServerUrl",
    "LiveAdBuffetMode",
    "SlateAdUrl",
    "TranscodeProfileName",
    "VideoContentSourceUrl",
    "VodAdBuffetMode",
];

#[tokio::test]
async fn a_read_modify_write_keeps_the_modes_the_read_reported() {
    // RULE: a playback configuration holds an ad buffet mode for live and one for VOD
    // content, and both are members of the write as well as of the read — so a caller
    // that reads a configuration, changes one member and writes the body back keeps
    // the two modes the read reported, rather than dropping them.
    //
    // The rows differ along which side the first write names and the value it names,
    // so no row's modes can be answered from a constant; the tokens are caller values,
    // the member's model copy giving `AdBuffetMode` no value set.
    let emulator = Emulator::new();
    let rows: [(&str, &str, Option<&str>, Option<&str>); 4] = [
        ("neither side named", "round-trip-neither", None, None),
        ("the live side only", "round-trip-live", Some("INSERT_NONE"), None),
        ("the vod side only", "round-trip-vod", None, Some("INSERT_NONE")),
        (
            "the two sides named differently",
            "round-trip-both",
            Some("INSERT_NONE"),
            Some("INSERT_ALL"),
        ),
    ];

    for (case, name, live, vod) in rows {
        let mut request = json!({
            "Name": name,
            "AdDecisionServerUrl": "https://ads.example.com/vast",
            "TranscodeProfileName": "profile-1",
        });
        if let Some(live) = live {
            request["LiveAdBuffetMode"] = json!(live);
        }
        if let Some(vod) = vod {
            request["VodAdBuffetMode"] = json!(vod);
        }
        let put = emulator.put(&request).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected the write to succeed, got {} {:?}",
            put.status, put.body
        );

        let read = emulator.get(name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the read to succeed, got {} {:?}",
            read.status, read.body
        );
        let reported_modes: Vec<Value> = AD_BUFFET_MODE_MEMBERS
            .iter()
            .map(|member| read.get(&format!("/{member}")).clone())
            .collect();
        for (member, reported) in AD_BUFFET_MODE_MEMBERS.iter().zip(&reported_modes) {
            assert!(
                reported.is_string(),
                "case {case:?}: expected the read to report {member} as a mode, got \
                 {reported:?}"
            );
        }

        // The write a caller builds out of what it just read: every member the read
        // reported that the write declares, with ONE of them changed. Nothing here
        // names the two modes itself — they come back only if the read reported them
        // and the write accepts them.
        let mut rewrite = json!({ "Name": name });
        for member in WRITABLE_STRING_MEMBERS {
            let reported = read.get(&format!("/{member}"));
            if !reported.is_null() {
                rewrite[member] = reported.clone();
            }
        }
        let modified_slate = format!("https://cdn.example.com/{name}.mp4");
        rewrite["SlateAdUrl"] = json!(&modified_slate);
        let rewritten = emulator.put(&rewrite).await;
        assert_eq!(
            rewritten.status, 200,
            "case {case:?}: expected the read-modify-write to succeed, got {} {:?}",
            rewritten.status, rewritten.body
        );

        let after = emulator.get(name).await;
        for (member, before) in AD_BUFFET_MODE_MEMBERS.iter().zip(&reported_modes) {
            assert_eq!(
                after.get(&format!("/{member}")),
                before,
                "case {case:?}: expected the round-trip to keep {member} {before:?}, got {:?}",
                after.get(&format!("/{member}"))
            );
        }
        assert_eq!(
            after.string("/SlateAdUrl"),
            modified_slate,
            "case {case:?}: expected the modified member to be stored, got {:?}",
            after.get("/SlateAdUrl")
        );
    }
}

#[tokio::test]
async fn the_modes_outlive_writes_to_the_rest_of_the_configuration() {
    // RULE: the two ad buffet modes are part of the stored configuration, so a write
    // that defines ANOTHER part of it — the log settings the logging operation owns,
    // the tag set the tagging operations own — leaves each side's mode as the write
    // that stored the configuration left it.
    //
    // The rows differ along which side the write names, so the modes a read reports
    // after the other writes cannot come from one stored value or from a constant.
    let emulator = Emulator::new();
    let rows: [(&str, &str, Option<&str>, Option<&str>); 3] = [
        ("neither side named", "outlives-neither", None, None),
        (
            "the vod side only",
            "outlives-vod",
            None,
            Some("INSERT_NONE"),
        ),
        (
            "the two sides named differently",
            "outlives-both",
            Some("INSERT_NONE"),
            Some("INSERT_ALL"),
        ),
    ];

    for (case, name, live, vod) in rows {
        let mut request = json!({ "Name": name });
        if let Some(live) = live {
            request["LiveAdBuffetMode"] = json!(live);
        }
        if let Some(vod) = vod {
            request["VodAdBuffetMode"] = json!(vod);
        }
        let put = emulator.put(&request).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected the write to succeed, got {} {:?}",
            put.status, put.body
        );
        let arn = put.string("/PlaybackConfigurationArn");

        let configured = crate::playback_configuration_logging::configure_logs(
            &emulator,
            name,
            &json!({ "PercentEnabled": 25 }),
        )
        .await;
        assert_eq!(
            configured.status, 200,
            "case {case:?}: expected the log settings to be written, got {} {:?}",
            configured.status, configured.body
        );
        let tagged = emulator.tag(&arn, json!({ "Env": "prod" })).await;
        assert_eq!(
            tagged.status, 204,
            "case {case:?}: expected the tag write to answer 204, got {} {:?}",
            tagged.status, tagged.body
        );

        let read = emulator.get(name).await;
        for (member, named) in [("LiveAdBuffetMode", live), ("VodAdBuffetMode", vod)] {
            let expected = named.unwrap_or(DEFAULT_AD_BUFFET_MODE);
            assert_eq!(
                read.get(&format!("/{member}")),
                &json!(expected),
                "case {case:?}: expected the read to still report {member} {expected:?}, got \
                 {:?}",
                read.get(&format!("/{member}"))
            );
        }
        // And the two writes that ran did take effect, so the modes survived writes
        // that really did change the configuration.
        assert_eq!(
            read.get("/LogConfiguration/PercentEnabled"),
            &json!(25),
            "case {case:?}: expected the log settings to be reported, got {:?}",
            read.get("/LogConfiguration")
        );
        assert_eq!(
            read.get("/tags"),
            &json!({ "Env": "prod" }),
            "case {case:?}: expected the tag to be reported, got {:?}",
            read.get("/tags")
        );
    }
}

#[tokio::test]
async fn a_replacing_write_reports_the_mode_that_write_named() {
    // RULE: a write defines the WHOLE configuration, so each side's mode is the one
    // that write named and the service default where it named none — a read of a
    // replaced configuration never carries a mode forward from the configuration the
    // write replaced.
    //
    // The rows differ along which sides each of the two writes names, so a mode
    // carried over, or answered from a constant, fails one of them.
    let emulator = Emulator::new();
    type Modes = (Option<&'static str>, Option<&'static str>);
    let rows: [(&str, &str, Modes, Modes); 4] = [
        (
            "both sides named, then neither",
            "replaced-to-default",
            (Some("INSERT_NONE"), Some("INSERT_NONE")),
            (None, None),
        ),
        (
            "neither side named, then both",
            "replaced-from-default",
            (None, None),
            (Some("INSERT_NONE"), Some("INSERT_NONE")),
        ),
        (
            "both sides named, then the vod side only",
            "replaced-one-side",
            (Some("INSERT_NONE"), Some("INSERT_NONE")),
            (None, Some("INSERT_ALL")),
        ),
        (
            "the sides swapped",
            "replaced-swapped",
            (Some("INSERT_NONE"), Some("INSERT_ALL")),
            (Some("INSERT_ALL"), Some("INSERT_NONE")),
        ),
    ];

    for (case, name, first, second) in rows {
        for (write, (live, vod)) in [("first", first), ("second", second)] {
            let mut request = json!({ "Name": name });
            if let Some(live) = live {
                request["LiveAdBuffetMode"] = json!(live);
            }
            if let Some(vod) = vod {
                request["VodAdBuffetMode"] = json!(vod);
            }
            let put = emulator.put(&request).await;
            assert_eq!(
                put.status, 200,
                "case {case:?}: expected the {write} write to succeed, got {} {:?}",
                put.status, put.body
            );
        }

        let read = emulator.get(name).await;
        for (member, named) in [("LiveAdBuffetMode", second.0), ("VodAdBuffetMode", second.1)] {
            let expected = named.unwrap_or(DEFAULT_AD_BUFFET_MODE);
            assert_eq!(
                read.get(&format!("/{member}")),
                &json!(expected),
                "case {case:?}: expected the read to report {member} {expected:?} — what the \
                 replacing write named, got {:?}",
                read.get(&format!("/{member}"))
            );
        }
    }
}

#[tokio::test]
async fn put_under_an_existing_name_updates_it_in_place() {
    let emulator = Emulator::new();
    let first = emulator
        .put(&json!({
            "Name": "replaced",
            "AdDecisionServerUrl": "https://ads.example.com/first",
            "SlateAdUrl": "https://cdn.example.com/slate.mp4",
            "tags": { "Env": "dev" },
        }))
        .await;
    assert_eq!(first.status, 200, "case {:?}: got {:?}", "create", first.body);

    let second = emulator
        .put(&json!({
            "Name": "replaced",
            "AdDecisionServerUrl": "https://ads.example.com/second",
            "InsertionMode": "PLAYER_SELECT",
        }))
        .await;
    assert_eq!(
        second.status, 200,
        "case {:?}: got {:?}",
        "replace", second.body
    );

    // The identity and the endpoints of a configuration do not change when it
    // is replaced.
    assert_eq!(
        second.string("/PlaybackConfigurationArn"),
        first.string("/PlaybackConfigurationArn"),
        "case {:?}: expected the ARN to stay {:?}",
        "replace",
        first.string("/PlaybackConfigurationArn")
    );
    assert_eq!(
        second.string("/SessionInitializationEndpointPrefix"),
        first.string("/SessionInitializationEndpointPrefix"),
        "case {:?}: expected the session endpoint prefix to stay put",
        "replace"
    );

    // The replacement's own members win, and a member it does not carry is
    // gone rather than carried over.
    assert_eq!(
        second.string("/AdDecisionServerUrl"),
        "https://ads.example.com/second",
        "case {:?}: expected the new ADS url, got {:?}",
        "replace",
        second.get("/AdDecisionServerUrl")
    );
    assert_eq!(
        second.get("/SlateAdUrl"),
        &Value::Null,
        "case {:?}: expected the omitted SlateAdUrl to be gone, got {:?}",
        "replace",
        second.get("/SlateAdUrl")
    );

    // Tags are managed by their own operations: a Put that says nothing about
    // them leaves them alone.
    assert_eq!(
        second.get("/tags"),
        &json!({ "Env": "dev" }),
        "case {:?}: expected the existing tags to survive, got {:?}",
        "replace",
        second.get("/tags")
    );

    let got = emulator.get("replaced").await;
    assert_eq!(
        body_beside_the_modes("replace", "the read", &json!({}), &got.body),
        body_beside_the_modes("replace", "the write", &json!({}), &second.body),
        "case {:?}: expected the read to report the replacement, got {:?}",
        "replace", got.body
    );

    let listed = emulator.list(None, None).await;
    assert_eq!(
        listed.get("/Items").as_array().map(Vec::len),
        Some(1),
        "case {:?}: expected one configuration, not a duplicate, got {:?}",
        "replace",
        listed.get("/Items")
    );
}

#[tokio::test]
async fn pagination_reports_every_configuration_exactly_once() {
    let emulator = Emulator::new();
    // Created out of order on purpose: the pages are ordered by name, not by
    // creation.
    let created = ["delta", "alpha", "echo", "charlie", "bravo"];
    for name in created {
        let reply = emulator.put(&json!({ "Name": name })).await;
        assert_eq!(
            reply.status, 200,
            "case {name:?}: expected the configuration to be created, got {:?}",
            reply.body
        );
    }
    let mut expected: Vec<String> = created.iter().map(|name| name.to_string()).collect();
    expected.sort();

    for page_size in [1_u32, 2, 3, 5, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let page = emulator.list(Some(page_size), token.as_deref()).await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected ListPlaybackConfigurations to answer 200, got {} {:?}",
                page.status, page.body
            );
            let items = page.get("/Items").as_array().cloned().unwrap_or_default();
            assert!(
                items.len() <= page_size as usize,
                "case {case:?}: expected at most {page_size} items on a page, got {}",
                items.len()
            );
            let names: Vec<String> = items
                .iter()
                .map(|item| item["Name"].as_str().unwrap_or_default().to_string())
                .collect();
            let mut sorted = names.clone();
            sorted.sort();
            assert_eq!(
                names, sorted,
                "case {case:?}: expected a page ordered by name, got {names:?}"
            );
            seen.extend(names);
            pages += 1;
            assert!(
                pages <= expected.len() + 1,
                "case {case:?}: pagination did not terminate after {pages} pages"
            );
            match page.get("/NextToken").as_str() {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, expected,
            "case {case:?}: expected every configuration exactly once in name order, got {seen:?}"
        );
    }

    // A token this service never issued is refused rather than served as if it
    // were a name.
    let refused = emulator.list(Some(2), Some("not-a-token")).await;
    assert_eq!(
        refused.status, 400,
        "case {:?}: expected a malformed NextToken to be refused, got {} {:?}",
        "bad NextToken", refused.status, refused.body
    );
    assert_eq!(
        refused.error_code, "BadRequestException",
        "case {:?}: expected BadRequestException, got {:?}",
        "bad NextToken", refused.error_code
    );
}

#[tokio::test]
async fn delete_removes_the_configuration_and_is_idempotent() {
    let emulator = Emulator::new();
    for name in ["kept", "removed"] {
        let reply = emulator.put(&json!({ "Name": name, "tags": { "Env": "dev" } })).await;
        assert_eq!(
            reply.status, 200,
            "case {name:?}: expected the configuration to be created, got {:?}",
            reply.body
        );
    }
    let arn = expected_arn("removed");

    let deleted = emulator.delete("removed").await;
    assert_eq!(
        deleted.status, 204,
        "case {:?}: expected DeletePlaybackConfiguration to answer 204, got {} {:?}",
        "delete", deleted.status, deleted.body
    );

    let got = emulator.get("removed").await;
    assert_eq!(
        got.status, NOT_FOUND_STATUS,
        "case {:?}: expected the read of a deleted configuration to fail as not found, got {} {:?}",
        "read after delete", got.status, got.body
    );
    assert_eq!(
        got.message(),
        configuration_not_found_message("removed"),
        "case {:?}: expected the configuration-miss sentence, got {:?}",
        "read after delete",
        got.message()
    );

    let listed = emulator.list(None, None).await;
    let names: Vec<String> = listed
        .get("/Items")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| item["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        names,
        vec!["kept".to_string()],
        "case {:?}: expected only the surviving configuration, got {names:?}",
        "list after delete"
    );

    // The deleted resource's tags went with it: its ARN names nothing now.
    let tags = emulator.list_tags(&arn).await;
    assert_eq!(
        tags.status, NOT_FOUND_STATUS,
        "case {:?}: expected the deleted resource's ARN to name nothing, got {} {:?}",
        "tags after delete", tags.status, tags.body
    );
    assert_eq!(
        tags.message(),
        RESOURCE_NOT_FOUND_MESSAGE,
        "case {:?}: expected the tagging routes' own not-found sentence, got {:?}",
        "tags after delete",
        tags.message()
    );

    // `@idempotent`: deleting it again answers the same way.
    let again = emulator.delete("removed").await;
    assert_eq!(
        again.status, 204,
        "case {:?}: expected a repeated delete to answer 204, got {} {:?}",
        "delete again", again.status, again.body
    );
}

#[tokio::test]
async fn tags_written_either_way_are_readable_both_ways() {
    let emulator = Emulator::new();
    let created = emulator
        .put(&json!({ "Name": "tagged", "tags": { "Env": "dev" } }))
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: got {:?}",
        "create tagged", created.body
    );
    let arn = created.string("/PlaybackConfigurationArn");

    // Tags written at create time are readable through the tagging surface.
    let listed = emulator.list_tags(&arn).await;
    assert_eq!(
        listed.get("/tags"),
        &json!({ "Env": "dev" }),
        "case {:?}: expected the tags the Put carried, got {:?}",
        "tags at create",
        listed.get("/tags")
    );

    // And tags written through the tagging surface are readable through the
    // resource: one tag set, two ways in.
    let tagged = emulator
        .tag(&arn, json!({ "Team": "video", "Env": "prod" }))
        .await;
    assert_eq!(
        tagged.status, 204,
        "case {:?}: expected TagResource to answer 204, got {} {:?}",
        "tag", tagged.status, tagged.body
    );
    let got = emulator.get("tagged").await;
    assert_eq!(
        got.get("/tags"),
        &json!({ "Env": "prod", "Team": "video" }),
        "case {:?}: expected the merged tag set on the resource, got {:?}",
        "tag",
        got.get("/tags")
    );

    let untagged = emulator.untag(&arn, &["Team", "absent"]).await;
    assert_eq!(
        untagged.status, 204,
        "case {:?}: expected UntagResource to answer 204, got {} {:?}",
        "untag", untagged.status, untagged.body
    );
    assert_eq!(
        emulator.list_tags(&arn).await.get("/tags"),
        &json!({ "Env": "prod" }),
        "case {:?}: expected only the remaining tag",
        "untag"
    );

    // Every tag removed: the resource reports an empty tag map — the member
    // MediaTailor always emits — and its tag listing reports an empty set
    // rather than failing.
    let untagged = emulator.untag(&arn, &["Env"]).await;
    assert_eq!(
        untagged.status, 204,
        "case {:?}: got {} {:?}",
        "untag the rest", untagged.status, untagged.body
    );
    assert_eq!(
        emulator.get("tagged").await.get("/tags"),
        &json!({}),
        "case {:?}: expected an empty tag map on an untagged resource",
        "untag the rest"
    );
    assert_eq!(
        emulator.list_tags(&arn).await.get("/tags"),
        &json!({}),
        "case {:?}: expected an empty tag set",
        "untag the rest"
    );

    // An ARN that names no resource of this service is refused, whatever the
    // shape of the value — including one that ends in a stored configuration's
    // name but whose partition, region or account is not the one the resource's
    // own ARN carries. A tag is addressed by the resource's whole ARN, so an
    // ARN no resource reports addresses nothing.
    for (case, bogus) in [
        ("unknown configuration", expected_arn("never-created")),
        ("another service's ARN", format!("arn:aws:s3:{REGION}:{ACCOUNT}:bucket/demo")),
        ("not an ARN at all", "tagged".to_string()),
        (
            "another account's ARN for a stored name",
            format!("arn:aws:mediatailor:{REGION}:999999999999:playbackConfiguration/tagged"),
        ),
        (
            "another region's ARN for a stored name",
            format!("arn:aws:mediatailor:eu-west-1:{ACCOUNT}:playbackConfiguration/tagged"),
        ),
        (
            "another partition's ARN for a stored name",
            format!("arn:aws-cn:mediatailor:{REGION}:{ACCOUNT}:playbackConfiguration/tagged"),
        ),
    ] {
        for reply in [
            emulator.list_tags(&bogus).await,
            emulator.tag(&bogus, json!({ "Env": "dev" })).await,
            emulator.untag(&bogus, &["Env"]).await,
        ] {
            assert_eq!(
                reply.status, NOT_FOUND_STATUS,
                "case {case:?}: expected the tagging operations to refuse {bogus:?} as not \
                 found, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code, NOT_FOUND_CODE,
                "case {case:?}: expected {NOT_FOUND_CODE}, got {:?}",
                reply.error_code
            );
            assert_eq!(
                reply.message(),
                RESOURCE_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the tagging routes' own not-found sentence, got {:?}",
                reply.message()
            );
        }
    }
}

#[tokio::test]
async fn a_request_that_names_no_storable_configuration_is_refused() {
    let emulator = Emulator::new();

    // A read of a name nothing is stored under fails — it is never a hollow 200.
    let missing = emulator.get("never-created").await;
    assert_eq!(
        missing.status, NOT_FOUND_STATUS,
        "case {:?}: expected the read to fail as not found, got {} {:?}",
        "unknown name", missing.status, missing.body
    );
    assert_eq!(
        missing.error_code, NOT_FOUND_CODE,
        "case {:?}: expected {NOT_FOUND_CODE}, got {:?}",
        "unknown name", missing.error_code
    );
    assert_eq!(
        missing.message(),
        configuration_not_found_message("never-created"),
        "case {:?}: expected the configuration-miss sentence, got {:?}",
        "unknown name",
        missing.message()
    );

    // A `Name` that cannot address a configuration, and a value outside the
    // modelled `InsertionMode` enum, are refused — and nothing is stored.
    for (case, request) in [
        ("an empty name", json!({ "Name": "" })),
        ("a name carrying the path separator", json!({ "Name": "a/b" })),
        (
            "an insertion mode outside the enum",
            json!({ "Name": "bogus-mode", "InsertionMode": "GUIDED_ONLY" }),
        ),
    ] {
        let reply = emulator.put(&request).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected the request to be refused, got {} {:?}",
            reply.status, reply.body
        );
    }

    let listed = emulator.list(None, None).await;
    assert_eq!(
        listed.get("/Items"),
        &json!([]),
        "case {:?}: expected a refused request to store nothing, got {:?}",
        "nothing stored",
        listed.get("/Items")
    );
}

/// Bounds the store refuses to grow past, each row naming the member it bounds
/// and a request one step outside it. Nothing may be stored by a refused
/// request, and a request just inside the bound must still succeed.
#[tokio::test]
async fn a_request_past_a_bound_on_what_is_stored_is_refused() {
    let emulator = Emulator::new();

    // `AdDecisionServerUrl` (documented maximum 25,000 characters) and
    // `VideoContentSourceUrl` (512): the published bound passes, one character
    // past it is refused.
    for (case, member, limit) in [
        ("AdDecisionServerUrl", "AdDecisionServerUrl", 25_000_usize),
        (
            "VideoContentSourceUrl",
            "VideoContentSourceUrl",
            512_usize,
        ),
    ] {
        let at_bound = format!("https://ads.example.com/{}", "a".repeat(limit - 24));
        assert_eq!(at_bound.chars().count(), limit, "the row builds {limit} characters");
        let accepted = emulator
            .put(&json!({ "Name": format!("{case}-at-bound"), member.to_string(): at_bound }))
            .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected the published maximum to be accepted, got {} {:?}",
            accepted.status, accepted.body
        );

        let refused = emulator
            .put(&json!({
                "Name": format!("{case}-past-bound"),
                member.to_string(): format!("https://ads.example.com/{}", "a".repeat(limit)),
            }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected one character past the maximum to be refused, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            emulator.get(&format!("{case}-past-bound")).await.status,
            NOT_FOUND_STATUS,
            "case {case:?}: expected the refused configuration not to be stored"
        );
    }

    // A tag set larger than AWS's 50-tag limit, and a tag key longer than its
    // 128-character limit, are refused on BOTH write paths.
    let many: serde_json::Map<String, Value> = (0..51)
        .map(|index| (format!("k{index}"), json!("v")))
        .collect();
    let long_key = json!({ "k".repeat(129): "v" });
    for (case, tags) in [
        ("51 tags", Value::Object(many)),
        ("a 129-character tag key", long_key),
    ] {
        let refused = emulator
            .put(&json!({ "Name": "over-tagged", "tags": tags.clone() }))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected PutPlaybackConfiguration to refuse it, got {} {:?}",
            refused.status, refused.body
        );

        let created = emulator.put(&json!({ "Name": "tag-bound" })).await;
        let arn = created.string("/PlaybackConfigurationArn");
        let refused = emulator.tag(&arn, tags).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected TagResource to refuse it, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            emulator.list_tags(&arn).await.get("/tags"),
            &json!({}),
            "case {case:?}: expected a refused tag write to store nothing"
        );
    }

    // The caller-sized maps are bounded too: aliases for more dynamic variables
    // than the store holds, and a `FunctionMapping` key outside the modelled
    // `EventName` set.
    let aliases: serde_json::Map<String, Value> = (0..51)
        .map(|index| (format!("player_params.v{index}"), json!({ "a": "1" })))
        .collect();
    for (case, request) in [
        (
            "aliases for 51 dynamic variables",
            json!({ "Name": "too-many-aliases", "ConfigurationAliases": Value::Object(aliases) }),
        ),
        (
            "a lifecycle hook outside EventName",
            json!({ "Name": "bogus-hook", "FunctionMapping": { "PRE_PLAYBACK": "fn-1" } }),
        ),
    ] {
        let refused = emulator.put(&request).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected the request to be refused, got {} {:?}",
            refused.status, refused.body
        );
    }

    // A `FunctionMapping` key the model does name is accepted and round-trips.
    let accepted = emulator
        .put(&json!({
            "Name": "mapped-hook",
            "FunctionMapping": { "PRE_ADS_REQUEST": "fn-1" },
        }))
        .await;
    assert_eq!(
        accepted.status, 200,
        "case {:?}: expected a modelled lifecycle hook to be accepted, got {} {:?}",
        "PRE_ADS_REQUEST", accepted.status, accepted.body
    );
    assert_eq!(
        emulator.get("mapped-hook").await.get("/FunctionMapping"),
        &json!({ "PRE_ADS_REQUEST": "fn-1" }),
        "case {:?}: expected the mapping to round-trip",
        "PRE_ADS_REQUEST"
    );
}

#[tokio::test]
async fn an_empty_tag_map_on_a_put_clears_the_resource_tags() {
    let emulator = Emulator::new();
    let created = emulator
        .put(&json!({ "Name": "cleared", "tags": { "Env": "dev" } }))
        .await;
    let arn = created.string("/PlaybackConfigurationArn");

    // An empty `Tags` map is a tag set with nothing in it, so the replacement
    // leaves the resource untagged — unlike an ABSENT `Tags` member, which says
    // nothing about tags and leaves them alone.
    let replaced = emulator
        .put(&json!({ "Name": "cleared", "tags": {} }))
        .await;
    assert_eq!(
        replaced.get("/tags"),
        &json!({}),
        "case {:?}: expected the tag set to be cleared, got {:?}",
        "empty tag map",
        replaced.get("/tags")
    );
    assert_eq!(
        emulator.list_tags(&arn).await.get("/tags"),
        &json!({}),
        "case {:?}: expected no tags on the resource",
        "empty tag map"
    );
}

#[tokio::test]
async fn the_store_holds_a_bounded_number_of_configurations() {
    let emulator = Emulator::new();
    // The bound the service declares (`crate::state::MAX_PLAYBACK_CONFIGURATIONS`),
    // named here as the number of configurations the store accepts.
    const MAX_PLAYBACK_CONFIGURATIONS: usize = 500;

    for index in 0..MAX_PLAYBACK_CONFIGURATIONS {
        let name = format!("config-{index:04}");
        let reply = emulator.put(&json!({ "Name": name })).await;
        assert_eq!(
            reply.status, 200,
            "case {name:?}: expected configuration {index} to be accepted, got {} {:?}",
            reply.status, reply.body
        );
    }

    // One more NEW name does not fit, and the refusal is the service's modelled
    // client error rather than an exhausted process.
    let refused = emulator.put(&json!({ "Name": "one-too-many" })).await;
    assert_eq!(
        refused.status, 400,
        "case {:?}: expected the store to be full, got {} {:?}",
        "one past the bound", refused.status, refused.body
    );
    assert_eq!(
        refused.error_code, "BadRequestException",
        "case {:?}: expected BadRequestException, got {:?}",
        "one past the bound", refused.error_code
    );

    // Replacing a configuration that is already stored consumes no capacity, so
    // it still succeeds at the bound.
    let replaced = emulator
        .put(&json!({ "Name": "config-0000", "InsertionMode": "PLAYER_SELECT" }))
        .await;
    assert_eq!(
        replaced.status, 200,
        "case {:?}: expected a replacement to be accepted at the bound, got {} {:?}",
        "replace at the bound", replaced.status, replaced.body
    );

    // And deleting one releases capacity for a new name.
    assert_eq!(
        emulator.delete("config-0001").await.status,
        204,
        "case {:?}: expected the delete to answer 204",
        "release capacity"
    );
    let accepted = emulator.put(&json!({ "Name": "one-too-many" })).await;
    assert_eq!(
        accepted.status, 200,
        "case {:?}: expected the released capacity to be reusable, got {} {:?}",
        "release capacity", accepted.status, accepted.body
    );
}

/// The configuration containers every projection of a playback configuration reports,
/// each declared by `PutPlaybackConfigurationResponse`,
/// `GetPlaybackConfigurationResponse` and the `PlaybackConfiguration` list item alike
/// (`smithy_query(query="shape",shape="GetPlaybackConfigurationResponse")`).
const CONFIGURATION_CONTAINERS: [&str; 7] = [
    "AdConditioningConfiguration",
    "AvailSuppression",
    "BeaconingConfiguration",
    "Bumper",
    "CdnConfiguration",
    "LivePreRollConfiguration",
    "ManifestProcessingRules",
];

/// What each of [`CONFIGURATION_CONTAINERS`] holds for a configuration whose write named
/// nothing for it: the empty container where none of its own members carries a documented
/// value, and the documented setting where one does — `AvailSuppression$Mode` ("By
/// default, ad suppression is off"), `AdMarkerPassthrough$Enabled` (the member's modelled
/// `@default` of `false`), `ClientSideBeaconingConfiguration$ReportingMode` ("If you omit
/// BeaconingConfiguration or ClientSide entirely, MediaTailor uses INSIGHTS") and
/// `AdConditioningConfiguration$StreamingMediaFileConditioning`, which is `@required` of
/// its container and conditions the ads unless they are already preconditioned.
fn default_containers() -> Value {
    json!({
        "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "TRANSCODE" },
        "AvailSuppression": { "Mode": "OFF" },
        "BeaconingConfiguration": { "ClientSide": { "ReportingMode": "INSIGHTS" } },
        "Bumper": {},
        "CdnConfiguration": {},
        "LivePreRollConfiguration": {},
        "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": false } },
    })
}

/// `expected` with the default of every container it does not name, so a row states only
/// the containers it is about.
fn containers_with_defaults(expected: &Value) -> Value {
    let mut containers = default_containers();
    let into = containers.as_object_mut().expect("an object");
    for (member, value) in expected.as_object().expect("an object") {
        into.insert(member.clone(), value.clone());
    }
    containers
}

#[tokio::test]
async fn every_projection_reports_every_container_at_its_effective_setting() {
    // RULE: a playback configuration holds a value for each of its configuration
    // containers whether or not the write named it — the write's own value, or the
    // service's where the write named none — so every projection of the configuration
    // (the write's echo, the read and the list item) reports every container, and a
    // client reading one of them finds the EFFECTIVE setting rather than nothing.
    //
    // The rows differ along what the rule generalises over: how much of a container the
    // write names (none of it, the container with nothing in it, some of its members, all
    // of them) and whether the value it names is the service's own or another.
    let emulator = Emulator::new();
    let rows: [(&str, Value, Value); 6] = [
        ("no container named at all", json!({}), json!({})),
        (
            "an avail suppression with no mode in it",
            json!({ "AvailSuppression": { "Value": "00:00:30" } }),
            json!({ "AvailSuppression": { "Mode": "OFF", "Value": "00:00:30" } }),
        ),
        (
            "empty containers",
            json!({ "ManifestProcessingRules": {}, "BeaconingConfiguration": {}, "Bumper": {} }),
            json!({}),
        ),
        (
            "beaconing named without a ClientSide object",
            json!({ "BeaconingConfiguration": {} }),
            json!({}),
        ),
        (
            "a setting named AWAY from the service default",
            json!({
                "AvailSuppression": { "Mode": "BEHIND_LIVE_EDGE" },
                "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": true } },
                "BeaconingConfiguration": { "ClientSide": { "ReportingMode": "DISABLED" } },
                "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "NONE" },
            }),
            json!({
                "AvailSuppression": { "Mode": "BEHIND_LIVE_EDGE" },
                "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": true } },
                "BeaconingConfiguration": { "ClientSide": { "ReportingMode": "DISABLED" } },
                "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "NONE" },
            }),
        ),
        (
            "every container named in full",
            json!({
                "CdnConfiguration": {
                    "AdSegmentUrlPrefix": "https://ads.cdn.example.com",
                    "ContentSegmentUrlPrefix": "https://content.cdn.example.com",
                },
                "Bumper": {
                    "StartUrl": "https://cdn.example.com/start.mp4",
                    "EndUrl": "https://cdn.example.com/end.mp4",
                },
                "LivePreRollConfiguration": {
                    "AdDecisionServerUrl": "https://ads.example.com/preroll",
                    "MaxDurationSeconds": 15,
                },
                "AvailSuppression": {
                    "Mode": "AFTER_LIVE_EDGE",
                    "Value": "00:00:10",
                    "FillPolicy": "PARTIAL_AVAIL",
                },
                "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": true } },
                "BeaconingConfiguration": {
                    "ClientSide": {
                        "ReportingMode": "INSIGHTS",
                        "AdditionalEventTypes": ["MUTE", "PAUSE"],
                    },
                },
                "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "TRANSCODE" },
            }),
            json!({
                "CdnConfiguration": {
                    "AdSegmentUrlPrefix": "https://ads.cdn.example.com",
                    "ContentSegmentUrlPrefix": "https://content.cdn.example.com",
                },
                "Bumper": {
                    "StartUrl": "https://cdn.example.com/start.mp4",
                    "EndUrl": "https://cdn.example.com/end.mp4",
                },
                "LivePreRollConfiguration": {
                    "AdDecisionServerUrl": "https://ads.example.com/preroll",
                    "MaxDurationSeconds": 15,
                },
                "AvailSuppression": {
                    "Mode": "AFTER_LIVE_EDGE",
                    "Value": "00:00:10",
                    "FillPolicy": "PARTIAL_AVAIL",
                },
                "ManifestProcessingRules": { "AdMarkerPassthrough": { "Enabled": true } },
                "BeaconingConfiguration": {
                    "ClientSide": {
                        "ReportingMode": "INSIGHTS",
                        "AdditionalEventTypes": ["MUTE", "PAUSE"],
                    },
                },
                "AdConditioningConfiguration": { "StreamingMediaFileConditioning": "TRANSCODE" },
            }),
        ),
    ];

    for (case, named, expected) in rows {
        let name = format!("containers-{}", case.replace(' ', "-"));
        let mut request = json!({ "Name": &name });
        for (member, value) in named.as_object().expect("an object row") {
            request[member] = value.clone();
        }
        let put = emulator.put(&request).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected the write to succeed, got {} {:?}",
            put.status, put.body
        );
        let got = emulator.get(&name).await;
        assert_eq!(
            got.status, 200,
            "case {case:?}: expected the read to succeed, got {} {:?}",
            got.status, got.body
        );
        let listed = emulator.list(Some(100), None).await;
        let item = listed
            .get("/Items")
            .as_array()
            .expect("Items is a list")
            .iter()
            .find(|item| item.get("Name") == Some(&json!(&name)))
            .cloned()
            .unwrap_or(Value::Null);

        let containers = containers_with_defaults(&expected);
        for member in CONFIGURATION_CONTAINERS {
            let expected = &containers[member];
            for (source, body) in [
                ("the write", &put.body),
                ("the read", &got.body),
                ("the list item", &item),
            ] {
                assert_eq!(
                    body.get(member),
                    Some(expected),
                    "case {case:?}: expected {source} to report {member} {expected:?}, got {:?}",
                    body.get(member)
                );
            }
        }
    }
}

/// The endpoint-prefix members every projection of a playback configuration carries, as
/// JSON pointers: the playback and session-initialization prefixes with their dual-stack
/// twins, and the manifest prefix of each of the HLS and DASH containers with theirs
/// (`smithy_query(query="shape",shape="GetPlaybackConfigurationResponse")`).
const ENDPOINT_PREFIXES: [(&str, &str); 8] = [
    ("/PlaybackEndpointPrefix", ""),
    ("/DualStackPlaybackEndpointPrefix", ""),
    ("/SessionInitializationEndpointPrefix", "/v1/session/"),
    (
        "/DualStackSessionInitializationEndpointPrefix",
        "/v1/session/",
    ),
    ("/HlsConfiguration/ManifestEndpointPrefix", "/v1/master/"),
    (
        "/HlsConfiguration/DualStackManifestEndpointPrefix",
        "/v1/master/",
    ),
    ("/DashConfiguration/ManifestEndpointPrefix", "/v1/dash/"),
    (
        "/DashConfiguration/DualStackManifestEndpointPrefix",
        "/v1/dash/",
    ),
];

/// The authority and the rest of an `https` prefix, which is what the endpoint assertions
/// are about.
fn split_prefix(case: &str, pointer: &str, prefix: &str) -> (String, String) {
    let rest = prefix.strip_prefix("https://").unwrap_or_else(|| {
        panic!("case {case:?}: expected {pointer} to be fetched over TLS, got {prefix:?}")
    });
    match rest.split_once('/') {
        Some((authority, path)) => (authority.to_string(), format!("/{path}")),
        None => (rest.to_string(), String::new()),
    }
}

/// One address a client reaches this emulator at and the address the endpoint prefixes
/// must then name: the authority the request's URI names, the `Host` header it carries
/// (`None` sends none at all, as an absolute-form request does), the base this emulator is
/// served at when it is served on one, and the authority the prefixes must announce.
struct Addressing {
    case: &'static str,
    authority: &'static str,
    host_header: Option<&'static str>,
    served: Option<&'static str>,
    announced: &'static str,
}

#[tokio::test]
async fn the_endpoint_prefixes_announce_the_address_this_emulator_answers_on() {
    // RULE: the playback, session-initialization and manifest endpoint prefixes a
    // configuration reports are addresses a player DIALS afterwards, so each names the
    // address this emulator is reached on — never a host AWS publishes its own endpoints
    // at, which resolves nowhere near this process — with the identity of the
    // configuration carried in the path.
    //
    // The rows differ along the shape of that address and where the request carries it,
    // including a request that states it on an absolute-form URI and carries no Host
    // header at all, and one that addressed one of AWS's own hosts on an emulator served
    // on a port.
    let rows: [Addressing; 6] = [
        Addressing {
            case: "an IPv4 literal with the data port",
            authority: "127.0.0.1:9297",
            host_header: Some("127.0.0.1:9297"),
            served: None,
            announced: "127.0.0.1:9297",
        },
        Addressing {
            case: "an IPv4 literal on the default port",
            authority: "127.0.0.1",
            host_header: Some("127.0.0.1"),
            served: None,
            announced: "127.0.0.1",
        },
        Addressing {
            case: "a loopback name",
            authority: "localhost:9297",
            host_header: Some("localhost:9297"),
            served: None,
            announced: "localhost:9297",
        },
        Addressing {
            case: "a bracketed IPv6 literal",
            authority: "[::1]:9297",
            host_header: Some("[::1]:9297"),
            served: None,
            announced: "[::1]:9297",
        },
        Addressing {
            case: "no Host header, the endpoint on an absolute-form URI",
            authority: "127.0.0.1:39355",
            host_header: None,
            served: None,
            announced: "127.0.0.1:39355",
        },
        Addressing {
            case: "an AWS hostname on an emulator served on a port",
            authority: API_HOST,
            host_header: Some(API_HOST),
            served: Some("https://[::1]:443"),
            announced: "[::1]:443",
        },
    ];

    for Addressing {
        case,
        authority,
        host_header,
        served,
        announced,
    } in rows
    {
        let emulator = match served {
            Some(base) => Emulator::served_at(base),
            None => Emulator::new(),
        };
        let name = "announced";
        let put = emulator
            .request_at(
                "PUT",
                &format!("https://{authority}/playbackConfiguration"),
                Some(json!({ "Name": name })),
                host_header,
            )
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected the write to succeed, got {} {:?}",
            put.status, put.body
        );
        // The read is made through the service's own API host, so what it reports is the
        // stored prefix rather than anything read off the reading request.
        let got = emulator.get(name).await;

        for (pointer, segment) in ENDPOINT_PREFIXES {
            let prefix = put.string(pointer);
            let (reported, path) = split_prefix(case, pointer, &prefix);
            assert_eq!(
                reported, announced,
                "case {case:?}: expected {pointer} to be announced at {announced:?}, got \
                 {prefix:?}"
            );
            // The point of the rule: the announced host is not one AWS publishes
            // endpoints at, because this process does not answer on those names.
            for suffix in [".amazonaws.com", ".api.aws", ".on.aws"] {
                assert!(
                    !reported.ends_with(suffix),
                    "case {case:?}: expected {pointer} not to name an AWS endpoint host, got \
                     {reported:?}"
                );
            }
            if segment.is_empty() {
                assert!(
                    path.is_empty(),
                    "case {case:?}: expected {pointer} to be the bare playback endpoint, got \
                     {prefix:?}"
                );
            } else {
                assert!(
                    path.starts_with(segment) && path.ends_with(&format!("/{name}/")),
                    "case {case:?}: expected {pointer} to carry {segment:?} and end in the \
                     configuration name, got {prefix:?}"
                );
            }
            assert_eq!(
                got.string(pointer),
                prefix,
                "case {case:?}: expected the read to report the stored {pointer} unchanged, got \
                 {:?}",
                got.get(pointer)
            );
        }
    }
}

#[tokio::test]
async fn an_unserved_emulator_announces_the_host_aws_publishes_the_endpoints_on() {
    // RULE: an emulator served on no port at all has no own address to announce, so a
    // caller that resolves AWS's own hostnames is told the host AWS itself publishes a
    // configuration's ad-insertion endpoints on: the configuration's generated label, the
    // labels that name this service in the Region the caller signed for, and the partition
    // DNS suffix — `amazonaws.com` single-stack, `api.aws` dual-stack.
    //
    // The rows differ in the configuration, so the generated label is a per-configuration
    // value rather than a constant.
    let emulator = Emulator::new();
    // How many characters the generated host label of such a host is written as
    // (`crate::state::configuration_endpoints`).
    const HOST_LABEL_CHARS: usize = 28;
    let mut labels: BTreeSet<String> = BTreeSet::new();

    for case in ["unserved-a", "unserved-b"] {
        let put = emulator.put(&json!({ "Name": case })).await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: expected the write to succeed, got {} {:?}",
            put.status, put.body
        );
        for (pointer, _) in ENDPOINT_PREFIXES {
            let prefix = put.string(pointer);
            let (authority, _) = split_prefix(case, pointer, &prefix);
            let dual_stack = pointer.contains("DualStack");
            let expected_tail = if dual_stack {
                format!(".mediatailor.{REGION}.api.aws")
            } else {
                format!(".mediatailor.{REGION}.amazonaws.com")
            };
            assert!(
                authority.ends_with(&expected_tail),
                "case {case:?}: expected {pointer} on a host ending in {expected_tail:?}, got \
                 {authority:?}"
            );
            let label = authority
                .split('.')
                .next()
                .expect("a host carries a first label");
            assert!(
                label.len() == HOST_LABEL_CHARS
                    && label
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "case {case:?}: expected {pointer} to name the configuration by a \
                 {HOST_LABEL_CHARS}-character hexadecimal label, got {label:?}"
            );
            labels.insert(label.to_string());
        }
    }
    assert_eq!(
        labels.len(),
        2,
        "expected each configuration to carry its own generated host label, got {labels:?}"
    );
}
