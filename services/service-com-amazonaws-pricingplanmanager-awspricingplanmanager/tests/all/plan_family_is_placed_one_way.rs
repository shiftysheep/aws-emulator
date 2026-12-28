// SPDX-License-Identifier: CC0-1.0

//! Whether a request's `planFamily` NAMES a plan family is one question, answered the same
//! way by every rule of this service that keys on a family.
//!
//! RULE: `planFamily` is a plain string in the model
//! (`smithy_query(query="shape",shape="CreateSubscriptionInput")`), so a family is
//! identified by its NAME, matched ignoring ASCII case — and that single reading decides
//! every family rule at once. A `planFamily` the plan catalogue resolves to a family's plan
//! is a `planFamily` that family's resource rules hold, and one the catalogue resolves to
//! nothing is held by no family's rules at all; the two can never disagree.
//!
//! One `CreateSubscription` call reaches all three rules a family decides — the catalogue
//! the plan is resolved from, the resource COMPOSITION the family documents ("the resources
//! must include exactly one Amazon CloudFront distribution and exactly one WAF web ACL"),
//! and what the plan TIER covers within that family (a CloudFront KeyValueStore, which the
//! free tier does not carry) — so each test below drives the whole set of spellings through
//! that one operation and pins which answer each rule gives. A second call under the first
//! one's `clientToken` reaches the fourth: whether a retry asks for the subscription the
//! token was minted for, which is the same question about the family and so has the same
//! answer.
//!
//! The rows differ along what the rule generalises over: the CASE a caller spells the family
//! in (the published spelling, all lower, all upper and mixed), the family itself (both the
//! catalogue's), the plan tier, which rule the row isolates, and — for the spellings that
//! name no family — how a value differs from a family's name (leading space, trailing space,
//! inner space, an extra letter, the empty string).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness, the `CreateSubscription` body builder and the ARN builders are the
// sibling suites' — the ONE harness of this crate's integration tests — and the expected
// plan-tier sentence is the one the suite that owns that wording writes.
use super::plan_tier_incompatibility_refusal::incompatible_with_tier;
use super::subscription_lifecycle::{create_body_naming, distribution, key_value_store, web_acl};
use super::subscription_refusal_surface::{CONFLICT_EXCEPTION, TOKEN_PARAMETERS_DIFFER};
use super::subscription_wire_form::{call, router, Answer};

/// The code the CloudFront family's flat-rate plan is published under, which is how a
/// refusal about one of its tiers names the plan.
///
/// Written out here rather than read from the crate — an assertion against the
/// implementation's own value could not fail.
const CLOUDFRONT_PLAN_CODE: &str = "CF_FRP";

/// Spellings that NAME the CloudFront family: its published name and its ASCII-case
/// variants, which are the one family.
const CLOUDFRONT_SPELLINGS: [&str; 5] = [
    "CloudFront",
    "cloudfront",
    "CLOUDFRONT",
    "ClOuDfRoNt",
    "cloudFRONT",
];

/// Spellings that name the OTHER family this service offers, the one the model documents no
/// composition and no tier-placed resource for.
const OTHER_FAMILY_SPELLINGS: [&str; 3] = ["Route53", "route53", "ROUTE53"];

/// Values that name NO family of this service: a family's name is matched whole, so
/// surrounding or inner space, an extra letter and the empty string each name something
/// else.
const NO_FAMILY_SPELLINGS: [&str; 6] = [
    " CloudFront",
    "CloudFront ",
    "Cloud Front",
    "CloudFronts",
    "CloudFront!",
    "",
];

/// `CreateSubscription` over the plan `family`/`tier` names and the resources `named`.
async fn create_over(
    router: &MultiServiceRouter,
    family: &str,
    tier: &str,
    named: &[String],
) -> Answer {
    call(
        router,
        "CreateSubscription",
        create_body_naming(family, tier, named, Some("IMMEDIATE")),
        None,
    )
    .await
}

