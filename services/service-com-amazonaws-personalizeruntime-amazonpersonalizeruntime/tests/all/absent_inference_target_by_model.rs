// SPDX-License-Identifier: CC0-1.0

//! The rule this suite pins, across every operation of this data plane at once: **a request
//! that names NO inference target is refused through the channel the MODEL puts that member
//! in, and a member naming the resource an operation acts on is never refused for a
//! requirement it broke when the model leaves it optional.**
//!
//! `smithy_query(query="operation",operation="GetRecommendations,GetPersonalizedRanking,GetActionRecommendations")`
//! reports three different arrangements of the member(s) that name a target, and each one
//! decides a different refusal:
//!
//! * `GetPersonalizedRanking$campaignArn` is `@required`, so the request never reaches the
//!   handler: the BOUNDARY answers its own constraint clause naming that member.
//! * `GetRecommendations` takes two optional ALTERNATIVES (`campaignArn`, `recommenderArn`),
//!   so a request supplying neither reaches the handler and earns that operation's fixed
//!   sentence naming the two members a caller could have supplied.
//! * `GetActionRecommendations$campaignArn` is optional and the operation models no
//!   alternative to it, so a request supplying none makes no complete reference to a
//!   campaign: it earns the invalid-reference sentence that operation words with the
//!   member's own resource kind, with the value the request did not send rendered as the
//!   literal `null`.
//!
//! Each of those three sentences is owned, over a table of requests, by the suite for its own
//! operation (`invalid_campaign_reference_value.rs`, `no_inference_target_refusal.rs`,
//! `absent_member_constraint_clause.rs`). What is pinned HERE is only what no single-operation
//! suite can see: that the three refusals this one plane states for one condition are
//! pairwise distinct AS ANSWERED, and that on every one of the three a target that IS named
//! and cannot be served earns the resolution sentence instead — so a client reading the
//! message can tell "you named no target" from "the target you named is not servable"
//! whichever of the three operations it called.

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType,
};

use crate::support::{
    absent_member_clause, actions, items, Emulator, ACCOUNT, ACTION_RECOMMENDATIONS,
    PERSONALIZE_RANKING, RECOMMENDATIONS, REGION,
};

/// The code a refusal the HANDLER takes carries on this plane.
const HANDLER_CODE: &str = "InvalidInputException";

/// The code the BOUNDARY answers a constraint the model carries with.
const BOUNDARY_CODE: &str = "ValidationException";

/// The user every row supplies, so nothing but the target it leaves out can decide the
/// refusal.
const USER: &str = "user-1";

/// How many entries the seeded catalogs hold.
const CATALOG_SIZE: usize = 3;

/// An ARN in the account and Region this harness serves, so no row carries a literal
/// account.
fn arn(resource: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{resource}")
}

/// The sentence `GetActionRecommendations` words a reference that is no complete campaign
/// reference with: the member's resource kind and the value the request sent. Written out
/// here rather than read from the crate, so the assertion cannot pass on whatever a constant
/// of the implementation says.
fn invalid_campaign_arn(reported: &str) -> String {
    format!("The given campaign ARN is invalid: {reported}")
}

/// What that sentence reports for a reference the request did not make at all.
const ABSENT_REFERENCE: &str = "null";

/// The sentence `GetRecommendations` answers a request naming neither alternative with.
const NO_TARGET: &str = "campaignArn or recommenderArn required.";

/// The boundary's clause for a `@required` member the request left out, in the envelope the
/// validation pass states one violation in.
fn boundary_absent_member(member: &str) -> String {
    format!("1 validation error detected: {}", absent_member_clause(member))
}

/// The sentence a COMPLETE reference the registry cannot serve earns, on every operation.
fn unresolvable(given: &str) -> String {
    format!("{given} does not exist or is not active yet.")
}

/// One operation of this plane, with how the model arranges the member(s) that name its
/// inference target and the refusal that follows from it.
struct AbsentTarget {
    /// The operation, and what the model says about its target member(s).
    case: &'static str,
    route: &'static str,
    /// A request that names no target at all. Every other member it carries is well formed,
    /// so nothing but the absent target can decide the refusal.
    body: Value,
    /// The error shape the refusal carries.
    code: &'static str,
    /// The whole message it states.
    message: String,
    /// The same operation carrying a COMPLETE reference to a campaign the registry holds
    /// nothing for: the refusal the no-target one has to stay distinct from.
    unservable: Value,
}

/// A campaign ARN no registry below holds.
fn unregistered() -> String {
    arn("campaign/never-created")
}

