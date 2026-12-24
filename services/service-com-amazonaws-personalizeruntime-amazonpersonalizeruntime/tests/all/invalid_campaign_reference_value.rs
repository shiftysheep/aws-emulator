// SPDX-License-Identifier: CC0-1.0

//! The rule this suite pins: **the value reported inside `GetActionRecommendations`'
//! invalid-campaign-reference sentence is read from the REQUEST** — the value the caller
//! supplied, verbatim, and the literal `null` exactly when the caller supplied none.
//!
//! `smithy_query(query="operation",operation="GetActionRecommendations")` marks no member of
//! that request `@required`, so a request that leaves `campaignArn` out reaches the handler,
//! where it is refused for the REFERENCE it makes rather than for a requirement it broke:
//! `InvalidInputException` (HTTP 400) `The given campaign ARN is invalid: <value>`, never
//! this service's absent-member constraint clause (`absent_member_constraint_clause.rs` owns
//! that dialect, and the member path it names).
//!
//! What this suite adds to the sibling suites that own the two sentences
//! (`absent_member_constraint_clause.rs`, `arn_resolution_rule.rs`) is where the trailing
//! value comes FROM, which is the half a handler can get right for one recorded request and
//! wrong for every other:
//!
//! * a request that supplies no value reports `null`, whatever else the request carries and
//!   whatever the registry holds;
//! * every value that IS supplied and references no campaign is reported verbatim, so two
//!   requests sending two different values earn two different messages;
//! * `null` is therefore not matched as TEXT: a supplied value whose resource id happens to
//!   read `null` is reported as itself, and a COMPLETE campaign reference spelled that way
//!   earns the resolution sentence instead.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign,
};

use crate::support::{
    absent_member_clause, actions, Emulator, ACCOUNT, ACTION_RECOMMENDATIONS, REGION,
};

/// The member naming the resource this operation acts on.
const INFERENCE_TARGET: &str = "campaignArn";

/// The code and error shape every refusal of this data plane carries.
const CODE: &str = "InvalidInputException";

/// How many entries the seeded Actions catalog holds.
const CATALOG_SIZE: usize = 3;

/// The ARN prefix every value below is built on, so a row varies only the resource part.
/// Built from the account and Region the harness serves, so no row carries a literal
/// account.
fn arn(resource: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{resource}")
}

/// The sentence this operation states for a value that references no campaign, written out
/// here rather than read from the crate: a test asserting the handler's own constant would
/// pass whatever that constant said.
fn invalid_campaign_arn(reported: &str) -> String {
    format!("The given campaign ARN is invalid: {reported}")
}

/// The sentence a COMPLETE campaign reference the plane does not serve earns instead.
fn unresolvable(given: &str) -> String {
    format!("{given} does not exist or is not active yet.")
}

/// What the sentence reports for a reference the request did not make at all.
const ABSENT_REFERENCE: &str = "null";

/// An emulator serving one `PERSONALIZED_ACTIONS` campaign, so a row can show that the
/// refusal of a reference the request never made does not depend on what the registry
/// holds.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    assert!(
        registry::register_campaign(
            &*emulator.engine,
            Campaign::new_actions(arn("campaign/served"), "demo", actions(CATALOG_SIZE))
        ),
        "the campaign seam must register the campaign the registry is meant to hold"
    );
    emulator
}

/// Assert `refusal` is this plane's invalid-input channel, and nothing else.
fn assert_invalid_input(case: &str, refusal: &crate::support::Refusal) {
    assert_eq!(
        (
            refusal.status,
            refusal.code.as_str(),
            refusal.errortype.as_str()
        ),
        (400, CODE, CODE),
        "case {case}: expected 400 {CODE}, got {refusal:?}"
    );
}

/// Requests that supply no `campaignArn`, each with something else around it so nothing but
/// the missing reference can decide the refusal. Every member they do carry is well formed
/// on its own terms — `numResults` inside the documented maximum ("The default is 5. The
/// maximum is 100." per `GetActionRecommendationsRequest$numResults`), the filter members
/// well formed.
fn requests_without_a_campaign_reference() -> Vec<(&'static str, Value)> {
    vec![
        ("with a user", json!({ "userId": "user-1" })),
        (
            "with a user and a numResults",
            json!({ "userId": "user-1", "numResults": 3 }),
        ),
        (
            "with a filter and its values, and no user",
            json!({
                "filterArn": arn("filter/any"),
                "filterValues": { "CHANNEL": "App" },
            }),
        ),
    ]
}

