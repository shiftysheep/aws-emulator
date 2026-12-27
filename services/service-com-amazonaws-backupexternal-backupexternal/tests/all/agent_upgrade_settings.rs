// SPDX-License-Identifier: CC0-1.0

//! The per-appliance daily auto-upgrade settings, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * `PutAgentUpgradeSettings` PERSISTS the daily window on the appliance it names, and
//!   `GetAgentUpgradeSettings` reports exactly what the last accepted put stored — for
//!   every admissible window, wrap-around and the published hour bounds included;
//! * a put that disables auto-upgrade stores no window, because the hours of such a
//!   request are ignored;
//! * a put that enables auto-upgrade without both hours, or with a window shorter than an
//!   hour, is REFUSED with the sentence that operation's own validation rule is worded by —
//!   the members at fault and what they have to satisfy, and nothing of the error shape's
//!   own description — and leaves the stored settings as they were;
//! * a put refused for an hour outside the published range leaves the window that stood
//!   standing, and the appliance still takes an admissible window afterwards, and is refused
//!   with the sentence AWS words a broken bound by — the member as the wire spells it and the
//!   bound the model publishes, with NOTHING of the hour the request submitted;
//! * an appliance nobody has configured reports auto-upgrade off and no window;
//! * the settings belong to ONE appliance: configuring one says nothing about another;
//! * an `ApplianceArn` this emulator holds no appliance for is refused (404
//!   `ResourceNotFoundException`) by both operations, never answered with a hollow 200;
//! * an appliance on its way out holds no configuration a caller can change (409
//!   `ConflictException`).
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness, and a case that has
//! to cross a transition's span advances it.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::{
    ComAmazonawsBackupexternalBackupexternalState as ApplianceStore, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "ap-south-1";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// The bounds `HourOfDayUtc` publishes (`@range(min: 0, max: 23)`), as
/// `smithy_query(query="shape",shape="HourOfDayUtc")` gives them.
const FIRST_HOUR_UTC: i64 = 0;
/// See [`FIRST_HOUR_UTC`].
const LAST_HOUR_UTC: i64 = 23;

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // Every case decides its own time: with the clock stopped, no transition falls due
        // until a case advances it, so a status asserted here cannot depend on how fast the
        // host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router, engine }
    }

    /// Move this emulator's clock on past a transition's span, which is how a case crosses
    /// one without waiting for it.
    fn settle(&self) {
        ::service_common::clock::advance(
            &*self.engine,
            state::TRANSITION_SPAN + Duration::from_secs(1),
        )
        .expect("the in-memory engine holds a clock");
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    /// Create an appliance that must be accepted, answering its `ApplianceArn`.
    async fn create_appliance(&self, name: &str) -> String {
        let answer = self
            .call(
                "POST",
                "/appliances/appliance",
                Some(json!({
                    "ApplianceName": name,
                    "EnvironmentType": "EC2",
                    "ApplianceIamRoleArn": ROLE_ARN,
                    "NodeFaultTolerance": 1,
                    "NetworkConfiguration": {
                        "SubnetGateway": "10.0.0.1",
                        "SubnetMask": "255.255.255.0",
                        "DnsServers": ["10.0.0.2"],
                        "NtpServers": ["10.0.0.3"],
                    },
                })),
            )
            .await;
        answer.expect_status(name, 201);
        answer.text(name, "ApplianceArn")
    }

    async fn put_settings(&self, appliance_arn: &str, body: Value) -> Answer {
        self.call(
            "PUT",
            &format!(
                "/appliances/appliance/{}/agent-upgrade-settings",
                encoded(appliance_arn)
            ),
            Some(body),
        )
        .await
    }

    async fn get_settings(&self, appliance_arn: &str) -> Answer {
        self.call(
            "GET",
            &format!(
                "/appliances/appliance/{}/agent-upgrade-settings",
                encoded(appliance_arn)
            ),
            None,
        )
        .await
    }

    /// The settings `GetAgentUpgradeSettings` reports, as the triple every case compares:
    /// `EnableAutoUpgrade`, `StartHourUtc`, `EndHourUtc`.
    async fn reported_settings(&self, case: &str, appliance_arn: &str) -> Settings {
        let answer = self.get_settings(appliance_arn).await;
        answer.expect_status(case, 200);
        Settings::from_document(case, &answer.document)
    }

    /// Record one node on the stored appliance, as a node that came up on it.
    ///
    /// A node registers itself out of band — no operation of this model registers one — so a
    /// case that needs an appliance whose deletion WAITS for a node to confirm it records that
    /// node in the store directly, the way the sibling suites arrange a state no operation
    /// reaches.
    fn register_node(&self, appliance_arn: &str) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.nodes.push(state::ApplianceNode::registered(
            state::node_arn(REGION, "00000000-0000-0000-0000-000000000000"),
            "10.0.1.0".to_string(),
            Some("1.2.3".to_string()),
            SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        ));
    }

    async fn delete_appliance(&self, case: &str, appliance_arn: &str) {
        let answer = self
            .call(
                "DELETE",
                &format!("/appliances/appliance/{}", encoded(appliance_arn)),
                None,
            )
            .await;
        answer.expect_status(case, 200);
    }
}

