// SPDX-License-Identifier: CC0-1.0

//! Which members of a `CreateSubscription` request say WHICH subscription it asks for.
//!
//! `clientToken` is "a unique, case-sensitive identifier that you provide to ensure that
//! the request is handled only once. If you send the same request with the same client
//! token, the API returns the original response without creating a duplicate subscription"
//! (`smithy_query(query="doc",shape="CreateSubscriptionInput",member="clientToken")`). The
//! promise is about the SAME request: a token is a safe-retry handle on one request, not a
//! name for whatever the caller sends next. So a replay is answered with the ORIGINAL
//! response — the subscription and the `ETag` the minting call itself answered with — only
//! when the request is the same one; a token replayed with different parameters is a caller
//! mistake — it asked for one subscription and would be handed another — and is refused
//! with the modelled `ConflictException` (HTTP 409, "The request conflicts with the current
//! state of the resource"), whose `resourceId` names the subscription the token already
//! stands for. Nothing is written on either path.
//!
//! Answering a retry with the ORIGINAL response, rather than with the record as the store
//! holds it at replay time, is the same reading every CHANGING call of this service gives
//! the member ([`super::mutation_idempotency`]): the answer a token stands for is the one
//! its call produced, so a caller that lost that answer gets it back verbatim however far
//! the subscription has moved on since.
//!
//! WHICH members identify the subscription a request asks for is the whole of what this
//! module decides: the plan it buys (`planFamily`, `planTier`, `usageLevel`), the resources
//! it covers (`resourceArns`) and whether it is held for approval (`approvalMode`) — every
//! member of `CreateSubscriptionInput` other than the token itself.
//!
//! A replay is weighed against the REQUEST the token was minted for, which is recorded with
//! the token at the mint ([`MintedToken`]) and never rewritten afterwards. The subscription's
//! own fields cannot answer the question: `planTier`, `usageLevel` and `resourceArns` all
//! move while the subscription lives — an update, a resource association or a scheduled
//! change that falls due writes them — so weighing a replay against the record as it stands
//! would refuse the first request once the subscription had moved on, and admit a request
//! that was never made under that token.

use super::plan_catalog::names_plan_family;
use super::resource_set;
use super::{ApprovalMode, SubscriptionRecord};
use crate::ops::types::ConflictException;

/// The members of a `CreateSubscription` request that say which subscription it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubscriptionIdentity<'request> {
    /// `planFamily`: the plan family the subscription is bought in, as the request spelled
    /// it — read as the family it NAMES ([`super::plan_catalog::names_plan_family`]).
    pub plan_family: &'request str,
    /// `planTier`: the tier within that family.
    pub plan_tier: &'request str,
    /// `usageLevel`: the level within the tier, when the request states one.
    pub usage_level: Option<&'request str>,
    /// `resourceArns`: the resources the subscription covers.
    pub resource_arns: &'request [String],
    /// `approvalMode`, after `CreateSubscription`'s own default has been applied — so a
    /// request that leaves it out asks for the same subscription as one that states the
    /// default.
    pub approval_mode: ApprovalMode,
}

impl SubscriptionIdentity<'_> {
    /// Whether this request is the one `minted` records, i.e. whether it is a replay of the
    /// call that minted the token rather than a different request carrying it.
    ///
    /// Every identifying member has to agree, and each is read the way this service reads
    /// that member everywhere else — two requests ask for the same subscription exactly when
    /// every member of the one NAMES what the other's does.
    ///
    /// The resources are compared as the SET they are — `resourceArns` names "the resources
    /// to include in the subscription", and a subscription covers each named resource once
    /// however the list was ordered or repeated — so the same resources named in another
    /// order are the same request, while one more or one fewer resource is a different one.
    /// That comparison is the service's one statement of the rule ([`super::resource_set`]),
    /// the same one a changing call's token is weighed by. The family is read by this
    /// service's one reading of a `planFamily` ([`super::plan_catalog::names_plan_family`]),
    /// the reading that decides which plan a request resolves to and which family rules hold
    /// it: two spellings that name the one family ask for the one plan, so they cannot be two
    /// requests here. `planTier` and `usageLevel` carry no such reading — a tier is matched
    /// exactly where the catalogue weighs it ([`super::plan_catalog::Plan::offers_tier`]) —
    /// so they are compared as stated.
    pub fn matches(&self, minted: &MintedRequest) -> bool {
        names_plan_family(self.plan_family, &minted.plan_family)
            && self.plan_tier == minted.plan_tier
            && self.usage_level == minted.usage_level.as_deref()
            && self.approval_mode == minted.approval_mode
            && resource_set::names_the_same(self.resource_arns, &minted.resource_arns)
    }

    /// These identifying members, owned, so the store can keep the request a `clientToken`
    /// was minted for for as long as the token answers for it.
    pub fn to_minted_request(&self) -> MintedRequest {
        MintedRequest {
            plan_family: self.plan_family.to_string(),
            plan_tier: self.plan_tier.to_string(),
            usage_level: self.usage_level.map(str::to_string),
            resource_arns: resource_set::owned(self.resource_arns),
            approval_mode: self.approval_mode,
        }
    }
}

