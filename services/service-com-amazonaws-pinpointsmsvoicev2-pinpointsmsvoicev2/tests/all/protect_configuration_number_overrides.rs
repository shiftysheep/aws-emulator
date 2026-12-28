// SPDX-License-Identifier: CC0-1.0

//! The phone-number rule overrides a protect configuration holds, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules pinned here, each over a table that spans the destination numbers and rules a
//! request can carry rather than one recorded request:
//!
//! * a put CREATES the rule one destination number carries on a protect configuration and a
//!   later put for the same number UPDATES that rule, keeping the instant the rule was
//!   created at — the number is the rule's identity within the configuration, and the
//!   optional leading `+` is not part of it;
//! * the country reported for a rule is the destination NUMBER's own, read off its E.164
//!   country code, and a number whose code names no country carries none;
//! * a replayed `ClientToken` has no second effect: it answers what the first request under
//!   it answered and rewrites nothing, and the same token with a different request is
//!   refused as a conflict;
//! * a delete REMOVES the rule its number names from the configuration and answers the
//!   record it removed, so a later list reports that number no more and a configuration left
//!   holding none reports an empty list; a rule this account does not hold removes nothing
//!   and is refused as not found;
//! * a list reports the configuration's stored overrides, narrowed by each
//!   `ProtectConfigurationRuleSetNumberOverrideFilterName` and paged over the stable
//!   destination-number order.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// A fixed instant in UNIX epoch seconds (2100-01-01T00:00:00Z), the form every `Timestamp`
/// of this service is documented in. A constant rather than a value read off the host clock,
/// so an expiry under assertion is the same instant on every machine.
const EXPIRES_AT: i64 = 4_102_444_800;

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// A protect configuration for these tests to hang overrides off, as its create mints it.
    async fn protect_configuration(&self) -> String {
        let created = self
            .ok("CreateProtectConfiguration", serde_json::json!({}))
            .await;
        member(&created, "ProtectConfigurationId")
    }

    /// Put one rule override, requiring HTTP 200.
    async fn put(&self, request: serde_json::Value) -> serde_json::Value {
        self.ok("PutProtectConfigurationRuleSetNumberOverride", request)
            .await
    }

    /// The overrides one configuration holds, as the unfiltered list reports them.
    async fn overrides(&self, protect_configuration_id: &str) -> Vec<serde_json::Value> {
        let listed = self
            .ok(
                "ListProtectConfigurationRuleSetNumberOverrides",
                serde_json::json!({"ProtectConfigurationId": protect_configuration_id}),
            )
            .await;
        reported(&listed)
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// An optional string member of a response body: `None` when the body carries none, which is
/// how this service reports a member a record holds no value for.
fn optional(body: &serde_json::Value, name: &str) -> Option<String> {
    body.get(name)
        .map(|value| value.as_str().unwrap_or_else(|| panic!("expected a string member {name} in {body}")).to_string())
}

/// A timestamp member of a response body, in the UNIX epoch seconds `awsJson1_0` carries it
/// as, or `None` when the body carries none.
fn instant(body: &serde_json::Value, name: &str) -> Option<i64> {
    body.get(name).map(|value| {
        value
            .as_f64()
            .unwrap_or_else(|| panic!("expected a timestamp member {name} in {body}")) as i64
    })
}

/// The `RuleSetNumberOverrides` a list answered, in the order it reported them; a body with
/// no such member reported none.
fn reported(body: &serde_json::Value) -> Vec<serde_json::Value> {
    body.get("RuleSetNumberOverrides")
        .map(|entries| {
            entries
                .as_array()
                .unwrap_or_else(|| panic!("expected RuleSetNumberOverrides to be an array in {body}"))
                .clone()
        })
        .unwrap_or_default()
}

/// The `DestinationPhoneNumber` of each reported override, in the order they were reported.
fn numbers(entries: &[serde_json::Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| member(entry, "DestinationPhoneNumber"))
        .collect()
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// The `Message` of a failed call.
fn error_message(body: &serde_json::Value) -> String {
    body.get("Message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// The ARN a stored protect configuration carries.
fn protect_configuration_arn(id: &str) -> String {
    format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:protect-configuration/{id}")
}

/// One row of the override table: one destination number and the rule put on it.
struct Row {
    case: &'static str,
    /// The number as the request spells it, with or without the optional leading `+` that
    /// `PhoneNumber` (`^\+?[1-9][0-9]{1,18}$`) admits.
    number: &'static str,
    /// A `ProtectConfigurationRuleOverrideAction`
    /// (`crate::ops::types::PROTECT_CONFIGURATION_RULE_OVERRIDE_ACTION_VALUES`).
    action: &'static str,
    /// The country the number's own E.164 country code names, from the shared assignment
    /// table (`service_common::e164_numbering_plan`), or `None` for a code assigned to a
    /// global service rather than to a country.
    iso_country_code: Option<&'static str>,
    /// The `ExpirationTimestamp` the put names, or `None` for a rule that does not expire.
    expiration: Option<i64>,
}

/// Every row is one override: both actions, both spellings of a number, a rule with an
/// expiry and one without, numbers in four different countries, one whose country code is a
/// global service's (so no country), and the shortest and longest numbers the modelled
/// `PhoneNumber` admits (2 and 19 digits).
const ROWS: &[Row] = &[
    Row {
        case: "a United States number written with the leading +, blocked, no expiry",
        number: "+12065550142",
        action: "BLOCK",
        iso_country_code: Some("US"),
        expiration: None,
    },
    Row {
        case: "a United Kingdom number written without the leading +, allowed, expiring",
        number: "447700900123",
        action: "ALLOW",
        iso_country_code: Some("GB"),
        expiration: Some(EXPIRES_AT),
    },
    Row {
        case: "a French number, blocked, expiring",
        number: "+33612345678",
        action: "BLOCK",
        iso_country_code: Some("FR"),
        expiration: Some(EXPIRES_AT),
    },
    Row {
        case: "an international freephone number, whose country code names no country",
        number: "+8001234567",
        action: "ALLOW",
        iso_country_code: None,
        expiration: None,
    },
    Row {
        case: "two digits, the shortest number PhoneNumber admits",
        number: "71",
        action: "BLOCK",
        iso_country_code: Some("RU"),
        expiration: Some(EXPIRES_AT),
    },
    Row {
        case: "nineteen digits, the longest number PhoneNumber admits",
        number: "+1234567890123456789",
        action: "ALLOW",
        iso_country_code: Some("US"),
        expiration: None,
    },
];

/// One row's put request against `protect_configuration_id`, under `token` when it carries
/// one.
fn put_request(
    protect_configuration_id: &str,
    number: &str,
    action: &str,
    expiration: Option<i64>,
    token: Option<&str>,
) -> serde_json::Value {
    let mut request = serde_json::json!({
        "ProtectConfigurationId": protect_configuration_id,
        "DestinationPhoneNumber": number,
        "Action": action,
    });
    let object = request
        .as_object_mut()
        .expect("the put request is a JSON object");
    if let Some(at) = expiration {
        object.insert("ExpirationTimestamp".to_string(), serde_json::json!(at));
    }
    if let Some(token) = token {
        object.insert(
            "ClientToken".to_string(),
            serde_json::Value::String(token.to_string()),
        );
    }
    request
}

/// The members a reported override carries, as this suite weighs them.
fn record(entry: &serde_json::Value) -> (String, String, Option<String>, Option<i64>) {
    (
        member(entry, "DestinationPhoneNumber"),
        member(entry, "Action"),
        optional(entry, "IsoCountryCode"),
        instant(entry, "ExpirationTimestamp"),
    )
}

#[tokio::test]
async fn each_put_stores_the_rule_its_number_carries_and_reads_it_back() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;

    for row in ROWS {
        let case = row.case;
        let answered = emulator
            .put(put_request(
                &configuration,
                row.number,
                row.action,
                row.expiration,
                None,
            ))
            .await;

        assert_eq!(
            (
                member(&answered, "ProtectConfigurationId"),
                member(&answered, "ProtectConfigurationArn"),
                record(&answered),
            ),
            (
                configuration.clone(),
                protect_configuration_arn(&configuration),
                (
                    row.number.to_string(),
                    row.action.to_string(),
                    row.iso_country_code.map(str::to_string),
                    row.expiration,
                ),
            ),
            "case {case:?}: expected the put to answer the rule it stored, got {answered}"
        );
        assert!(
            instant(&answered, "CreatedTimestamp").is_some(),
            "case {case:?}: a stored rule carries the instant it was created at, got {answered}"
        );

        // The rule OUTLIVES the put: the list reports it, with every member the put
        // answered.
        let listed = emulator.overrides(&configuration).await;
        let found = listed
            .iter()
            .find(|entry| member(entry, "DestinationPhoneNumber") == row.number)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the list to report the stored rule, got {listed:?}")
            });
        assert_eq!(
            (record(found), instant(found, "CreatedTimestamp")),
            (
                record(&answered),
                instant(&answered, "CreatedTimestamp")
            ),
            "case {case:?}: a later read must report the rule the put stored, got {found}"
        );
    }

    // One rule per number, and the account's own configuration holds them all.
    assert_eq!(
        numbers(&emulator.overrides(&configuration).await).len(),
        ROWS.len(),
        "expected one stored rule per destination number put"
    );
}

#[tokio::test]
async fn a_later_put_updates_the_rule_one_number_carries() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;

    for row in ROWS {
        let case = row.case;
        let first = emulator
            .put(put_request(
                &configuration,
                row.number,
                row.action,
                row.expiration,
                None,
            ))
            .await;

        // The same number, addressed in the OTHER spelling, with the other action and the
        // other expiry: the number's identity ignores the optional `+`, so this is an update
        // of the rule above and not a second rule.
        let respelled = match row.number.strip_prefix('+') {
            Some(digits) => digits.to_string(),
            None => format!("+{}", row.number),
        };
        let other_action = match row.action {
            "BLOCK" => "ALLOW",
            _ => "BLOCK",
        };
        let other_expiration = match row.expiration {
            Some(_) => None,
            None => Some(EXPIRES_AT),
        };
        let updated = emulator
            .put(put_request(
                &configuration,
                &respelled,
                other_action,
                other_expiration,
                None,
            ))
            .await;

        assert_eq!(
            (
                record(&updated),
                instant(&updated, "CreatedTimestamp")
            ),
            (
                (
                    // The spelling that CREATED the rule is the one reported back.
                    row.number.to_string(),
                    other_action.to_string(),
                    row.iso_country_code.map(str::to_string),
                    other_expiration,
                ),
                instant(&first, "CreatedTimestamp"),
            ),
            "case {case:?}: expected the later put to update the rule and keep its creation \
             instant, got {updated}"
        );
    }

    let listed = emulator.overrides(&configuration).await;
    assert_eq!(
        listed.len(),
        ROWS.len(),
        "expected one rule per number however the puts spelled it, got {listed:?}"
    );
}

