Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: b67c690bd9d8a6af22ad47c178534c0850b6c78c

# MAX_IDEMPOTENCY_TOKENS' doc credits DeleteInstance with removing the record and dropping its tokens, which that handler does neither of

_Filed: 2026-12-27T08:24:00Z_
_Operation: DeleteInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b67c690bd9d8a6af22ad47c178534c0850b6c78c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_IDEMPOTENCY_TOKENS` derives its invariant from a statement about `DeleteInstance` that this crate's own `DeleteInstance` contradicts twice over: the handler removes no record and touches the idempotency table at all. `DeleteInstance::handle` only calls `InstanceRecord::begin_deletion`, which sets `state = Deleting` and records `deletion_due`; the record, and the `clientToken` entries naming it, are taken out later by `ComAmazonawsSupplychainGalaxypublicapigatewayState::remove_instance`, which the CLOCK calls from `materialize_due_transitions` — a pass every operation of this service runs, not the delete. A reader who trusts the constant's doc reads the reclamation as part of the delete and so as synchronous with it, which is exactly the distinction the rest of the crate is built around (the `Deleting` window, `INSTANCE_NOT_ACTIVE_MESSAGE`, and the fact that a resource addressed by a `Deleting` instance stays readable). `remove_instance`'s own doc states the same reclamation correctly and attributes it to itself, so the crate gives two incompatible accounts of which call drops a token.

## Evidence

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:165-172 — "/// The number of `clientToken` entries the idempotency table holds.\n/// Each token names the one instance it created and `DeleteInstance` drops the tokens\n/// naming a record it removes, so the table never holds more entries than there are live\n/// instances" / `pub const MAX_IDEMPOTENCY_TOKENS: usize = MAX_INSTANCES;`

Both halves of that sentence are false of the handler it names:

(1) `DeleteInstance` removes no record. services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/delete_instance.rs:184-190 — "// Accepting the deletion moves the instance to `Deleting` and records WHEN the\n// removal falls due; the record and everything addressed by it stay in the store\n// until then ... The removal itself is the clock's work, materialised by whichever call next observes the store" followed by the only write the handler makes, `record.begin_deletion(now);`. state.rs:336-343 — `pub fn begin_deletion(&mut self, now: SystemTime)` sets `self.state = INSTANCE_STATE_DELETING.to_string(); self.deletion_due = Some(now + INSTANCE_DELETION_DELAY);` and nothing else.

(2) `DeleteInstance` drops no token. The `idempotency` table is only ever pruned by `remove_instance`, whose own doc attributes the drop to itself: state.rs:2142-2147 — "/// ... The idempotency tokens\n/// that named this instance go too, so a replayed `CreateInstance` cannot be answered\n/// with a record the store no longer holds." / `self.instances.remove(instance_id); self.idempotency.retain(|_, named| named != instance_id);`. `grep -n 'remove_instance|begin_deletion'` over the whole crate shows `remove_instance` has exactly ONE call site, state.rs:2071, inside `materialize_due_transitions` (state.rs:2064-2072, the pass selecting records whose `deletion_due.is_some_and(|due| due <= now)`).

The test suite states the clock-does-it rule too, against the sibling `webAppDnsDomain` reclamation: tests/all/instance_lifecycle.rs:1340-1341 — "// Deleting the holder frees the domain once the deletion has settled, so the same\n// create succeeds again — the holder keeps the domain while it is `Deleting`." and then calls `wait_until_deleted(...)` (line 1349) rather than relying on the DELETE itself. No test pins the constant's wording; `grep -n 'idempotency' tests/` shows the token tests (instance_lifecycle.rs:502-546, 1160-1218) cover replay and the cap, never the reclamation.

## Steps to Reproduce

1. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:165-172 and note the claim that `DeleteInstance` "drops the tokens naming a record it removes".
2. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/delete_instance.rs:152-195: the handler's only store write is `record.begin_deletion(now)` and it never mentions `idempotency`.
3. Read state.rs:336-343 (`begin_deletion`): it sets `state`/`deletion_due` and returns; it removes nothing.
4. grep the crate for `remove_instance`: the only call site is state.rs:2071, inside `materialize_due_transitions` — i.e. the clock pass any later call runs, not the delete.
5. Read state.rs:2142-2147: `remove_instance` is where `self.idempotency.retain(...)` lives and its doc claims that reclamation for itself, contradicting state.rs:165-172.
