Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.rbin#AmazonRecycleBin
Issue-Commit: 3c47419d45a19d0639f96e178e20ffbcc55d55f7

# `Rule::begin_pending`'s doc claims "every call that mints or modifies a rule" goes through it, while four of the crate's six rule writers do not — and a sibling test pins the opposite for two of them

_Filed: 2026-12-29T07:52:43Z_
_Operation: LockRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3c47419d45a19d0639f96e178e20ffbcc55d55f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::Rule::begin_pending` is the one place this crate implements the `pending` -> `available` invariant, and its doc states which calls are held to it: "Every call that mints or modifies a rule goes through this". That sentence is the only statement of the class, so it is what a reader extending the crate is told to hold a new writer to.

Six handlers write to a stored `Rule`. Only two of them call `begin_pending`: `CreateRule` and `UpdateRule`. The other four each modify the stored record and do not:

* `LockRule` assigns `lock_configuration`, `lock_state` and `lock_end_time`;
* `UnlockRule` assigns `lock_state` and `lock_end_time`;
* `TagResource` calls `rule.apply_tags(..)`, which mutates `Rule::tags`;
* `UntagResource` calls `rule.remove_tags(..)`, which mutates `Rule::tags`.

Worse, the crate's own test suite states the CONTRARY reason for the two lock doors — `tests/all/rule_lock_transitions.rs` pins that locking "neither advances nor reverts" `Status` because "`Status` is the CLOCK's to move, not this call's" — so the behaviour the code has is deliberate and test-pinned, and it is the doc sentence in `state.rs` that is false. The doc and the test cannot both be right about the same class, and the doc is the one a reader of `begin_pending` finds first.

The defect is the stale census, not the behaviour: the sentence should name the class the code actually implements (a call that mints a rule or changes its CONFIGURATION — the retention period, the description and the two resource selections, which is exactly what `Rule::update_changes_configuration`'s own doc already enumerates). Narrowing it leaves every response and every existing test unchanged; leaving it as written tells the next person to add a `begin_pending` call to `LockRule`/`TagResource` and break `rule_lock_transitions.rs`.

## Evidence

The census, in `crate::state`:

services/service-com-amazonaws-rbin-amazonrecyclebin/src/state.rs:543-550 —
```
    /// Enter `pending` now and owe `available` one [`STATUS_TRANSITION`] later.
    ///
    /// Every call that mints or modifies a rule goes through this: "Only retention
    /// rules that are in the `available` state retain resources", and a rule that has
    /// just been created or changed is not retaining yet. A call that changes nothing
    /// has modified no rule, so it does not go through this
    /// ([`Self::update_changes_configuration`]).
    pub fn begin_pending(&mut self, now: SystemTime) {
```

The only two callers (grep for `begin_pending` over `src/`):
* services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/create_rule.rs:353 — `rule.begin_pending(now);`
* services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/update_rule.rs:339 — `rule.begin_pending(now);`

The four writers that modify a stored rule without it:

services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/lock_rule.rs:253-255 —
```
        rule.lock_configuration = Some(input.lock_configuration);
        rule.lock_state = Some(crate::state::LOCK_STATE_LOCKED.to_string());
        rule.lock_end_time = None;
```

services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/unlock_rule.rs:219-220 —
```
        rule.lock_state = Some(crate::state::LOCK_STATE_PENDING_UNLOCK.to_string());
        rule.lock_end_time = Some(lock_end_time);
```

services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/tag_resource.rs:193 — `rule.apply_tags(input.tags);` (which is `upsert_tags(&mut self.tags, tags)`, state.rs:476-478)

services/service-com-amazonaws-rbin-amazonrecyclebin/src/ops/untag_resource.rs:183 — `rule.remove_tags(&input.tag_keys);` (which is `self.tags.retain(..)`, state.rs:491-493)

The test that pins the contrary reason for the lock doors, and so proves the code is the intended side:

services/service-com-amazonaws-rbin-amazonrecyclebin/tests/all/rule_lock_transitions.rs:186 and :194-197 —
```
        // Locking changes the lock, and nothing else about the rule.
...
        // `Status` is the CLOCK's to move, not this call's: locking neither advances
        // nor reverts it, so inside the transition span the locked rule still reports
        // the `pending` the create left, and past it the `available` the clock made
        // due. `tests/all/rule_status_transitions.rs` pins the transition itself.
```

The narrower class the code actually implements is already written down one screen above, in `Rule::update_changes_configuration`:

services/service-com-amazonaws-rbin-amazonrecyclebin/src/state.rs:518-523 —
```
    /// A rule's configuration is what a caller can set through `UpdateRule`: the
    /// retention period, the description and the two resource selections.
```

Test coverage of the behaviour (which must not change): `tests/all/rule_lock_transitions.rs` (Status across LockRule/UnlockRule), `tests/all/rule_status_transitions.rs`, `tests/all/update_rule_refusal_atomicity.rs` and `tests/all/resource_tags.rs` (the tagging slice).

## Steps to Reproduce

1. Open services/service-com-amazonaws-rbin-amazonrecyclebin/src/state.rs and read the doc on `Rule::begin_pending` at lines 543-550: "Every call that mints or modifies a rule goes through this".
2. Grep the crate's `src/` for `begin_pending`: the only call sites are create_rule.rs:353 and update_rule.rs:339.
3. Grep the same tree for the other writers of a stored rule — lock_rule.rs:253-255, unlock_rule.rs:219-220, tag_resource.rs:193, untag_resource.rs:183 — and observe that each mutates a field of `Rule` and none calls `begin_pending`.
4. Read tests/all/rule_lock_transitions.rs:186 and :194-197, which pin `Status` as unchanged by a lock with the stated reason "`Status` is the CLOCK's to move, not this call's", i.e. the opposite of the census sentence for two of those four writers.
5. Compare with Rule::update_changes_configuration's own doc at state.rs:518-523, which enumerates the narrower class ("a rule's configuration ... the retention period, the description and the two resource selections") that the two actual call sites implement.