/// The message this service refuses a token reused for another request with, which is a
/// requirement of the error and not of one recording.
const CONFLICT_MESSAGE: &str = "Token used for different request";

#[tokio::test]
async fn a_replayed_client_token_has_no_second_effect() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let token = format!("replayed-{index}");
        let request = put_request(
            &configuration,
            row.number,
            row.action,
            row.expiration,
            Some(&token),
        );
        let first = emulator.put(request.clone()).await;

        // An immediate replay of the same request answers exactly what it answered.
        let replayed = emulator.put(request.clone()).await;
        assert_eq!(
            replayed, first,
            "case {case:?}: a replayed token must answer the rule it already wrote, unchanged"
        );

        // A put under ANOTHER token changes the rule this number carries \u2014 that is what
        // makes the replay below observable.
        let other_action = match row.action {
            "BLOCK" => "ALLOW",
            _ => "BLOCK",
        };
        let changed = emulator
            .put(put_request(
                &configuration,
                row.number,
                other_action,
                row.expiration,
                Some(&format!("changed-{index}")),
            ))
            .await;
        assert_eq!(
            member(&changed, "Action"),
            other_action,
            "case {case:?}: a put under a fresh token must write the rule it names"
        );

        // The LATE replay of the first put: it answers what the first put answered and
        // rewrites nothing, so the rule the number carries is still the changed one.
        let late = emulator.put(request.clone()).await;
        assert_eq!(
            late, first,
            "case {case:?}: a replayed token must answer the first put's own answer"
        );
        let listed = emulator.overrides(&configuration).await;
        let held = listed
            .iter()
            .find(|entry| member(entry, "DestinationPhoneNumber") == row.number)
            .unwrap_or_else(|| panic!("case {case:?}: expected the stored rule in {listed:?}"));
        assert_eq!(
            member(held, "Action"),
            other_action,
            "case {case:?}: a replayed token must not rewrite the rule, got {held}"
        );

        // The same token with a DIFFERENT request is a different request: refused, and
        // refused without a trace.
        let mut different = request.clone();
        different
            .as_object_mut()
            .expect("the put request is a JSON object")
            .insert(
                "Action".to_string(),
                serde_json::Value::String(other_action.to_string()),
            );
        let (status, refused) = emulator
            .call("PutProtectConfigurationRuleSetNumberOverride", different)
            .await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (
                400,
                "ConflictException".to_string(),
                CONFLICT_MESSAGE.to_string()
            ),
            "case {case:?}: a token reused for another request must be refused as a conflict, \
             got {refused}"
        );
        let after = emulator.overrides(&configuration).await;
        assert_eq!(
            after, listed,
            "case {case:?}: a refused put must change nothing"
        );
    }
}

