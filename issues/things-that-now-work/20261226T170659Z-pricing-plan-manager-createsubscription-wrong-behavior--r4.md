Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 0b91f62e48bafb18f7e81d5285a71fcc4e912e04

# CreateSubscription clientToken replay compares planFamily byte-for-byte, contradicting the crate's single case-insensitive reading of a plan family

_Filed: 2026-12-26T17:06:59Z_
_Operation: CreateSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0b91f62e48bafb18f7e81d5285a71fcc4e912e04`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states exactly once how a `planFamily` value is read: `names_plan_family` matches the family name ignoring ASCII case, and its doc declares that reading to be the crate's ONE answer to "does this value name this family", used by the catalogue, the documented resource composition and the plan-tier coverage rule alike. The crate's own integration suite pins the consequence: every ASCII-case spelling of `CloudFront` "are the one family", and a create under any of those spellings resolves to the same plan, is held to the same composition and the same tier coverage.

The `clientToken` identity does not use that reading. `SubscriptionIdentity::matches` — the comparison that decides whether a `CreateSubscription` call carrying an already-minted token is a RETRY of the request the token stands for or a different request — compares `plan_family` with `==`, raw text. Every other member of that same comparison IS normalised through the crate's canonical reading: `resource_arns` goes through `resource_set::names_the_same` (which compares entries as the RESOURCES they name, so either ARN separator spelling is one resource), and `approval_mode` is compared after the operation's own default has been applied, precisely so "a request that leaves it out asks for the same subscription as one that states the default". Only `planFamily` escapes its normalisation.

So two `CreateSubscription` requests that this crate treats as asking for the same plan, the same composition and the same tier coverage — differing only in the ASCII case of `planFamily` — are treated by the token as two different requests. The retry is answered with `ConflictException` (HTTP 409, "The clientToken matches a previous request but the request parameters differ") instead of "the original response" the member's own doc promises. Nothing is written on that path, so no duplicate subscription is created; the defect is that a retry the crate's own family reading calls the same request earns the conflict rather than the recorded answer.

Note that `planTier` being compared exactly is correct and is NOT part of this report: `Plan::offers_tier` deliberately matches tiers exactly ("The published tiers are upper-case tokens, so they are matched exactly"), so the exact comparison of `plan_tier` in `matches` agrees with the crate's one reading of a tier. Only the family half disagrees with its own.

## Evidence

The crate's one reading of a plan family, and its claim to be the only one:

`src/state/plan_catalog.rs:99-113`
```
/// Whether the `planFamily` a request carries NAMES the plan family `family`.
///
/// This is the crate's one reading of that question, asked wherever a family decides
/// anything: which catalogue row a request resolves to ([`plan`]), whether the documented
/// resource prerequisite and the tier coverage apply to it
/// ([`super::resource_eligibility`]), and which resource kinds the family requires exactly
/// one of ([`super::subscription_resources`]). ... the name is matched ignoring ASCII case — the published
/// spelling and a caller's own casing of it are the one family
pub fn names_plan_family(plan_family: &str, family: &str) -> bool {
    plan_family.eq_ignore_ascii_case(family)
}
```

The crate's own integration suite, pinning that those spellings are one family:

`tests/all/plan_family_is_placed_one_way.rs:43-51`
```
/// Spellings that NAME the CloudFront family: its published name and its ASCII-case
/// variants, which are the one family.
const CLOUDFRONT_SPELLINGS: [&str; 5] = [
    "CloudFront",
    "cloudfront",
    "CLOUDFRONT",
    "ClOuDfRoNt",
    "cloudFRONT",
];
```
(and `tests/all/plan_family_is_placed_one_way.rs:6-11`: "a family is identified by its NAME, matched ignoring ASCII case — and that single reading decides every family rule at once ... the two can never disagree.")

The other side — the comparison that does not use it, while normalising every other member through the crate's canonical reading:

`src/state/subscription_identity.rs:69-75`
```
    pub fn matches(&self, minted: &MintedRequest) -> bool {
        self.plan_family == minted.plan_family
            && self.plan_tier == minted.plan_tier
            && self.usage_level == minted.usage_level.as_deref()
            && self.approval_mode == minted.approval_mode
            && resource_set::names_the_same(self.resource_arns, &minted.resource_arns)
    }
```

What the mismatching arm produces, in the handler:

`src/ops/create_subscription.rs:443-445`
```
        crate::state::TokenReplay::OtherRequest(refusal) => Some(Err(
            CreateSubscriptionErrorModeled::ConflictException(refusal).into(),
        )),
```

And the promise it breaks, quoted in the handler's own modelled-contract header:

`src/ops/create_subscription.rs:61-64`
```
//! * `clientToken` (IdempotencyToken, len 1..64, @idempotencyToken) — A unique,
//!   case-sensitive identifier that you provide to ensure that the request is handled only
//!   once. If you send the same request with the same client token, the API returns the
//!   original response without creating a duplicate subscription.
```

Test coverage: `tests/all/client_token_request_identity.rs` exercises replays of the minting request verbatim (`let mut minting = create_body_naming(FAMILY, ...)`, replayed as `minting.clone()` at line 151) and `src/state/subscription_identity.rs:207-246` enumerates which member differences make a different request ("another plan family" uses `Route53`, a genuinely different family). No test covers a retry whose `planFamily` differs only in ASCII case, so the current behaviour is pinned by nothing and no stated reason justifies it.

## Steps to Reproduce

1. POST /v1/CreateSubscription with body {"planFamily":"CloudFront","planTier":"PRO","resourceArns":["arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE","arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555"],"approvalMode":"IMMEDIATE","clientToken":"t-1"} — answered 200 with a minted subscription and its ETag.
2. Confirm the crate reads the family case-insensitively: POST the same body with "planFamily":"cloudfront" and a fresh clientToken against a fresh store — it resolves to the same CloudFront plan and is held to the same composition (this is what tests/all/plan_family_is_placed_one_way.rs asserts).
3. Now retry step 1 against the SAME store, changing only the spelling: {"planFamily":"cloudfront", ... ,"clientToken":"t-1"}.
4. Expected, per the crate's single reading of a family (plan_catalog.rs:111) and the clientToken doc: the original response — the subscription and ETag the minting call served — and no second subscription.
5. Actual: SubscriptionIdentity::matches returns false on `self.plan_family == minted.plan_family` (subscription_identity.rs:70), client_token_replay yields TokenReplay::OtherRequest, and the call is answered HTTP 409 ConflictException "The clientToken matches a previous request but the request parameters differ. Reuse a clientToken only for an identical request."
6. Contrast with resourceArns, where the same comparison DOES apply the crate's canonical reading: retry step 1 writing the distribution as `arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE` (colon separator) and it is correctly served the original response.
