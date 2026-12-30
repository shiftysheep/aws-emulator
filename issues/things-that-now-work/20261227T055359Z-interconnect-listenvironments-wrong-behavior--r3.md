Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 55ddd892bc64e833275712e536c5fb7668c2f71a

# The clock pass is documented twice with two different, both-wrong call-site censuses — ListEnvironments holds the store lock and runs no pass, while the three search operations run one the state module says is for "each connection operation"

_Filed: 2026-12-27T05:53:59Z_
_Operation: ListEnvironments | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `55ddd892bc64e833275712e536c5fb7668c2f71a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate funnels every clock-owed change through ONE pass, `ComAmazonawsInterconnectInterconnectState::materialise_due_transitions`, which settles connection-state transitions, evicts records whose `DELETED_RECORD_RETENTION` has run out, drops dangling index entries, and then calls `expire_due_searches` to drop partner-availability searches past their documented 24 hours. Which handlers run that pass is stated in TWO places, and the two statements disagree with each other and with the code.

1. `src/state/partner_availability.rs:652-654` says the pass "runs at the top of **every operation**", and uses that claim to justify why the search expiry "is not a write a read decided on". It does not: of the 16 operations this service binds, 14 call it. `ListEnvironments` reaches the store, takes the lock (`state.lock()`) to copy `page_token_key`, and returns without running the pass — the one handler that holds the very lock the pass needs and skips it. `GetEnvironment` never reaches the store at all (`let _ = &self.engine;`).

2. `src/state.rs:419` states the same function's call-site rule the other way round — "Called at the top of each **connection** operation, including the reporting ones" — and lists only connection-state effects. But `StartPartnerAvailabilitySearch`, `GetPartnerAvailabilitySearch` and `ListPartnerAvailabilitySearches` all call it too, and they are not connection operations: they call it precisely for the search half of the pass the other sentence describes. So the state module's own census omits the three operations the sibling module's census was written for, and the sibling module's census claims two operations that do not call it.

No response changes today: nothing `ListEnvironments` or `GetEnvironment` answers reads a connection record or a search, so the pass they skip has no observable effect on their own answers, and any search or connection read runs the pass first. The defect is that the one invariant the whole crate's clock model rests on — "the expiry is owed at the instant the retention runs out whether or not anybody asks", which is what makes the pass a materialisation rather than a read-mutates-state write — is asserted over a call-site set the code does not have, in two mutually inconsistent spellings. A reviewer adding a sixteenth store-touching handler, or moving a record read into `ListEnvironments`, is told by one sentence that the pass is already universal and by the other that it is only for connection operations.

## Evidence

The claim that the pass is universal — `services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:649-664`:
```rust
    /// Drop every search whose documented [`SEARCH_RETENTION`] has elapsed, and every
    /// token entry naming a search the store no longer holds.
    ///
    /// Called from [`Self::materialise_due_transitions`], which runs at the top of
    /// every operation: the expiry is owed at the instant the retention runs out
    /// whether or not anybody asks, so materialising it is not a write a read decided
    /// on. ...
    pub fn expire_due_searches(&mut self, now: Instant) {
```

The SAME function's other census, which instead restricts it to connection operations — `src/state.rs:416-433`:
```rust
impl ComAmazonawsInterconnectInterconnectState {
    /// Apply every state change the clock has already made due.
    ///
    /// Called at the top of each connection operation, including the reporting
    /// ones: a newly created connection is accepted and then provisioned, a
    /// `deleting` connection becomes `deleted`, and an `updating` one settles back,
    /// ...
    pub fn materialise_due_transitions(&mut self, now: Instant) {
```
...whose body is what reaches the search expiry — `src/state.rs:461-465`:
```rust
        self.drop_dangling_index_entries();
        // The other clock-driven expiry this store owes: a partner availability search
        // whose documented 24 hours have run out. Owed at the same instant whether or
        // not anybody asked, like every transition above.
        self.expire_due_searches(now);
```

The handler that takes the store lock and runs no pass — `src/ops/list_environments.rs:173-188`:
```rust
        // Environments are AWS-managed (the model binds no `CreateEnvironment`), so the
        // catalog is the fixed function `crate::state::environment_catalog` of that
        // Region and nothing of this service's own records is read or written here. The
        // store is reached for ONE thing: the secret its page cursors are authenticated
        // under, ...
        let Some(state) = crate::state::service_state(&*self.engine) else {
            ...
        };
        let token_key = state.lock().page_token_key;
```
(no `materialise_due_transitions` anywhere in the file).

The other operation that calls it nowhere — `src/ops/get_environment.rs:155-158`:
```rust
        // Environments are AWS-managed (the model binds no `CreateEnvironment`), so the
        // catalog is the fixed function `crate::state::environment_catalog` of that
        // Region and nothing of this service's own store is read or written here.
        let _ = &self.engine;
```

The three non-connection operations that DO call it, contradicting `state.rs`'s "each connection operation":
- `src/ops/start_partner_availability_search.rs:182` — `store.materialise_due_transitions(now);`
- `src/ops/get_partner_availability_search.rs:169` — `store.materialise_due_transitions(now);`
- `src/ops/list_partner_availability_searches.rs:178` — `store.materialise_due_transitions(now);`

The full call-site census, for the count: `rg -n 'materialise_due_transitions' services/service-com-amazonaws-interconnect-interconnect/src/ops` matches 16 lines in 14 files (`create_connection.rs:458,493` and `accept_connection_proposal.rs:482,527` each call it twice) — i.e. 14 of the service's 16 operations; `get_environment.rs` and `list_environments.rs` are the two with no match.

Test coverage of the behaviour as implemented, which must stay unchanged: `tests/all/partner_availability_search.rs` (search status/retention over the shared pass), `tests/all/connection_state_progression.rs` and `tests/all/acceptance_stops_at_the_delete.rs` (the connection legs and the eviction), `tests/all/published_environment_catalog.rs` and `tests/all/region_scoped_environment_catalog.rs` (the two environment operations, which assert nothing about any stored record).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs` at lines 649-657 and read the doc on `expire_due_searches`: the pass it is called from "runs at the top of every operation".
2. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 416-433 and read the doc on `materialise_due_transitions` — the very function the sentence above names: "Called at the top of each connection operation, including the reporting ones". The two sentences state two different call-site sets for one function.
3. Run `rg -n 'materialise_due_transitions' services/service-com-amazonaws-interconnect-interconnect/src/ops` and count the files: 14 of the 16 operation modules match (two of them twice). `get_environment.rs` and `list_environments.rs` do not.
4. Open `src/ops/list_environments.rs` at lines 179-188: the handler resolves `crate::state::service_state`, takes `state.lock()` to copy `page_token_key`, and returns without running the pass — so the one handler holding the lock the pass needs skips it, falsifying "every operation".
5. Open `src/ops/get_environment.rs` at lines 155-158: `let _ = &self.engine;` — the store is never reached, so the pass cannot run there either.
6. Open `src/ops/start_partner_availability_search.rs:182`, `src/ops/get_partner_availability_search.rs:169` and `src/ops/list_partner_availability_searches.rs:178`: three operations that are not connection operations call the pass, falsifying `state.rs`'s narrower census in the other direction.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every suite passes, because no answer of the two environment operations depends on a stored record — the defect is that both statements of the crate's clock-pass invariant disagree with the code and with each other.