#[tokio::test]
async fn a_rule_for_an_unheld_configuration_is_refused_as_not_found() {
    let emulator = Emulator::new();
    // Held, so the refusals below are about the configuration the request NAMES and not
    // about an account that holds none at all.
    let configuration = emulator.protect_configuration().await;
    let unheld = format!("{configuration}-absent");
    let expected = format!(
        "Resource Not Found - ResourceType=\"protect-configuration\" ResourceId=\"{unheld}\""
    );

    for (operation, request) in [
        (
            "PutProtectConfigurationRuleSetNumberOverride",
            put_request(&unheld, "+12065550142", "BLOCK", None, None),
        ),
        (
            "ListProtectConfigurationRuleSetNumberOverrides",
            serde_json::json!({"ProtectConfigurationId": unheld}),
        ),
    ] {
        let (status, refused) = emulator.call(operation, request).await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                expected.clone()
            ),
            "case {operation:?}: a configuration this account does not hold must be refused as \
             not found, got {refused}"
        );
    }

    // Nothing was created by the refused put: the configuration the account DOES hold still
    // holds no rule.
    assert!(
        emulator.overrides(&configuration).await.is_empty(),
        "a refused put must create nothing"
    );
}

/// One row of the filter table: the filter a list carries and the destination numbers it
/// must report, in the order the list reports them.
struct FilterRow {
    case: &'static str,
    name: &'static str,
    /// The filter's values; `{earliest}`, `{latest}` and `{expires}` stand for the stored
    /// instants a bound is read against ([`filter_values`]).
    values: &'static [&'static str],
    expected: &'static [&'static str],
}

