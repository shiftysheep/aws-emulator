Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 3000af6679f4e20e096ac285f3fd4a2511fd302c

# note_child_change's census calls note_modified_at "the guard every record of this service is re-stamped through", while the crate's own two other docs scope it to the environment/VLAN pair and no host or connector stamp ever goes through it

_Filed: 2026-12-29T07:52:11Z_
_Operation: DeleteEnvironmentConnector | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3000af6679f4e20e096ac285f3fd4a2511fd302c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredEnvironment::note_child_change` closes with a census sentence that states a rule over EVERY record this service holds: that `note_modified_at` is "the guard every record of this service is re-stamped through". Four handler comments echo that sentence verbatim as their justification.

The crate states the opposite rule in two other places and the code follows the opposite rule:

1. `note_modified_at`'s OWN doc scopes itself to exactly two records — the environment and the VLANs it holds — and says in so many words that a host, a connector and an entitlement are dated some other way.
2. `applied_change_at_ms`'s doc names `note_modified_at` as the guard "where a record SHARES ONE STAMP WITH ANOTHER", i.e. the pair only.
3. No write of a host's or a connector's `modified_at_ms` goes through `note_modified_at` anywhere in the crate: the two `materialise_due_transition` bodies RAW-ASSIGN it, and the two `start_teardown` bodies (plus `UpdateEnvironmentConnector`) write it through the DIFFERENT guard `applied_change_at_ms`.

`DeleteEnvironmentConnector` is where both halves meet in one handler: it re-stamps the connector through `start_teardown` → `applied_change_at_ms`, and then re-stamps the environment through `note_child_change` → `note_modified_at`, under a comment chain that claims the latter covers every record.

The defect is the over-broad census, not the stamping: the two guards are deliberately different (one takes the later instant and may leave a stamp where it stands; the other guarantees a stamp strictly past the one the record carried), and a maintainer who trusts the `note_child_change` sentence will reach for the wrong one when adding a write of a child record's `modifiedAt` — the exact mistake three already-fixed issues in this crate's history were about.

## Evidence

The over-broad claim — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2664-2668:

```
    /// The stamp never goes backwards: a change is dated at the later of the instant it
    /// happened and the instant the record already carried, so a transition the clock
    /// owed at a future instant ([`Self::materialise_due_transition`]) is not undone by a
    /// child change evaluated before it comes due. That is [`note_modified_at`], the
    /// guard every record of this service is re-stamped through.
    pub fn note_child_change(&mut self, at_ms: i64) {
        note_modified_at(&mut self.modified_at_ms, at_ms);
    }
```

The crate's own contradicting scope — state.rs:392-394 and state.rs:402-414 (`note_modified_at`'s doc):

```
/// The guard the environment and the VLANs it holds are both re-stamped through, because
/// those records share ONE lifecycle transition and so one stamp: ...
/// A host, a connector and an entitlement each ride a transition of their OWN and are
/// dated from the instant their change is applied, ...
/// So every write of the PAIR's stamp goes through here: ...
```

and state.rs:432-433 (`applied_change_at_ms`'s doc):

```
/// ... which is also what keeps it from ever moving backwards
/// ([`note_modified_at`] is that guard where a record shares one stamp with another).
```

The code that proves no child record goes through `note_modified_at` —

- state.rs:951-958, `StoredConnector::materialise_due_transition`, raw assignment:
```
        self.state = pending.state.to_string();
        self.modified_at_ms = pending.due_at_ms;
```
- state.rs:1460-1467, `StoredHost::materialise_due_transition`, the same raw assignment:
```
        self.state = pending.status.to_string();
        self.modified_at_ms = pending.due_at_ms;
```
- state.rs:1011, `StoredConnector::start_teardown`, the OTHER guard:
```
        self.modified_at_ms = applied_change_at_ms(self.modified_at_ms, applied_at_ms);
```
- state.rs:1510, `StoredHost::start_teardown`, likewise:
```
        self.modified_at_ms = applied_change_at_ms(self.modified_at_ms, applied_at_ms);
```
- src/ops/update_environment_connector.rs:431-432:
```
            connector.modified_at_ms =
                crate::state::applied_change_at_ms(connector.modified_at_ms, modified_at_ms);
```

The handler that shows both halves in one body — src/ops/delete_environment_connector.rs:308-317:
```
        let due_at = connector.start_teardown(
            crate::state::PendingConnectorState::starting_now(crate::state::CONNECTOR_DELETED),
            modified_at_ms,
        );
        ...
            environment.note_child_change(modified_at_ms);
```

Handlers that quote the census verbatim: src/ops/tag_resource.rs:253-256 ("through the guard every record of this service is re-stamped through"), src/ops/untag_resource.rs:205-207, src/ops/get_depot_url.rs:241-245, src/ops/delete_environment.rs:262-264.

Test coverage of the two guards: the in-module test `a_stamp_states_the_change_applied_to_its_record_and_never_moves_backwards` (state.rs:4798-4834) exercises `note_modified_at` and `applied_change_at_ms` side by side and its own doc already states the correct split ("the one for a record that SHARES its stamp with another ... and the one for a change a handler APPLIED to a record of its own"); the suites tests/all/record_stamp_monotonicity.rs, tests/all/record_stamp_backwards_guard.rs, tests/all/environment_child_change_stamps.rs, tests/all/child_record_create_stamp.rs and tests/all/environment_deletion_cascade_stamp.rs pin the stamps themselves. None of them pins the census sentence, which is why it can be corrected without changing any response.

## Steps to Reproduce

1. Read services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2664-2668 — `note_child_change` calls `note_modified_at` "the guard every record of this service is re-stamped through".
2. Read state.rs:392-414 — `note_modified_at`'s own doc scopes it to "the PAIR's stamp" (the environment and its VLANs) and states that "A host, a connector and an entitlement each ride a transition of their OWN and are dated from the instant their change is applied".
3. Read state.rs:432-433 — `applied_change_at_ms` calls `note_modified_at` "that guard where a record shares one stamp with another", i.e. the pair, not every record.
4. Grep the crate for `note_modified_at(` and confirm every call site writes either `StoredEnvironment::modified_at_ms` or `StoredVlan::modified_at_ms` (or `StoredAccountSetting::changed_at_ms`) — no host, connector or entitlement stamp is written through it.
5. Read state.rs:956 and state.rs:1465 — the connector's and the host's `materialise_due_transition` each RAW-ASSIGN `self.modified_at_ms = pending.due_at_ms;`, bypassing both guards.
6. Read state.rs:1011 and state.rs:1510 — the connector's and the host's `start_teardown` write that same field through `applied_change_at_ms`, the other guard.
7. Read src/ops/delete_environment_connector.rs:308-317 — one handler re-stamps the connector through `applied_change_at_ms` and the environment through `note_modified_at`, under comments that claim the latter covers every record.
