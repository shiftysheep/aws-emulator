// SPDX-License-Identifier: CC0-1.0

//! What the "recent web clickstream activity" an ENABLED intent type is classified against
//! actually is, end to end over the wire.
//!
//! RULE: "Predictive Intent analyzes the recent web clickstream activity of the profile to
//! generate the requested intents", so the activity one enabled intent type is classified
//! against is the objects the domain holds ON THAT PROFILE, ingested under an object type
//! whose keys declare the `WEB_ANALYTICS` standard identifier — read through the mapping the
//! type is ingested through, so a type built from a published template through that
//! template's keys and a caller-defined type through its own — and only while the retention
//! that type sets has not run out. A profile with such an object is answered for an enabled
//! type as an intent the service could not generate, every other profile for want of recent
//! activity.
//!
//! The rows differ along what the rule generalises over: WHICH object the profile was fed
//! (none, one whose type declares no web-analytics role, one ingested through the published
//! clickstream template, one ingested through a caller-defined type that declares the role
//! itself), WHOSE profile the object was ingested onto, and whether the object is still
//! inside the retention its type sets.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`; the intent calls are the ones
//! `tests/all/intent_for_profile.rs` drives the operation through, and the contact record is
//! the object type of `tests/all/profile_objects.rs`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::{
    service_state, INTENT_ERROR_INSUFFICIENT_DATA, INTENT_ERROR_INTERNAL_SERVER_ERROR,
    INTENT_TYPE_PRICE_SENSITIVITY, SECONDS_PER_DAY,
};

use crate::domain_profile_lifecycle::{Emulator, REGION};
use crate::intent_for_profile::{batch_get, put_definition, put_template_type, reported_codes};
use crate::profile_objects::{contact, ingest, put_contact_type, put_object_type};

/// The one domain every row below lives in.
const DOMAIN: &str = "intentactivitydom";

/// The intent type the definition below ENABLES, so that every row turns on the activity
/// rather than on the definition.
const ENABLED_INTENT: &str = INTENT_TYPE_PRICE_SENSITIVITY;

/// The `IntentErrorCode` for an enabled type with no recent activity to analyse.
const INSUFFICIENT_DATA: &str = INTENT_ERROR_INSUFFICIENT_DATA;

/// The `IntentErrorCode` for an enabled type the service could not generate an intent for,
/// which is how an enabled type over a profile that HAS activity is answered.
const INTERNAL_SERVER_ERROR: &str = INTENT_ERROR_INTERNAL_SERVER_ERROR;

/// The object type built from the published clickstream template, and the `TemplateId` it is
/// built from.
const TEMPLATE_TYPE: &str = "Clickstream";
const CLICKSTREAM_TEMPLATE: &str = "WebAnalytics-Clickstream";

/// The object type a caller defines itself, declaring the `WEB_ANALYTICS` standard
/// identifier on its own key.
const CALLER_TYPE: &str = "SiteVisit";

/// The object type that declares no web-analytics role at all.
const CONTACT_TYPE: &str = "Contact";

/// How long [`CALLER_TYPE`] keeps an object, in days — its own `ExpirationDays`, shorter
/// than the domain's default, so a row can age one object past it.
const CALLER_TYPE_RETENTION_DAYS: u64 = 2;

/// `PutProfileObjectType` for a type a caller writes itself: its UNIQUE key carries the
/// `WEB_ANALYTICS` standard identifier — one of the values the model's `StandardIdentifier`
/// enum declares — and its PROFILE key is the predefined key naming a profile by its own id.
async fn put_caller_defined_type(emulator: &Emulator) {
    put_object_type(
        emulator,
        DOMAIN,
        CALLER_TYPE,
        json!({
            "Description": "site visits a caller ingests itself",
            "AllowProfileCreation": false,
            "ExpirationDays": CALLER_TYPE_RETENTION_DAYS,
            "Fields": {
                "visit": {
                    "ContentType": "STRING",
                    "Source": "_source.visitId",
                    "Target": "_profile.Attributes.visitId",
                },
                "member": {
                    "ContentType": "STRING",
                    "Source": "_source.profileId",
                    "Target": "_profile.Attributes.visitProfileId",
                },
            },
            "Keys": {
                "_visitId": [{
                    "StandardIdentifiers": ["UNIQUE", "WEB_ANALYTICS"],
                    "FieldNames": ["visit"],
                }],
                "_profileId": [{
                    "StandardIdentifiers": ["PROFILE"],
                    "FieldNames": ["member"],
                }],
            },
        }),
    )
    .await;
}

