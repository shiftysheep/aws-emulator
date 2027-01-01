Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: b7e7a4fa937bf97b4e92ed211ae3801a84d93ac7

# A WAF web ACL written with the colon type separator is not COUNTED as a web ACL, so a CloudFront subscription is admitted covering two of them

_Filed: 2026-12-28T05:40:15Z_
_Operation: CreateSubscription | Class: validation_

> _Note: this issue was identified against the code base at commit `b7e7a4fa937bf97b4e92ed211ae3801a84d93ac7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE reading of which resource a `resourceArns` entry names, and that reading folds the two separators AWS writes between a resource type and its id (`…:<type>/<id>` and `…:<type>:<id>`): `crate::state::resource_identity::identity` rewrites the first colon of the resource field to a slash, and the module header says that reading is also the one "the classification the eligibility gate places a resource by" uses.

It is not. The web-ACL half of that classification — `resource_eligibility::names_a_web_acl`, which `subscription_resources::required_kind` is the only reader of — is a SUBSTRING test for `"/webacl/"` against the RAW resource field. So the two halves disagree for exactly one resource kind:

* `identity("arn:aws:wafv2:us-east-1:000000000000:global:webacl/acl/<uuid>")` rewrites to `arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/<uuid>` — by this crate's own reading that entry NAMES a WAF web ACL (and `names_the_same_resource` folds it against the slash spelling, so the duplicate gate and the cross-subscription exclusivity scan both treat it as that web ACL);
* `names_a_web_acl` on the same entry is `false` — its raw resource field `global:webacl/acl/<uuid>` carries no `"/webacl/"` — so `required_kind` reports `None`, i.e. "a resource of no required kind", and `satisfies_required_composition` does not count it.

Two consequences, both from the one root cause:

1. A `CreateSubscription` for the CloudFront family naming a distribution, one web ACL in the slash spelling and a SECOND, different web ACL in the colon spelling counts exactly one web ACL and is ADMITTED. The emulator then stores and reports a CloudFront-family subscription covering two WAF web ACLs — the state the model says never exists ("exactly one WAF web ACL") and that this crate's own module header calls "as far outside" the composition "as one naming none". `AssociateResourcesToSubscription` admits the same addition onto an existing subscription, through the same `satisfies_required_composition` call in `plan_resource_addition`.
2. The mirror: a set naming a distribution and ONLY the colon-spelled web ACL is refused `ValidationException` "Resources are incompatible with plan tier '<tier>'" for having no web ACL — for a set whose entry this crate's own `identity` reads as that web ACL, and which the exclusivity scan would refuse as "already associated with another subscription" if another subscription held the slash spelling of it.

The syntax gate makes the same raw-substring test (`resource_arn_syntax::is_resource_arn`, the `WAFV2_VENDOR` arm), so the colon spelling is admitted as a well-formed ARN of an "unknown kind" rather than refused — which is what lets it reach the stored set.

## Evidence

The crate's claim that the KIND classification uses the separator-folding reading:

`src/state/resource_identity.rs:10-19`
```
//! name ONE resource. Everything in this crate that asks WHICH resource an entry names
//! already reads it that way — the syntax gate ([`super::resource_arn_syntax`]) and the
//! classification the eligibility gate places a resource by
//! ([`super::resource_eligibility`]) both go through that parse — so everything that asks
//! WHETHER two entries name the same resource has to agree, or the same value would be one
//! resource when the plan rules read it and two when a set rule compares it. A subscription
//! covering a resource under one spelling therefore covers it under the other: ...
```

and the suite that pins that rule, `tests/all/one_resource_whichever_separator_names_it.rs:15-17`:
```
//! naming a covered resource takes it off. It is the same reading the service places a
//! resource by when it asks which KIND of resource an entry names, so the set rules and the
//! plan rules cannot come to disagree about which resource an entry is.
```
(its rows cover a hosted zone, a distribution and a KeyValueStore — never a web ACL, the one kind where the rule does not hold).

The folding reading itself, `src/state/resource_identity.rs:44-59`:
```
pub fn identity(value: &str) -> Cow<'_, str> {
    let Some(arn) = ::service_common::arn::parse(value) else { return Cow::Borrowed(value); };
    let Some((resource_type, id)) = arn.resource.split_once(':') else { return Cow::Borrowed(value); };
    if resource_type.contains(CANONICAL_SEPARATOR) { return Cow::Borrowed(value); }
    Cow::Owned(format!(
        "arn:{}:{}:{}:{}:{resource_type}{CANONICAL_SEPARATOR}{id}",
        arn.partition, arn.vendor, arn.region, arn.account
    ))
}
```
(for `…:global:webacl/acl/<uuid>` the type half is `global`, which carries no `/`, so the entry IS rewritten to `…:global/webacl/acl/<uuid>`.)

The classification that does NOT fold, `src/state/resource_eligibility.rs:332-337`:
```
/// Whether the ARN `value` names a WAF web ACL, of either namespace.
pub(super) fn names_a_web_acl(value: &str) -> bool {
    ::service_common::arn::resource(value)
        .is_some_and(|resource| resource.contains(WEB_ACL_SEGMENT))
        && ::service_common::arn::is_resource_arn_of(value, WAFV2_VENDOR)
}
```
with `WEB_ACL_SEGMENT: &str = "/webacl/"` (`src/state/resource_eligibility.rs:89`) and `::service_common::arn::resource` returning the RAW field — "The whole `resource` field of the ARN `value`" (`services/common/src/arn.rs:308-313`), unlike `resource_id_of_type`, which "may be empty" but reads the id out from under BOTH separators (`services/common/src/arn.rs:336-339`: `rest.strip_prefix('/').or_else(|| rest.strip_prefix(':'))`) and which the distribution half does go through (`resource_eligibility.rs:324-330`).

The counting that reads it, `src/state/subscription_resources.rs:111-116`:
```
fn required_kind(resource_arn: &str) -> Option<RequiredKind> {
    if distribution_id(resource_arn).is_some() { return Some(RequiredKind::Distribution); }
    names_a_web_acl(resource_arn).then_some(RequiredKind::WebAcl)
}
```
under its own header `src/state/subscription_resources.rs:96-99`: "The CloudFront family names two: \"the associated resources must always include exactly one Amazon CloudFront distribution and exactly one WAF web ACL\". Which ARN names which is read through [`super::resource_eligibility`]'s own classification, so this crate places a resource ARN in exactly one place." and `:14-16`: "the multiplicity it states is EXACT rather than a floor, so a set naming a second resource of a required kind is as far outside it as one naming none."

The model sentence those quote (`smithy_query(query="doc", shape="DisassociateResourcesFromSubscription")`): "For subscriptions in the CloudFront plan family, the associated resources must always include exactly one Amazon CloudFront distribution and exactly one WAF web ACL."

The handler that admits the set, `src/ops/create_subscription.rs:238-242`:
```
        if let Some(refusal) =
            crate::state::plan_composition_refusal(&plan_family, &plan_tier, &resource_arns)
        {
            return Err(CreateSubscriptionErrorModeled::ValidationException(refusal).into());
        }