/// The three members `GetAgentUpgradeSettings` answers with.
#[derive(Debug, PartialEq, Eq)]
struct Settings {
    enable_auto_upgrade: bool,
    start_hour_utc: Option<i64>,
    end_hour_utc: Option<i64>,
}

impl Settings {
    /// Auto-upgrade off, with no window — what an appliance nobody configured reports.
    fn off() -> Self {
        Self {
            enable_auto_upgrade: false,
            start_hour_utc: None,
            end_hour_utc: None,
        }
    }

    /// Auto-upgrade on, over the daily window `start_hour_utc`..`end_hour_utc`.
    fn window(start_hour_utc: i64, end_hour_utc: i64) -> Self {
        Self {
            enable_auto_upgrade: true,
            start_hour_utc: Some(start_hour_utc),
            end_hour_utc: Some(end_hour_utc),
        }
    }

    fn from_document(case: &str, document: &Value) -> Self {
        Self {
            enable_auto_upgrade: document["EnableAutoUpgrade"].as_bool().unwrap_or_else(|| {
                panic!("case {case:?}: expected an EnableAutoUpgrade, got {document}")
            }),
            start_hour_utc: document["StartHourUtc"].as_i64(),
            end_hour_utc: document["EndHourUtc"].as_i64(),
        }
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':'])
            .next()
            .unwrap_or(raw)
            .to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }
}

/// Percent-encode the one reserved character an `ApplianceArn` carries so the whole ARN
/// fits the single URI label these operations bind it to: `:` is a path delimiter
/// (RFC 3986 section 2.2).
fn encoded(appliance_arn: &str) -> String {
    appliance_arn.replace('%', "%25").replace(':', "%3A")
}

/// A `PutAgentUpgradeSettings` body: the `@required` `EnableAutoUpgrade`, plus whichever
/// hours the case carries.
fn put_body(enable: bool, start_hour_utc: Option<i64>, end_hour_utc: Option<i64>) -> Value {
    let mut body = json!({ "EnableAutoUpgrade": enable });
    if let Some(start) = start_hour_utc {
        body["StartHourUtc"] = json!(start);
    }
    if let Some(end) = end_hour_utc {
        body["EndHourUtc"] = json!(end);
    }
    body
}

/// Every put the published bounds of `HourOfDayUtc` refuse at the REQUEST boundary: one
/// below and one past each bound, on either member, and both members past the last bound —
/// each with the WHOLE sentence its refusal carries.
///
/// A refusal for a value outside a declared bound states the member as the wire spells it
/// and the bound the model publishes, and NOTHING of the value the request submitted: the
/// clause is the requirement, not an echo of the request.
///
/// One list, read by every case that asserts what such a refusal leaves behind, so the rows
/// cannot drift apart from each other when the published bounds change.
fn hours_outside_the_published_range() -> [(&'static str, Value, String); 5] {
    [
        (
            "a start hour below the first published one",
            put_body(true, Some(FIRST_HOUR_UTC - 1), Some(6)),
            refusal(&[at_least_clause("startHourUtc", FIRST_HOUR_UTC)]),
        ),
        (
            "a start hour past the last published one",
            put_body(true, Some(LAST_HOUR_UTC + 1), Some(6)),
            refusal(&[at_most_clause("startHourUtc", LAST_HOUR_UTC)]),
        ),
        (
            "an end hour below the first published one",
            put_body(true, Some(6), Some(FIRST_HOUR_UTC - 1)),
            refusal(&[at_least_clause("endHourUtc", FIRST_HOUR_UTC)]),
        ),
        (
            "an end hour past the last published one",
            put_body(true, Some(6), Some(LAST_HOUR_UTC + 1)),
            refusal(&[at_most_clause("endHourUtc", LAST_HOUR_UTC)]),
        ),
        (
            "both hours past the last published one",
            put_body(true, Some(LAST_HOUR_UTC + 1), Some(LAST_HOUR_UTC + 2)),
            refusal(&[
                at_most_clause("startHourUtc", LAST_HOUR_UTC),
                at_most_clause("endHourUtc", LAST_HOUR_UTC),
            ]),
        ),
    ]
}

/// AWS's envelope over the clauses one refusal states, as every other suite of this crate
/// states it ([`crate::validation_envelope::refusal`]).
fn refusal(clauses: &[String]) -> String {
    crate::validation_envelope::refusal(clauses)
}

/// The clause a value PAST a published maximum earns.
fn at_most_clause(member: &str, max: i64) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have value less than \
         or equal to {max}"
    )
}

