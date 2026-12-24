Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 104391d5c4c18484ce57c8e8f6e760a6748d9595

# "Is this request's planFamily the CloudFront family?" is written out three times instead of once

_Filed: 2026-12-19T18:01:37Z_
_Operation: CreateSubscription | Class: maintainability_

> _Note: this issue was identified against the code base at commit `104391d5c4c18484ce57c8e8f6e760a6748d9595`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

How this service decides whether a request's `planFamily` IS the CloudFront family — a plain-string comparison ignoring ASCII case — is a rule the crate states in prose once and then implements three separate times, in three different modules, with no shared predicate. `plan_catalog::plan` matches the catalogue row that way, `resource_eligibility` matches the family that way twice (once in the gate that asks CloudFront about a distribution, once in the half that places a resource by the plan tier), and `subscription_resources::required_kinds` matches it a third time to decide which resource kinds the family requires exactly one of.

The copies decide different halves of ONE request: `CreateSubscription` reaches all three in a single call — `resolve_plan` (catalogue), `plan_composition_refusal` -> `required_kinds` (composition), and `ineligible_resources` (prerequisite + tier coverage). Because they are independent copies they can drift: if family matching ever changes (trimming surrounding whitespace, a non-ASCII case fold, an alias), a `planFamily` the catalogue copy still resolves would be placed in NO family by the other two, which silently switches off the CloudFront composition rule ("exactly one distribution and exactly one WAF web ACL") and the free-tier KeyValueStore rule for that spelling — a subscription the crate otherwise refuses to create.

The crate already recognises the copies are one rule: `plan_catalog`'s doc says the family is matched "the same way the resource-eligibility gate places a request's family", i.e. it points at a sibling copy rather than calling it. One `is_cloudfront_plan_family(&str) -> bool` (or routing all three through the catalogue lookup already in the crate) leaves every response and every existing test byte-for-byte unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state/plan_catalog.rs:101-109, whose own doc names the duplication:
```
/// The family is matched ignoring ASCII case, the same way the resource-eligibility gate
/// places a request's family ([`super::resource_eligibility`]): the member is a plain
/// string, so the family is identified by its name rather than by an enum the boundary
/// validator would have narrowed.
pub fn plan(plan_family: &str) -> Option<&'static Plan> {
    PLAN_CATALOG
        .iter()
        .find(|plan| plan.family.eq_ignore_ascii_case(plan_family))
}
```

Copy 2 — src/state/resource_eligibility.rs:220 (the prerequisite gate):
```
    if !plan_family.eq_ignore_ascii_case(CLOUDFRONT_PLAN_FAMILY) {
        return ineligible;
    }
```
and src/state/resource_eligibility.rs:264 (the tier-coverage half):
```
    if !plan_family.eq_ignore_ascii_case(CLOUDFRONT_PLAN_FAMILY) {
        return Vec::new();
    }
```

Copy 3 — src/state/subscription_resources.rs:117-123 (the composition rule):
```
fn required_kinds(plan_family: &str) -> &'static [RequiredKind] {
    if plan_family.eq_ignore_ascii_case(CLOUDFRONT_PLAN_FAMILY) {
        &[RequiredKind::Distribution, RequiredKind::WebAcl]
    } else {
        &[]
    }
}
```

All three are reached by one `CreateSubscription` call — src/ops/create_subscription.rs:212 (`crate::state::resolve_plan(&plan_family, &plan_tier)`), :238-240 (`crate::state::plan_composition_refusal(&plan_family, &plan_tier, &resource_arns)`), :313-320 (`crate::state::ineligible_resources(ctx, &region, &plan_family, &plan_tier, &resource_arns)`).

No shared predicate exists: `grep -n 'eq_ignore_ascii_case' src/` returns exactly those four sites and nothing else.

Test coverage that must stay green and unchanged: `src/state/plan_catalog.rs::tests::only_an_offered_family_resolves` (asserts the catalogue copy accepts `CloudFront`/`cloudfront`/`CLOUDFRONT` and rejects `" CloudFront"`, `"CloudFront "`, `"Cloud Front"`), `src/state/plan_catalog.rs::tests::the_refusals_name_the_rejected_value` (drives `cloudfront` and `ROUTE53`), plus the integration suites `tests/all/subscription_plan_composition.rs`, `tests/all/required_kind_cardinality.rs`, `tests/all/resource_eligibility_grounding.rs` and `tests/all/plan_tier_incompatibility_refusal.rs`, which exercise copies 2 and 3.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state/plan_catalog.rs and read lines 99-109: the catalogue places a request's `planFamily` with `plan.family.eq_ignore_ascii_case(plan_family)`, and its doc says this is done "the same way the resource-eligibility gate places a request's family".
2. Open src/state/resource_eligibility.rs lines 220 and 264: the same question is asked twice more, each time as its own `plan_family.eq_ignore_ascii_case(CLOUDFRONT_PLAN_FAMILY)` branch.
3. Open src/state/subscription_resources.rs lines 117-123: `required_kinds` asks it a third time with its own copy of the comparison.
4. Run `grep -rn 'eq_ignore_ascii_case' services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src` — four independent sites, no shared helper.
5. Confirm one request reaches all of them: src/ops/create_subscription.rs:212, :238-240 and :313-320 call `resolve_plan`, `plan_composition_refusal` and `ineligible_resources` with the same `plan_family` value.
