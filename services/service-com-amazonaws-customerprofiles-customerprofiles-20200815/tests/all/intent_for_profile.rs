// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `BatchGetIntentForProfile`.
//!
//! Two rules, both about answering a request from the records the domain already holds:
//!
//! 1. the request's search key — a `KeyName` with one value per FIELD of that key — is
//!    resolved against the domain's key index and must match exactly one profile: a key no
//!    profile matches (and a domain that is not stored) is `ResourceNotFoundException`
//!    (404), a key more than one profile matches is `BadRequestException` (400), and a key
//!    exactly one profile matches is answered;
//! 2. each requested intent type is then answered on its own, because "[t]he operation
//!    supports partial success": a type the stored intent definition does not enable is
//!    reported in `Errors` with `INTENT_NOT_ENABLED`, an enabled type over a profile whose
//!    domain holds no recent web clickstream activity with `INSUFFICIENT_DATA`, and an
//!    enabled type over a profile that HAS such activity with `INTERNAL_SERVER_ERROR` —
//!    the class of an intent the service could not generate, since no Predictive Intent
//!    model runs in this emulator. A type named twice is answered once, in the order the
//!    request named the types, and nothing the call reads is changed by reading it.
//!
//! Each rule is asserted over a SET of inputs — the kind of key, the number of fields it
//! carries, how many profiles it reaches, which types a definition enables and what the
//! profile has been fed — rather than for one recorded request. Every case goes through the
//! real router, so what is asserted is the wire behaviour a client sees. The HTTP plumbing
//! and the create helpers are this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::ops::types::{
    INTENT_ERROR_CODE_VALUES, INTENT_TYPE_VALUES,
};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The one `IntentDomain` the model declares.
const INTENT_DOMAIN: &str = "DEFAULT";

/// The `IntentErrorCode` for a type the intent definition does not enable.
const NOT_ENABLED: &str = "INTENT_NOT_ENABLED";

/// The `IntentErrorCode` for an enabled type with no recent activity to analyse.
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// The `IntentErrorCode` for an enabled type the service could not generate an intent for.
const INTERNAL_SERVER_ERROR: &str = "INTERNAL_SERVER_ERROR";

/// The sentence each of those codes is reported with, asserted here beside the code and over
/// the whole set of codes in `tests/all/intent_error_wording.rs`.
pub(crate) const NOT_ENABLED_SENTENCE: &str =
    "This intent is not enabled for the domain. Enable the intent, and try again.";
pub(crate) const INSUFFICIENT_DATA_SENTENCE: &str =
    "There is not enough profile data to resolve this intent. Try again after more activity \
     is recorded for the profile.";
pub(crate) const NOT_GENERATED_SENTENCE: &str = "An internal service error occurred.";

/// `BatchGetIntentForProfile` over the wire:
/// `POST /domains/{DomainName}/intents/{IntentDomain}/batch-get-for-profile`.
pub(crate) async fn batch_get(
    emulator: &Emulator,
    domain: &str,
    key_name: &str,
    key_values: &[&str],
    intents: &[&str],
) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/intents/{INTENT_DOMAIN}/batch-get-for-profile"),
            json!({
                "KeyName": key_name,
                "KeyValues": key_values,
                "Intents": intents,
            }),
        )
        .await
}

/// The `Errors` of an answer, as (`IntentType`, `Code`, `Message`) triples in the order the
/// response listed them.
pub(crate) fn reported_errors(body: &Value) -> Vec<(String, String, String)> {
    body.get("Errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|entry| {
            let member = |name: &str| {
                entry
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            (member("IntentType"), member("Code"), member("Message"))
        })
        .collect()
}

/// The `Errors` of an answer as (`IntentType`, `Code`) pairs — what a row asserts when the
/// sentence is asserted once elsewhere.
pub(crate) fn reported_codes(body: &Value) -> Vec<(String, String)> {
    reported_errors(body)
        .into_iter()
        .map(|(intent_type, code, _)| (intent_type, code))
        .collect()
}

/// One row of the classification table below: the case's name, the intent types the request
/// names, and the (`IntentType`, `Code`) entries the answer must carry, in order.
type ClassificationRow = (
    &'static str,
    Vec<&'static str>,
    Vec<(&'static str, &'static str)>,
);

/// `AddProfileKey` over the wire, asserting it succeeded: the one way a test associates a
/// key value with a profile.
async fn add_key(emulator: &Emulator, domain: &str, profile_id: &str, values: &[&str]) {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}/profiles/keys"),
            json!({ "ProfileId": profile_id, "KeyName": SESSION_KEY, "Values": values }),
        )
        .await;
    assert_eq!(
        status, 200,
        "AddProfileKey {values:?}: expected 200, got {status} {body:?}"
    );
}

