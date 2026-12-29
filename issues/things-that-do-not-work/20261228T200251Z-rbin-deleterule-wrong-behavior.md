Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.rbin#AmazonRecycleBin
Issue-Commit: d2b3e499b4f677925c573bc0b4417951f9c2d6bf

# DeleteRule is the one lock-state reader that never settles the rule, contradicting the suite census that names it among the readers that do

_Filed: 2026-12-28T20:02:51Z_
_Operation: DeleteRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d2b3e499b4f677925c573bc0b4417951f9c2d6bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every other operation in this crate that reads a rule's lock state materialises the transitions the clock has already made due before deciding anything: it takes the rule through the mutable resolver and calls `Rule::settle(now)` (or, for the pager, `settle_rules_in_region`). `DeleteRule` does not. It resolves the rule through the READ-ONLY resolver `store.rule(&region, &input.identifier)` and then decides on `rule.is_lock_protected(now)` without ever writing the due `pending_unlock` -> `unlocked` and `pending` -> `available` transitions back to the record.

That makes two statements in this crate false for `DeleteRule`:

1. `tests/all/unlock_delay_boundedness.rs` states as the rule under test that a stored `pending_unlock` carrying no lock end time "is settled to `unlocked` by every reader of the lock state", and its test body enumerates exactly `["GetRule", "ListRules", "UpdateRule", "DeleteRule"]` as those readers. `DeleteRule` settles nothing, and the row passes only because `is_lock_protected` independently treats an absent end time as a delay already over. The same census also omits `LockRule` and `UnlockRule`, which read the lock state too (`locked_with` / `is_lock_protected`, and `lock_state != locked`).
2. `crate::state::Rule::settle`'s own doc says it exists so "a caller is answered with the state the clock has actually reached rather than one it has already left" — the reason the four siblings call it on exactly the same read.

The practical effect is that a `DeleteRule` the rule's lock refuses (HTTP 409) leaves behind a record whose lock state and status are the ones the last writer left, not the ones the clock owes, so the record this handler read is the only lock-state read in the crate that does not bring the record up to date. The decision `DeleteRule` itself makes is unaffected, so this is a consistency defect with no response-visible divergence — hence LOW.

## Evidence

Handler that skips the settle — services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/delete_rule.rs:150-161:
```
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();
        let Some(rule) = store.rule(&region, &input.identifier) else {
...
        if rule.is_lock_protected(now) {
```
(no `rule.settle(now)` anywhere in the file)

The four siblings that DO settle on the same read:
- src/ops/get_rule.rs:195 `        rule.settle(now);`
- src/ops/lock_rule.rs:201 `        rule.settle(now);`
- src/ops/unlock_rule.rs:198 `        rule.settle(now);`
- src/ops/update_rule.rs:228 `            rule.settle(now);`
- src/ops/list_rules.rs:208 `        store.settle_rules_in_region(&region, now);`

The census the handler contradicts — tests/all/unlock_delay_boundedness.rs:9-11:
```
//! and, read from the other side, a stored `pending_unlock` carrying no lock end time
//! names no delay period at all and is settled to `unlocked` by every reader of the lock
//! state.
```
and tests/all/unlock_delay_boundedness.rs:375-378:
```
    // The same record read through every operation that reads a lock state: the absent
    // end time names no delay period, so each of them answers `unlocked` and none of them
    // refuses the write a delay would.
    for reader in ["GetRule", "ListRules", "UpdateRule", "DeleteRule"] {
```

The rule the skip breaks — src/state.rs:565-571:
```
    /// Materialise every transition the clock owes this rule — [`Self::settle_status`]
    /// and [`Self::settle_lock_state`] — so a caller is answered with the state the
    /// clock has actually reached rather than one it has already left.
    pub fn settle(&mut self, now: SystemTime) {
        self.settle_status(now);
        self.settle_lock_state(now);
    }
```

Test coverage: `tests/all/unlock_delay_boundedness.rs::a_pending_unlock_rule_with_no_end_time_is_inside_no_delay_period` asserts only the HTTP outcome of the delete (204), never that the stored record was settled, so the census passes while the handler does not implement it.

## Steps to Reproduce

1. Open services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/delete_rule.rs and search for `settle` — there is no call; the rule is taken through the read-only `store.rule(...)` at line 152 and judged by `rule.is_lock_protected(now)` at line 161.
2. Open src/ops/get_rule.rs:195, src/ops/lock_rule.rs:201, src/ops/unlock_rule.rs:198 and src/ops/update_rule.rs:228 — each of those handlers takes the rule through `store.rule_mut(...)` and calls `rule.settle(now)` before reading the lock state.
3. Open tests/all/unlock_delay_boundedness.rs:9-11 and :375-378 — the suite states the invariant holds for "every reader of the lock state" and names `DeleteRule` in the reader list (while omitting LockRule and UnlockRule, which also read the lock state).
4. Create a rule with a LockConfiguration, lock it, unlock it, and let the unlock delay fall due; call DeleteRule on a rule whose lock still protects it (409) and re-read the stored record: its lock state and status are still the ones the last writer left, not the ones the clock owes — the write every sibling reader performs on the same read.