/// One object of `object_type` carrying `tag` as its own identifier and naming `profile` as
/// the profile it belongs to, written the way that type reads its source. Answers the
/// `ProfileObjectUniqueKey` the service derived.
async fn feed(emulator: &Emulator, object_type: &str, profile: &str, tag: &str) -> String {
    let object = match object_type {
        TEMPLATE_TYPE => json!({
            "EventId": tag,
            "EventType": "page_view",
            "EventTimestamp": 1_766_000_000_000_u64,
            "Session": { "Id": "session-1", "StartTimestamp": 1_765_999_000_000_u64 },
            "User": { "ProfileId": profile },
            "Page": { "Title": "Offers", "Location": "https://www.example.com/offers" },
        }),
        CALLER_TYPE => json!({ "visitId": tag, "profileId": profile }),
        other => panic!("case {other:?}: not one of the web-analytics types defined here"),
    };
    ingest(emulator, DOMAIN, object_type, &object).await
}

/// Age one object stored under [`CALLER_TYPE`] so the retention that type sets has run out:
/// the retention is measured in DAYS, so it is set through the same shared engine the router
/// handed the service rather than waited out.
fn age_past_retention(emulator: &Emulator, profile: &str, unique_key: &str) {
    let state = service_state(&*emulator.engine).expect("the service's store");
    let mut store = state.lock();
    let domain = store
        .domain_mut(REGION, DOMAIN)
        .expect("the domain created above");
    let stored = domain
        .profile_objects
        .get_mut(&(
            CALLER_TYPE.to_string(),
            profile.to_string(),
            unique_key.to_string(),
        ))
        .unwrap_or_else(|| panic!("the object ingested under {CALLER_TYPE:?} is stored"));
    stored.created_at =
        SystemTime::now() - Duration::from_secs((CALLER_TYPE_RETENTION_DAYS + 1) * SECONDS_PER_DAY);
}

