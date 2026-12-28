Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 8328d9cd01310a319ba421de076b3d49fd337787

# A subscription ARN the syntax gate admits in the `subscription/<id>` spelling can never resolve, because every lookup compares the ARN byte-for-byte

_Filed: 2026-12-27T22:50:06Z_
_Operation: GetSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8328d9cd01310a319ba421de076b3d49fd337787`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE reading of which resource an ARN names, and that reading folds the two separators AWS writes between a resource type and its id (`…:<type>/<id>` and `…:<type>:<id>`). `is_subscription_arn` places a subscription ARN through exactly that separator-folding parse, so BOTH spellings of one subscription ARN pass the syntax gate every ARN-taking operation runs first — the crate's own refusal suite pins the `/` spelling as well-formed-but-absent (404), not malformed (400).

Every lookup of the record, however, compares the ARN as raw text: `ComAmazonawsPricingplanmanagerAwspricingplanmanagerState::subscription` is `self.subscriptions.get(arn)` and `resolve_for_mutation` is `self.subscriptions.get_mut(arn)`, over a `BTreeMap` keyed by the ARN exactly as `mint_subscription_arn` wrote it — and that function writes the resource field with a COLON (`subscription:sub_<id>`).

So the slash spelling of a subscription this emulator minted is admitted as a well-formed name for it by the gate and then answered `ResourceNotFoundException` — "Verify the ARN is correct and the subscription exists in your account" — by the lookup, for a subscription that exists. The two halves of the same question (is this value a name for a subscription of this service? which subscription does it name?) are answered by two different readings of the resource field, which is the inconsistency `resource_identity` says this crate must not hold: the same value is one resource when the parse reads it and another when the store compares it. The crate already folds the separator everywhere it compares a RESOURCE ARN (`names_the_same_resource`, used by the duplicate gate, the exclusivity scan, additions and removals); the subscription ARN — the identity of this service's own primary resource — is the one place the fold is applied at the gate and dropped at the comparison. GetSubscription is the simplest path that shows it, but every operation that resolves a subscription (`ApprovePaidSubscription`, `AssociateResourcesToSubscription`, `CancelSubscription`, `CancelSubscriptionChange`, `DisassociateResourcesFromSubscription`, `UpdateSubscription`) resolves through the same two functions.

## Evidence

The crate's single reading of an ARN's resource field, which the subscription gate uses:

`src/state/resource_identity.rs:6-9` — "An ARN's resource field writes the resource type and the resource id with either separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — and the workspace's one parse reads the id out from under both ([`service_common::arn::resource_id_of_type`])."

`src/state/resource_identity.rs:14-19` — "everything that asks WHETHER two entries name the same resource has to agree, or the same value would be one resource when the plan rules read it and two when a set rule compares it."

The gate admits both spellings, through that very parse:

`src/state.rs:1153-1157`
```
    let Some(id) =
        ::service_common::arn::resource_id_of_type(value, SUBSCRIPTION_RESOURCE_TYPE)
    else {
        return false;
    };
```

and this crate's own refusal suite pins the `/` spelling as WELL FORMED (it is a row of the 404 suite, not of the 400 suite):

`tests/all/subscription_refusal_surface.rs:280-283`
```
        (
            "the '/' separator with a published id",
            format!("arn:aws:pricingplanmanager::{ACCOUNT}:subscription/sub_absent6"),
        ),
```
(suite header, `tests/all/subscription_refusal_surface.rs:244-249`: "Rule 2: a well-formed ARN that names nothing is a 404 `ResourceNotFoundException` … The rows differ along the parts a subscription ARN may vary in: … which of the two resource forms is used …")

The lookups compare the ARN byte-for-byte:

`src/state.rs:749-752`
```
    /// The subscription `arn` names, for a reporting operation.
    pub fn subscription(&self, arn: &str) -> Option<&SubscriptionRecord> {
        self.subscriptions.get(arn)
    }
```

`src/state.rs:876-879`
```
        let record = self
            .subscriptions
            .get_mut(arn)
            .ok_or(PreconditionFailure::NotFound)?;
```

and the key is always the colon spelling, by the mint's own statement:

`src/state.rs:1056-1057` — "The resource is written `<type>:<id>` with a colon."

The handler that joins them:

`src/ops/get_subscription.rs:153-178`
```
        if !crate::state::is_subscription_arn(&input.arn) {
            return Err(GetSubscriptionErrorModeled::ValidationException(
                crate::state::invalid_subscription_arn(&input.arn),
            )
            .into());
        }
        …
        let Some(record) = store.subscription(&input.arn) else {
            return Err(GetSubscriptionErrorModeled::ResourceNotFoundException(
                crate::state::subscription_not_found(&input.arn),
            )
            .into());
        };
```

Test coverage: `tests/all/one_resource_whichever_separator_names_it.rs` pins the fold for `resourceArns` entries (and issue 20261217T233824Z-pricing-plan-manager-createsubscription-validation--r3 fixed exactly this class for resource ARNs), while no suite exercises the `/` spelling of an ARN naming a subscription that EXISTS — `subscription_refusal_surface.rs:282` uses an id no subscription holds, so fixing this leaves that row (and every other existing assertion) answering 404 unchanged.

## Steps to Reproduce

1. POST /v1/CreateSubscription with a valid CloudFront-family body; note the minted `arn`, e.g. `arn:aws:pricingplanmanager::000000000000:subscription:sub_<id>` (mint writes the resource field with a colon).
2. POST /v1/GetSubscription with that `arn` verbatim — 200, the stored subscription.
3. POST /v1/GetSubscription with the same ARN written with the other separator the crate's own parse folds: `arn:aws:pricingplanmanager::000000000000:subscription/sub_<id>`.
4. Observe: not 400 `Invalid subscription ARN` (the gate accepts the spelling — see the 404 row pinned in subscription_refusal_surface.rs:282), but 404 `ResourceNotFoundException` "Subscription not found: … Verify the ARN is correct and the subscription exists in your account" — for a subscription that exists.
5. Repeat with ApprovePaidSubscription / UpdateSubscription / CancelSubscription (any If-Match): the same ARN resolves through `resolve_for_mutation` and answers 404 instead of reaching the record.