/// The identifying members of the `CreateSubscription` request a `clientToken` was minted
/// for, owned and never rewritten: what a later call carrying that token is weighed against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintedRequest {
    /// `planFamily`, as the minting request stated it — weighed as the family it NAMES, so a
    /// retry spelling that family another way is still this request ([`SubscriptionIdentity::matches`]).
    pub plan_family: String,
    /// `planTier`, as the minting request stated it — not the tier the subscription is on
    /// now, which an update or a due downgrade may since have changed.
    pub plan_tier: String,
    /// `usageLevel`, as the minting request stated it, when it stated one.
    pub usage_level: Option<String>,
    /// The resources the minting request named, each once in a stable order, since a
    /// request names a SET and the subscription's own set moves as resources are
    /// associated and disassociated.
    pub resource_arns: Vec<String>,
    /// `approvalMode`, after `CreateSubscription`'s own default was applied.
    pub approval_mode: ApprovalMode,
}

/// What a `clientToken` this store has already seen stands for: the subscription the call
/// carrying it minted, the request that call made, and the answer it served.
#[derive(Debug, Clone)]
pub struct MintedToken {
    /// The `arn` of the subscription the token minted.
    pub arn: String,
    /// The request the token was minted for.
    pub request: MintedRequest,
    /// The subscription as the minting call answered it — the original response a retry
    /// earns, `ETag` included. Held beside the live record because the record moves while
    /// the subscription lives (an update, a resource association, a change the clock
    /// applied), and the answer a retry is owed is the one the first call produced.
    pub answered: SubscriptionRecord,
}

/// How a `CreateSubscription` call carrying a `clientToken` the store has already seen is
/// answered.
#[derive(Debug)]
pub enum TokenReplay<'store> {
    /// The token stands for THIS request, so the call is a retry of it: it is answered with
    /// the original response — the subscription and the `ETag` the minting call served —
    /// and no second subscription.
    Original(&'store SubscriptionRecord),
    /// The token stands for a different request, so answering with the stored subscription
    /// would hand the caller a subscription it did not ask for: the modelled conflict.
    OtherRequest(ConflictException),
}