/// The numbers the filter table's overrides are put on: one blocked United States number
/// without an expiry, one allowed United States number with one, and one allowed German
/// number with one.
const BLOCKED_US: &str = "+12065550142";
/// See [`BLOCKED_US`].
const ALLOWED_US: &str = "+13105550177";
/// See [`BLOCKED_US`].
const ALLOWED_DE: &str = "+4915112345678";

/// Every row is one filter, spanning every value of the model's
/// `ProtectConfigurationRuleSetNumberOverrideFilterName`
/// (`crate::ops::types::PROTECT_CONFIGURATION_RULE_SET_NUMBER_OVERRIDE_FILTER_NAME_VALUES`):
/// the two value filters, the prefix filter in both spellings, and each time bound on a stored
/// instant itself and one second past the side of it that must select nothing.
const FILTER_ROWS: &[FilterRow] = &[
    FilterRow {
        case: "action BLOCK",
        name: "action",
        values: &["BLOCK"],
        expected: &[BLOCKED_US],
    },
    FilterRow {
        case: "action ALLOW",
        name: "action",
        values: &["ALLOW"],
        expected: &[ALLOWED_US, ALLOWED_DE],
    },
    FilterRow {
        case: "both actions, which is every rule",
        name: "action",
        values: &["ALLOW", "BLOCK"],
        expected: &[BLOCKED_US, ALLOWED_US, ALLOWED_DE],
    },
    FilterRow {
        case: "iso-country-code US",
        name: "iso-country-code",
        values: &["US"],
        expected: &[BLOCKED_US, ALLOWED_US],
    },
    FilterRow {
        case: "iso-country-code DE",
        name: "iso-country-code",
        values: &["DE"],
        expected: &[ALLOWED_DE],
    },
    FilterRow {
        case: "iso-country-code of a country no rule is in",
        name: "iso-country-code",
        values: &["FR"],
        expected: &[],
    },
    FilterRow {
        case: "destination-phone-number-begins-with, written with the +",
        name: "destination-phone-number-begins-with",
        values: &["+1310"],
        expected: &[ALLOWED_US],
    },
    FilterRow {
        case: "destination-phone-number-begins-with, written without the +",
        name: "destination-phone-number-begins-with",
        values: &["1"],
        expected: &[BLOCKED_US, ALLOWED_US],
    },
    FilterRow {
        case: "created-after the earliest instant a rule was created at, which is inclusive",
        name: "created-after",
        values: &["{earliest}"],
        expected: &[BLOCKED_US, ALLOWED_US, ALLOWED_DE],
    },
    FilterRow {
        case: "created-after one second past the latest of those instants",
        name: "created-after",
        values: &["{latest+1}"],
        expected: &[],
    },
    FilterRow {
        case: "created-before the latest of those instants, which is inclusive",
        name: "created-before",
        values: &["{latest}"],
        expected: &[BLOCKED_US, ALLOWED_US, ALLOWED_DE],
    },
    FilterRow {
        case: "created-before one second earlier than the earliest",
        name: "created-before",
        values: &["{earliest-1}"],
        expected: &[],
    },
    FilterRow {
        case: "expires-after the expiry, which is inclusive and skips a rule with none",
        name: "expires-after",
        values: &["{expires}"],
        expected: &[ALLOWED_US, ALLOWED_DE],
    },
    FilterRow {
        case: "expires-after one second past the expiry",
        name: "expires-after",
        values: &["{expires+1}"],
        expected: &[],
    },
    FilterRow {
        case: "expires-before the expiry, which is inclusive and skips a rule with none",
        name: "expires-before",
        values: &["{expires}"],
        expected: &[ALLOWED_US, ALLOWED_DE],
    },
    FilterRow {
        case: "expires-before one second earlier",
        name: "expires-before",
        values: &["{expires-1}"],
        expected: &[],
    },
];