/// The clause a value BELOW a published minimum earns.
fn at_least_clause(member: &str, min: i64) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have value greater \
         than or equal to {min}"
    )
}

/// An `ApplianceArn` of the modelled form that nothing minted.
fn unminted_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:appliance:00000000-0000-4000-8000-000000000000",
        ::engine::emulator_account_id()
    )
}

#[tokio::test]
async fn an_unconfigured_appliance_reports_auto_upgrade_off() {
    let emulator = Emulator::new();
    for name in ["pending-appliance", "available-appliance"] {
        let arn = emulator.create_appliance(name).await;
        if name == "available-appliance" {
            emulator.settle();
        }
        assert_eq!(
            emulator.reported_settings(name, &arn).await,
            Settings::off(),
            "case {name:?}: an appliance nobody configured must report auto-upgrade off \
             with no window"
        );
    }
}

#[tokio::test]
async fn an_accepted_put_is_what_a_later_read_reports() {
    let emulator = Emulator::new();
    let arn = emulator.create_appliance("configured").await;

    // Every row is a window the operation's own rules admit: the two hours differ, so the
    // window is at least an hour long, and a window that opens later in the day than it
    // closes wraps around. The bounds are `HourOfDayUtc`'s published ones.
    let accepted: [(&str, Value, Settings); 7] = [
        (
            "a window inside the day",
            put_body(true, Some(2), Some(6)),
            Settings::window(2, 6),
        ),
        (
            "a window that wraps around midnight",
            put_body(true, Some(22), Some(4)),
            Settings::window(22, 4),
        ),
        (
            "the widest window, between both published bounds",
            put_body(true, Some(FIRST_HOUR_UTC), Some(LAST_HOUR_UTC)),
            Settings::window(FIRST_HOUR_UTC, LAST_HOUR_UTC),
        ),
        (
            "a wrapping window between both published bounds",
            put_body(true, Some(LAST_HOUR_UTC), Some(FIRST_HOUR_UTC)),
            Settings::window(LAST_HOUR_UTC, FIRST_HOUR_UTC),
        ),
        (
            "the narrowest window the rules admit",
            put_body(true, Some(13), Some(14)),
            Settings::window(13, 14),
        ),
        (
            "a window that wraps around the end of the working day",
            put_body(true, Some(9), Some(5)),
            Settings::window(9, 5),
        ),
        (
            "auto-upgrade disabled",
            put_body(false, None, None),
            Settings::off(),
        ),
    ];

    for (case, body, expected) in accepted {
        let answer = emulator.put_settings(&arn, body).await;
        answer.expect_status(case, 200);
        let reported = emulator.reported_settings(case, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: the read must report what the put stored, got {reported:?}"
        );
        // Reading twice reports the same thing: a read of the settings changes none of
        // them.
        let again = emulator.reported_settings(case, &arn).await;
        assert_eq!(
            again, expected,
            "case {case:?}: a second read must report the same settings, got {again:?}"
        );
    }
}

