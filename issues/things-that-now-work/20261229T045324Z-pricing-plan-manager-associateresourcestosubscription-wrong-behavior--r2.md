Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 0dca765c2ee597391cb350b411d14a9b19c6d27b

# The own-subscription exclusion in resource_in_another_subscription compares ARNs verbatim, so the '/' spelling of the target is scanned as "another" subscription

_Filed: 2026-12-29T04:53:24Z_
_Operation: AssociateResourcesToSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0dca765c2ee597391cb350b411d14a9b19c6d27b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::resource_in_another_subscription` takes the subscription the request is ABOUT so that it is not counted as a competing holder of the named resources. It excludes that record with a raw string comparison against `record.arn`, not through `crate::state::subscription_key` — the crate's single reading of WHICH subscription a value names.

`AssociateResourcesToSubscription` passes `Some(&arn)` with the ARN exactly as the request wrote it, and this service deliberately admits BOTH ARN resource separators: `is_subscription_arn` accepts `…:subscription/<id>` as well as the minted `…:subscription:<id>`, `resolve_for_mutation` resolves either through `subscription_key`, and `MutationRequest::new` normalises the ARN through `subscription_key` so a retry in the other spelling is the same request. A caller that addresses the association with the `/` spelling (which the crate's own test suite exercises and expects to succeed) therefore hands this scan a value that never equals the stored `record.arn`, and the target subscription is walked as if it were a foreign one — exactly what the function's own doc says it is not.

The refusal is not reachable today only because `plan_resource_addition` rejects any requested resource the target already covers with `ResourceChangeRefusal::AlreadyAssociated` first, so the target record can never match on the scan. The defect is the broken invariant and the brittleness: the exclusion silently stops excluding under a spelling the service accepts everywhere else, and any reordering of the two gates (or a future caller that passes `Some(..)` without the AlreadyAssociated gate ahead of it) turns it into a wrong `UsedByAnotherSubscription` refusal against the caller's own subscription. No response or existing test changes if the comparison is routed through `subscription_key` like every sibling site.

## Evidence

The rule the code under it breaks — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state/subscription_resources.rs:500-502:
```
/// `subscription`, when given, is the subscription the request is ABOUT, which is never
/// "another" one: a request that names a resource its own subscription already covers is a
/// different refusal ([`ResourceChangeRefusal::AlreadyAssociated`]).
```
The comparison itself — src/state/subscription_resources.rs:512-515:
```
    for record in stored {
        if subscription == Some(record.arn.as_str()) {
            continue;
        }
```
The crate's census of that question — src/state.rs:1099-1105 (doc of `subscription_key`):
```
/// ARN therefore name ONE subscription ([`resource_identity`]). Every question this store answers
/// about WHICH subscription a value names therefore goes through this reading: the record a
/// read reports, the record a change is applied to, the record a cancellation removes and
/// the subscription a `clientToken` was given to.
```
Sibling sites that DO call the helper — src/state.rs:753-755 `self.subscriptions.get(subscription_key(arn).as_ref())`; src/state.rs:883-886 `self.subscriptions.get_mut(subscription_key(arn).as_ref())`; src/state.rs:830 `self.subscriptions.remove(subscription_key(arn).as_ref())`; src/state/mutation_idempotency.rs:100-102 `arn: super::subscription_key(arn).into_owned(),` with the doc at mutation_idempotency.rs:93-97 "WHICH subscription the call is addressed at is the store's own reading of the ARN ([`super::subscription_key`]), so a retry that writes the ARN with the other separator AWS admits is still a retry of the same request".
The caller that hands it the un-normalised value — src/ops/associate_resources_to_subscription.rs:339-343:
```
        if let Some(taken) = crate::state::resource_in_another_subscription(
            store.subscriptions.values(),
            &resource_arns,
            Some(&arn),
        ) {
```
That the `/` spelling is a value this operation really receives — tests/all/one_subscription_whichever_separator_names_it.rs:41-54 and 141-156 drive `ARN_OPERATIONS` (which includes `AssociateResourcesToSubscription`) with `respelt(&arn)` and assert HTTP 200. No existing test asserts anything about the exclusion arm under that spelling, so routing it through `subscription_key` leaves every current assertion unchanged.

## Steps to Reproduce

1. POST /v1/CreateSubscription for the CloudFront family covering exactly one distribution and one web ACL; note the minted `arn` (`arn:aws:pricingplanmanager::<account>:subscription:sub_<id>`) and the `ETag`.
2. Re-spell that ARN with the other separator the service admits: `arn:aws:pricingplanmanager::<account>:subscription/sub_<id>`.
3. POST /v1/AssociateResourcesToSubscription with that re-spelt `arn`, `If-Match: <ETag>` and a spare resource (e.g. a Route 53 hosted zone).
4. Trace `crate::state::resource_in_another_subscription`: `subscription == Some(record.arn.as_str())` is false for the target record (`…:subscription:sub_<id>` != `…:subscription/sub_<id>`), so the target is scanned as a competing holder instead of being skipped — contradicting the function's own doc and the `subscription_key` census in src/state.rs:1099-1105.
5. Compare with src/ops/associate_resources_to_subscription.rs:209 (`MutationRequest::new`) and src/state.rs:883-886 (`resolve_for_mutation`) in the same request, both of which normalise the identical value through `subscription_key`.