/// One row's filter values, with the stored instants put in for the placeholders.
///
/// The two creation bounds are weighed against the EARLIEST and the LATEST instant the
/// configuration's rules were created at, which are one instant only where the three writes
/// landed inside one second: the instant each rule carries is its own, and nothing here decides
/// how fast a host serves three writes — so a bound that must select every rule is weighed
/// against the earliest, and one that must select none against the latest.
fn filter_values(row: &FilterRow, earliest: i64, latest: i64) -> Vec<String> {
    row.values
        .iter()
        .map(|value| match *value {
            "{earliest}" => earliest.to_string(),
            "{earliest-1}" => (earliest - 1).to_string(),
            "{latest}" => latest.to_string(),
            "{latest+1}" => (latest + 1).to_string(),
            "{expires}" => EXPIRES_AT.to_string(),
            "{expires+1}" => (EXPIRES_AT + 1).to_string(),
            "{expires-1}" => (EXPIRES_AT - 1).to_string(),
            literal => literal.to_string(),
        })
        .collect()
}

#[tokio::test]
async fn filters_narrow_the_rules_a_list_reports() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;

    let blocked = emulator
        .put(put_request(&configuration, BLOCKED_US, "BLOCK", None, None))
        .await;
    let allowed_us = emulator
        .put(put_request(
            &configuration,
            ALLOWED_US,
            "ALLOW",
            Some(EXPIRES_AT),
            None,
        ))
        .await;
    let allowed_de = emulator
        .put(put_request(
            &configuration,
            ALLOWED_DE,
            "ALLOW",
            Some(EXPIRES_AT),
            None,
        ))
        .await;
    // The instants the rules were stored at, read off the stored records rather than off the
    // host clock, which is what a bound on them is weighed against. Three writes need not land
    // inside one second, so what the bounds are read against is the earliest and the latest of
    // them rather than one rule's own ([`filter_values`]).
    let instants: Vec<i64> = [&blocked, &allowed_us, &allowed_de]
        .iter()
        .map(|answer| instant(answer, "CreatedTimestamp").expect("a stored rule carries one"))
        .collect();
    let earliest = *instants.iter().min().expect("three rules were stored");
    let latest = *instants.iter().max().expect("three rules were stored");

    for row in FILTER_ROWS {
        let case = row.case;
        let listed = emulator
            .ok(
                "ListProtectConfigurationRuleSetNumberOverrides",
                serde_json::json!({
                    "ProtectConfigurationId": configuration,
                    "Filters": [
                        {"Name": row.name, "Values": filter_values(row, earliest, latest)}
                    ],
                }),
            )
            .await;
        assert_eq!(
            numbers(&reported(&listed)),
            row.expected
                .iter()
                .map(|number| (*number).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected exactly the rules the filter selects, got {listed}"
        );
    }

    // Two filters narrow TOGETHER: a rule must match both.
    let both = emulator
        .ok(
            "ListProtectConfigurationRuleSetNumberOverrides",
            serde_json::json!({
                "ProtectConfigurationId": configuration,
                "Filters": [
                    {"Name": "action", "Values": ["ALLOW"]},
                    {"Name": "iso-country-code", "Values": ["DE"]},
                ],
            }),
        )
        .await;
    assert_eq!(
        numbers(&reported(&both)),
        vec![ALLOWED_DE.to_string()],
        "expected only the rule both filters select, got {both}"
    );

    // A time bound this service cannot READ is refused rather than matched.
    let (status, refused) = emulator
        .call(
            "ListProtectConfigurationRuleSetNumberOverrides",
            serde_json::json!({
                "ProtectConfigurationId": configuration,
                "Filters": [{"Name": "created-after", "Values": ["the day before yesterday"]}],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "ValidationException".to_string()),
        "a filter value that names no instant must be refused, got {refused}"
    );
}

#[tokio::test]
async fn a_list_pages_over_the_stored_rules() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;
    for row in ROWS {
        emulator
            .put(put_request(
                &configuration,
                row.number,
                row.action,
                row.expiration,
                None,
            ))
            .await;
    }
    let whole = numbers(&emulator.overrides(&configuration).await);

    // Every page size from one rule to one more than the account holds walks the same
    // numbers, in the same order, once each.
    for page_size in 1..=whole.len() + 1 {
        let mut walked: Vec<String> = Vec::new();
        let mut next: Option<String> = None;
        loop {
            let mut request = serde_json::json!({
                "ProtectConfigurationId": configuration,
                "MaxResults": page_size,
            });
            let object = request
                .as_object_mut()
                .expect("the list request is a JSON object");
            if let Some(token) = next.clone() {
                object.insert("NextToken".to_string(), serde_json::Value::String(token));
            }
            let listed = emulator
                .ok("ListProtectConfigurationRuleSetNumberOverrides", request)
                .await;
            let page = numbers(&reported(&listed));
            assert!(
                page.len() <= page_size,
                "page size {page_size}: a page must hold at most MaxResults rules, got {listed}"
            );
            walked.extend(page);
            next = optional(&listed, "NextToken");
            if next.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, whole,
            "page size {page_size}: paging must walk every stored rule once, in order"
        );
    }

    // A cursor this service did not issue is refused.
    let (status, refused) = emulator
        .call(
            "ListProtectConfigurationRuleSetNumberOverrides",
            serde_json::json!({
                "ProtectConfigurationId": configuration,
                "NextToken": "not-a-cursor-this-service-issued",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused)),
        (400, "ValidationException".to_string()),
        "a cursor this service did not issue must be refused, got {refused}"
    );

    // A configuration that holds no rule reports an EMPTY list: the member is present and
    // carries nothing.
    let empty = emulator.protect_configuration().await;
    let listed = emulator
        .ok(
            "ListProtectConfigurationRuleSetNumberOverrides",
            serde_json::json!({"ProtectConfigurationId": empty}),
        )
        .await;
    assert_eq!(
        listed.get("RuleSetNumberOverrides"),
        Some(&serde_json::json!([])),
        "a configuration holding no rule must report an empty RuleSetNumberOverrides list, \
         got {listed}"
    );
}