/// How many subscriptions the account holds, read through `ListSubscriptions`.
async fn stored_subscriptions(router: &MultiServiceRouter, label: &str) -> usize {
    let listed = call(router, "ListSubscriptions", json!({}), None).await;
    assert_eq!(
        listed.status, 200,
        "case {label:?}: ListSubscriptions must answer, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["subscriptionSummaries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// Every spelling of a family's name resolves to that family's PLAN: a tier the plan does
/// not offer is refused naming that plan's published code, and a tier it offers is created
/// and reads back carrying the spelling the request sent.
#[tokio::test]
async fn every_spelling_of_a_family_resolves_to_its_plan() {
    for (index, spelling) in CLOUDFRONT_SPELLINGS.iter().enumerate() {
        let label = format!("{spelling:?} resolves to the CloudFront plan");
        let router = router();
        let named = vec![
            distribution(&format!("E{index}CATALOG")),
            web_acl(&format!("acl-catalog-{index}")),
        ];

        // The catalogue placed the family: the tier is weighed WITHIN the plan that family
        // names, and the refusal names that plan.
        let refused = create_over(&router, spelling, "NotARealPlanTier", &named).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: a tier the plan does not offer must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        let expected = format!(
            "Invalid plan tier \"NotARealPlanTier\" for the plan \"{CLOUDFRONT_PLAN_CODE}\""
        );
        let message = refused.message(&label);
        assert_eq!(
            message, expected,
            "case {label:?}: expected the message {expected:?}, got {message:?}"
        );

        let created = create_over(&router, spelling, "PRO", &named).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: a tier the plan offers must be created, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["planFamily"],
            json!(spelling),
            "case {label:?}: expected the subscription to carry the family the request named, \
             got {:?}",
            created.body["planFamily"]
        );

        // The ROUND TRIP: what the create stored is what a read reports.
        let arn = created.string("arn");
        let read = call(&router, "GetSubscription", json!({"arn": arn}), None).await;
        assert_eq!(
            read.status, 200,
            "case {label:?}: GetSubscription must answer the stored subscription, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["planFamily"],
            json!(spelling),
            "case {label:?}: expected the stored family {spelling:?}, got {:?}",
            read.body["planFamily"]
        );
    }
}

/// Every spelling of the documented family is held to that family's resource COMPOSITION: a
/// set missing one of the kinds it requires is refused whichever case the family is spelled
/// in, while the other family — which documents no composition — admits the same set.
#[tokio::test]
async fn every_spelling_of_the_family_is_held_to_its_composition() {
    // The tier rotates across the rows so the composition rule is seen to be the family's
    // rather than any one tier's.
    let tiers = ["FREE", "PRO", "BUSINESS", "PREMIUM", "PRO"];

    for (index, spelling) in CLOUDFRONT_SPELLINGS.iter().enumerate() {
        let tier = tiers[index % tiers.len()];
        let label = format!("{spelling:?} at {tier} over a distribution alone");
        let router = router();
        // A distribution with no web ACL: a set the documented composition does not admit,
        // and one the tier covers at every tier, so only the composition can refuse it.
        let named = vec![distribution(&format!("E{index}COMPOSE"))];

        let refused = create_over(&router, spelling, tier, &named).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: a set the family's composition does not admit must be refused 400, \
             got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {label:?}: expected the business-rule error, got {:?}",
            refused.error_code
        );
        let expected = incompatible_with_tier(tier);
        let message = refused.message(&label);
        assert_eq!(
            message, expected,
            "case {label:?}: expected the message {expected:?}, got {message:?}"
        );
        assert_eq!(
            stored_subscriptions(&router, &label).await,
            0,
            "case {label:?}: a refused create must store no subscription"
        );
    }

    for (index, spelling) in OTHER_FAMILY_SPELLINGS.iter().enumerate() {
        let label = format!("{spelling:?} documents no composition");
        let router = router();
        let named = vec![distribution(&format!("E{index}NOCOMPOSE"))];

        let created = create_over(&router, spelling, "PRO", &named).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: a family with no documented composition must admit the set, got {} \
             {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["resourceArns"],
            json!(named),
            "case {label:?}: expected the subscription to cover {named:?}, got {:?}",
            created.body["resourceArns"]
        );
    }
}