#[tokio::test]
async fn disabling_auto_upgrade_clears_the_window() {
    let emulator = Emulator::new();
    // The hours of a request that disables auto-upgrade are ignored, so whatever window
    // stood before, a disabled appliance reports none.
    for (case, body) in [
        ("disabled with no hours", put_body(false, None, None)),
        ("disabled with hours", put_body(false, Some(1), Some(8))),
        (
            "disabled with hours that are not a legal window",
            put_body(false, Some(7), Some(7)),
        ),
    ] {
        let arn = emulator.create_appliance(case).await;
        let opening = emulator.put_settings(&arn, put_body(true, Some(3), Some(11))).await;
        opening.expect_status(case, 200);
        assert_eq!(
            emulator.reported_settings(case, &arn).await,
            Settings::window(3, 11),
            "case {case:?}: the window must stand before it is disabled"
        );

        let answer = emulator.put_settings(&arn, body).await;
        answer.expect_status(case, 200);
        let reported = emulator.reported_settings(case, &arn).await;
        assert_eq!(
            reported,
            Settings::off(),
            "case {case:?}: a disabled appliance must report no window, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_put_that_describes_no_admissible_window_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let arn = emulator.create_appliance("guarded").await;
    let standing = put_body(true, Some(2), Some(6));
    emulator
        .put_settings(&arn, standing)
        .await
        .expect_status("the standing window", 200);

    // Enabling auto-upgrade requires BOTH hours of the window, and the window must be at
    // least an hour long — which it is exactly when the two hours differ. Each row states the
    // WHOLE sentence its refusal carries: the members at fault and what they have to satisfy,
    // with nothing of the `ValidationException` shape's own description in front of it.
    let zero_window = "StartHourUtc and EndHourUtc must not be equal (window duration would be \
                       zero)";
    let refused: [(&str, Value, &str); 6] = [
        (
            "enabled with neither hour",
            put_body(true, None, None),
            "StartHourUtc and EndHourUtc are required when EnableAutoUpgrade is true.",
        ),
        (
            "enabled with only the start hour",
            put_body(true, Some(2), None),
            "EndHourUtc is required when EnableAutoUpgrade is true.",
        ),
        (
            "enabled with only the end hour",
            put_body(true, None, Some(6)),
            "StartHourUtc is required when EnableAutoUpgrade is true.",
        ),
        (
            "enabled over a window of no length",
            put_body(true, Some(7), Some(7)),
            zero_window,
        ),
        (
            "enabled over a window of no length at the first published hour",
            put_body(true, Some(FIRST_HOUR_UTC), Some(FIRST_HOUR_UTC)),
            zero_window,
        ),
        (
            "enabled over a window of no length at the last published hour",
            put_body(true, Some(LAST_HOUR_UTC), Some(LAST_HOUR_UTC)),
            zero_window,
        ),
    ];

    for (case, body, expected) in refused {
        let answer = emulator.put_settings(&arn, body).await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        let reported = emulator.reported_settings(case, &arn).await;
        assert_eq!(
            reported,
            Settings::window(2, 6),
            "case {case:?}: a refused put must leave the stored settings as they were, \
             got {reported:?}"
        );
    }
}

#[tokio::test]
async fn an_hour_outside_the_published_range_is_refused() {
    let emulator = Emulator::new();
    let arn = emulator.create_appliance("bounded").await;

    // An hour outside the published bounds, on either member — each with the whole sentence
    // its refusal carries: the member as the wire spells it and the bound the model
    // publishes, and nothing of the hour the request submitted.
    for (case, body, expected) in hours_outside_the_published_range() {
        let answer = emulator.put_settings(&arn, body).await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        assert!(
            !answer.message().contains("Value '"),
            "case {case:?}: a refusal of a value outside a published bound quotes no value \
             at all, got {:?}",
            answer.message()
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        let reported = emulator.reported_settings(case, &arn).await;
        assert_eq!(
            reported,
            Settings::off(),
            "case {case:?}: a refused put must store nothing, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_hour_leaves_the_standing_window_and_a_later_put_replaces_it() {
    let emulator = Emulator::new();
    let arn = emulator.create_appliance("standing").await;
    let standing = Settings::window(3, 9);
    emulator
        .put_settings(
            &arn,
            put_body(true, standing.start_hour_utc, standing.end_hour_utc),
        )
        .await
        .expect_status("the standing window", 200);

    // A put refused at the request boundary stores NOTHING, so the read keeps reporting the
    // window that stood — the refusal must not clear it, and must not half-apply the hour the
    // request carried.
    for (case, body, _) in hours_outside_the_published_range() {
        let answer = emulator.put_settings(&arn, body).await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: got {}",
            answer.document
        );
        let reported = emulator.reported_settings(case, &arn).await;
        assert_eq!(
            reported,
            Settings::window(3, 9),
            "case {case:?}: a refused put must leave the window that stood, got {reported:?}"
        );
    }

    // And the appliance still takes an admissible window after every refusal, which the read
    // then reports in place of the one that stood.
    let case = "a window accepted after the refusals";
    let replacement = Settings::window(2, LAST_HOUR_UTC);
    emulator
        .put_settings(
            &arn,
            put_body(true, replacement.start_hour_utc, replacement.end_hour_utc),
        )
        .await
        .expect_status(case, 200);
    let reported = emulator.reported_settings(case, &arn).await;
    assert_eq!(
        reported, replacement,
        "case {case:?}: the read must report the window the accepted put stored, \
         got {reported:?}"
    );
}

#[tokio::test]
async fn the_settings_belong_to_one_appliance() {
    let emulator = Emulator::new();
    let windows = [
        ("first", Settings::window(1, 2)),
        ("second", Settings::window(20, 3)),
        ("third", Settings::off()),
    ];
    let mut arns = Vec::new();
    for (name, expected) in &windows {
        let arn = emulator.create_appliance(name).await;
        let body = put_body(
            expected.enable_auto_upgrade,
            expected.start_hour_utc,
            expected.end_hour_utc,
        );
        emulator
            .put_settings(&arn, body)
            .await
            .expect_status(name, 200);
        arns.push(arn);
    }

    for ((name, expected), arn) in windows.iter().zip(&arns) {
        let reported = emulator.reported_settings(name, arn).await;
        assert_eq!(
            &reported, expected,
            "case {name:?}: each appliance must report its own settings, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn an_appliance_this_emulator_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    // An ARN of the modelled form that nothing minted, and one minted in another Region:
    // an appliance belongs to the Region its create was signed for.
    let elsewhere = emulator
        .create_appliance("minted-here")
        .await
        .replace(REGION, "us-west-2");
    for (case, arn) in [
        ("an ARN nothing minted", unminted_arn()),
        ("an ARN of another Region", elsewhere),
    ] {
        for (operation, answer) in [
            ("GetAgentUpgradeSettings", emulator.get_settings(&arn).await),
            (
                "PutAgentUpgradeSettings",
                emulator
                    .put_settings(&arn, put_body(true, Some(2), Some(6)))
                    .await,
            ),
        ] {
            let case = format!("{operation} on {case}");
            answer.expect_status(&case, 404);
            assert_eq!(
                answer.error_code(),
                "ResourceNotFoundException",
                "case {case:?}: got {}",
                answer.document
            );
        }
    }
}

#[tokio::test]
async fn an_appliance_on_its_way_out_cannot_be_configured() {
    let emulator = Emulator::new();
    // Both statuses a deletion puts an appliance through: the wait for it to confirm the
    // deletion, and the deletion itself.
    for (case, cross_the_span, expected_status) in [
        ("a deleting appliance", false, state::STATUS_DELETING),
        ("a deleted appliance", true, state::STATUS_DELETED),
    ] {
        let arn = emulator.create_appliance(case).await;
        emulator.settle();
        // A node came up on this appliance, so its deletion waits for that node to confirm
        // it: that wait is the `DELETING` stage, and `DELETED` is reached once the clock owes
        // it.
        emulator.register_node(&arn);
        emulator.delete_appliance(case, &arn).await;
        if cross_the_span {
            emulator.settle();
        }

        let answer = emulator
            .put_settings(&arn, put_body(true, Some(2), Some(6)))
            .await;
        answer.expect_status(case, 409);
        assert_eq!(
            answer.error_code(),
            "ConflictException",
            "case {case:?}: got {}",
            answer.document
        );
        // The refusal is worded by THIS operation: the words it names its own call by, the
        // appliance's own 36-character identifier (never the whole ARN) and the status the
        // appliance stands in.
        let identifier = arn.rsplit(':').next().unwrap_or_default();
        let expected = format!(
            "Cannot update agent upgrade settings for appliance {identifier}: appliance is in \
             state {expected_status}."
        );
        assert_eq!(
            answer.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.message()
        );
        assert!(
            !answer.message().contains(&arn),
            "case {case:?}: the refusal names the identifier, not the whole ARN, got {:?}",
            answer.message()
        );
        // The read still answers, and reports the settings that stand.
        assert_eq!(
            emulator.reported_settings(case, &arn).await,
            Settings::off(),
            "case {case:?}: a refused put must store nothing"
        );
    }
}