/// One delete request: the protect configuration as `configuration` spells it and the
/// destination number as `number` spells it.
fn delete_request(configuration: &str, number: &str) -> serde_json::Value {
    serde_json::json!({
        "ProtectConfigurationId": configuration,
        "DestinationPhoneNumber": number,
    })
}

/// The same destination number in the OTHER spelling the modelled `PhoneNumber`
/// (`^\+?[1-9][0-9]{1,18}$`) admits: the optional leading `+` added where it is absent and
/// dropped where it is present.
fn other_spelling(number: &str) -> String {
    match number.strip_prefix('+') {
        Some(digits) => digits.to_string(),
        None => format!("+{number}"),
    }
}

#[tokio::test]
async fn each_delete_removes_the_rule_its_number_carries_and_answers_it() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;
    let arn = protect_configuration_arn(&configuration);

    // Every row is put first, so each delete below takes one rule out of a configuration
    // that holds several and leaves the rest where they are.
    let mut stored: Vec<serde_json::Value> = Vec::new();
    for row in ROWS {
        stored.push(
            emulator
                .put(put_request(
                    &configuration,
                    row.number,
                    row.action,
                    row.expiration,
                    None,
                ))
                .await,
        );
    }
    let mut remaining = numbers(&emulator.overrides(&configuration).await);

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // The configuration is addressed by id and by ARN in turn
        // (`ProtectConfigurationIdOrArn`), and the number in the other spelling than the put
        // used: neither the form the configuration is named by nor the optional `+` is part
        // of the record's identity.
        let addressed = if index % 2 == 0 {
            configuration.clone()
        } else {
            arn.clone()
        };
        let removed = emulator
            .ok(
                "DeleteProtectConfigurationRuleSetNumberOverride",
                delete_request(&addressed, &other_spelling(row.number)),
            )
            .await;

        assert_eq!(
            (
                member(&removed, "ProtectConfigurationId"),
                member(&removed, "ProtectConfigurationArn"),
                record(&removed),
                instant(&removed, "CreatedTimestamp"),
            ),
            (
                configuration.clone(),
                arn.clone(),
                (
                    // The spelling that CREATED the rule is the one reported back, with the
                    // rule, the country and the expiry the removed record carried.
                    row.number.to_string(),
                    row.action.to_string(),
                    row.iso_country_code.map(str::to_string),
                    row.expiration,
                ),
                instant(&stored[index], "CreatedTimestamp"),
            ),
            "case {case:?}: expected the delete to answer the record it removed, got {removed}"
        );

        // The removal OUTLIVES the call: the listing stops reporting that number and keeps
        // every rule the configuration still holds.
        remaining.retain(|held| held != row.number);
        let listed = numbers(&emulator.overrides(&configuration).await);
        assert_eq!(
            listed, remaining,
            "case {case:?}: expected the listing to report exactly the rules the \
             configuration still holds"
        );
    }

    // The lifecycle ends where it began: a configuration left holding no rule reports an
    // EMPTY `RuleSetNumberOverrides` list — the member is present and carries nothing, which
    // is how this service reports a result set with nothing in it.
    let listed = emulator
        .ok(
            "ListProtectConfigurationRuleSetNumberOverrides",
            serde_json::json!({"ProtectConfigurationId": configuration}),
        )
        .await;
    assert_eq!(
        listed.get("RuleSetNumberOverrides"),
        Some(&serde_json::json!([])),
        "after every rule was deleted the listing must carry an empty \
         RuleSetNumberOverrides list, got {listed}"
    );
}