/// How this service refuses a `clientToken` replayed with different parameters: the
/// modelled `ConflictException` (HTTP 409), whose `resourceId` is `@required` and names the
/// subscription `arn` the token already stands for.
///
/// The sentence is fixed text: it states what a `clientToken` is for, so it carries no
/// value from the request and none from the store. Recorded behaviour.
pub fn client_token_parameters_differ(arn: &str) -> ConflictException {
    ConflictException {
        message: "The clientToken matches a previous request but the request parameters \
                  differ. Reuse a clientToken only for an identical request."
            .to_string(),
        resource_id: arn.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::plan_catalog::PLAN_CATALOG;

    /// The ARN forms the owning services mint, which the rows below name.
    const DISTRIBUTION: &str = "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE";
    const WEB_ACL: &str =
        "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555";
    const HOSTED_ZONE: &str = "arn:aws:route53:::hostedzone/Z1EXAMPLE";

    /// The request every row is compared against: the `CloudFront` family at the free tier
    /// with no usage level, immediate approval, covering the distribution and the web ACL.
    fn minted() -> MintedRequest {
        MintedRequest {
            plan_family: "CloudFront".to_string(),
            plan_tier: "FREE".to_string(),
            usage_level: None,
            resource_arns: vec![DISTRIBUTION.to_string(), WEB_ACL.to_string()],
            approval_mode: ApprovalMode::Immediate,
        }
    }

    /// A request over `resources`, otherwise the minted request's own parameters.
    fn request<'a>(resources: &'a [String]) -> SubscriptionIdentity<'a> {
        SubscriptionIdentity {
            plan_family: "CloudFront",
            plan_tier: "FREE",
            usage_level: None,
            resource_arns: resources,
            approval_mode: ApprovalMode::Immediate,
        }
    }

    /// A request in the plan family `family` over `resources`, otherwise the minted
    /// request's own parameters.
    fn request_in<'a>(family: &'a str, resources: &'a [String]) -> SubscriptionIdentity<'a> {
        SubscriptionIdentity {
            plan_family: family,
            ..request(resources)
        }
    }

    /// RULE: the family a request states is weighed as the family it NAMES — the name
    /// matched ignoring ASCII case, this crate's one reading of a `planFamily` — so two
    /// spellings of one family are one request, while a value naming another family or no
    /// family at all is another request. The rows differ along the case pattern, along which
    /// family is named, and along how a value fails to name a family (leading, trailing and
    /// inner space, an extra letter, the empty string).
    #[test]
    fn a_family_spelled_in_another_ascii_case_asks_for_the_same_subscription() {
        let pair = vec![DISTRIBUTION.to_string(), WEB_ACL.to_string()];

        // (case, the family the minting request stated, the family the replay states,
        //  whether the replay asks for the minted subscription)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the published spelling, replayed verbatim",
                "CloudFront",
                "CloudFront",
                true,
            ),
            (
                "the published spelling, replayed all lower",
                "CloudFront",
                "cloudfront",
                true,
            ),
            (
                "all lower, replayed all upper",
                "cloudfront",
                "CLOUDFRONT",
                true,
            ),
            (
                "mixed case, replayed in another mixed case",
                "ClOuDfRoNt",
                "cloudFRONT",
                true,
            ),
            // The catalogue's other family, which the report does not cite.
            (
                "the other family, replayed all lower",
                "Route53",
                "route53",
                true,
            ),
            (
                "the other family, replayed all upper",
                "route53",
                "ROUTE53",
                true,
            ),
            (
                "one family replayed as the other",
                "CloudFront",
                "Route53",
                false,
            ),
            (
                "replayed with a leading space",
                "CloudFront",
                " CloudFront",
                false,
            ),
            (
                "replayed with a trailing space",
                "CloudFront",
                "CloudFront ",
                false,
            ),
            (
                "replayed with an inner space",
                "CloudFront",
                "Cloud Front",
                false,
            ),
            (
                "replayed with one more letter",
                "CloudFront",
                "CloudFronts",
                false,
            ),
            (
                "replayed as the empty string",
                "CloudFront",
                "",
                false,
            ),
        ];

        for (case, minting, replaying, expected) in rows {
            let recorded = request_in(minting, &pair).to_minted_request();
            let actual = request_in(replaying, &pair).matches(&recorded);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected matches == {expected}, got {actual} for \
                 {replaying:?} replayed against {recorded:?}"
            );
        }

        // Every family the catalogue offers, in the spellings that name it — so a family
        // added to the catalogue is covered by this rule without a row of its own.
        for plan in PLAN_CATALOG {
            let recorded = request_in(plan.family, &pair).to_minted_request();
            for spelling in [
                plan.family.to_string(),
                plan.family.to_ascii_lowercase(),
                plan.family.to_ascii_uppercase(),
            ] {
                let actual = request_in(&spelling, &pair).matches(&recorded);
                assert!(
                    actual,
                    "case {spelling:?}: every spelling of {:?} names the one family, so it is \
                     the one request, got {actual}",
                    plan.family
                );
            }
        }

        // The tier half carries no such reading: the published tiers are upper-case tokens
        // the catalogue matches exactly ([`super::super::plan_catalog::Plan::offers_tier`]),
        // so another case of a tier is another request.
        for tier in ["free", "Free", "fREE"] {
            let recorded = request_in("CloudFront", &pair).to_minted_request();
            let actual = SubscriptionIdentity {
                plan_tier: tier,
                ..request_in("cloudfront", &pair)
            }
            .matches(&recorded);
            assert!(
                !actual,
                "case {tier:?}: a tier is matched exactly, so this is another request, got \
                 {actual}"
            );
        }
    }

    /// RULE: a replay is the same request only when every identifying member agrees; the
    /// rows differ along which member differs, and along the order and repetition of the
    /// resource list, which name the same set.
    #[test]
    fn a_replay_matches_only_when_every_identifying_member_agrees() {
        let record = minted();
        let pair = vec![DISTRIBUTION.to_string(), WEB_ACL.to_string()];
        let reversed = vec![WEB_ACL.to_string(), DISTRIBUTION.to_string()];
        let repeated = vec![
            DISTRIBUTION.to_string(),
            WEB_ACL.to_string(),
            DISTRIBUTION.to_string(),
        ];
        let fewer = vec![DISTRIBUTION.to_string()];
        let more = vec![
            DISTRIBUTION.to_string(),
            WEB_ACL.to_string(),
            HOSTED_ZONE.to_string(),
        ];
        let other = vec![HOSTED_ZONE.to_string(), WEB_ACL.to_string()];

        // (case, the request, whether it asks for the minted subscription)
        let rows: Vec<(&str, SubscriptionIdentity<'_>, bool)> = vec![
            ("the identical request", request(&pair), true),
            ("the same resources, reordered", request(&reversed), true),
            ("the same resources, one repeated", request(&repeated), true),
            ("one resource fewer", request(&fewer), false),
            ("one resource more", request(&more), false),
            ("another resource in place of one", request(&other), false),
            (
                "another plan tier",
                SubscriptionIdentity {
                    plan_tier: "PRO",
                    ..request(&pair)
                },
                false,
            ),
            (
                "another plan family",
                SubscriptionIdentity {
                    plan_family: "Route53",
                    ..request(&pair)
                },
                false,
            ),
            (
                "a usage level the minted one does not carry",
                SubscriptionIdentity {
                    usage_level: Some("DEFAULT"),
                    ..request(&pair)
                },
                false,
            ),
            (
                "another approval mode",
                SubscriptionIdentity {
                    approval_mode: ApprovalMode::Manual,
                    ..request(&pair)
                },
                false,
            ),
        ];

        for (case, identity, expected) in rows {
            let actual = identity.matches(&record);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected matches == {expected}, got {actual} for {identity:?}"
            );
        }
    }

    /// RULE: the request a token is recorded for is the request itself, whatever shape the
    /// resource list arrived in — so the recorded form of a request matches that request,
    /// and matches every other wording of the same set.
    #[test]
    fn the_recorded_request_is_the_request_it_was_built_from() {
        let pair = vec![DISTRIBUTION.to_string(), WEB_ACL.to_string()];
        let reversed = vec![WEB_ACL.to_string(), DISTRIBUTION.to_string()];
        let repeated = vec![
            WEB_ACL.to_string(),
            DISTRIBUTION.to_string(),
            WEB_ACL.to_string(),
        ];
        let more = vec![
            DISTRIBUTION.to_string(),
            WEB_ACL.to_string(),
            HOSTED_ZONE.to_string(),
        ];

        // (case, the resources the minting request named, the resources the replay names,
        //  whether the replay is that request)
        let rows: &[(&str, &Vec<String>, &Vec<String>, bool)] = &[
            ("the identical list", &pair, &pair, true),
            ("the other order", &pair, &reversed, true),
            ("one entry repeated", &pair, &repeated, true),
            ("recorded repeated, replayed once", &repeated, &pair, true),
            ("one resource more", &pair, &more, false),
            ("one resource fewer", &more, &pair, false),
        ];

        for (case, minting, replaying, expected) in rows {
            let recorded = request(minting).to_minted_request();
            let actual = request(replaying).matches(&recorded);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected matches == {expected}, got {actual} for \
                 {recorded:?} replayed over {replaying:?}"
            );
        }

        assert_eq!(
            request(&reversed).to_minted_request(),
            request(&repeated).to_minted_request(),
            "a resource set recorded from two wordings of the same request must be one value"
        );
    }

    /// RULE: the refusal states the fixed sentence and names the subscription the token
    /// already stands for.
    #[test]
    fn the_refusal_names_the_subscription_the_token_stands_for() {
        let arn = "arn:aws:pricingplanmanager:us-east-1:000000000000:subscription/sub_1";
        let refusal = client_token_parameters_differ(arn);
        assert_eq!(
            refusal.message,
            "The clientToken matches a previous request but the request parameters differ. \
             Reuse a clientToken only for an identical request.",
            "the sentence is fixed text, got {:?}",
            refusal.message
        );
        assert_eq!(
            refusal.resource_id, arn,
            "the refusal must name the subscription the token stands for, got {:?}",
            refusal.resource_id
        );
    }
}