/// A key name no object type and no profile of a fresh domain carries, associated with
/// profiles by the tests below so a search key can have more than one FIELD.
const SESSION_KEY: &str = "SessionKey";

/// `PutIntentDefinition` over the wire, asserting it succeeded: `Intents` carries one
/// configuration per named type, enabled or not.
pub(crate) async fn put_definition(emulator: &Emulator, domain: &str, configured: &[(&str, bool)]) {
    let intents: Vec<Value> = configured
        .iter()
        .map(|(intent_type, enabled)| json!({ config_member(intent_type): { "Enabled": enabled } }))
        .collect();
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/intents/{INTENT_DOMAIN}"),
            Some(json!({ "Intents": intents })),
        )
        .await;
    assert_eq!(
        status, 200,
        "PutIntentDefinition {configured:?}: expected 200, got {status} {body:?}"
    );
}

/// The `IntentConfig` union member that configures one intent type — each member is
/// documented "The configuration of the `<INTENT_TYPE>` intent type"
/// (`smithy_query(query="shape", shape="IntentConfig")`).
fn config_member(intent_type: &str) -> &'static str {
    match intent_type {
        "PRICE_SENSITIVITY" => "PriceSensitivityConfig",
        "WEB_SESSION_SUMMARY" => "WebSessionSummaryConfig",
        "UPGRADE_UPSELL_PROPENSITY" => "UpgradeUpsellPropensityConfig",
        "LAST_SEARCH_INTENT" => "LastSearchIntentConfig",
        other => panic!("case {other:?}: not a published intent type"),
    }
}

/// `PutProfileObjectType` built from a published template, asserting it succeeded.
pub(crate) async fn put_template_type(emulator: &Emulator, domain: &str, name: &str, template_id: &str) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{name}"),
            Some(json!({ "Description": "built from a template", "TemplateId": template_id })),
        )
        .await;
    assert_eq!(
        status, 200,
        "PutProfileObjectType {name:?}: expected 200, got {status} {body:?}"
    );
}

/// `PutProfileObject`, asserting it succeeded: the object as the source application writes
/// it, read through the template's own mapping.
async fn put_object(emulator: &Emulator, domain: &str, object_type: &str, object: Value) {
    let (status, body) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/profiles/objects"),
            Some(json!({ "ObjectTypeName": object_type, "Object": object.to_string() })),
        )
        .await;
    assert_eq!(
        status, 200,
        "PutProfileObject under {object_type:?}: expected 200, got {status} {body:?}"
    );
}

