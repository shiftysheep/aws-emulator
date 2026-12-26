Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1

# DeleteRegistry refuses a non-empty registry although the model documents the registry being removed along with its records

_Filed: 2026-12-26T00:46:01Z_
_Operation: DeleteRegistry | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents DeleteRegistry as removing the registry together with the records it holds: deletion is asynchronous, the registry goes to DELETING and "is removed along with its registry records". The handler instead refuses the delete outright with a ConflictException as long as the registry holds any record, so the documented behaviour (accept the delete, go to DELETING, then remove the registry and its records) is unreachable: a caller who created records can never delete the registry without deleting every record first. The crate already implements the documented removal — `RegistryTransition::Removed` is documented as "`DELETING` -> gone: the registry and its records are removed." and the clock's removal path drops the whole `Registry` value (records included) — so the only thing standing in the way is the emptiness precondition the handler adds in front of it, and the handler's own comment two statements later quotes the model sentence it contradicts.

## Evidence

Smithy, DeleteRegistry documentation (smithy_query query=doc shape=com.amazonaws.agentregistrycontrol#DeleteRegistry): "Deletes a registry. Deletion is asynchronous: the registry transitions to the DELETING status and is removed along with its registry records."

Handler refusing that very case — services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/delete_registry.rs:176-185:
```
// A registry is deleted only once it is empty: the delete is refused while any
// registry record still lives under it, and the refusal leaves the registry
// exactly as it was (no status change, no `updatedAt` bump, no armed removal).
if !registry.records.is_empty() {
    let message = crate::state::registry_not_empty_message(&registry.registry_arn);
    return Err(DeleteRegistryErrorModeled::ConflictException(ConflictException {
        message: Some(message),
    })
    .into());
}
```
The same handler, nine lines later, quotes the model sentence it has just contradicted — delete_registry.rs:192-193:
```
// Deletion is asynchronous: the model documents the registry transitioning
// to DELETING and then being removed along with its records.
```
And the state module already performs that removal — src/state.rs:542-543 `/// `DELETING` -> gone: the registry and its records are removed.` with src/state.rs:903-906 dropping the registry (and the `records` map inside it) when the transition comes due.

Test coverage: tests/all/registry_delete_precondition.rs pins today's refusal, but states only an emulator convention as its reason ("The rule under test: a container resource is deleted only once it is empty", registry_delete_precondition.rs:6-11) and cites the model only for the ConflictException status; the refusal sentence itself is emulator-invented (registry_delete_precondition.rs:334-341, src/state.rs:179-184), not a recorded AWS message. Fixing this operation requires updating that test.

## Steps to Reproduce

1. POST /registries with {"name":"delete-me"} and wait for the registry to reach READY.
2. POST /registries/{registryId}/records with a valid record body and wait for the record to reach DRAFT.
3. DELETE /registries/{registryId}.
4. Observe HTTP 409 ConflictException "Cannot delete registry '<arn>' because it contains registry records. Delete all registry records before deleting the registry." instead of the documented 202 with status DELETING followed by the registry and its records being removed.
