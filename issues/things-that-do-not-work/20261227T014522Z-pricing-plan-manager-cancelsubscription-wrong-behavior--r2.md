Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: a596f7b135d60816ab2a2ff4f4ea23580052a0d6

# CancelSubscription's PENDING_APPROVAL deletion answers with the caller's own If-Match tag and a stale updatedAt, skipping the touch every other write of this crate makes

_Filed: 2026-12-27T01:45:22Z_
_Operation: CancelSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a596f7b135d60816ab2a2ff4f4ea23580052a0d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CancelSubscription` has two branches. The ACTIVE branch attaches a pending `CANCELLATION` and then calls `record.touch(now)`, so the response carries the NEXT entity tag and `updatedAt == now`. The `PENDING_APPROVAL` branch deletes the subscription outright and answers from a clone taken BEFORE any write, with no `touch` at all.

Because `resolve_for_mutation` only returns a record whose `etag()` equals the caller's `If-Match`, and `etag()` is just `revision.to_string()`, the `e_tag` this branch publishes is byte-for-byte the value the caller sent in `If-Match` — the model documents that output member as "The updated entity tag for concurrency control". The `subscription.updatedAt` it reports is likewise the value from before the cancel, although the model documents it as "The date and time when the subscription was last modified" and this call is what last modified (ended) the subscription.

This also contradicts the rule this crate states for `SubscriptionRecord::touch`: "Every write a caller asks for goes through here, and nothing else does" — deleting the subscription is a write a caller asked for, and it does not. Every other caller-asked write in the crate goes through `touch` (ApprovePaidSubscription, CancelSubscriptionChange, UpdateSubscription, and `begin_sync` for the two resource mutators), so this one branch is the only place a successful mutation answers with the tag it was weighed under.

The branch's own comment ("the response reports the record as it stood when it went away") justifies reporting the record's fields, but says nothing about the entity tag, which the model says is the UPDATED one. This is distinct from the crate's deliberate "a request that changes nothing writes nothing" rule (UpdateSubscription restating the stored plan, Disassociate removing nothing): this branch DOES change state — it removes the record — and still publishes the unchanged tag.

## Evidence

MODEL — the output member this branch fills (`smithy_query(query="shape", shape="CancelSubscriptionOutput")`):
```
"eTag": {"target": "String", "httpHeader": "ETag", "required": true, "doc": "<p>The updated entity tag for concurrency control.</p>"}
```
and `Subscription$updatedAt` (`smithy_query(query="shape", shape="Subscription")`):
```
"updatedAt": {... "doc": "<p>The date and time when the subscription was last modified, in ISO 8601 format.</p>"}
```

THE BRANCH THAT SKIPS THE WRITE — services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/ops/cancel_subscription.rs:260-275:
```
        // "For subscriptions in PENDING_APPROVAL status, the subscription is deleted
        // immediately without scheduling." Nothing is scheduled and nothing is left to
        // read back, so the response reports the record as it stood when it went away.
        if record.status == crate::state::Status::PendingApproval {
            let removed = record.clone();
            store.remove_subscription(&arn);
            let output = CancelSubscriptionOutput {
                subscription: removed.to_subscription(),
                e_tag: removed.etag(),
            };
```
(no `touch` anywhere on this path)

THE SIBLING BRANCH, 20 LINES BELOW — cancel_subscription.rs:283-295:
```
        record.scheduled_change = Some(crate::state::ScheduledChangeRecord::pending_cancellation(
            now,
        ));
        record.touch(now);
        ...
        let answered = record.clone();
        let output = CancelSubscriptionOutput {
            subscription: answered.to_subscription(),
            e_tag: answered.etag(),
        };
```

THE CRATE'S OWN RULE — src/state.rs:529-540:
```
    /// Record a mutation a CALLER made at `now`: bump `updatedAt` and the revision the
    /// eTag is, so the next read sees a new modification time and the next
    /// concurrency token.
    ///
    /// Every write a caller asks for goes through here, and nothing else does: a transition
    /// the clock owed is materialised without it
    /// ([`...::apply_due_changes`]),
    /// because no caller wrote the record.
    pub fn touch(&mut self, now: DateTime) {
        self.updated_at = now;
        self.revision = self.revision.saturating_add(1);
    }
```

WHY THE PUBLISHED TAG IS EXACTLY THE CALLER'S `If-Match` — src/state.rs:491-493 and src/state.rs:876-885:
```
    pub fn etag(&self) -> String {
        self.revision.to_string()
    }
```
```
        let record = self
            .subscriptions
            .get_mut(arn)
            .ok_or(PreconditionFailure::NotFound)?;
        if record.etag() != if_match {
            return Err(PreconditionFailure::ETagMismatch {
                rejected: if_match.to_string(),
            });
        }
```
so `removed.etag() == if_match` on every successful call down this branch.

EVERY OTHER CALLER-ASKED WRITE DOES TOUCH: src/ops/approve_paid_subscription.rs:261-262 (`record.status = Active; record.touch(now);`), src/ops/cancel_subscription_change.rs:292-293 (`record.scheduled_change = None; record.touch(now);`), src/ops/update_subscription.rs:320 and :335 (`record.touch(now);`), src/ops/associate_resources_to_subscription.rs:357 (`record.begin_sync(applied_at);`, which calls `touch` at state.rs:550), src/ops/disassociate_resources_from_subscription.rs:289.

TEST COVERAGE — no suite pins this branch's entity tag or `updatedAt`: tests/all/subscription_lifecycle.rs:623-634 (`cancel_schedules_for_an_active_subscription_and_deletes_a_pending_one`) asserts only `cancelled.status == 200` for the `deleted: true` rows and then checks the 404, and tests/all/subscription_lifecycle.rs:787-816 (`a_cancelled_subscription_disappears_without_another_call`) asserts only the status and the absence of `scheduledChange`. tests/all/cancel_subscription_status_admission.rs and tests/all/cancel_completes_after_a_refused_cancel.rs likewise assert the status and the eventual 404, not the tag.

## Steps to Reproduce

1. CreateSubscription with planFamily="CloudFront", planTier="PREMIUM", approvalMode="MANUAL" and a valid distribution + web ACL pair; the response is PENDING_APPROVAL and publishes an ETag, e.g. "1".
2. Call CancelSubscription with that arn and If-Match: 1.
3. Observe the 200 response: the `ETag` response header is "1" — identical to the If-Match the request carried — and `subscription.updatedAt` is the create-time instant, even though this call deleted the subscription.
4. Compare with the ACTIVE branch: create the same subscription with approvalMode="IMMEDIATE" (ETag "2"), cancel it with If-Match: 2, and observe ETag "3" with `updatedAt` moved to the cancel instant.
5. Read src/ops/cancel_subscription.rs:263-275 against :283-295 and src/state.rs:533 ("Every write a caller asks for goes through here, and nothing else does") to see that the deleting branch is the one write of this crate that never calls `touch`.
