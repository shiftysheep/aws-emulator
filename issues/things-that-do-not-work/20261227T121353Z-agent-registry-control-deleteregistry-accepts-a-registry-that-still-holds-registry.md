Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: agent-registry-control.delete-registry-blocked-while-records-exist
Issue-Shape-Id: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Key: agent-registry-control.delete-registry-blocked-while-records-exist|_error#12|AssertionError|raise AssertionError(f"expected the delete to be rejected, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Trace-Services: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 4a134bd9d50288d1b5a97e539a0176ce2baa1e67

# DeleteRegistry accepts a registry that still holds registry records instead of refusing it with ConflictException (regression)

> _Note: this issue was identified against the code base at commit `4a134bd9d50288d1b5a97e539a0176ce2baa1e67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteRegistry

## Description
Cause 1 of 1: DeleteRegistry no longer enforces the empty-registry precondition, so a registry that still holds registry records is accepted for deletion and asynchronously destroyed together with its records.

NOTE — regression: this exact divergence was filed and closed before as `20261104T021320Z-agent-registry-control-deleteregistry-deletes-a-non-empty-registry-instead-of.md` (status fixed, same replay key `agent-registry-control.delete-registry-blocked-while-records-exist`). A later static-surface issue, `20261226T004601Z-agent-registry-control-deleteregistry-wrong-behavior.md` (also marked fixed), argued from the operation's prose ("removed along with its registry records") that the refusal was wrong and its fix REMOVED the precondition, re-introducing the recorded divergence. Both readings cannot hold; the recording is the arbiter, and it shows the precondition is evaluated BEFORE the delete is accepted. The prose sentence describes what happens AFTER an accepted delete (the asynchronous removal carries the records away); it does not license accepting a delete while records still exist. Fixing this must keep the DELETING->removed path intact (an empty registry still deletes, and removal still drops the records map) and restore only the refusal in front of it, and the unit test that was relaxed in the 2026-12-26 fix must be restored with it so the two issues stop oscillating.

AWS: DeleteRegistry refuses a non-empty registry with the modeled ConflictException. Smithy: DeleteRegistry declares ConflictException (errorKind client, httpError 409) alongside AccessDenied/Validation/ResourceNotFound/Throttling/InternalServer; success is http code 202 with required output member `status` of enum RegistryStatus; input `registryId` is a RegistryIdentifier httpLabel. The recorded message is `Cannot delete registry '<registryArn>' because it contains registry records. Delete all registry records before deleting the registry.` — fixed text: `Cannot delete registry '` and `' because it contains registry records. Delete all registry records before deleting the registry.`; the single variable part is `<registryArn>`, the full ARN of the targeted registry read from service state (the same value CreateRegistry returned as `registryArn`), never a literal ARN from one run. The refusal is side-effect free: a following GetRegistry still reports `READY`. Once every record under the registry has been deleted, DeleteRegistry succeeds with HTTP 202 and `status: DELETING`, and the registry subsequently 404s on GetRegistry.

Emulator: the call is accepted. Replay of a registry holding one DRAFT record records HTTP 202 with body `{"status": "DELETING"}` and no error; the check fails with `AssertionError: expected the delete to be rejected, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'status': 'DELETING'}`. ConflictException is never constructed for this condition, and the registry is then carried away along with its records.

Why: a client relying on AWS's behavior loses the guard that protects a populated registry. Code that calls DeleteRegistry expecting a 409 to say "records still exist, drain them first" instead sees a 202 and proceeds, and the registry plus every record under it is destroyed. Catch blocks keyed on ConflictException become dead code, and a caller can no longer tell "deleted an empty registry" apart from "silently wiped a populated one".

Fix: the DeleteRegistry handler's precondition check, ahead of the status transition it already performs. Before setting REGISTRY_DELETING it must consult the registry's record collection and, when any record exists, return the modeled ConflictException carrying the message template above, making no mutation at all (no status change, no updatedAt bump, no armed removal transition). The accepted path and the removal transition stay as they are.

Traces: agent-registry-control.delete-registry-blocked-while-records-exist.

## Evidence
Check: agent-registry-control.delete-registry-blocked-while-records-exist (verdict: mismatch).

Setup replayed: CreateRegistry(name=<unique>) -> wait status READY; CreateRegistryRecord(registryId, name=<unique>, recordType='CUSTOM', descriptors={'custom': {'data': '{}'}}) -> wait status DRAFT. Then DeleteRegistry(registryId) against the now non-empty registry.

Expected (AWS): HTTP 409, Error.Code `ConflictException`, Error.Message `Cannot delete registry '<registryArn>' because it contains registry records. Delete all registry records before deleting the registry.` with <registryArn> taken from state. Registry untouched: GetRegistry still `READY`. Positive control after DeleteRegistryRecord: DeleteRegistry returns HTTP 202 with `status: DELETING`, then GetRegistry eventually raises ResourceNotFoundException.

Actual (emulator): HTTP 202, body `{"status":"DELETING"}` (content-length 21), no error. Harness output:
  AssertionError: expected the delete to be rejected, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 202, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '21', ...}, 'RetryAttempts': 0}, 'status': 'DELETING'}

Code: services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/delete_registry.rs lines 164-199 — after the ResourceNotFound lookup, lines 176-181 carry a comment explicitly declaring that "The records a registry holds are no precondition of its delete", and lines 182-195 unconditionally set REGISTRY_DELETING, bump updated_at and arm RegistryTransition::Removed. No branch inspects `registry.records`, so the ConflictException variant of DeleteRegistryErrorModeled is unreachable on this path. The earlier fix had that check at the same spot (see the quoted block in issue 20261226T004601Z); it was deleted.

Model: smithy_query(operation=DeleteRegistry) -> errors include {"shape": "ConflictException", "errorKind": "client", "httpError": 409}; http {code: 202, method: DELETE, uri: /registries/{registryId}}; output.status required, enum RegistryStatus.

## Steps to Reproduce
1. CreateRegistry(name=<unique>); poll GetRegistry until status is READY; keep registryArn and derive registryId from its last path segment.
2. CreateRegistryRecord(registryId, name=<unique>, recordType='CUSTOM', descriptors={'custom': {'data': '{}'}}); poll GetRegistryRecord until status is DRAFT.
3. Call DeleteRegistry(registryId) while that record still exists.
   - Expected: ClientError, HTTP 409, Code 'ConflictException', Message "Cannot delete registry '<registryArn>' because it contains registry records. Delete all registry records before deleting the registry."
   - Actual: HTTP 202 with {'status': 'DELETING'}.
4. Call GetRegistry(registryId): expected still 'READY'; the emulator reports DELETING and then removes the registry and its record.
5. Positive control (must keep working after the fix): DeleteRegistryRecord(registryId, recordId), then DeleteRegistry(registryId) returns HTTP 202 with status 'DELETING' and GetRegistry eventually raises ResourceNotFoundException.
