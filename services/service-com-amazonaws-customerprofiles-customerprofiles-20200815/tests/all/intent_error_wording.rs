// SPDX-License-Identifier: CC0-1.0

//! How `BatchGetIntentForProfile` WORDS what it could not answer, end to end over the wire.
//!
//! Three rules, each asserted over a set of inputs rather than for one recorded request:
//!
//! 1. every `Errors` entry carries the ONE fixed sentence its `IntentError$Code` is reported
//!    with — the sentence is selected by the code alone, so nothing in it is derived from the
//!    request (not the intent type, not the search key, not the profile), and two entries
//!    sharing a code read identically;
//! 2. `Errors` carries one entry per DISTINCT requested intent type, in the order the
//!    request's own `Intents` list named them, so a client can line the failures up
//!    positionally with what it asked for;
//! 3. a search key that resolves to no profile is refused by the VALUE(S) the request
//!    searched for, and a key more than one profile matches by the `KeyName` whose values
//!    were ambiguous, each in the fixed wording of its error class.
//!
//! The rows differ along what the rules generalise over: which code an entry carries, which
//! and how many intent types a request names and in which order, the kind of search key, how
//! many fields it carries, and the shape of the value searched for. The HTTP plumbing and the
//! create helpers are this crate's one test harness, in `tests/all/domain_profile_lifecycle.rs`;
//! the intent calls are the ones `tests/all/intent_for_profile.rs` drives the operation
//! through.

use serde_json::json;

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::ops::types::{
    INTENT_ERROR_CODE_VALUES, INTENT_TYPE_VALUES,
};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::intent_for_profile::{
    batch_get, put_definition, put_template_type, reported_codes, reported_errors,
    INSUFFICIENT_DATA_SENTENCE, NOT_ENABLED_SENTENCE, NOT_GENERATED_SENTENCE,
};
use crate::profile_objects::ingest;

/// The one domain every row below lives in.
const DOMAIN: &str = "intentwordingdom";

/// The object type built from the published clickstream template, through which a profile is
/// given the web activity that moves an enabled type off `INSUFFICIENT_DATA`.
const CLICKSTREAM_TYPE: &str = "Clickstream";
const CLICKSTREAM_TEMPLATE: &str = "WebAnalytics-Clickstream";

/// The sentence one `IntentErrorCode` is reported with. The three rows are the values the
/// model's `IntentErrorCode` enum declares (`smithy_query(query="shape",
/// shape="IntentErrorCode")`, generated as `INTENT_ERROR_CODE_VALUES`), so the table below
/// spans the whole class and `every_modelled_code_is_covered` checks it does.
fn sentence(code: &str) -> &'static str {
    match code {
        "INTENT_NOT_ENABLED" => NOT_ENABLED_SENTENCE,
        "INSUFFICIENT_DATA" => INSUFFICIENT_DATA_SENTENCE,
        "INTERNAL_SERVER_ERROR" => NOT_GENERATED_SENTENCE,
        other => panic!("case {other:?}: not a modelled IntentErrorCode"),
    }
}

/// One row of the message table below: the case's name, the email the profile is reached
/// by, the intent types the request names, and the (`IntentType`, `Code`) entries the
/// answer must carry, in order.
type MessageRow = (
    &'static str,
    &'static str,
    Vec<&'static str>,
    Vec<(&'static str, &'static str)>,
);

/// One clickstream event for `profile`, so that an enabled type over that profile is no
/// longer classified for want of recent activity.
async fn feed_clickstream(emulator: &Emulator, profile: &str, tag: &str) {
    ingest(
        emulator,
        DOMAIN,
        CLICKSTREAM_TYPE,
        &json!({
            "EventId": tag,
            "EventType": "page_view",
            "User": { "ProfileId": profile },
            "Page": { "Title": "Offers", "Location": "https://www.example.com/offers" },
        }),
    )
    .await;
}

/// The domain of the rows below, with: an intent definition that ENABLES two of the four
/// published types, DISABLES a third and configures the fourth with no entry at all; one
/// profile that has been fed web clickstream activity; and one that has been fed nothing.
/// Answers the two profiles' email addresses, in that order.
async fn fixture(emulator: &Emulator) -> (&'static str, &'static str) {
    emulator.create_domain(DOMAIN, 90).await;
    put_definition(
        emulator,
        DOMAIN,
        &[
            ("PRICE_SENSITIVITY", true),
            ("WEB_SESSION_SUMMARY", true),
            ("LAST_SEARCH_INTENT", false),
        ],
    )
    .await;
    put_template_type(emulator, DOMAIN, CLICKSTREAM_TYPE, CLICKSTREAM_TEMPLATE).await;

    let with_activity = emulator
        .create_profile(DOMAIN, json!({ "EmailAddress": "ada@example.com" }))
        .await;
    feed_clickstream(emulator, &with_activity, "event-1").await;
    emulator
        .create_profile(DOMAIN, json!({ "EmailAddress": "grace@example.com" }))
        .await;
    ("ada@example.com", "grace@example.com")
}

