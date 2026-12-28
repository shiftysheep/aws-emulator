Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: e288df990d1574c73200732e154f333d81ffe8a0

# MAX_CONNECTIONS's doc says "deleting a connection frees the budget at once", while the quota predicate keeps a `deleting` record counted until the clock settles it — the crate's own test states the opposite rule

_Filed: 2026-12-27T01:43:40Z_
_Operation: CreateConnection | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e288df990d1574c73200732e154f333d81ffe8a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The account connection quota is counted through one predicate (`exists_as_resource`, reached by `held_connection_count`), and `MAX_CONNECTIONS`'s doc states when a place on that quota is freed. The sentence and the predicate disagree about the span a `DeleteConnection` leaves behind.

`exists_as_resource` answers `stored.connection.state != DELETED_CONNECTION_STATE`, so a record consumes a quota place for as long as it is in ANY non-terminal state — including the transient `deleting` one that `DeleteConnection` itself writes. `apply_deletion` does not write the terminal state: it hands the connection to the clock through `enter_transient_state`, which sets `deleting` now and the terminal `deleted` one `PROVISIONING_SPAN` (400 ms) later, materialised by whichever call comes next. So the place a delete frees is freed when the clock settles the record, not when the delete is made.

`MAX_CONNECTIONS`'s doc nevertheless states the rule as "deleting a connection frees the budget at once". The crate's own end-to-end suite states the opposite rule in the same breath, and sleeps for it: `create_connection_stops_at_the_connection_quota` comments "deleting one frees a place, and the next create is accepted once the clock has settled that record into its terminal `deleted` state" and inserts a `SETTLE_WAIT` before the replacement create — a wait that would be unnecessary if the budget were freed at once, and whose absence makes that create fail.

Observable consequence of the rule as implemented, which the doc's sentence denies: an account holding exactly `MAX_CONNECTIONS` connections that issues `DeleteConnection` and then `CreateConnection` inside the 400 ms teardown span is refused with `ServiceQuotaExceededException`, because `held_connection_count()` still counts the `deleting` record. The defect is that the crate states one rule where it defines the quota and the opposite rule where it tests it, so a reader of `state.rs` reasons about the quota from a sentence the predicate under it does not implement — and the predicate is shared with the ARN-addressed tag writers (`connection_in_for_arn_mut`), so the sentence is the one place a reviewer would look to learn when a record stops being "a resource the account holds".

## Evidence

The rule as `state.rs` states it — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:112-122`:
```rust
/// The most connections an account HOLDS at once.
///
/// AWS enforces a per-account connection quota but publishes no number, so the
/// limit itself is emulator-chosen; what matters is that there IS one, and that
/// exceeding it is answered with the quota error the service models
/// (`ServiceQuotaExceededException`) rather than by growing the store for the life
/// of the process. A quota counts live resources, so a record that has reached the
/// terminal `deleted` state does not consume it — deleting a connection frees the
/// budget at once — and such records leave the store entirely after
/// [`DELETED_RECORD_RETENTION`], which is what bounds the memory.
pub const MAX_CONNECTIONS: usize = 200;
```

The predicate under it, which counts a `deleting` record — `src/state.rs:2105-2111`:
```rust
/// Whether `stored` is still a resource of this account WRITES can be made on: a
/// connection that has reached the terminal `deleted` state is gone, while the record
/// itself stays readable by its identifier so a caller polling a delete sees that
/// terminal state — and so every READER of that record reports what it holds.
fn exists_as_resource(stored: &StoredConnection) -> bool {
    stored.connection.state != DELETED_CONNECTION_STATE
}
```
...reached by the quota count — `src/state.rs:626-631`:
```rust
    pub fn held_connection_count(&self) -> usize {
        self.connections
            .values()
            .filter(|stored| exists_as_resource(stored))
            .count()
    }
```

What a delete actually writes — `src/state.rs:2311-2318` (`apply_deletion`) over `src/state.rs:2262-2273` (`enter_transient_state`) and `src/state.rs:88`:
```rust
pub fn apply_deletion(stored: &mut StoredConnection, now: Instant) {
    enter_transient_state(
        stored,
        DELETING_CONNECTION_STATE,
        DELETED_CONNECTION_STATE.to_string(),
        now,
    );
}
```
```rust
    stored.connection.state = transient.to_string();
    stored.pending_transition = Some(PendingTransition {
        due: now + PROVISIONING_SPAN,
        state: settles_into,
    });
```
```rust
pub const PROVISIONING_SPAN: Duration = Duration::from_millis(400);
```

The create that asks the count — `src/ops/create_connection.rs:511-519`:
```rust
        let live_connections = store.held_connection_count();
        if live_connections >= crate::state::MAX_CONNECTIONS {
            return Err(CreateConnectionErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    message: Some(crate::state::connection_quota_exceeded_message()),
                },
            )
            .into());
        }
```

The crate's own test, stating the OPPOSITE rule and waiting for the clock — `tests/all/connection_lifecycle.rs:880-898`:
```rust
    // A quota counts the connections the account HOLDS: deleting one frees a
    // place, and the next create is accepted once the clock has settled that
    // record into its terminal `deleted` state.
    let first_id = { /* ... */ };
    emulator
        .ic_ok("DeleteConnection", json!({ "identifier": first_id }))
        .await;
    tokio::time::sleep(SETTLE_WAIT).await;

    let (status, body) = emulator.ic("CreateConnection", case.request()).await;
    assert_eq!(
        status, 200,
        "case \"after deleting one of the quota\": expected the freed place to be usable, got {status} with {body:?}"
    );
```

Test coverage of the behaviour as implemented (which must stay unchanged): `tests/all/connection_lifecycle.rs::create_connection_stops_at_the_connection_quota` and `tests/all/held_resource_predicate_is_shared.rs::the_quota_and_the_tag_writers_ask_one_question_of_a_stored_record`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 112-122 and read `MAX_CONNECTIONS`'s doc: "deleting a connection frees the budget at once".
2. Open the same file at lines 2105-2111 and read `exists_as_resource`: it answers true for every state but `deleted`, so a record in the transient `deleting` state still counts.
3. Open `src/state.rs:2311-2318` and `:2262-2273`: `DeleteConnection` writes `deleting` and schedules `deleted` `PROVISIONING_SPAN` later (`src/state.rs:88` — 400 ms), so the state the predicate keys on is not reached by the delete itself.
4. Follow the count into the create: `src/ops/create_connection.rs:511-519` refuses with `ServiceQuotaExceededException` while `held_connection_count() >= MAX_CONNECTIONS`.
5. Open `tests/all/connection_lifecycle.rs:880-898` and read the suite's own statement of the rule — "the next create is accepted once the clock has settled that record into its terminal `deleted` state" — followed by `tokio::time::sleep(SETTLE_WAIT)` before the replacement create.
6. Drive it: fill one Region's account to `MAX_CONNECTIONS`, issue `DeleteConnection`, then `CreateConnection` with no wait. The create is refused `ServiceQuotaExceededException` (HTTP 402) although the doc says the budget was freed at once; repeat with a wait past `PROVISIONING_SPAN` and it is accepted.
