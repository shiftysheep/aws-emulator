Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-direct-memory-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-direct-memory-lifecycle
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: osm|GetMemory|2xx->2xx|$.memory.systemMetadata.createdAt
Issue-Key: osm|GetMemory|2xx->2xx|$.memory.systemMetadata.updatedAt
Issue-Key: osm|CreateMemory|4xx->4xx|$.message
Issue-Key: osm|GetMemory|4xx->2xx|$
Issue-Key: osm|GetMemory|4xx->2xx|$.__type
Issue-Key: osm|GetMemory|4xx->2xx|$.message
Issue-Key: osm|GetMemory|4xx->2xx|$.resourceId
Issue-Key: osm|GetMemory|4xx->2xx|$.resourceType
Issue-Key: osm|GetMemory|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 712a63f19718ce40c6bdfb2aedfa44fa6c14a40b

# osm memory plane: epoch-seconds systemMetadata timestamps, emulator-authored CreateMemory strategy refusal, and a deleted memory still readable

> _Note: this issue was identified against the code base at commit `712a63f19718ce40c6bdfb2aedfa44fa6c14a40b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMemory, CreateMemory, DeleteMemory

## Description
Three net-new causes in the opensearchmemory emulator's MEMORY plane (service token `osm`), all seen replaying the direct-memory lifecycle fixture. A fixer must close ALL THREE before submitting. None is owned by an open issue: the open wire issue 20261217T171113Z-opensearchmemory-eventtimestamp-is-serialized-as-an-epoch-seconds-number.md covers the EVENT plane's eventTimestamp member only, and the open behavioral issue 20261218T190332Z-opensearchmemory-2-net-new-causes-the-memory-plane.md carries no wire replay key for any of these steps (its Cause 1 is the GetMemory not-found MESSAGE, not the read-after-delete behaviour below, and its Cause 2 is the DeleteMemory stub as a behavioral check).

Cause 1 of 3 — GetMemory serializes $.memory.systemMetadata.createdAt and .updatedAt as epoch-seconds JSON numbers instead of the modeled date-time strings (GetMemory, and every projection that returns the SystemMetadata block).
AWS: Smithy: GetMemory output member `memory` targets Memory; Memory.systemMetadata is @required and targets SystemMetadata, whose `createdAt` and `updatedAt` members target Timestamp and each carry @timestampFormat("date-time"). The service protocol is awsJson1_0, whose default timestamp encoding is epoch-seconds, so the explicit @timestampFormat("date-time") on these two members is precisely the instruction to emit an RFC-3339 date-time STRING. The SystemMetadata doc states "ListMemories and GetMemory always return createdAt and updatedAt", and Memory.systemMetadata's doc states "updatedAt equals createdAt for a memory that has never been updated" — so both members are always present on this read and both must be strings. The instant itself is a per-run clock value and is NOT the requirement; the JSON type is.
Emulator: both members come back as bare JSON numbers with a fractional part (the replay saw 1797624992.155 for both where a date-time string was required).
Why: a client decoding the response against the published model expects a quoted RFC-3339 string for these two members. An SDK or hand-written client that parses them as the modeled timestamp format fails outright, or silently records a wrong instant, and any value round-tripped back into a time filter/sort over system_metadata.created_at is the wrong wire shape.
Fix: the service's awsJson1_0 response serializer for timestamp members — it must honour the @timestampFormat("date-time") carried by the SystemMetadata.createdAt/updatedAt members rather than falling back to the protocol's epoch-seconds default. The handler and the state projection are not at fault: they already build DateTime values.
Traces: opensearchmemory-direct-memory-lifecycle#task#4. Source of the projection: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/state/memories.rs:100-107 (StoredMemory::system_metadata) via memory_view at :184-195.

Cause 2 of 3 — CreateMemory's refusal for a strategy name the space does not declare carries emulator-authored prose instead of the service's sentence (CreateMemory, and any pre-formed memory submitted to an undeclared strategy).
AWS: Smithy: CreateMemory models ValidationException (errorKind client, httpError 400); CreateMemoryInput.name's doc states "The space must already declare the strategy, and the memory's type comes from that strategy". Recorded behavior: the refusal is a 400 ValidationException whose message is "name '<name>' does not match any strategy declared on space <spaceId>; declare the strategy before submitting a pre-formed memory to it". The fixed text is "name '", "' does not match any strategy declared on space " and "; declare the strategy before submitting a pre-formed memory to it"; the only variable parts are the request's `name` member value (single-quoted) and the request's `spaceId`.
Emulator: the status (400) and error class (ValidationException) are right, but the message is "Space <spaceId> doesn't declare a memory strategy named <name>." — a different sentence with the same two values in the opposite order and no instruction clause.
Why: a client that classifies or surfaces this refusal by its message text sees wording AWS never emits; the sentence also drops the remediation AWS states (declare the strategy first), so a caller cannot act on the refusal from the message alone.
Fix: the shared undeclared-strategy refusal builder in the service's state module, as lifted by the CreateMemory handler's strategy lookup — not the lookup itself, which already picks the right error class.
Traces: opensearchmemory-direct-memory-lifecycle#task#6. Source of the diverging text: src/state/memories.rs:292-298 (undeclared_strategy), raised from src/ops/create_memory.rs:299-307.

Cause 3 of 3 — a deleted memory stays readable: GetMemory keeps answering 200 with the full memory where AWS answers ResourceNotFoundException, because the memory plane has no delete path at all (GetMemory after DeleteMemory).
AWS: Smithy: DeleteMemory takes spaceId/memoryId (both required) plus the optional actorId/strategyName scope and returns the deleted memoryId; GetMemory models ResourceNotFoundException (errorKind client, httpError 404) and CreateMemoryDetail.memoryId's doc states that until a memory is readable "GetMemory, UpdateMemory, and DeleteMemory return ResourceNotFoundException for it". Recorded behavior: after the owner's DeleteMemory, GetMemory for that memoryId is refused ResourceNotFoundException with __type com.amazonaws.services.opensearchmemory.exceptions#ResourceNotFoundException, message "No memory with the requested id exists in the space." (the whole string is fixed text — no spaceId/memoryId/actorId is interpolated), resourceId = the requested memoryId and resourceType "Memory", and the refusal is durable (the fixture polls for it).
Emulator: GetMemory answers 200 with the memory body — memoryId, memoryType, strategyName, content, systemMetadata and metadata — for 60 consecutive poll attempts after the delete, and never emits a ResourceNotFoundException at all. The reason is that services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/delete_memory.rs:183 is still the generated scaffold returning crate::scaffolded::Scaffolded::not_implemented("DeleteMemory"), so nothing is ever removed from the space's memory map.
Why: a client that deletes a memory and then reads it back is told the memory still exists and is handed its content, so deletion is unobservable; any erasure or retention flow built on DeleteMemory silently does nothing, and a read-after-delete loop never terminates.
Fix: implement the DeleteMemory handler against the space's memory store (the same scope filter GetMemory applies, then removal from Space::memories), return the deleted memoryId and drop the SCAFFOLDED marker, so the subsequent GetMemory resolves to the shared memory-not-found refusal. Note the message that refusal must carry is itself the subject of open issue 20261218T190332Z-opensearchmemory-2-net-new-causes-the-memory-plane.md Cause 1; this cause is the missing 404 itself, not its wording.
Traces: opensearchmemory-direct-memory-lifecycle#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health answered 200).

Cause 1 — fixture opensearchmemory-direct-memory-lifecycle, step task#4, operation GetMemory, verdict mismatch, status 200 -> 200:
  $.memory.systemMetadata.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797624992.155)
  $.memory.systemMetadata.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797624992.155)
  Required wire type: a quoted RFC-3339 date-time string per @timestampFormat("date-time") on SystemMetadata.createdAt/updatedAt. Actual wire type: JSON number (epoch seconds, fractional). The literal 1797624992.155 is this run's clock and is NOT part of the requirement.

Cause 2 — fixture opensearchmemory-direct-memory-lifecycle, step task#6, operation CreateMemory, verdict mismatch, status 400 -> 400:
  $.message: value_mismatch
    expected: "name 'undeclared-notes' does not match any strategy declared on space sp-000000000001; declare the strategy before submitting a pre-formed memory to it"
    actual:   "Space sp-000000000001 doesn't declare a memory strategy named undeclared-notes."
  'undeclared-notes' is the request's `name` member and sp-000000000001 the request's spaceId — both are values, not fixed text; everything else in the expected string is fixed.

Cause 3 — fixture opensearchmemory-direct-memory-lifecycle, step task#9, operation GetMemory, verdict mismatch, status 400 -> 200:
  $.__type: missing (expected 'com.amazonaws.services.opensearchmemory.exceptions#ResourceNotFoundException', got None)
  $.message: missing (expected 'No memory with the requested id exists in the space.', got None)
  $.resourceId: missing (expected 'mem-000000000001', got None)
  $.resourceType: missing (expected 'Memory', got None)
  $: poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s); the emulator kept answering the memory body {'memory': {'memoryId': ..., 'memoryType': 'SEMANTIC', 'strategyName': 'traveller-facts', 'content': ..., 'systemMetadata': {...}, 'metadata': {...}}}
  mem-000000000001 is the memoryId this run created and is the request's value echoed into resourceId, not fixed text.
  Code: src/ops/delete_memory.rs:183 returns Scaffolded::not_implemented("DeleteMemory"), so the memory is never removed.

## Steps to Reproduce
1. CreateSpace with a memoryStrategies entry (e.g. {type: SEMANTIC, name: 'traveller-facts'}) and poll GetSpace until status is ACTIVE.
2. CreateMemory(spaceId, name='traveller-facts', actorId=<actor>, sessionId=<session>, content=<text>, metadata={...}).
3. GetMemory(spaceId, memoryId) — Cause 1: $.memory.systemMetadata.createdAt and .updatedAt come back as JSON numbers such as 1797624992.155 instead of quoted RFC-3339 date-time strings.
4. CreateMemory(spaceId, name='undeclared-notes', ...) naming a strategy the space does not declare — Cause 2: the 400 ValidationException message is "Space <spaceId> doesn't declare a memory strategy named <name>." instead of "name '<name>' does not match any strategy declared on space <spaceId>; declare the strategy before submitting a pre-formed memory to it".
5. DeleteMemory(spaceId, memoryId) for the memory from step 2, then GetMemory(spaceId, memoryId) repeatedly — Cause 3: every call keeps answering 200 with the full memory instead of ResourceNotFoundException ('No memory with the requested id exists in the space.', resourceId=<memoryId>, resourceType='Memory'); DeleteMemory itself is answered by the scaffold's NotImplemented, so nothing is deleted.
