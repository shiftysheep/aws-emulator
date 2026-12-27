Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 5b01af6cfaa048a957fdf98377aa6add54b3e898

# The child-record teardown/materialise/liveness triple is implemented twice in state.rs — once on StoredConnector and once on StoredHost — although the crate calls it "THE RULE, stated once on the record that carries it"

_Filed: 2026-12-26T20:26:09Z_
_Operation: DeleteEnvironmentHost | Class: maintainability_

> _Note: this issue was identified against the code base at commit `5b01af6cfaa048a957fdf98377aa6add54b3e898`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredConnector` and `StoredHost` each carry their own byte-for-byte copy of the SAME three rules about a child record's lifecycle:

1. `start_teardown` — refuse if the record is not live, move it to its `DELETING` value, date it through `applied_change_at_ms`, store the owed terminal change and answer the due instant;
2. `materialise_due_transition` — if the clock has reached the owed due instant, apply the state, stamp the record with the STORED `due_at_ms` and clear `pending`;
3. `is_live` — the record's state is neither the `DELETING` nor the `DELETED` value of its own enum.

The two copies differ only in which constant names `DELETING`/`DELETED` and whether the pending struct's field is called `state` or `status`. The crate itself describes this as one rule stated in one place (`tests/all/teardown_step.rs:3-15`, and the host doc comments say outright "the host counterpart of [`StoredConnector::start_teardown`], and the same one state change"), so the self-description and the code disagree about how many places the rule lives in.

The copies can — and already did — drift: the FIXED issue `20261215T092950Z-evs-deleteenvironment-wrong-behavior--r3` ("The environment-deletion cascade raw-assigns each connector's modifiedAt, skipping the applied_change_at_ms guard the per-connector delete applies to the same field") is exactly a copy of this rule drifting away from the single-homed one. The crate already has the pattern that fixes it: `FinishedRecord` (src/state.rs:3060-3103) is a trait over the same two record kinds (plus `StoredEnvironment`) that single-homes the retention rule into `purge_finished_records`, introduced by the FIXED issue `20261029T011710Z-evs-deleteenvironmenthost-maintainability` ("The finished-record retention purge is written out three times in state.rs, once per record kind").

The fix is the same shape: one trait over the (state field, terminal values, pending, modified_at) tuple, with the three steps written once and `StoredConnector`/`StoredHost` supplying only their own constants and pending type. Every response member and every existing test stays exactly as it is — the computation is unchanged, only its number of copies is.

## Evidence

The crate's own statement that this is ONE rule in ONE place — services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/teardown_step.rs:3-15:

```
//! The ONE step that starts a child record's teardown, driven through every call site that
//! applies it.
//!
//! THE RULE, stated once on the record that carries it
//! (`evs::state::StoredConnector::start_teardown`, and its host counterpart
//! `evs::state::StoredHost::start_teardown`): starting the teardown of a child record of an
//! environment is one state change made of three inseparable moves — the record goes to
//! `DELETING`, its `modifiedAt` is dated through the guard every change a handler APPLIES
//! to a record of its own goes through (`evs::state::applied_change_at_ms`...), and
//! the clock is owed the terminal `DELETED` the teardown ends at. A record whose teardown
//! has already started is left exactly as it stands.
```

COPY 1 — src/state.rs:997-1010 (`StoredConnector::start_teardown`):

```rust
    pub fn start_teardown(
        &mut self,
        pending: PendingConnectorState,
        applied_at_ms: i64,
    ) -> Option<Instant> {
        if !self.is_live() {
            return None;
        }
        let due_at = pending.due_at;
        self.state = CONNECTOR_DELETING.to_string();
        self.modified_at_ms = applied_change_at_ms(self.modified_at_ms, applied_at_ms);
        self.pending = Some(pending);
        Some(due_at)
    }
```

COPY 2 — src/state.rs:1496-1509 (`StoredHost::start_teardown`), whose own doc at src/state.rs:1485-1491 says "the host counterpart of [`StoredConnector::start_teardown`], and the same one state change... Stated once on the record, for the same reason the connector's is":

```rust
    pub fn start_teardown(
        &mut self,
        pending: PendingStatus,
        applied_at_ms: i64,
    ) -> Option<Instant> {
        if !self.is_live() {
            return None;
        }
        let due_at = pending.due_at;
        self.state = HOST_DELETING.to_string();
        self.modified_at_ms = applied_change_at_ms(self.modified_at_ms, applied_at_ms);
        self.pending = Some(pending);
        Some(due_at)
    }