/// RULE 1: every `Errors` entry's `Message` is the one fixed sentence its `Code` is reported
/// with, whatever was asked for and whichever profile answered.
///
/// The rows differ in the code the entry carries, in the intent type it is carried for, and
/// in whether the profile the key resolved to has web activity — the three states the three
/// codes are reached through.
#[tokio::test]
async fn every_error_entry_reads_the_fixed_sentence_of_its_code() {
    let emulator = Emulator::new();
    let (with_activity, fed_nothing) = fixture(&emulator).await;

    // (case, the profile's email, the types the request names, the (type, code) entries)
    let rows: Vec<MessageRow> = vec![
        (
            "a type the definition disables",
            fed_nothing,
            vec!["LAST_SEARCH_INTENT"],
            vec![("LAST_SEARCH_INTENT", "INTENT_NOT_ENABLED")],
        ),
        (
            "a type no entry configures",
            fed_nothing,
            vec!["UPGRADE_UPSELL_PROPENSITY"],
            vec![("UPGRADE_UPSELL_PROPENSITY", "INTENT_NOT_ENABLED")],
        ),
        (
            "an enabled type over a profile fed nothing",
            fed_nothing,
            vec!["PRICE_SENSITIVITY"],
            vec![("PRICE_SENSITIVITY", "INSUFFICIENT_DATA")],
        ),
        (
            "another enabled type over the same profile",
            fed_nothing,
            vec!["WEB_SESSION_SUMMARY"],
            vec![("WEB_SESSION_SUMMARY", "INSUFFICIENT_DATA")],
        ),
        (
            "an enabled type over a profile with web activity",
            with_activity,
            vec!["PRICE_SENSITIVITY"],
            vec![("PRICE_SENSITIVITY", "INTERNAL_SERVER_ERROR")],
        ),
        (
            "every published type at once",
            with_activity,
            INTENT_TYPE_VALUES.to_vec(),
            vec![
                ("LAST_SEARCH_INTENT", "INTENT_NOT_ENABLED"),
                ("PRICE_SENSITIVITY", "INTERNAL_SERVER_ERROR"),
                ("UPGRADE_UPSELL_PROPENSITY", "INTENT_NOT_ENABLED"),
                ("WEB_SESSION_SUMMARY", "INTERNAL_SERVER_ERROR"),
            ],
        ),
    ];

    for (case, email, requested, expected) in rows {
        let (status, body) = batch_get(&emulator, DOMAIN, "_email", &[email], &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchGetIntentForProfile 200, got {status} {body:?}"
        );
        // Each entry is (IntentType, Code, Message), and the Message is read out of the
        // per-code table rather than out of the request.
        let expected: Vec<(String, String, String)> = expected
            .iter()
            .map(|(intent_type, code)| {
                (
                    (*intent_type).to_string(),
                    (*code).to_string(),
                    sentence(code).to_string(),
                )
            })
            .collect();
        let reported = reported_errors(&body);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
        // Nothing of the request leaks into the sentence: not the type the entry is for, not
        // the key the profile was found by, not the value searched under it.
        for (intent_type, code, message) in &reported {
            assert!(
                !message.contains(intent_type)
                    && !message.contains(email)
                    && !message.contains("_email"),
                "case {case:?}: expected the {code} sentence to carry no part of the request, \
                 got {message:?}"
            );
        }
    }
}

/// RULE 1, stated over the whole class: the table above has a sentence for every value the
/// model's `IntentErrorCode` enum declares, and no two codes read the same.
#[test]
fn every_modelled_code_is_covered_by_one_distinct_sentence() {
    let mut sentences: Vec<&str> = Vec::new();
    for code in INTENT_ERROR_CODE_VALUES {
        let message = sentence(code);
        // `IntentError$Message` is `@length(0..1024)`.
        assert!(
            (1..=1024).contains(&message.chars().count()),
            "case {code:?}: expected a sentence inside the declared length, got {message:?}"
        );
        assert!(
            !sentences.contains(&message),
            "case {code:?}: expected a sentence of its own, got {message:?} again"
        );
        sentences.push(message);
    }
    assert_eq!(
        sentences.len(),
        INTENT_ERROR_CODE_VALUES.len(),
        "expected one sentence per modelled code, got {sentences:?}"
    );
}