#[tokio::test]
async fn a_delete_of_a_rule_the_account_does_not_hold_is_refused_as_not_found() {
    let emulator = Emulator::new();
    let configuration = emulator.protect_configuration().await;
    // Two rules the account DOES hold, so every refusal below is about the resource the
    // request names and not about a configuration that holds nothing at all.
    for (number, action) in [(BLOCKED_US, "BLOCK"), (ALLOWED_US, "ALLOW")] {
        emulator
            .put(put_request(&configuration, number, action, None, None))
            .await;
    }
    // Removed once, so the delete of it below addresses a rule the configuration held and
    // holds no longer.
    emulator
        .ok(
            "DeleteProtectConfigurationRuleSetNumberOverride",
            delete_request(&configuration, ALLOWED_US),
        )
        .await;
    let unheld_configuration = format!("{configuration}-absent");

    for (case, addressed, number, resource_type, resource_id) in [
        (
            "a configuration this account does not hold",
            unheld_configuration.as_str(),
            BLOCKED_US,
            "protect-configuration",
            unheld_configuration.as_str(),
        ),
        (
            "a number the configuration has never overridden",
            configuration.as_str(),
            ALLOWED_DE,
            "phone-number",
            ALLOWED_DE,
        ),
        (
            "a number whose rule was already removed",
            configuration.as_str(),
            ALLOWED_US,
            "phone-number",
            ALLOWED_US,
        ),
    ] {
        let (status, refused) = emulator
            .call(
                "DeleteProtectConfigurationRuleSetNumberOverride",
                delete_request(addressed, number),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!(
                    "Resource Not Found - ResourceType=\"{resource_type}\" \
                     ResourceId=\"{resource_id}\""
                ),
            ),
            "case {case:?}: a rule this account does not hold must be refused as not found, \
             got {refused}"
        );
    }

    // Nothing the refusals addressed was removed: the one rule the configuration still holds
    // is the one no delete above succeeded against.
    assert_eq!(
        numbers(&emulator.overrides(&configuration).await),
        vec![BLOCKED_US.to_string()],
        "a refused delete must remove nothing"
    );
}