```
and the syntax gate that lets the spelling through, `src/state/resource_arn_syntax.rs:120-122`:
```
        (WAFV2_VENDOR, _) if arn.resource.contains(WEB_ACL_SEGMENT) => {
            is_web_acl_resource(arn.resource)
        }
```
(the colon spelling misses this arm and falls to `_ => true`).

Test coverage: `tests/all/required_kind_cardinality.rs:6-14` sweeps the count of each required kind ("admitted at exactly one of each required kind and refused at every other count") but builds every web ACL in the slash spelling; `tests/all/one_resource_whichever_separator_names_it.rs` pins the fold for hosted zones, distributions and KeyValueStores only; `src/state/resource_arn_syntax.rs:237-271` pins `global/webacl/...` and `global/ipset/...` but no colon-spelled web ACL. So folding the separator in `names_a_web_acl` (and in the `WAFV2_VENDOR` arm that repeats the same substring test) leaves every existing assertion unchanged.

## Steps to Reproduce

1. POST /v1/CreateSubscription with planFamily="CloudFront", planTier="PRO" and resourceArns = ["arn:aws:cloudfront::000000000000:distribution/E1A2B3C4D5E6F7", "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555", "arn:aws:wafv2:us-east-1:000000000000:global:webacl/other/22222222-3333-4444-5555-666666666666"] — the third entry is a SECOND web ACL written with the colon type separator this crate's `identity` folds.
2. Observe 200: the subscription is minted. GetSubscription on the returned arn reports all three resources — a CloudFront-family subscription covering TWO WAF web ACLs, where the model and this crate's own composition rule allow exactly one.
3. Mirror symptom: POST /v1/CreateSubscription with planFamily="CloudFront", planTier="PRO" and resourceArns = ["arn:aws:cloudfront::000000000000:distribution/E1A2B3C4D5E6F7", "arn:aws:wafv2:us-east-1:000000000000:global:webacl/acl/11111111-2222-3333-4444-555555555555"] (the ONLY web ACL in the colon spelling). Observe 400 ValidationException "Resources are incompatible with plan tier 'PRO': modify resources or select a different tier." — the composition gate counted no web ACL, for an entry `crate::state::resource_identity::identity` rewrites into exactly the slash-spelled web ACL that is accepted.
4. Disagreement inside one request path: create a subscription covering the slash-spelled web ACL W, then CreateSubscription a second subscription naming W in the colon spelling together with another distribution — the cross-subscription exclusivity scan (`resource_in_another_subscription`, which compares through `names_the_same_resource`) treats it as the SAME resource, while `required_kind` treats it as no web ACL at all.
