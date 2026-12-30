Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# Two suite comments still call this service's operations "scaffolded" — the tagging read they say is unwritten is implemented and read by sibling tests in the same suite

_Filed: 2026-12-29T20:46:14Z_
_Operation: ListTagsForResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's test suite carries two stale statements of fact about the state of the service's own operations. Both are contradicted by code in the same crate, and one of them is the *stated reason* a test asserts less than it could.

1. `tests/all/pricing_rule_core_loop.rs` tells a reader that `ListTagsForResource` "is still a scaffold (its own stub issue), so a create's tags are stored but not yet readable". That is false: `src/ops/list_tags_for_resource.rs` is a written handler that resolves the `ResourceArn` and returns the stored tag map, `tests/all/tagging_surface.rs` drives all three tagging operations end to end over the real `restJson1` wire, and `tests/all/pricing_plan_update.rs` reads a resource's tags *through `ListTagsForResource`* in the very same suite. A reader following the comment would believe the tags a `Create*` call persists are unreadable today, and would not think to cover them.

2. `tests/all/custom_line_item_and_create_name_refusals.rs` justifies the weak assertion of `a_conforming_arn_or_name_is_not_refused` with "These operations are still scaffolded, so what matters is that the answer is not a constraint refusal". The operations that test drives — `UpdateCustomLineItem` (`POST /update-custom-line-item`) and `CreatePricingPlan` (`POST /create-pricing-plan`) — both have written handlers. No file under `src/ops/` carries the `//! SCAFFOLDED, NOT IMPLEMENTED:` header at all, so nothing in this service answers the scaffold's 501 any more. The reason the test gives for only asserting "not a `ValidationException`" therefore no longer holds, and the stated reason is what stops the assertion being tightened to the answer the service really gives that harness (the payer-account 403, since that file's own harness comment says the store "records no payer account").

There is no behavioral impact on any response: the fix is to correct the two sentences so they describe what the crate already does. Nothing about the tagging handlers, the scaffold census or either test's assertions needs to change for the first sentence; the second may stay as a comment correction alone.

## Evidence

Stale claim 1 — `tests/all/pricing_rule_core_loop.rs:34-37`:
```
/// `Tags` is NOT among them: `PricingRuleListElement` models no `Tags` member, and
/// the operation that would report a rule's tags, `ListTagsForResource`, is still a
/// scaffold (its own stub issue), so a create's tags are stored but not yet readable
/// — one accepted row below sends them so the create path is exercised with them.
```

The same crate contradicts it. `src/ops/list_tags_for_resource.rs:185-198` is a written handler that reads the stored map:
```
        let Some(stored) = state.resource_tags(&input.resource_arn) else {
            return Err(crate::state::tagging_not_found());
        };
...
        Ok(ListTagsForResourceOutput {
            tags: Some(stored.clone().into_iter().collect()),
        })
```
`tests/all/tagging_surface.rs:3-5`:
```
//! The tagging surface — `TagResource`, `ListTagsForResource`, `UntagResource` — driven
//! end to end over the service's real `restJson1` wire through
//! [`MultiServiceRouter::dispatch`], the same path the production router serves.
```
and a sibling test in the SAME suite already reads a created resource's tags back through it — `tests/all/pricing_plan_update.rs:236-240`:
```
    /// The plan's tags, read through `ListTagsForResource` (`GET /tags/{ResourceArn}`,
    /// the ARN travelling as ONE percent-encoded path segment).
    async fn tags(&self, arn: &str) -> Value {
        let path = format!("/tags/{}", encode_label(arn));
        let (status, parsed) = self.call("GET", &path, None).await;
```

Stale claim 2 — `tests/all/custom_line_item_and_create_name_refusals.rs:263-266`:
```
/// A conforming value on the same members is NOT refused: the rule rejects what the
/// pattern rejects and nothing else. These operations are still scaffolded, so what
/// matters is that the answer is not a constraint refusal — asserted on the error code
/// rather than only on the status, so a 500 could not pass for an acceptance.
```
The operations it drives are written: `src/ops/update_custom_line_item.rs:189` (`async fn handle`, which resolves the item and merges the request) and `src/ops/create_pricing_plan.rs:180-311` (which mints and stores a plan). A repo-wide search for the scaffold marker finds nothing: `grep -rn 'SCAFFOLDED, NOT IMPLEMENTED' services/service-com-amazonaws-billingconductor-awsbillingconductor/src` → "No matches." What that harness really answers is the payer gate, per its own comment at `tests/all/custom_line_item_and_create_name_refusals.rs:48-51` ("A router over this service's DEFAULT store, which records no payer account") and `src/service.rs:487-489`:
```
            if self.payer_gated && !crate::state::caller_is_payer_account(&*self.engine) {
                return payer_account_denial(protocol, ctx, Op::NAME, started);
            }
```

Test coverage of the surface the stale sentences describe (none of which reads those comments, which is why the drift is not caught): `tests/all/tagging_surface.rs`, `tests/all/custom_line_item_tag_lifecycle.rs`, `tests/all/aws_managed_pricing_plan_tagging.rs`, `tests/all/reserved_tag_keys.rs`, `tests/all/pricing_plan_update.rs`, `tests/all/payer_account_gate.rs`. Every response and every existing assertion stays unchanged by correcting the two sentences.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/tests/all/pricing_rule_core_loop.rs:34-37`: it states that `ListTagsForResource` "is still a scaffold (its own stub issue), so a create's tags are stored but not yet readable".
2. Read `src/ops/list_tags_for_resource.rs:156-199`: the handler is written — it refuses an AWS-owned ARN 403, answers `tagging_not_found()` for an unheld one, and otherwise returns `Tags` from `state.resource_tags(...)`.
3. Read `tests/all/tagging_surface.rs:3-5` and `tests/all/pricing_plan_update.rs:236-240`: the suite already drives `ListTagsForResource` end to end and reads a created resource's tags back through it, so the claim that tags are "not yet readable" is contradicted inside the same suite.
4. Read `tests/all/custom_line_item_and_create_name_refusals.rs:263-266`: the comment justifies asserting only "not a constraint refusal" with "These operations are still scaffolded".
5. Read `src/ops/update_custom_line_item.rs:189` and `src/ops/create_pricing_plan.rs:180`: both operations the test drives have written handlers.
6. Search the crate for the scaffold census marker: `grep -rn 'SCAFFOLDED, NOT IMPLEMENTED' services/service-com-amazonaws-billingconductor-awsbillingconductor/src` returns no matches, so no operation of this service answers the scaffold's 501.
7. Read `tests/all/custom_line_item_and_create_name_refusals.rs:48-51` beside `src/service.rs:487-489`: that harness records no payer account, so a conforming request there is answered by the payer-account 403 gate — not by a scaffold.