/// Every spelling of the documented family is held to what its plan TIER covers: the free
/// tier does not carry a KeyValueStore whichever case the family is spelled in, every paid
/// tier does, and the other family places no resource by the tier at all.
#[tokio::test]
async fn every_spelling_of_the_family_is_held_to_its_tier_coverage() {
    for (index, spelling) in CLOUDFRONT_SPELLINGS.iter().enumerate() {
        // The composition is satisfied in every row below, so what the tier covers is the
        // only question left to refuse the set.
        let named = vec![
            distribution(&format!("E{index}TIER")),
            web_acl(&format!("acl-tier-{index}")),
            key_value_store(&format!("kvs-tier-{index}")),
        ];

        let free_label = format!("{spelling:?} at FREE over a KeyValueStore");
        let free_router = router();
        let refused = create_over(&free_router, spelling, "FREE", &named).await;
        assert_eq!(
            refused.status, 400,
            "case {free_label:?}: a resource the free tier does not cover must be refused 400, \
             got {} {:?}",
            refused.status, refused.body
        );
        let expected = incompatible_with_tier("FREE");
        let message = refused.message(&free_label);
        assert_eq!(
            message, expected,
            "case {free_label:?}: expected the message {expected:?}, got {message:?}"
        );
        assert_eq!(
            stored_subscriptions(&free_router, &free_label).await,
            0,
            "case {free_label:?}: a refused create must store no subscription"
        );

        for tier in ["PRO", "BUSINESS", "PREMIUM"] {
            let paid_label = format!("{spelling:?} at {tier} over a KeyValueStore");
            let paid_router = router();
            let created = create_over(&paid_router, spelling, tier, &named).await;
            assert_eq!(
                created.status, 200,
                "case {paid_label:?}: a paid tier covers a KeyValueStore, got {} {:?}",
                created.status, created.body
            );
            assert_eq!(
                created.body["resourceArns"],
                json!(named),
                "case {paid_label:?}: expected the subscription to cover {named:?}, got {:?}",
                created.body["resourceArns"]
            );
        }
    }

    for (index, spelling) in OTHER_FAMILY_SPELLINGS.iter().enumerate() {
        let label = format!("{spelling:?} places no resource by the tier");
        let router = router();
        let named = vec![key_value_store(&format!("kvs-notier-{index}"))];

        let created = create_over(&router, spelling, "FREE", &named).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: a family the model places no resource by the tier for must admit \
             the set, got {} {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["resourceArns"],
            json!(named),
            "case {label:?}: expected the subscription to cover {named:?}, got {:?}",
            created.body["resourceArns"]
        );
    }
}

