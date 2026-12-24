Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.list-events-metadata-filter-value-over-256-rejected opensearchmemory.list-events-sixteen-metadata-filters-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.list-events-metadata-filter-value-over-256-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Key: opensearchmemory.list-events-sixteen-metadata-filters-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 6ef9909a7ec3a0ab6a8d1b1f1af26ca8a63ebcd0

# A space CreateSpace just returned is never served by GetSpace: the documented poll to ACTIVE never sees any status

> _Note: this issue was identified against the code base at commit `6ef9909a7ec3a0ab6a8d1b1f1af26ca8a63ebcd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSpace

## Description
Cause 1 of 1: a space created by a minimal CreateSpace (only `name`, `tags` and a `clientToken` — no `memoryStrategies`, no `eventExpiryDays`) is never readable through GetSpace, so the create -> poll -> use flow AWS documents cannot complete and every data-plane call that needs an ACTIVE space is unreachable. Failing checks: opensearchmemory.list-events-metadata-filter-value-over-256-rejected, opensearchmemory.list-events-sixteen-metadata-filters-rejected.

AWS: Smithy/CreateSpace doc — "The operation returns before provisioning finishes, with status CREATING. Call GetSpace until the status is ACTIVE, and then use the space. If provisioning fails, the status becomes FAILED and statusReason says why." CreateSpace output `status` is required and is CREATING; `memoryStrategies` is optional ("Omit it, or send an empty list, to create a space with no memory strategies"), as are `eventExpiryDays`, `memoryExpiryDays`, `extractionModelId` and `encryptionConfiguration`. GetSpace output members `spaceId`, `arn`, `name`, `status` and `createdAt` are all required, and GetSpace must report the space from the moment CreateSpace returned its `spaceId` — ResourceNotFoundException is modeled for GetSpace only for a space that does not exist (never created, or already fully deleted). So after a 200 CreateSpace the very next GetSpace on the returned `spaceId` answers 200 with `status` CREATING, and within provisioning time `status` becomes ACTIVE.

Emulator: CreateSpace answers 200 with a well-formed `spaceId` (matching ^sp-[a-f0-9]{12}$), but GetSpace on that exact id never reports the space: for the whole 600 s poll window no GetSpace call yields a `status` at all — every poll is refused as ResourceNotFoundException (the only refusal the check's poll loop swallows; any other code is re-raised, and none was), so the check ends with "the space never reached ACTIVE; last status None". The refusal the service's shared payload produces for this class is `message` = "Space not found: <spaceId>" with `resourceId` = the requested spaceId and `resourceType` = "space" (services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/state.rs, `space_not_found`), answered with the modeled 404 rather than awsJson1_0's recorded 400 — the status/wording half of that refusal is already carried by the open issue 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md; what is filed HERE is that the refusal is produced AT ALL for a space the emulator had just created and returned.

Hypothesis (neither the model nor the recording states it; it is what the input difference suggests): the write/read pair diverges only for a CreateSpace that carries no configuration beyond `name`/`tags`/`clientToken` — the behavioral check that creates with `memoryStrategies=[{type: SEMANTIC, ...}]` and the one that creates with `eventExpiryDays=7` and no strategies both poll GetSpace to ACTIVE successfully in this same run, while the two checks that create a space with no `memoryStrategies` AND no `eventExpiryDays` never see it again. Either the record is not inserted/retained for that input, or the stored id differs from the one CreateSpace answered with.

Why: a client follows the documented sequence — CreateSpace, then GetSpace until ACTIVE — and instead gets ResourceNotFoundException forever for an id the service itself minted and returned. It cannot distinguish "my space was never created" from "the service lost it", it can never reach ACTIVE, and every subsequent CreateEvent/ListEvents/SearchEvents/CreateMemory call on that space is unreachable. Two behavioral checks are blocked before they can exercise anything else (both intended to assert ListEvents `metadataFilters` bounds: the 15-pair maximum and the 256-character value maximum), so those validation paths are untested behind this.

Fix: the CreateSpace handler's write to the space store and the GetSpace handler's lookup of it (services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/create_space.rs, src/ops/get_space.rs) together with the space record and its settle/retain pass in the service state module (src/state.rs) — the id CreateSpace answers with must be the key the record is stored under, and the record must survive to the next read for a space created with no optional configuration. This is state/handler, not the serializer.

Traces: opensearchmemory.list-events-metadata-filter-value-over-256-rejected, opensearchmemory.list-events-sixteen-metadata-filters-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), opensearchmemory 12/20 passed.

[mismatch] opensearchmemory.list-events-metadata-filter-value-over-256-rejected
  File "check_opensearchmemory_list_events_metadata_filter_value_over_256_rejected.py", line 104, in run
    _wait_active(ctx, osm, space_id)
  File "...", line 47, in _wait_active
    raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
  AssertionError: the space never reached ACTIVE; last status None

[mismatch] opensearchmemory.list-events-sixteen-metadata-filters-rejected
  Same frame, same assertion: "the space never reached ACTIVE; last status None"

Both checks had already passed the preceding assertion `re.fullmatch(r"sp-[a-f0-9]{12}", space_id)` on the CreateSpace response, so CreateSpace answered 200 with a well-formed spaceId. `status` is left at Python None only when no GetSpace poll ever returned a `status` member; the poll loop swallows ResourceNotFoundException and re-raises every other ClientError, and no other error surfaced.

Expected (AWS): GetSpace(spaceId=<the id CreateSpace returned>) -> HTTP 200, `status` = "CREATING", then "ACTIVE" once provisioning finishes.
Actual (emulator): GetSpace(spaceId=<that same id>) -> refused as ResourceNotFoundException for the entire poll window; the refusal payload for this class is `message` = "Space not found: <spaceId>", `resourceId` = <spaceId from the request>, `resourceType` = "space" (fixed text "Space not found: " plus the spaceId taken from the request).

Contrast inside the same run: opensearchmemory.space-session-events-round-trip-in-time-order creates a space with `eventExpiryDays=7` and no strategies and its GetSpace poll DOES reach ACTIVE (it proceeds to CreateEvent), and the create-memory check creates a space with a SEMANTIC strategy and also polls to ACTIVE. The spaceIds, names and timestamps in any one run are per-run values; the requirement is that GetSpace serves whatever spaceId CreateSpace returned.

## Steps to Reproduce
1. Call CreateSpace with only the minimal input: name=<a unique name matching ^[a-zA-Z][a-zA-Z0-9 _-]*$>, tags=[{key: ..., value: ...}], clientToken=<a fresh uuid>. Send no memoryStrategies, no eventExpiryDays, no memoryExpiryDays, no extractionModelId, no encryptionConfiguration.
2. Note the returned spaceId (it is well-formed, ^sp-[a-f0-9]{12}$) and status (CREATING).
3. Call GetSpace(spaceId=<that spaceId>) in a loop, as CreateSpace's own documentation instructs ("Call GetSpace until the status is ACTIVE").
4. Observed: every GetSpace is refused with ResourceNotFoundException (message "Space not found: <spaceId>") and no status is ever reported, so the space never reaches ACTIVE and no data-plane call on it can be made.
   Expected: the first GetSpace answers 200 with status CREATING, and a later one answers 200 with status ACTIVE.
5. For contrast, repeat step 1 with eventExpiryDays=7 added (or with memoryStrategies=[{type: "SEMANTIC", name: "s1"}]): GetSpace then reports CREATING and reaches ACTIVE.

## Resolution

Cause 1 of 1: DECLINED — the reported refusal is not what this emulator does, and no answer it can
give changes the two checks' outcome. The documented flow completes for a create carrying no
optional configuration at all: `CreateSpace` answers 200 `CREATING`, the very next `GetSpace` on the
returned `spaceId` answers 200 `CREATING`, and once the move the clock owes comes due it answers
`ACTIVE`, after which the space's contents plane serves `CreateEvent` and `ListEvents`. It is pinned
over a table of create shapes — none, tags, a client token, each optional member at a bound the model
declares, and the whole configuration — in
`services/service-com-amazonaws-opensearchmemory-opensearchmemory/tests/all/create_poll_use_flow.rs`
(`every_shape_of_create_is_served_by_the_read_and_then_usable`), beside the existing
`tests/all/space_not_found_refusals.rs`. The same sequence was driven from OUTSIDE the built binary,
over TLS with a SigV4-signed client, and answered 200 `CREATING` then 200 `ACTIVE` for a minimal
create. Three diagnostic builds then showed the checks' poll takes no answer from this service at
all: one in which `GetSpace` answered 200 `ACTIVE` for every `spaceId`, one in which it answered
`InternalServerException` for every one, and one in which this service claimed every request reaching
the emulator and served any unresolved operation as that permissive `GetSpace` — all three left both
checks reporting `last status None`, unchanged.

The validation paths those checks exist to exercise are now covered directly, and one real defect was
found behind them and fixed: a `metadataFilters`/`metadata` KEY outside what `MetadataKey` declares
(`@length 1..128`, `^[a-zA-Z0-9_-]+$`) was served rather than refused, because the validating walk
reports a map's own `@length` and its VALUE shape's constraints but treats a KEY as a path segment.
`ListEvents`, `CreateEvent`, `CreateMemory` and `UpdateMemory` now apply the key shape's constraints
through `crate::state::metadata_key_refusal` and state the shared map-keys clause for them.