/// What a row's own profile has been fed before its enabled intent type is requested.
enum Fed {
    /// Nothing at all.
    Nothing,
    /// One object under the type that declares no web-analytics role.
    ContactRecord,
    /// One object under the named web-analytics type, onto the row's OWN profile.
    WebAnalytics(&'static str),
    /// One object under a web-analytics type, onto ANOTHER profile of the same domain.
    WebAnalyticsOnAnotherProfile,
    /// One object under a web-analytics type, aged past the retention that type sets.
    WebAnalyticsPastItsRetention,
}

/// The `(IntentType, Code)` entry an answer for the one enabled type must carry.
fn expected_entry(code: &str) -> Vec<(String, String)> {
    vec![(ENABLED_INTENT.to_string(), code.to_string())]
}

/// The one enabled intent type, asked for the profile reached by `email`.
async fn classified(emulator: &Emulator, case: &str, email: &str) -> Vec<(String, String)> {
    let (status, body) = batch_get(emulator, DOMAIN, "_email", &[email], &[ENABLED_INTENT]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected BatchGetIntentForProfile 200, got {status} {body:?}"
    );
    reported_codes(&body)
}

/// RULE: an enabled intent type is classified against the web-analytics objects the domain
/// holds on the very profile the search key resolved to, and only while their type still
/// keeps them.
#[tokio::test]
async fn an_enabled_intent_is_classified_against_that_profiles_own_web_analytics_objects() {
    let emulator = Emulator::new();
    // A domain retention far longer than the one the caller-defined type sets, so the row
    // that ages an object past a retention turns on the TYPE's own.
    emulator.create_domain(DOMAIN, 90).await;
    put_template_type(&emulator, DOMAIN, TEMPLATE_TYPE, CLICKSTREAM_TEMPLATE).await;
    put_caller_defined_type(&emulator).await;
    put_contact_type(&emulator, DOMAIN, CONTACT_TYPE, false).await;
    put_definition(&emulator, DOMAIN, &[(ENABLED_INTENT, true)]).await;

    // The profile every "another profile" row ingests its object onto: the one profile of
    // the domain that is fed from outside its own rows.
    let bystander_email = "bystander@example.com";
    let bystander = emulator
        .create_profile(
            DOMAIN,
            json!({ "EmailAddress": bystander_email, "PhoneNumber": "+15550009999" }),
        )
        .await;

    let rows: Vec<(&str, Fed, &str)> = vec![
        ("a profile fed nothing at all", Fed::Nothing, INSUFFICIENT_DATA),
        (
            "a profile fed an object whose type declares no web-analytics role",
            Fed::ContactRecord,
            INSUFFICIENT_DATA,
        ),
        (
            "a profile fed an event through the published clickstream template",
            Fed::WebAnalytics(TEMPLATE_TYPE),
            INTERNAL_SERVER_ERROR,
        ),
        (
            "a profile fed an object through a caller-defined web-analytics type",
            Fed::WebAnalytics(CALLER_TYPE),
            INTERNAL_SERVER_ERROR,
        ),
        (
            "a profile whose domain holds an event of ANOTHER profile",
            Fed::WebAnalyticsOnAnotherProfile,
            INSUFFICIENT_DATA,
        ),
        (
            "a profile whose only event is past the retention its type sets",
            Fed::WebAnalyticsPastItsRetention,
            INSUFFICIENT_DATA,
        ),
    ];

    for (index, (case, fed, expected)) in rows.iter().enumerate() {
        let email = format!("activity-{index}@example.com");
        let phone = format!("+1555111{index:04}");
        let profile = emulator
            .create_profile(
                DOMAIN,
                json!({ "EmailAddress": email.clone(), "PhoneNumber": phone.clone() }),
            )
            .await;
        let tag = format!("object-{index}");
        match fed {
            Fed::Nothing => {}
            Fed::ContactRecord => {
                ingest(
                    &emulator,
                    DOMAIN,
                    CONTACT_TYPE,
                    &contact(&tag, json!({ "phone": phone }), json!({})),
                )
                .await;
            }
            Fed::WebAnalytics(object_type) => {
                feed(&emulator, object_type, &profile, &tag).await;
            }
            Fed::WebAnalyticsOnAnotherProfile => {
                feed(&emulator, TEMPLATE_TYPE, &bystander, &tag).await;
            }
            Fed::WebAnalyticsPastItsRetention => {
                let unique_key = feed(&emulator, CALLER_TYPE, &profile, &tag).await;
                age_past_retention(&emulator, &profile, &unique_key);
            }
        }

        let reported = classified(&emulator, case, &email).await;
        assert_eq!(
            reported,
            expected_entry(expected),
            "case {case:?}: expected the enabled type to be reported as {expected}, got \
             {reported:?}"
        );
    }

    // The control for the rows that fed another profile: those events ARE activity, just
    // not the row's — the profile they named is answered as one that has activity.
    let reported = classified(
        &emulator,
        "the profile the other rows' events named",
        bystander_email,
    )
    .await;
    assert_eq!(
        reported,
        expected_entry(INTERNAL_SERVER_ERROR),
        "expected the profile the events named to have activity of its own, got {reported:?}"
    );
}

/// RULE: reading an intent changes nothing a later caller sees — neither the objects the
/// activity was read off nor what a second read of the same request answers.
#[tokio::test]
async fn reading_an_intent_leaves_the_activity_it_was_read_off_untouched() {
    let emulator = Emulator::new();
    emulator.create_domain(DOMAIN, 90).await;
    put_template_type(&emulator, DOMAIN, TEMPLATE_TYPE, CLICKSTREAM_TEMPLATE).await;
    put_definition(&emulator, DOMAIN, &[(ENABLED_INTENT, true)]).await;
    let email = "reread@example.com";
    let profile = emulator
        .create_profile(DOMAIN, json!({ "EmailAddress": email }))
        .await;
    let unique_key = feed(&emulator, TEMPLATE_TYPE, &profile, "event-reread").await;

    let first = classified(&emulator, "the first read", email).await;
    let second = classified(&emulator, "the second read", email).await;
    assert_eq!(
        (first.clone(), second.clone()),
        (
            expected_entry(INTERNAL_SERVER_ERROR),
            expected_entry(INTERNAL_SERVER_ERROR)
        ),
        "expected two reads to answer the same way, got {first:?} and {second:?}"
    );

    // The object the activity was read off is still the one the profile holds.
    let (status, listed) = emulator
        .post(
            &format!("/domains/{DOMAIN}/profiles/objects"),
            json!({ "ObjectTypeName": TEMPLATE_TYPE, "ProfileId": profile }),
        )
        .await;
    assert_eq!(
        status, 200,
        "after the reads: expected ListProfileObjects 200, got {status} {listed:?}"
    );
    let keys: Vec<String> = listed
        .get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            item.get("ProfileObjectUniqueKey")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    assert_eq!(
        keys,
        vec![unique_key.clone()],
        "after the reads: expected the profile to still hold exactly {unique_key:?}, got \
         {keys:?}"
    );
}