/// RULE 1: the search key must resolve to exactly one profile of the stored domain, and what
/// it resolves to is the index the domain holds — the intersection over the key's fields.
///
/// The rows differ in the KIND of key (one the service predefines, one a caller associated),
/// in the number of fields the request carries for it, and in how many profiles the key
/// reaches (none, one, several).
#[tokio::test]
async fn the_search_key_must_match_exactly_one_profile_of_the_domain() {
    let emulator = Emulator::new();
    let domain = "intentkeydom";
    emulator.create_domain(domain, 90).await;

    let one = emulator
        .create_profile(
            domain,
            json!({ "AccountNumber": "ACCT-A", "EmailAddress": "ada@example.com" }),
        )
        .await;
    let two = emulator
        .create_profile(
            domain,
            json!({ "AccountNumber": "ACCT-B", "EmailAddress": "shared@example.com" }),
        )
        .await;
    // A third profile carrying the SAME email as the second, so that one predefined key
    // reaches two profiles.
    emulator
        .create_profile(
            domain,
            json!({ "AccountNumber": "ACCT-C", "EmailAddress": "shared@example.com" }),
        )
        .await;
    // An associated key with two values on the first profile and one of them on the second:
    // one field reaches both, both fields reach only the first.
    add_key(&emulator, domain, &one, &["s-1", "s-2"]).await;
    add_key(&emulator, domain, &two, &["s-1"]).await;

    // (case, domain, key name, the values the request carries, the answer)
    //
    // `Ok` is the profile the key must resolve to, asserted through the answer being served
    // at all; `Err` is the (status, error code, message) the refusal carries.
    enum Expected {
        Served,
        Refused(u16, &'static str, String),
    }
    let rows: Vec<(&str, &str, &str, Vec<&str>, Expected)> = vec![
        (
            "a predefined key exactly one profile carries",
            domain,
            "_email",
            vec!["ada@example.com"],
            Expected::Served,
        ),
        (
            "another predefined key of the same profile",
            domain,
            "_account",
            vec!["ACCT-A"],
            Expected::Served,
        ),
        (
            "an associated key exactly one profile carries",
            domain,
            SESSION_KEY,
            vec!["s-2"],
            Expected::Served,
        ),
        (
            "every field of a composite key, all carried by one profile",
            domain,
            SESSION_KEY,
            vec!["s-1", "s-2"],
            Expected::Served,
        ),
        (
            "a predefined key two profiles carry",
            domain,
            "_email",
            vec!["shared@example.com"],
            Expected::Refused(
                400,
                "BadRequestException",
                "KeyName _email with the given KeyValues matches more than one profile."
                    .to_string(),
            ),
        ),
        (
            "one field of a composite key, carried by two profiles",
            domain,
            SESSION_KEY,
            vec!["s-1"],
            Expected::Refused(
                400,
                "BadRequestException",
                format!(
                    "KeyName {SESSION_KEY} with the given KeyValues matches more than one \
                     profile."
                ),
            ),
        ),
        (
            "a predefined key no profile carries",
            domain,
            "_email",
            vec!["nobody@example.com"],
            Expected::Refused(
                404,
                "ResourceNotFoundException",
                "Profile nobody@example.com was not found.".to_string(),
            ),
        ),
        (
            "a key name nothing in the domain is indexed under",
            domain,
            "_shopifyOrderId",
            vec!["4242"],
            Expected::Refused(
                404,
                "ResourceNotFoundException",
                "Profile 4242 was not found.".to_string(),
            ),
        ),
        (
            "a composite key whose fields no ONE profile carries together",
            domain,
            SESSION_KEY,
            vec!["s-2", "s-3"],
            Expected::Refused(
                404,
                "ResourceNotFoundException",
                "Profile s-2, s-3 was not found.".to_string(),
            ),
        ),
        (
            "a key of a domain that is not stored",
            "nosuchintentdom",
            "_email",
            vec!["ada@example.com"],
            Expected::Refused(
                404,
                "ResourceNotFoundException",
                "Domain nosuchintentdom is not found".to_string(),
            ),
        ),
    ];

    for (case, asked, key_name, key_values, expected) in rows {
        let (status, body) = batch_get(
            &emulator,
            asked,
            key_name,
            &key_values,
            &["PRICE_SENSITIVITY"],
        )
        .await;
        match expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?} ({key_name}={key_values:?}): expected the answer to be \
                     served, got {status} {body:?}"
                );
                // The domain holds no intent definition, so the one requested type is
                // answered as a type nothing enables — never as an absent list.
                assert_eq!(
                    reported_codes(&body),
                    vec![("PRICE_SENSITIVITY".to_string(), NOT_ENABLED.to_string())],
                    "case {case:?} ({key_name}={key_values:?}): expected one classified \
                     entry, got {:?}",
                    reported_codes(&body)
                );
            }
            Expected::Refused(expected_status, expected_code, expected_message) => {
                assert_eq!(
                    (status, error_code(&body)),
                    (expected_status, expected_code),
                    "case {case:?} ({key_name}={key_values:?}): expected \
                     {expected_status} {expected_code}, got {status} {body:?}"
                );
                assert_eq!(
                    error_message(&body),
                    expected_message,
                    "case {case:?} ({key_name}={key_values:?}): expected the Message \
                     {expected_message:?}, got {:?}",
                    error_message(&body)
                );
            }
        }
    }

    // A key no profile matches is refused by the VALUE the caller searched for, which is
    // what tells it which of the values it submitted resolved to nothing; the key NAME,
    // identical for every value of one request, is not what that refusal names.
    let (_, body) = batch_get(
        &emulator,
        domain,
        "_email",
        &["nobody@example.com"],
        &["PRICE_SENSITIVITY"],
    )
    .await;
    assert!(
        error_message(&body).contains("nobody@example.com")
            && !error_message(&body).contains("_email"),
        "expected the refusal to name the searched value and not the key name, got {:?}",
        error_message(&body)
    );
}