```

The materialisation, duplicated the same way — src/state.rs:947-954 (connector):

```rust
    pub fn materialise_due_transition(&mut self, now: Instant) {
        let Some(pending) = self.pending.clone().filter(|pending| now >= pending.due_at) else {
            return;
        };
        self.state = pending.state.to_string();
        self.modified_at_ms = pending.due_at_ms;
        self.pending = None;
    }
```

and src/state.rs:1456-1463 (host), doc'd at src/state.rs:1453-1455 as "the host counterpart of [`StoredConnector::materialise_due_transition`], and owed on the same terms":

```rust
    pub fn materialise_due_transition(&mut self, now: Instant) {
        let Some(pending) = self.pending.clone().filter(|pending| now >= pending.due_at) else {
            return;
        };
        self.state = pending.status.to_string();
        self.modified_at_ms = pending.due_at_ms;
        self.pending = None;
    }
```

The liveness line, duplicated a third time — src/state.rs:969-971:

```rust
    pub fn is_live(&self) -> bool {
        self.state != CONNECTOR_DELETING && self.state != CONNECTOR_DELETED
    }
```

and src/state.rs:1481-1483, whose doc at src/state.rs:1465-1466 says "the host counterpart of [`StoredConnector::is_live`], and the same line":

```rust
    pub fn is_live(&self) -> bool {
        self.state != HOST_DELETING && self.state != HOST_DELETED
    }
```

The pattern the crate already uses for exactly this kind of per-record-kind rule — src/state.rs:3122-3142:

```rust
/// THE retention rule [`MAX_ENVIRONMENTS`] states, applied to one map of records...
/// One implementation for every record kind that is kept after it is finished with
pub fn purge_finished_records<R: FinishedRecord>(records: &mut BTreeMap<String, R>, limit: usize) {
```

Call sites of the two copies: src/ops/delete_environment_host.rs:266-269 (`host.start_teardown(...)`), src/ops/delete_environment_connector.rs:308-311 (`connector.start_teardown(...)`), src/state.rs:2248-2255 (the environment-deletion cascade), and src/state.rs:2176-2181 (`materialise_dependent_transitions` driving both).

Test coverage that must stay unchanged: `tests/all/teardown_step.rs` (`the_per_connector_delete_applies_the_shared_teardown_step`, `the_environment_deletion_cascade_applies_the_shared_teardown_step`, `the_per_host_delete_applies_the_shared_teardown_step`), `tests/all/connector_deletion.rs::the_teardown_line_is_one_rule_for_both_deletes`, `tests/all/host_teardown_line.rs::the_host_teardown_line_is_the_one_the_record_states`, `tests/all/host_deletion.rs`, `tests/all/environment_deletion_cascade_stamp.rs`, `tests/all/environment_deletion_cascade_due_order.rs`, `tests/all/record_stamp_backwards_guard.rs` and `tests/all/record_stamp_monotonicity.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/teardown_step.rs and read lines 3-15: the suite calls the step "The ONE step that starts a child record's teardown" and "THE RULE, stated once on the record that carries it", then names TWO records that carry it.
2. Open src/state.rs:997-1010 and src/state.rs:1496-1509 and diff the two `start_teardown` bodies: they differ only in the pending type (`PendingConnectorState` vs `PendingStatus`) and the constant assigned (`CONNECTOR_DELETING` vs `HOST_DELETING`).
3. Diff src/state.rs:947-954 against src/state.rs:1456-1463: the two `materialise_due_transition` bodies differ only in `pending.state` vs `pending.status`.
4. Diff src/state.rs:969-971 against src/state.rs:1481-1483: the two `is_live` bodies differ only in which enum's `DELETING`/`DELETED` constants they name.
5. Confirm the drift this invites is not hypothetical: the fixed issue 20261215T092950Z-evs-deleteenvironment-wrong-behavior--r3 records a copy of this very rule raw-assigning `modified_at_ms` instead of going through `applied_change_at_ms`.
6. Confirm the crate already has the single-homing pattern for a per-record-kind rule: src/state.rs:3060-3103 (`FinishedRecord`, implemented for `StoredEnvironment`, `StoredConnector` and `StoredHost`) and src/state.rs:3135 (`purge_finished_records`).