fn rows() -> Vec<AbsentTarget> {
    vec![
        AbsentTarget {
            case: "GetActionRecommendations, whose campaignArn is optional with no modelled \
                   alternative",
            route: ACTION_RECOMMENDATIONS,
            body: json!({ "userId": USER }),
            code: HANDLER_CODE,
            message: invalid_campaign_arn(ABSENT_REFERENCE),
            unservable: json!({ "campaignArn": unregistered(), "userId": USER }),
        },
        AbsentTarget {
            case: "GetRecommendations, whose campaignArn and recommenderArn are optional \
                   alternatives",
            route: RECOMMENDATIONS,
            body: json!({ "userId": USER }),
            code: HANDLER_CODE,
            message: NO_TARGET.to_string(),
            unservable: json!({ "campaignArn": unregistered(), "userId": USER }),
        },
        AbsentTarget {
            case: "GetPersonalizedRanking, whose campaignArn is @required",
            route: PERSONALIZE_RANKING,
            // Every other `@required` member of this request IS supplied, so the one
            // violation the envelope counts is the absent target.
            body: json!({ "userId": USER, "inputList": ["item-1", "item-2"] }),
            code: BOUNDARY_CODE,
            message: boundary_absent_member("campaignArn"),
            unservable: json!({
                "campaignArn": unregistered(),
                "userId": USER,
                "inputList": ["item-1", "item-2"],
            }),
        },
    ]
}

/// An emulator serving one campaign of each recipe type these operations ask for, so no row
/// is refused for an empty registry rather than for the member under test, and the
/// unservable-reference row names the one ARN nothing holds.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    let engine = &*emulator.engine;
    for (resource, recipe_type) in [
        ("campaign/user", RecipeType::UserPersonalization),
        ("campaign/ranking", RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                engine,
                Campaign::new(arn(resource), "demo", recipe_type, items(CATALOG_SIZE))
            ),
            "case {resource}: the campaign seam must register the campaign"
        );
    }
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new_actions(arn("campaign/actions"), "actions", actions(CATALOG_SIZE))
        ),
        "the campaign seam must register the PERSONALIZED_ACTIONS campaign"
    );
    emulator
}

#[tokio::test]
async fn each_operation_states_its_own_absent_target_refusal_and_no_two_read_alike() {
    let emulator = seeded();
    // What the three operations ANSWERED, so the distinctness below is asserted over the
    // emulator's own messages rather than over the expectations this file writes.
    let mut answered: Vec<(&str, String)> = Vec::new();

    for row in rows() {
        let case = row.case;
        let refusal = emulator.refusal(row.route, row.body.clone()).await;
        assert_eq!(
            (
                refusal.status,
                refusal.code.as_str(),
                refusal.errortype.as_str()
            ),
            (400, row.code, row.code),
            "case {case}: expected 400 {} in both __type and x-amzn-errortype, got {refusal:?}",
            row.code
        );
        assert_eq!(
            refusal.message, row.message,
            "case {case}: expected {:?}, got {:?}",
            row.message, refusal.message
        );
        // An operation whose model leaves the target member optional never answers the
        // absent-member constraint clause for it: the boundary cannot have told the caller
        // the member was missing, so the handler states the reference the request failed to
        // make instead.
        if row.code == HANDLER_CODE {
            for clause in [
                absent_member_clause("campaignArn"),
                boundary_absent_member("campaignArn"),
            ] {
                assert_ne!(
                    refusal.message, clause,
                    "case {case}: an optional target member is never refused as an absent \
                     required member"
                );
            }
        }
        answered.push((case, refusal.message));
    }

    // One plane, three operations, and on two of them one code and one status: the message
    // is the only observable separating them, so no two of the answers may read alike.
    for (index, (case, message)) in answered.iter().enumerate() {
        for (other_case, other) in answered.iter().skip(index + 1) {
            assert_ne!(
                message, other,
                "case {case} against {other_case}: the refusals must stay distinguishable, got \
                 {message:?} twice"
            );
        }
    }
}

#[tokio::test]
async fn a_target_that_is_named_and_cannot_be_served_earns_the_resolution_sentence_instead() {
    // The complement that keeps the rule to the class it is about: on every one of the three
    // operations a COMPLETE reference the registry holds nothing for is a condition that
    // changes by itself once the create behind it completes, so it is worded by naming the
    // ARN the request sent — never as no reference at all, and never as the boundary's
    // clause about the member.
    let emulator = seeded();
    let expected = unresolvable(&unregistered());

    for row in rows() {
        let refusal = emulator.refusal(row.route, row.unservable.clone()).await;
        assert_eq!(
            (
                refusal.status,
                refusal.code.as_str(),
                refusal.errortype.as_str()
            ),
            (400, HANDLER_CODE, HANDLER_CODE),
            "case {}: a named target is resolved by the handler, got {refusal:?}",
            row.case
        );
        assert_eq!(
            refusal.message, expected,
            "case {}: expected {expected:?}, got {:?}",
            row.case, refusal.message
        );
        assert_ne!(
            refusal.message, row.message,
            "case {}: naming a target the registry cannot serve must not read like naming no \
             target at all",
            row.case
        );
    }
}
