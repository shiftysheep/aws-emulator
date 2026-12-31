// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of a member this service needs a value for, reached from every handler
//! that has one.
//!
//! RULE: for a member this service cannot do without a value for, a request that bound
//! NOTHING is as unserveable as one that bound a value the member's shape does not admit —
//! both are the same single finding, so both earn the very same refusal (`BadRequestException`,
//! HTTP 400, naming that member), and nothing is recorded; a value the shape admits is served
//! and recorded EXACTLY as it was bound.
//!
//! WHAT THIS SUITE ADDS to the ones beside it: `send_voice_message_member_forms.rs` and
//! `blank_value_is_decided_once.rs` span the forms a BOUND value arrives in, member by member,
//! so the rows here do not repeat them — this suite pins the OTHER half, that an ABSENT value
//! earns that same one answer, and pins it through an operation for each of the handlers that
//! reads such a member: `CreateConfigurationSet` (`ConfigurationSetName`, the
//! `WordCharactersWithDelimiters` form), `CreateConfigurationSetEventDestination`
//! (`EventDestinationName`, the `NonEmptyString` form) and `SendVoiceMessage`
//! (`DestinationPhoneNumber`, that same form) —
//! `smithy_query(query="shape",shape="CreateConfigurationSetRequest,CreateConfigurationSetEventDestinationRequest,SendVoiceMessageRequest",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`.
//! The rows differ along what the rule generalises over: which handler read the member, which
//! shape's form it is held to, whether a value bound at all, and the class of character the
//! form turns on.
//!
//! The expected sentence is derived FROM THE RULE ([`one_sentence`]) rather than asked of the
//! module that words it, which would compare that module with itself.
//!
//! The suite drives the real `restJson1` router, so these are the bytes an AWS SDK
//! `pinpoint-sms-voice` client sends.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The configuration set every event-destination row attaches its destination to, so the
/// `{ConfigurationSetName}` label of those requests is usable and the member under test is the
/// only parameter that can fail.
const PARENT_SET: &str = "needed-member-parent";

/// One HTTP answer: the status and the parsed JSON body (`Value::Null` when empty).
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The `__type` discriminator of a `restJson1` error envelope, or `""` on a success.
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The detail text under the member this service reports it in.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

/// The emulator under test, over the one shared engine the suite also reads the record of a
/// sent message from: this API models no reader for sent messages, so the store is the only
/// place that record is observable.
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
        // The account holds the entitlement this API's resource-scoped actions need, so a row
        // whose value the shape admits reaches the store rather than the authorization refusal
        // (`legacy_surface_authorization.rs` owns that half).
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// Send one request and read the answer back.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://sms-voice.pinpoint.us-east-1.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/sms-voice/aws4_request, \
                 SignedHeaders=host, Signature=00",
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
        Answer { status, body }
    }

    /// Drive `site`'s operation with `value` bound to the member under test, or with that
    /// member absent from the request altogether (`None`).
    ///
    /// Every other parameter of each request is usable, so the member under test is the only
    /// one that can be refused.
    async fn bind(&self, site: Site, value: Option<&str>) -> Answer {
        let mut body = match site {
            Site::ConfigurationSetName | Site::EventDestinationName => json!({}),
            // `Content` carries exactly one body, so the send fails on the destination rather
            // than on what it was asked to say.
            Site::DestinationPhoneNumber => {
                json!({ "Content": { "PlainTextMessage": { "Text": "hello" } } })
            }
        };
        if let Some(value) = value {
            body[site.member()] = json!(value);
        }
        self.call("POST", &site.path(), Some(body)).await
    }

    /// The values `site`'s operation has recorded so far, as this service reports them back.
    async fn recorded(&self, site: Site) -> Vec<String> {
        match site {
            Site::ConfigurationSetName => self
                .reported("GET", "/v1/sms-voice/configuration-sets", "ConfigurationSets")
                .await
                .iter()
                .map(|name| name.as_str().unwrap_or_default().to_string())
                .collect(),
            Site::EventDestinationName => self
                .reported(
                    "GET",
                    &format!("/v1/sms-voice/configuration-sets/{PARENT_SET}/event-destinations"),
                    "EventDestinations",
                )
                .await
                .iter()
                .map(|destination| {
                    destination
                        .get("Name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect(),
            // No operation of this model reports a sent message, so its record is read where
            // the send wrote it.
            Site::DestinationPhoneNumber => self
                .engine
                .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
                .lock()
                .sent_messages
                .iter()
                .filter_map(|message| message.destination_phone_number.clone())
                .collect(),
        }
    }

    /// The list one reader reports under `member`, read back over the wire.
    async fn reported(&self, method: &str, path: &str, member: &str) -> Vec<Value> {
        let answer = self.call(method, path, None).await;
        assert_eq!(
            answer.status, 200,
            "reading {path:?} must be served, got {} {}",
            answer.status, answer.body
        );
        answer
            .body
            .get(member)
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("the answer to {path:?} must carry {member}"))
            .clone()
    }
}

/// One handler that reads a member this service needs a value for.
#[derive(Debug, Clone, Copy)]
enum Site {
    /// `CreateConfigurationSet`'s `ConfigurationSetName`: the key the set is filed under, held
    /// to the `WordCharactersWithDelimiters` form.
    ConfigurationSetName,
    /// `CreateConfigurationSetEventDestination`'s `EventDestinationName`: the key the
    /// destination is filed under within its set, held to the `NonEmptyString` form.
    EventDestinationName,
    /// `SendVoiceMessage`'s `DestinationPhoneNumber`: the recipient there is no message
    /// without, held to that same form.
    DestinationPhoneNumber,
}

impl Site {
    /// The modelled member name the site's handler reads — and so the name its refusal reports.
    fn member(self) -> &'static str {
        match self {
            Self::ConfigurationSetName => "ConfigurationSetName",
            Self::EventDestinationName => "EventDestinationName",
            Self::DestinationPhoneNumber => "DestinationPhoneNumber",
        }
    }

    /// The route the site's operation is bound to.
    fn path(self) -> String {
        match self {
            Self::ConfigurationSetName => "/v1/sms-voice/configuration-sets".to_string(),
            Self::EventDestinationName => {
                format!("/v1/sms-voice/configuration-sets/{PARENT_SET}/event-destinations")
            }
            Self::DestinationPhoneNumber => "/v1/sms-voice/voice/message".to_string(),
        }
    }

    /// Values the member's shape does NOT admit, as `(what makes the row different, value)` —
    /// one per class the form turns on, the exhaustive tables being
    /// `send_voice_message_member_forms.rs`'s and `blank_value_is_decided_once.rs`'s.
    fn rejected(self) -> &'static [(&'static str, &'static str)] {
        match self {
            // The name form admits word characters written with delimiters, so a value
            // carrying anything else, or spelling no word, is outside it.
            Self::ConfigurationSetName => &[
                ("the empty value", ""),
                ("whitespace alone", "   "),
                ("an inner space", "needed member"),
                ("punctuation", "needed-member!!"),
                ("delimiters alone", "-.-"),
            ],
            // The non-empty form admits a value carrying content, so the empty value and
            // whitespace alone are outside it.
            Self::EventDestinationName | Self::DestinationPhoneNumber => &[
                ("the empty value", ""),
                ("one tab", "\t"),
                ("several kinds of whitespace", " \t\r\n "),
            ],
        }
    }

    /// Values the member's shape admits, each distinct so a row is never refused as a repeat
    /// of the row before it.
    fn admitted(self) -> &'static [&'static str] {
        match self {
            Self::ConfigurationSetName => &["needed-member-set", "Needed_member.2026-b"],
            Self::EventDestinationName => &["events", "events.2026-b"],
            // A value carrying content is admitted as bound, padding included.
            Self::DestinationPhoneNumber => &["+12065550100", "  +12065550101  "],
        }
    }
}

