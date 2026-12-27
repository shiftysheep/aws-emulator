Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 0c1dd8696d135829e799cf8d571d9a3760cd7fe2

# QuarantineRegisteredWorkload writes a record while its registry is not READY, the precondition every other write of this service applies

_Filed: 2026-12-26T14:48:08Z_
_Operation: QuarantineRegisteredWorkload | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0c1dd8696d135829e799cf8d571d9a3760cd7fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Five handlers of this crate refuse a write whose parent registry has not reached `READY`, and two of them state that as a rule of the whole service ("the same rule every other write of this service holds itself to" / "the same rule every other record-writing operation of this service holds a write to"). `QuarantineRegisteredWorkload` resolves the registry only to reach the record and never looks at `registry.status`, then writes `record.quarantine`. So a registry whose update is still being processed (status `UPDATING`, which it carries for the whole `ASYNC_TRANSITION` span) refuses a `PATCH` of the registry, a record create, a record edit, a status change and a submission with 409 ConflictException, while a quarantine of one of its records is accepted with 202 and persisted — and a later `GetRegistryRecord` reports `quarantineStatus` on a record of a registry that was not usable when the quarantine was accepted. `UnquarantineRegisteredWorkload` (src/ops/unquarantine_registered_workload.rs:183-247) and `DeleteRegistryRecord` (src/ops/delete_registry_record.rs:164-175) skip the same precondition on the same lock, so the family diverges together.

## Evidence

The rule, stated as the service's own — src/ops/update_registry.rs:283-287:
```
        // A registry is usable once it reaches READY, so one that is still being created or
        // is being deleted has no settled configuration for a patch to apply to, and one
        // whose previous update is still being processed is already carrying out a change —
        // the same rule every other write of this service holds itself to.
        if registry.status != crate::state::REGISTRY_READY {
```
and src/ops/update_registry_record.rs:371-374:
```
        // A registry is usable once it reaches READY, so its records cannot be edited
        // while it is still being created or is being deleted — the same rule every
        // other record-writing operation of this service holds a write to.
        if registry.status != crate::state::REGISTRY_READY {
```
The same check is in src/ops/create_registry_record.rs:393 (`if registry.status != crate::state::REGISTRY_READY {`), src/ops/update_registry_record_status.rs:212 ("the same rule `SubmitRegistryRecordForApproval` holds a submission to") and src/ops/submit_registry_record_for_approval.rs:318.

The quarantine handler has no such check — src/ops/quarantine_registered_workload.rs:185-217 goes straight from the lock to the lookups and the quarantine conflict:
```
        let mut state = state.lock();
        state.materialise_due_transitions();

        let Some(registry) = state.registries.get_mut(registry_id) else {
...
        let Some(record) = registry.records.get_mut(record_id) else {
...
        if let Some(quarantine) = record.quarantine.as_ref() {
```
and then writes at src/ops/quarantine_registered_workload.rs:250: `record.quarantine = Some(quarantine);`

Test coverage: tests/all/record_patch_semantics.rs:2101-2156 drives exactly this rule for a registry update — rows `REGISTRY_CREATING`, `REGISTRY_UPDATING`, `REGISTRY_DELETING` all expect `(409, Some("ConflictException"))` whose message "names the status the registry is in" — and tests/all/record_patch_semantics.rs:1371-1432 drives it for a record edit. tests/all/workload_quarantine.rs only ever quarantines against a settled registry (`registry_reaching(router, case, &registry_id, "READY")`, workload_quarantine.rs:399), so no test pins the current acceptance.

## Steps to Reproduce

1. POST /registries with {"name":"quarantine-gate"} and wait until GET /registries/{registryId} reports READY.
2. POST /registries/{registryId}/records with a valid record body and wait until it reports DRAFT.
3. PATCH /registries/{registryId} with {"description":{"optionalValue":"x"}} — the registry answers 202 and now carries status UPDATING.
4. Immediately POST /registries/{registryId}/records/{recordId}/quarantine with {"reason":"abuse report"}.
5. Observe 202 with quarantineStatus QUARANTINING, where the same registry answers 409 ConflictException ("registry {id} is in status UPDATING; ...") for PATCH /registries/{registryId}/records/{recordId}, POST .../records, PATCH .../records/{recordId}/status and POST .../submit-for-approval.
6. GET /registries/{registryId}/records/{recordId} after the update settles and see the quarantine persisted.