/// RULE 2: `Errors` lists one entry per distinct requested type, in the order the request's
/// `Intents` list named them.
///
/// The rows differ in how many types the request names, in the ORDER it names them (orders
/// that disagree with each other, with the published order and with the names' own, so
/// neither a sort nor a fixed order could pass), and in whether a type is named twice.
#[tokio::test]
async fn errors_follow_the_requests_own_intent_order() {
    let emulator = Emulator::new();
    let (_, fed_nothing) = fixture(&emulator).await;

    // (case, the types the request names, the types the answer must list, in order)
    let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        (
            "one type",
            vec!["PRICE_SENSITIVITY"],
            vec!["PRICE_SENSITIVITY"],
        ),
        (
            "two types, the enabled one first",
            vec!["PRICE_SENSITIVITY", "LAST_SEARCH_INTENT"],
            vec!["PRICE_SENSITIVITY", "LAST_SEARCH_INTENT"],
        ),
        (
            "the same two types, the disabled one first",
            vec!["LAST_SEARCH_INTENT", "PRICE_SENSITIVITY"],
            vec!["LAST_SEARCH_INTENT", "PRICE_SENSITIVITY"],
        ),
        (
            "every published type, in the published order",
            INTENT_TYPE_VALUES.to_vec(),
            INTENT_TYPE_VALUES.to_vec(),
        ),
        (
            "every published type, reversed",
            INTENT_TYPE_VALUES.iter().rev().copied().collect(),
            INTENT_TYPE_VALUES.iter().rev().copied().collect(),
        ),
        (
            "every published type, interleaved",
            vec![
                "UPGRADE_UPSELL_PROPENSITY",
                "PRICE_SENSITIVITY",
                "WEB_SESSION_SUMMARY",
                "LAST_SEARCH_INTENT",
            ],
            vec![
                "UPGRADE_UPSELL_PROPENSITY",
                "PRICE_SENSITIVITY",
                "WEB_SESSION_SUMMARY",
                "LAST_SEARCH_INTENT",
            ],
        ),
        (
            "a type named twice is answered once, where it was first named",
            vec![
                "WEB_SESSION_SUMMARY",
                "LAST_SEARCH_INTENT",
                "WEB_SESSION_SUMMARY",
            ],
            vec!["WEB_SESSION_SUMMARY", "LAST_SEARCH_INTENT"],
        ),
    ];

    for (case, requested, expected) in rows {
        let (status, body) = batch_get(&emulator, DOMAIN, "_email", &[fed_nothing], &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchGetIntentForProfile 200, got {status} {body:?}"
        );
        let listed: Vec<String> = reported_codes(&body)
            .into_iter()
            .map(|(intent_type, _)| intent_type)
            .collect();
        assert_eq!(
            listed,
            expected
                .iter()
                .map(|intent_type| (*intent_type).to_string())
                .collect::<Vec<_>>(),
            "case {case:?}: expected the request's own order {expected:?}, got {listed:?}"
        );
    }
}

/// RULE 3: the two refusals of a search key name different halves of the input — the key
/// VALUES when nothing matched, the KEY NAME when more than one profile did.
///
/// The rows differ in the kind of key (one the service predefines by id, one it predefines by
/// attribute), in the number of fields the request carries, and in the shape of the value
/// searched for (an opaque id, an address, a number).
#[tokio::test]
async fn a_key_that_resolves_to_no_profile_is_refused_by_the_value_it_searched_for() {
    let emulator = Emulator::new();
    fixture(&emulator).await;
    // Two profiles that share one attribute value, so one key reaches both of them.
    for _ in 0..2 {
        emulator
            .create_profile(DOMAIN, json!({ "AccountNumber": "ACCT-SHARED" }))
            .await;
    }

    // (case, key name, the values the request carries, the message the refusal must carry)
    let unresolved: Vec<(&str, &str, Vec<&str>, String)> = vec![
        (
            "a profile id no profile of the domain has",
            "_profileId",
            vec!["0000804421ea2fb1af1ff9a4a3a8108b"],
            "Profile 0000804421ea2fb1af1ff9a4a3a8108b was not found.".to_string(),
        ),
        (
            "an address nothing is indexed under",
            "_email",
            vec!["nobody@example.com"],
            "Profile nobody@example.com was not found.".to_string(),
        ),
        (
            "a numeric identifier nothing is indexed under",
            "_shopifyOrderId",
            vec!["4242"],
            "Profile 4242 was not found.".to_string(),
        ),
        (
            "every field of a key no ONE profile carries together",
            "_email",
            vec!["ada@example.com", "grace@example.com"],
            "Profile ada@example.com, grace@example.com was not found.".to_string(),
        ),
    ];
    for (case, key_name, key_values, expected) in unresolved {
        let (status, body) = batch_get(
            &emulator,
            DOMAIN,
            key_name,
            &key_values,
            &["PRICE_SENSITIVITY"],
        )
        .await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?} ({key_name}={key_values:?}): expected 404 \
             ResourceNotFoundException {expected:?}, got {status} {body:?}"
        );
    }

    // A key more than one profile matches names the KeyName and the values only as a whole,
    // because what is ambiguous is the key rather than any one of its fields.
    let (status, body) = batch_get(
        &emulator,
        DOMAIN,
        "_account",
        &["ACCT-SHARED"],
        &["PRICE_SENSITIVITY"],
    )
    .await;
    let expected = "KeyName _account with the given KeyValues matches more than one profile.";
    assert_eq!(
        (status, error_code(&body), error_message(&body)),
        (400, "BadRequestException", expected),
        "case \"a key two profiles carry\": expected 400 BadRequestException {expected:?}, got \
         {status} {body:?}"
    );
    assert!(
        !error_message(&body).contains("ACCT-SHARED"),
        "case \"a key two profiles carry\": expected the values to be referred to as a whole, \
         got {:?}",
        error_message(&body)
    );
}
