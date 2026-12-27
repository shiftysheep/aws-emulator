Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: aa98718aae591650e7cf7b19ce9a453cffde4d73

# The region-scoping census of the crate's write paths omits DeleteNotificationRule, leaving the one destructive write's region guard unasserted

_Filed: 2026-12-17T09:31:37Z_
_Operation: DeleteNotificationRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `aa98718aae591650e7cf7b19ce9a453cffde4d73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states one rule for every handler that writes to a stored notification rule: the rule must be resolved REGION-SCOPED before the write, so a request signed for a region that does not hold the rule changes nothing. The suite that owns that rule enumerates the set in a census const whose doc comment claims completeness ("Every operation of this service whose handler MUTATES a stored notification rule — the whole set that has to resolve the rule region-scoped before it writes"), and the const under that comment lists five operations: Subscribe, UpdateNotificationRule, TagResource, UntagResource, Unsubscribe.

DeleteNotificationRule is the sixth. Its handler mutates a stored rule by REMOVING it, and it resolves the rule region-scoped exactly as the rule demands — `store.remove_rule(&region, &input.arn)`, whose first statement is `self.rule_in_region(region, arn)?;`. It is omitted from the census, so the comment above the const states a set the const itself does not hold.

The sibling exclusion in the same crate IS justified: `DeleteTarget` also mutates stored rules, and `state.rs` declares a dedicated un-scoped accessor for it ("for the one write that is NOT scoped to a region"). Nothing anywhere in the crate justifies excluding DeleteNotificationRule, and nothing in the crate asserts its guard: no test issues a delete for an EXISTING rule through an endpoint of another region. The absent-ARN delete is covered (idempotent 200), and the randomized lifecycle model deletes only "through its own endpoint". The practical consequence is that the single statement protecting the most destructive write in the crate (`state.rs:411`) can be dropped and the entire test target still passes, while a delete signed for any region would then destroy another region's rule, its name-index entry, its target subscriptions and its idempotency records — the state loss the rule exists to prevent.

## Evidence

The census, with the completeness claim in the comment directly above it — `tests/all/rule_arn_authorization.rs:485-493`:
```rust
/// Every operation of this service whose handler MUTATES a stored notification rule —
/// the whole set that has to resolve the rule region-scoped before it writes.
const WRITE_PATHS: &[&str] = &[
    "Subscribe",
    "UpdateNotificationRule",
    "TagResource",
    "UntagResource",
    "Unsubscribe",
];
```
The rule the census is crossed with — `tests/all/rule_arn_authorization.rs:573-581`: "RULE: a handler that MUTATES a stored notification rule resolves it through the region-scoped lookup — a rule is addressed through the endpoint of the region that holds it — so every write path serves only that endpoint: another region answers that operation's own absence answer and leaves the rule exactly as it was. ... The rows are every write path of the service ... crossed with two (holding region, asking region) pairs". The const is the only source of those rows: `write_request` panics for anything else (`tests/all/rule_arn_authorization.rs:556`: `other => panic!("no write request is defined for {other:?}")`).

The omitted handler, which performs the very write the rule governs — `src/ops/delete_notification_rule.rs:160-164`:
```rust
        // `remove_rule` drops everything that only existed for this rule: its name
        // index entry, its target subscriptions and the tokens that served it (no token
        // may replay a rule that is gone). `None` means this region never held it,
        // which this operation models no error for.
        store.remove_rule(&region, &input.arn);
```
and the guard itself — `src/state.rs:407-412`:
```rust
    /// Remove the rule `arn` names from this region, with everything that only existed
    /// for it: its name index entry, its target subscriptions and the idempotency
    /// records that served it. `None` when this region does not hold it.
    pub fn remove_rule(&mut self, region: &str, arn: &str) -> Option<NotificationRule> {
        self.rule_in_region(region, arn)?;
        let removed = self.rules.remove(arn)?;
```
The one exclusion the crate DOES justify, for contrast — `src/state.rs:369-371`: "The rule `arn` names wherever the account holds it, for the one write that is NOT scoped to a region: dropping an address's associations with every notification rule of the account (`DeleteTarget`'s `ForceUnsubscribeAll`)."

Existing coverage does not reach the case: `tests/all/rule_arn_authorization.rs:306-318` deletes only a well-formed ABSENT ARN ("The idempotent delete answers for the ARN it was given, absent or not"); `tests/all/rule_arn_authorization.rs:326-357` ("a_rule_arn_from_another_region_is_absent_rather_than_denied") exercises `/describeNotificationRule` only; and the randomized interleaving at `tests/all/notification_rule_lifecycle.rs:3996-4008` posts the delete to `dropped.region` and asserts "deleting a rule through its own endpoint must succeed".

## Steps to Reproduce

1. Read the census comment and const at tests/all/rule_arn_authorization.rs:485-493: it claims "the whole set" of handlers that mutate a stored rule and lists five operations.
2. Read src/ops/delete_notification_rule.rs:164 and src/state.rs:410-412: DeleteNotificationRule mutates a stored rule and resolves it through the region-scoped `rule_in_region` inside `remove_rule`, so it belongs to that set.
3. Note that the crate justifies the only other exclusion (DeleteTarget) at src/state.rs:369-371, and justifies nothing for DeleteNotificationRule.
4. Search the test target for a delete of an EXISTING rule issued through another region's endpoint: tests/all/rule_arn_authorization.rs:306-318 deletes an absent ARN; tests/all/rule_arn_authorization.rs:326-357 uses describe only; tests/all/notification_rule_lifecycle.rs:3996-4008 deletes through the rule's own endpoint. None exists.
5. Delete the line `self.rule_in_region(region, arn)?;` at src/state.rs:411 and run the crate's tests: every test still passes, while a DeleteNotificationRule signed for any region now removes another region's rule, its name claim, its target subscriptions and its idempotency records.