/// Every spelling of a family's name is that one family to a `clientToken` too: a retry of
/// the minting request that spells the family another way is the SAME request, so it is
/// answered with the original response — the subscription and the `ETag` the minting call
/// served — and mints nothing; a token carrying the OTHER family is a different request and
/// earns the modelled conflict; and a value naming no family at all is still refused by the
/// catalogue, which runs ahead of the token.
///
/// The rows differ along which family the subscription is bought in and along the case the
/// retry spells it in.
#[tokio::test]
async fn every_spelling_of_a_family_is_one_request_under_one_client_token() {
    // (the family the minting request states, every spelling that names it, a value naming
    //  the OTHER family this service offers)
    let families: [(&str, &[&str], &str); 2] = [
        ("CloudFront", &CLOUDFRONT_SPELLINGS, "Route53"),
        ("Route53", &OTHER_FAMILY_SPELLINGS, "CloudFront"),
    ];

    for (family_index, (minting_family, spellings, other_family)) in families.iter().enumerate() {
        for (index, spelling) in spellings.iter().enumerate() {
            let label = format!("{minting_family:?} retried as {spelling:?}");
            // A store of its own per row: a resource is covered by at most one subscription.
            let router = router();
            // Composed as the documented family requires, so the set is admitted whichever
            // family the row buys in.
            let named = vec![
                distribution(&format!("E{family_index}{index}TOKEN")),
                web_acl(&format!("acl-token-{family_index}-{index}")),
            ];
            let token = format!("token-family-{family_index}-{index}");

            let mut minting = create_body_naming(minting_family, "PRO", &named, Some("IMMEDIATE"));
            minting["clientToken"] = json!(token);
            let created = call(&router, "CreateSubscription", minting.clone(), None).await;
            assert_eq!(
                created.status, 200,
                "case {label:?}: the minting call must be served, got {} {:?}",
                created.status, created.body
            );
            let created_etag = created.require_etag(&label);

            // 1. The minting request, retried with the family spelled another way: the one
            //    family, so the one request.
            let mut retry = minting.clone();
            retry["planFamily"] = json!(spelling);
            let replay = call(&router, "CreateSubscription", retry.clone(), None).await;
            assert_eq!(
                replay.status, 200,
                "case {label:?}: a retry naming the one family must be served the original \
                 response, got {} {:?}",
                replay.status, replay.body
            );
            assert_eq!(
                replay.body, created.body,
                "case {label:?}: expected the original response {:?}, got {:?}",
                created.body, replay.body
            );
            assert_eq!(
                replay.require_etag(&label),
                created_etag,
                "case {label:?}: a retry must answer the entity tag the minting call served"
            );
            assert_eq!(
                stored_subscriptions(&router, &label).await,
                1,
                "case {label:?}: one clientToken mints exactly one subscription"
            );

            // 2. The same token carrying the OTHER family: a request nobody made under it.
            let mut other = minting.clone();
            other["planFamily"] = json!(other_family);
            let refused = call(&router, "CreateSubscription", other, None).await;
            assert_eq!(
                refused.status, 409,
                "case {label:?}: the other family under this token is a different request, so \
                 it must be refused 409, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code.as_deref(),
                Some(CONFLICT_EXCEPTION),
                "case {label:?}: unexpected error code for {:?}",
                refused.body
            );
            assert_eq!(
                refused.message(&label),
                TOKEN_PARAMETERS_DIFFER,
                "case {label:?}: unexpected message for {:?}",
                refused.body
            );

            // 3. A value naming no family is refused by the catalogue, which runs ahead of
            //    the token, so the token never weighs it.
            let mut nameless = minting.clone();
            nameless["planFamily"] = json!(NO_FAMILY_SPELLINGS[0]);
            let invalid = call(&router, "CreateSubscription", nameless, None).await;
            assert_eq!(
                invalid.status, 400,
                "case {label:?}: a value naming no family must be refused 400, got {} {:?}",
                invalid.status, invalid.body
            );
            let expected = format!("Invalid plan name: {}", NO_FAMILY_SPELLINGS[0]);
            let message = invalid.message(&label);
            assert_eq!(
                message, expected,
                "case {label:?}: expected the message {expected:?}, got {message:?}"
            );

            // Neither refusal wrote anything, and the retry minted nothing.
            assert_eq!(
                stored_subscriptions(&router, &label).await,
                1,
                "case {label:?}: a replayed token must leave the one subscription it minted"
            );
            let arn = created.string("arn");
            let read = call(&router, "GetSubscription", json!({"arn": arn}), None).await;
            assert_eq!(
                read.status, 200,
                "case {label:?}: GetSubscription must answer the stored subscription, got {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                read.body["planFamily"],
                json!(minting_family),
                "case {label:?}: the stored family is the one the minting call named, got {:?}",
                read.body["planFamily"]
            );
            assert_eq!(
                read.require_etag(&label),
                created_etag,
                "case {label:?}: a replayed token must not move the concurrency token"
            );
        }
    }
}

/// A `planFamily` that names no family of this service is refused by the catalogue — with
/// the family the request carried — so no later family rule weighs it and nothing is
/// stored.
#[tokio::test]
async fn a_value_that_names_no_family_is_refused_by_the_catalogue() {
    for (index, spelling) in NO_FAMILY_SPELLINGS.iter().enumerate() {
        let label = format!("{spelling:?} names no family");
        let router = router();
        // A set the documented family's composition WOULD admit: what refuses the row is
        // the family, not its resources.
        let named = vec![
            distribution(&format!("E{index}NOFAMILY")),
            web_acl(&format!("acl-nofamily-{index}")),
        ];

        let refused = create_over(&router, spelling, "PRO", &named).await;
        assert_eq!(
            refused.status, 400,
            "case {label:?}: a family no plan is offered for must be refused 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {label:?}: expected the business-rule error, got {:?}",
            refused.error_code
        );
        let expected = format!("Invalid plan name: {spelling}");
        let message = refused.message(&label);
        assert_eq!(
            message, expected,
            "case {label:?}: expected the message {expected:?}, got {message:?}"
        );
        assert_eq!(
            refused.opt_string("resourceId"),
            None,
            "case {label:?}: a plan family identifies no resource, got {:?}",
            refused.body
        );
        assert_eq!(
            stored_subscriptions(&router, &label).await,
            0,
            "case {label:?}: a refused create must store no subscription"
        );
    }
}