/// The ONE sentence this service refuses a request with for a parameter its own validation
/// cannot use, naming `member`.
///
/// This is the RULE, written out here independently of the module that words it: the layer
/// names a parameter by its own spelling, which is the modelled member name with its first
/// character lowercased.
fn one_sentence(member: &str) -> String {
    let mut characters = member.chars();
    let spelled: String = match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    };
    format!("The following parameter is null, empty or invalid: ['{spelled}']")
}

/// Assert one answer is the refusal the rule words for `site`'s member.
fn assert_refused(site: Site, case: &str, answer: &Answer) {
    let expected = one_sentence(site.member());
    assert_eq!(
        answer.status, 400,
        "case {case:?} at {site:?}: expected HTTP 400, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "BadRequestException",
        "case {case:?} at {site:?}: expected the modelled BadRequestException, got {}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?} at {site:?}: expected the message {expected:?}, got {}",
        answer.body
    );
}

/// RULE: a member this service needs a value for earns the one refusal both when the request
/// bound nothing at all and when it bound a value the member's shape does not admit, in every
/// handler that reads such a member — and a value the shape admits is served and recorded
/// exactly as it was bound.
#[tokio::test]
async fn a_needed_member_reads_the_same_way_in_every_handler_that_has_one() {
    let harness = Harness::new();

    let parent = harness
        .bind(Site::ConfigurationSetName, Some(PARENT_SET))
        .await;
    assert_eq!(
        parent.status, 200,
        "the parent configuration set must be created, got {} {}",
        parent.status, parent.body
    );

    for site in [
        Site::ConfigurationSetName,
        Site::EventDestinationName,
        Site::DestinationPhoneNumber,
    ] {
        let mut expected = harness.recorded(site).await;
        expected.sort();

        // The absent member, and every value outside the shape's form, are answered
        // identically — one finding, one refusal — and none of them records anything.
        let absent = harness.bind(site, None).await;
        assert_refused(site, "the member absent", &absent);
        for (case, value) in site.rejected() {
            let answer = harness.bind(site, Some(value)).await;
            let case = format!("{case} ({value:?})");
            assert_refused(site, &case, &answer);
            assert_eq!(
                (answer.status, answer.error_code(), answer.message()),
                (absent.status, absent.error_code(), absent.message()),
                "case {case:?} at {site:?}: an unadmitted value must earn the answer an \
                 absent member earns, got {} and {}",
                answer.body,
                absent.body
            );
        }
        let mut after_refusals = harness.recorded(site).await;
        after_refusals.sort();
        assert_eq!(
            after_refusals, expected,
            "at {site:?}: a refused request must record nothing, expected {expected:?}, got \
             {after_refusals:?}"
        );

        // A value the shape admits is served, and what it recorded is the value as bound.
        for value in site.admitted() {
            let answer = harness.bind(site, Some(value)).await;
            assert_eq!(
                answer.status, 200,
                "case {value:?} at {site:?}: an admitted value must be served, got {} {}",
                answer.status, answer.body
            );
            expected.push((*value).to_string());
            expected.sort();
            let mut observed = harness.recorded(site).await;
            observed.sort();
            assert_eq!(
                observed, expected,
                "case {value:?} at {site:?}: expected {expected:?} recorded, got {observed:?}"
            );
        }
    }
}
