Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-direct-memory-lifecycle
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-direct-memory-lifecycle
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: osm|GetMemory|4xx->4xx|status
Issue-Key: osm|DeleteMemory|4xx->4xx|$.message
Issue-Key: osm|DeleteMemory|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: a9e14594c1af6fe140d7787f42d814aac73ddc35

# Memory-plane not-found refusals answer HTTP 404 with an emulator-authored message instead of the recorded 400

> _Note: this issue was identified against the code base at commit `a9e14594c1af6fe140d7787f42d814aac73ddc35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMemory, DeleteMemory

## Description
TWO net-new causes in the opensearchmemory emulator's MEMORY plane under the `osm` service token, seen replaying the direct-memory lifecycle fixture after a memory has been deleted. A fixer must close BOTH before submitting. Neither is owned by an open issue: 20261218T202702Z-osm-memory-plane-epoch-seconds-systemmetadata-timestamps-emulator.md Cause 3 covered the case where GetMemory kept answering 200 after DeleteMemory (the memory is now removed — the emulator does refuse), so what remains is the refusal's STATUS and MESSAGE, which that issue does not carry a key for; 20261217T171113Z-osm-token-refusals-diverge-getspace-not-found-and.md covers GetSpace/CreateSpace in the SPACE plane only.

Both causes share one root fault: the memory plane raises the modeled ResourceNotFoundException with its @httpError status (404), whereas the recorded awsJson1_0 traffic answers this refusal class with HTTP 400, and the refusal messages are emulator prose that drops the ids the service interpolates.

Cause 1 of 2 — GetMemory for a memoryId that no longer exists answers HTTP 404 where the recorded refusal is HTTP 400 (GetMemory, and every read-after-delete of a memory record).
AWS: Smithy: GetMemory models ResourceNotFoundException (errorKind client, httpError 404) and ValidationException (errorKind client, httpError 400); GetMemoryInput.memoryId is @required (@length 1..128). Recorded behavior: the refusal for an unknown/deleted memoryId is served over awsJson1_0 with HTTP status 400 (the error class is still carried in the body's __type); the status recorded for this refusal, not the shape's modeled @httpError, is what a client observes.
Emulator: HTTP 404.
Why: awsJson1_0 clients and proxies branch on the HTTP status class before they look at __type; a 404 where the service answers 400 sends retry, circuit-breaking and error-mapping logic down a different branch (and some HTTP middleware treats 404 as a routing failure rather than a modeled API error), so a caller polling for the deleted state mis-handles the very refusal it is waiting for.
Fix: the status-selection step for raised errors in the service's awsJson1_0 error serializer as reached from the GetMemory handler's not-found path — it must answer the status this protocol's recorded refusals use rather than reflecting the shape's modeled @httpError. This is the memory-plane instance of the same status question raised for the space plane in 20261217T171113Z-osm-token-refusals-diverge-getspace-not-found-and.md; it is not covered there.
Traces: opensearchmemory-direct-memory-lifecycle#task#9.

Cause 2 of 2 — DeleteMemory for an already-deleted memoryId answers HTTP 404 AND a message that names neither the memoryId nor the spaceId (DeleteMemory, and any repeat delete of a memory record).
AWS: Smithy: DeleteMemoryInput.spaceId (@pattern ^sp-[a-f0-9]{12}$) and memoryId are both @required; DeleteMemory models ResourceNotFoundException (httpError 404) and ValidationException (httpError 400). Recorded behavior: HTTP status 400 with message "No memory record <memoryId> in <spaceId>" — the fixed text is "No memory record " and " in ", and the two variable parts are the request's memoryId and spaceId.
Emulator: HTTP 404 with message "No memory record with the requested id exists in the space." — a different sentence that interpolates nothing.
Why: beyond the status mis-branch described in Cause 1, a client deleting records in bulk cannot tell from the refusal WHICH memoryId or space was unknown, so it cannot log or retry the specific failing record; and any client matching the service's message text sees wording AWS never emits.
Fix: the DeleteMemory handler's not-found path plus the memory-not-found refusal builder in the service's memory state module (carry the request's memoryId and spaceId into the message), together with the same error-status selection as Cause 1.
Traces: opensearchmemory-direct-memory-lifecycle#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health answered 200).

Cause 1 — fixture opensearchmemory-direct-memory-lifecycle, step task#9, operation GetMemory, verdict mismatch:
  status: expected 400, got 404
  (the body's error class matched; only the HTTP status diverges)

Cause 2 — fixture opensearchmemory-direct-memory-lifecycle, step task#10, operation DeleteMemory, verdict mismatch:
  status: expected 400, got 404
  $.message: value_mismatch
    expected: 'No memory record <memoryId> in <spaceId>' (this run: 'No memory record mem-000000000001 in sp-000000000001')
    actual:   'No memory record with the requested id exists in the space.'
  mem-000000000001 and sp-000000000001 are this run's generated ids filling the template; the requirement is the template and the interpolation of the request's memoryId and spaceId.

## Steps to Reproduce
1. CreateSpace with a memory strategy (e.g. {type: SEMANTIC, name: 'traveller-facts'}) and poll GetSpace until ACTIVE.
2. CreateMemory(spaceId, name=<the strategy>, actorId, sessionId, content=<text>) and note the memoryId.
3. DeleteMemory(spaceId, memoryId) so the record is gone.
4. GetMemory(spaceId, memoryId) — Cause 1: the refusal is served with HTTP 404 instead of the recorded HTTP 400.
5. DeleteMemory(spaceId, memoryId) again — Cause 2: HTTP 404 with 'No memory record with the requested id exists in the space.' instead of HTTP 400 with 'No memory record <memoryId> in <spaceId>'.
