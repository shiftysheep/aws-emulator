Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1

# DisassociatePublisher forgets the record's CreateRegistryRecord idempotency token, turning a later replay into a 409

_Filed: 2026-12-26T00:46:01Z_
_Operation: DisassociatePublisher | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

DisassociatePublisher forgets every remembered idempotent answer whose ARN is the record's ARN. But `AssociatePublisher` and `CreateRegistryRecord` remember their answers under the SAME value — the registry record's ARN — and `forget_idempotency_under` matches on the remembered ARN alone, not on the operation the token was remembered under. So disassociating a record (or even calling DisassociatePublisher on a record that never had an association, which the handler accepts as a success) also erases the `clientToken` binding of the call that CREATED the record. A later replay of that create is then no longer recognised as a replay: it falls through to a fresh create and is refused with ConflictException for the duplicate record name, contradicting the @idempotencyToken contract the create handler itself quotes ("a replay of the SAME request answers with what the first call answered and creates no second record"). The handler's comment claims only association tokens are dropped.

## Evidence

services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/disassociate_publisher.rs:184-187:
```
        state.associations.remove(&input.record_arn);
        // The tokens that named the association are of no use to anybody now: a replay of
        // the call that created it associates the record afresh.
        state.forget_idempotency_under(&input.record_arn);
```
But the create remembers its answer under that very ARN — src/ops/create_registry_record.rs:516-523:
```
        if let Some(token) = token {
            state.remember_idempotent_answer(
                Self::NAME,
                &token,
                &fingerprint,
                crate::state::RememberedCreate::from_arn_and_status(&record_arn, &status),
            );
        }
```
and the forgetting helper ignores which operation remembered it — src/state.rs:1044-1057:
```
    /// Forget every remembered answer naming a removed resource: ...
    pub fn forget_idempotency_under(&mut self, arn: &str) {
        self.idempotency.retain(|_, remembered| {
            remembered.answer.arn != arn
                && !remembered
                    .answer
                    .arn
                    .strip_prefix(arn)
                    .is_some_and(|nested| nested.starts_with('/'))
        });
    }
```
The contract broken is the one create_registry_record.rs:265-275 states: "`clientToken` is an @idempotencyToken: a replay of the SAME request answers with what the first call answered and creates no second record". Note the record is NOT removed here, so the helper's own premise ("naming a REMOVED resource") does not hold for this call site; DeleteRegistryRecord (delete_registry_record.rs:188-194) is the call site where it does.

Test coverage: tests/all/idempotency_tokens.rs:314-429 and tests/all/idempotency_token_binding.rs:435-442 pin CreateRegistryRecord replays, but no test calls DisassociatePublisher between the create and its replay, so nothing pins today's behaviour.

## Steps to Reproduce

1. POST /registries with {"name":"tok"} and wait for READY.
2. POST /registries/{registryId}/records with a body carrying "clientToken":"<33+ char token>" and note the returned recordArn.
3. DELETE /associations/{recordArn} (succeeds with 204 even though the record has no publisher association).
4. Re-send the identical POST /registries/{registryId}/records request with the same clientToken.
5. Observe HTTP 409 ConflictException "A record with name '<name>' already exists in registry <registryId>" instead of the 202 replay carrying the first call's recordArn and status.