#[tokio::test]
async fn a_reference_the_request_never_made_is_reported_as_no_value_at_all() {
    // Whatever else the request carries, and whatever the registry holds: the member names
    // the only resource this operation can recommend from, so a request supplying none
    // references nothing — a fact about the request alone.
    let expected = invalid_campaign_arn(ABSENT_REFERENCE);

    for (described, emulator) in [
        ("an empty registry", Emulator::new()),
        ("a served campaign", seeded()),
    ] {
        for (form, body) in requests_without_a_campaign_reference() {
            let case = format!("{form}, against {described}");
            let refusal = emulator.refusal(ACTION_RECOMMENDATIONS, body).await;
            assert_invalid_input(&case, &refusal);
            assert_eq!(
                refusal.message, expected,
                "case {case}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert!(
                !refusal.message.contains(INFERENCE_TARGET),
                "case {case}: the refusal is no clause about the member, got {:?}",
                refusal.message
            );
            assert_ne!(
                refusal.message,
                absent_member_clause(INFERENCE_TARGET),
                "case {case}: the member carries no @required, so its absence is never the \
                 absent-member clause"
            );
        }
    }
}

/// Values the boundary admits — each satisfies `Arn`'s modelled
/// `@pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$` — that reference no campaign: another
/// Personalize resource type, no owning account, or no resource named after the campaign
/// type. Each names a DIFFERENT resource, so the value a refusal reports identifies the row
/// that produced it.
fn supplied_values_referencing_no_campaign() -> Vec<(&'static str, String)> {
    vec![
        ("another resource type", arn("dataset-group/analytics")),
        ("a schema, not a campaign", arn("schema/interactions")),
        (
            "a filter whose resource id reads like no value at all",
            arn("filter/null"),
        ),
        (
            "no owning account",
            format!("arn:aws:personalize:{REGION}::campaign/unowned"),
        ),
        (
            "no resource named after the campaign type",
            arn("campaign/"),
        ),
    ]
}

#[tokio::test]
async fn a_supplied_value_that_references_no_campaign_is_reported_verbatim() {
    let emulator = seeded();
    let mut reported_messages: BTreeSet<String> = BTreeSet::new();

    for (case, sent) in supplied_values_referencing_no_campaign() {
        let refusal = emulator
            .refusal(
                ACTION_RECOMMENDATIONS,
                json!({ "campaignArn": sent, "userId": "user-1" }),
            )
            .await;
        assert_invalid_input(case, &refusal);
        let expected = invalid_campaign_arn(&sent);
        assert_eq!(
            refusal.message, expected,
            "case {case}: expected {expected:?}, got {:?}",
            refusal.message
        );
        assert_ne!(
            refusal.message,
            invalid_campaign_arn(ABSENT_REFERENCE),
            "case {case}: a value the request DID send is never reported as no value at all"
        );
        assert!(
            reported_messages.insert(refusal.message.clone()),
            "case {case}: two different values must not earn one message, got {:?} twice",
            refusal.message
        );
    }
}

#[tokio::test]
async fn a_complete_reference_earns_the_resolution_sentence_whatever_it_spells() {
    // The condition that must stay distinct from both of the above: a complete reference the
    // registry holds no campaign for changes by itself once the create behind it completes,
    // which a reference the request never made does not. Including one whose resource id
    // reads `null` — the absent reference is reported as that text, never matched as it.
    let emulator = seeded();

    for (case, sent) in [
        ("an unregistered campaign", arn("campaign/never-created")),
        (
            "an unregistered campaign whose resource id reads like no value at all",
            arn("campaign/null"),
        ),
    ] {
        let refusal = emulator
            .refusal(
                ACTION_RECOMMENDATIONS,
                json!({ "campaignArn": sent, "userId": "user-1" }),
            )
            .await;
        assert_invalid_input(case, &refusal);
        let expected = unresolvable(&sent);
        assert_eq!(
            refusal.message, expected,
            "case {case}: expected {expected:?}, got {:?}",
            refusal.message
        );
        assert_ne!(
            refusal.message,
            invalid_campaign_arn(ABSENT_REFERENCE),
            "case {case}: a complete reference is never reported as no reference at all"
        );
    }
}
