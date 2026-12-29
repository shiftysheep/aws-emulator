Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 7aa7d6d70fda4c8a0250cda52129c2d97ed69261

# Classify a WAF web ACL ARN through the crate's one resource reading, not the literal "/webacl/" text

_Filed: 2026-12-29T07:00:32Z_
_Operation: CreateSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7aa7d6d70fda4c8a0250cda52129c2d97ed69261`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states — and tests — that the two separators an ARN's resource field may use (`…:<type>/<id>` and `…:<type>:<id>`) name ONE resource, and that every place asking which resource an entry names goes through that reading. The web ACL classifier does not: `names_a_web_acl` matches the literal segment "/webacl/" in the raw resource field, so a web ACL written with the colon separator (`arn:aws:wafv2:<region>:<account>:global:webacl/<name>/<id>`) is not recognised as a web ACL at all, while the distribution half of the very same classifier (`distribution_id`, via `resource_id_of_type`) reads both spellings. Consequence: a `CreateSubscription` for the CloudFront family naming exactly one distribution and exactly one web ACL, with the web ACL in the colon spelling, is refused by the composition rule with "Resources are incompatible with plan tier '<tier>': modify resources or select a different tier.", even though the crate's own identity reading says that entry names the one web ACL the family requires — the identical request with the slash spelling succeeds. The same blind spot makes `ineligible_resources` leave such a web ACL out of `named_web_acls`, so a distribution it fronts would be reported as prerequisite-unmet.

## Evidence

The rule this crate states, `src/state/resource_identity.rs:6-15`:
```
//! An ARN's resource field writes the resource type and the resource id with either
//! separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — and the workspace's one parse
//! reads the id out from under both ([`service_common::arn::resource_id_of_type`]). So the
//! two spellings carry the same six fields, the same resource type and the same id: they
//! name ONE resource. Everything in this crate that asks WHICH resource an entry names
//! already reads it that way — the syntax gate ([`super::resource_arn_syntax`]) and the
//! classification the eligibility gate places a resource by
//! ([`super::resource_eligibility`]) both go through that parse
```
and its own test pins it FOR A WEB ACL, `src/state/resource_identity.rs:316-321` + `:363-368`:
```
            (
                "a web ACL, whose id carries the separator itself",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/1111",
                "arn:aws:wafv2:us-east-1:000000000000:global:webacl/acl/1111",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/1111",
            ),
...
            assert!(
                names_the_same_resource(colon, slash),
                "case {case:?}: both spellings must name one resource, ...
```
The classifier that does not, `src/state/resource_eligibility.rs:332-337`:
```
/// Whether the ARN `value` names a WAF web ACL, of either namespace.
pub(super) fn names_a_web_acl(value: &str) -> bool {
    ::service_common::arn::resource(value)
        .is_some_and(|resource| resource.contains(WEB_ACL_SEGMENT))
        && ::service_common::arn::is_resource_arn_of(value, WAFV2_VENDOR)
}
```
(`WEB_ACL_SEGMENT` is `"/webacl/"`, `src/state/resource_eligibility.rs:89`), used beside the separator-agnostic distribution half in `src/state/subscription_resources.rs:111-116`:
```
fn required_kind(resource_arn: &str) -> Option<RequiredKind> {
    if distribution_id(resource_arn).is_some() {
        return Some(RequiredKind::Distribution);
    }
    names_a_web_acl(resource_arn).then_some(RequiredKind::WebAcl)
}
```
which `satisfies_required_composition` (`src/state/subscription_resources.rs:159-167`) counts, so the CloudFront composition refuses the set. `CreateSubscription` reaches it at `src/ops/create_subscription.rs:238-242` via `crate::state::plan_composition_refusal`. The crate's integration suite `tests/all/one_resource_whichever_separator_names_it.rs:5-7` restates the either-separator rule and exercises it for a hosted zone, a distribution and a KeyValueStore — no test pins the web ACL exception, and `src/state/resource_arn_syntax.rs:190-194` shows the colon spelling is admitted as well-formed for a distribution, so the two halves of one classifier disagree.

## Steps to Reproduce

1. POST /v1/CreateSubscription with {"planFamily":"CloudFront","planTier":"PRO","resourceArns":["arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE","arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555"],"approvalMode":"IMMEDIATE"} — the set is admitted (composition satisfied).
2. Repeat with the web ACL written in the other separator the crate accepts: "arn:aws:wafv2:us-east-1:000000000000:global:webacl/acl/11111111-2222-3333-4444-555555555555" (the distribution may be written either way).
3. Observe HTTP 400 ValidationException "Resources are incompatible with plan tier 'PRO': modify resources or select a different tier." — the set is read as naming no web ACL, although `names_the_same_resource` (and its own test) treats that entry as the very same web ACL as the slash spelling.