/// RULE 2: every requested intent type is classified against the state the answer is read
/// off — the types the stored definition enables, and the recent web clickstream activity
/// the domain holds for the resolved profile.
///
/// The rows differ in what the definition says about a type (enabled, disabled, configured
/// by no entry at all, no definition in the domain), in what the profile has been fed
/// (nothing, an object of a type that is not web analytics, a web analytics clickstream
/// object), and in how the request lists the types (one, several, the same one twice).
#[tokio::test]
async fn each_requested_intent_type_is_classified_against_the_definition_and_the_activity() {
    let emulator = Emulator::new();
    let domain = "intentprofiledom";
    emulator.create_domain(domain, 90).await;
    let profile_id = emulator
        .create_profile(
            domain,
            json!({ "EmailAddress": "ada@example.com", "FirstName": "Ada" }),
        )
        .await;
    let key = ("_email", ["ada@example.com"]);

    // Every code this operation reports is a value of the model's own `IntentErrorCode`
    // enum, and every type it answers for is a value of `IntentType`.
    for code in [NOT_ENABLED, INSUFFICIENT_DATA, INTERNAL_SERVER_ERROR] {
        assert!(
            INTENT_ERROR_CODE_VALUES.contains(&code),
            "case {code:?}: expected a modelled IntentErrorCode, got {INTENT_ERROR_CODE_VALUES:?}"
        );
    }

    // With no intent definition in the domain, nothing is enabled: every published type is
    // reported as one the definition does not enable, and the sentence is the service's own.
    let (status, body) = batch_get(&emulator, domain, key.0, &key.1, INTENT_TYPE_VALUES).await;
    assert_eq!(
        status, 200,
        "case \"no intent definition\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        reported_errors(&body),
        INTENT_TYPE_VALUES
            .iter()
            .map(|intent_type| (
                (*intent_type).to_string(),
                NOT_ENABLED.to_string(),
                NOT_ENABLED_SENTENCE.to_string(),
            ))
            .collect::<Vec<_>>(),
        "case \"no intent definition\": expected every requested type to be reported as not \
         enabled, got {:?}",
        reported_errors(&body)
    );
    assert_eq!(
        body.get("Intents")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case \"no intent definition\": expected no intent to be generated, got {body:?}"
    );

    // A definition that enables two of the four types, disables one, and configures the
    // fourth with no entry at all.
    put_definition(
        &emulator,
        domain,
        &[
            ("PRICE_SENSITIVITY", true),
            ("WEB_SESSION_SUMMARY", true),
            ("LAST_SEARCH_INTENT", false),
        ],
    )
    .await;

    // (case, the types the request names, the (type, code) entries the answer must carry)
    let enabled_rows: Vec<ClassificationRow> = vec![
        (
            "an enabled type alone",
            vec!["PRICE_SENSITIVITY"],
            vec![("PRICE_SENSITIVITY", INSUFFICIENT_DATA)],
        ),
        (
            "a disabled type alone",
            vec!["LAST_SEARCH_INTENT"],
            vec![("LAST_SEARCH_INTENT", NOT_ENABLED)],
        ),
        (
            "a type no entry configures",
            vec!["UPGRADE_UPSELL_PROPENSITY"],
            vec![("UPGRADE_UPSELL_PROPENSITY", NOT_ENABLED)],
        ),
        (
            "every published type, in the request's own order",
            vec![
                "LAST_SEARCH_INTENT",
                "WEB_SESSION_SUMMARY",
                "UPGRADE_UPSELL_PROPENSITY",
                "PRICE_SENSITIVITY",
            ],
            vec![
                ("LAST_SEARCH_INTENT", NOT_ENABLED),
                ("WEB_SESSION_SUMMARY", INSUFFICIENT_DATA),
                ("UPGRADE_UPSELL_PROPENSITY", NOT_ENABLED),
                ("PRICE_SENSITIVITY", INSUFFICIENT_DATA),
            ],
        ),
        (
            "one type named twice",
            vec!["WEB_SESSION_SUMMARY", "WEB_SESSION_SUMMARY"],
            vec![("WEB_SESSION_SUMMARY", INSUFFICIENT_DATA)],
        ),
        (
            "an enabled and a disabled type, the disabled one first",
            vec!["LAST_SEARCH_INTENT", "PRICE_SENSITIVITY"],
            vec![
                ("LAST_SEARCH_INTENT", NOT_ENABLED),
                ("PRICE_SENSITIVITY", INSUFFICIENT_DATA),
            ],
        ),
    ];
    for (case, requested, expected) in &enabled_rows {
        let (status, body) = batch_get(&emulator, domain, key.0, &key.1, requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {body:?}"
        );
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(intent_type, code)| ((*intent_type).to_string(), (*code).to_string()))
            .collect();
        assert_eq!(
            reported_codes(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported_codes(&body)
        );
    }

    // An object of a type that is NOT web analytics is not the activity Predictive Intent
    // analyses, so an enabled type is still answered for want of recent activity.
    put_template_type(&emulator, domain, "Contact", "Salesforce-Contact").await;
    put_object(
        &emulator,
        domain,
        "Contact",
        json!({
            "Id": "0035g00000AbCdEfGH",
            "FirstName": "Ada",
            "Email": "ada@example.com",
        }),
    )
    .await;
    let (status, body) = batch_get(
        &emulator,
        domain,
        key.0,
        &key.1,
        &["PRICE_SENSITIVITY", "LAST_SEARCH_INTENT"],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an object that is not web analytics\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        reported_codes(&body),
        vec![
            ("PRICE_SENSITIVITY".to_string(), INSUFFICIENT_DATA.to_string()),
            ("LAST_SEARCH_INTENT".to_string(), NOT_ENABLED.to_string()),
        ],
        "case \"an object that is not web analytics\": expected the answer to be unchanged, \
         got {:?}",
        reported_codes(&body)
    );

    // Web clickstream activity: an object ingested under a type that feeds the domain's web
    // analytics object. The event carries the members that template's keys read — its own
    // `EventId` (the UNIQUE key) and the `User.ProfileId` of the profile it was collected for
    // (the PROFILE key), since a clickstream event names no email and creates no profile of
    // its own — so the activity lands on the profile under test. The enabled types then have
    // activity to analyse, which this emulator generates no intent from, while a type the
    // definition does not enable is unaffected.
    put_template_type(&emulator, domain, "Clickstream", "WebAnalytics-Clickstream").await;
    put_object(
        &emulator,
        domain,
        "Clickstream",
        json!({
            "EventId": "event-1",
            "EventType": "PAGE_VIEW",
            "Page": { "Location": "https://example.com/offers" },
            "User": { "ProfileId": profile_id },
        }),
    )
    .await;
    let (status, body) = batch_get(&emulator, domain, key.0, &key.1, INTENT_TYPE_VALUES).await;
    assert_eq!(
        status, 200,
        "case \"with web clickstream activity\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        reported_errors(&body),
        vec![
            (
                "LAST_SEARCH_INTENT".to_string(),
                NOT_ENABLED.to_string(),
                NOT_ENABLED_SENTENCE.to_string(),
            ),
            (
                "PRICE_SENSITIVITY".to_string(),
                INTERNAL_SERVER_ERROR.to_string(),
                NOT_GENERATED_SENTENCE.to_string(),
            ),
            (
                "UPGRADE_UPSELL_PROPENSITY".to_string(),
                NOT_ENABLED.to_string(),
                NOT_ENABLED_SENTENCE.to_string(),
            ),
            (
                "WEB_SESSION_SUMMARY".to_string(),
                INTERNAL_SERVER_ERROR.to_string(),
                NOT_GENERATED_SENTENCE.to_string(),
            ),
        ],
        "case \"with web clickstream activity\": expected the enabled types to be classified \
         as intents the service could not generate, got {:?}",
        reported_errors(&body)
    );

    // The sentence for a profile without recent activity is the service's own, stated for a
    // profile of the same domain that was fed nothing.
    emulator
        .create_profile(domain, json!({ "EmailAddress": "grace@example.com" }))
        .await;
    let (status, body) = batch_get(
        &emulator,
        domain,
        "_email",
        &["grace@example.com"],
        &["PRICE_SENSITIVITY"],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a profile fed nothing\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        reported_errors(&body),
        vec![(
            "PRICE_SENSITIVITY".to_string(),
            INSUFFICIENT_DATA.to_string(),
            INSUFFICIENT_DATA_SENTENCE.to_string(),
        )],
        "case \"a profile fed nothing\": expected the activity sentence, got {:?}",
        reported_errors(&body)
    );

    // Reading changes nothing a later caller sees: the same request answers the same way,
    // and the definition the answers were read off is still the one that was stored.
    let (first_status, first) = batch_get(&emulator, domain, key.0, &key.1, INTENT_TYPE_VALUES).await;
    let (second_status, second) =
        batch_get(&emulator, domain, key.0, &key.1, INTENT_TYPE_VALUES).await;
    assert_eq!(
        (first_status, reported_errors(&first)),
        (second_status, reported_errors(&second)),
        "expected two reads of the same request to answer the same way, got {:?} and {:?}",
        reported_errors(&first),
        reported_errors(&second)
    );
    let (status, definition) = emulator
        .send(
            "GET",
            &format!("/domains/{domain}/intents/{INTENT_DOMAIN}"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "after the reads: expected the definition to be served, got {status} {definition:?}"
    );
    assert_eq!(
        definition
            .get("Intents")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(3),
        "after the reads: expected the three stored configurations, got {definition:?}"
    );
}
