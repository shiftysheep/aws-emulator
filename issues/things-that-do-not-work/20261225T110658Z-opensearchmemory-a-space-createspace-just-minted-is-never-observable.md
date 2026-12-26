Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.list-events-metadata-filter-value-over-256-rejected opensearchmemory.list-events-sixteen-metadata-filters-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.list-events-metadata-filter-value-over-256-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Key: opensearchmemory.list-events-sixteen-metadata-filters-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: ad5a95d87f08d80ac9171f4e8d81f5a39b2f8f7e

# A space CreateSpace just minted is never observable through GetSpace: the poll to ACTIVE only ever sees ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `ad5a95d87f08d80ac9171f4e8d81f5a39b2f8f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSpace

## Description
Cause 1 of 1 — a space accepted by CreateSpace never becomes readable (let alone ACTIVE) through GetSpace, so every check that follows the documented create-then-poll flow stalls out. Failing checks: opensearchmemory.list-events-metadata-filter-value-over-256-rejected, opensearchmemory.list-events-sixteen-metadata-filters-rejected.

AWS: Smithy/model — CreateSpace returns `spaceId` (@required, pattern ^sp-[a-f0-9]{12}$), `arn`, `name`, `status` (SpaceStatus) and `createdAt`; its own documentation states "The operation returns before provisioning finishes, with status CREATING. Call GetSpace until the status is ACTIVE, and then use the space. If provisioning fails, the status becomes FAILED and statusReason says why." GetSpace is @readonly, takes that same `spaceId`, and returns `status` (@required, one of CREATING|ACTIVE|UPDATING|DELETING|DELETED|FAILED). GetSpace models ResourceNotFoundException (HTTP 404, "The specified resource doesn't exist. Check the IDs in the request."); the SpaceStatus model says DELETED is "Not returned: after a space is deleted, GetSpace returns ResourceNotFoundException" — i.e. 404 is correct ONLY for a space that was never created or has finished deleting. A space whose id CreateSpace just returned must therefore be reported by GetSpace, first as CREATING and then, once provisioning settles, as ACTIVE.

Emulator: CreateSpace succeeds and returns a well-formed spaceId (the checks' `^sp-[a-f0-9]{12}$` assertion passes on it). Immediately afterwards GetSpace on exactly that spaceId answers the client error code `ResourceNotFoundException`, and keeps answering it for the whole polling window — the poll helper only records a status on a successful GetSpace and only swallows the code `ResourceNotFoundException`, so its terminal `AssertionError: the space never reached ACTIVE; last status None` means no GetSpace call in the window ever returned a body at all. Expected over that window: GetSpace returns 200 with status `CREATING` and then `ACTIVE`. Actual: HTTP 404 / `ResourceNotFoundException` for the id CreateSpace minted. In the 404 message, the fixed text is the error class's sentence and the only variable part is the resource id/type taken from the request — but the refusal itself is wrong here, not its wording.

Why: the create-then-poll sequence AWS documents for this service is unusable. Any client (and every SDK waiter or script written against the published guidance) that calls CreateSpace and then polls GetSpace until ACTIVE loops until its own timeout and then fails, because the resource it was just handed an id and ARN for reads as nonexistent. Nothing downstream of a space — CreateEvent, ListEvents, SearchEvents, memories — can be reached by a client that honours the documented readiness gate.

Fix: belongs in the GetSpace handler's lookup against the space store and in the store's settle/retention path that CreateSpace primes (services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/get_space.rs, .../src/ops/create_space.rs, .../src/state.rs — the record CreateSpace inserts under the minted spaceId, the CREATING->ACTIVE pending transition it schedules, and the retain/settle pass GetSpace runs before reading). A space inserted by CreateSpace must be found by GetSpace under the id that was returned, must report CREATING before the transition comes due and ACTIVE after it, and must only be purged by the DELETING->gone path.

Note for the fixer: both grounded checks abort at this poll, so the assertions after it were never exercised and are NOT covered by any evidence here. Re-replaying the two check ids will continue past the poll into them, and they must also hold: ListEvents `metadataFilters` is a MetadataMap with modelled @length max 15 and values of MetadataValue (@length 0..256, pattern ^[a-zA-Z0-9\s._:\/=+@-]*$), so a 16th pair must be refused with ValidationException and the modelled length message, and a 257-character value must be refused with ValidationException and the modelled map-value constraint message.

Traces: opensearchmemory.list-events-metadata-filter-value-over-256-rejected, opensearchmemory.list-events-sixteen-metadata-filters-rejected (both [mismatch], both failing at the GetSpace poll helper, both reporting last status None).

## Evidence
Check opensearchmemory.list-events-sixteen-metadata-filters-rejected and opensearchmemory.list-events-metadata-filter-value-over-256-rejected, identical failure:

  File "check_opensearchmemory_list_events_*.py", line 104, in run
    _wait_active(ctx, osm, space_id)
  File "check_opensearchmemory_list_events_*.py", line 47, in _wait_active
    raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
  AssertionError: the space never reached ACTIVE; last status None

Sequence actually exercised:
  1. CreateSpace(name=<unique>, tags=[...], clientToken=<uuid>) -> 200, spaceId matching ^sp-[a-f0-9]{12}$ (the check's regex assertion on it passes).
  2. GetSpace(spaceId=<that id>), repeated across the polling window.

Expected (AWS): step 2 returns 200 with status "CREATING", then status "ACTIVE" once provisioning settles — CreateSpace's documentation: "Call GetSpace until the status is ACTIVE".
Actual (emulator): step 2 returns HTTP 404 with Error.Code "ResourceNotFoundException" on every poll. The helper records a status only on success and re-raises any code other than ResourceNotFoundException, so `last status None` proves no poll ever got a body and every poll was that 404.

Per the model, 404/ResourceNotFoundException is reserved for an id that does not exist or a space whose deletion has completed (SpaceStatus.DELETED: "Not returned: after a space is deleted, GetSpace returns ResourceNotFoundException"); it is never correct for the id CreateSpace has just returned.

## Steps to Reproduce
1. Boot the emulator and point an opensearchmemory client at it.
2. Call CreateSpace with a unique `name`, a `tags` entry and a fresh `clientToken`; note the returned `spaceId` (it matches ^sp-[a-f0-9]{12}$) and `status`.
3. Immediately call GetSpace with that `spaceId`, and keep polling it every 2 s.
4. Observe every call returns HTTP 404 / ResourceNotFoundException instead of 200 with status CREATING and then ACTIVE; the space never becomes readable.
5. Equivalently, replay opensearchmemory.list-events-sixteen-metadata-filters-rejected or opensearchmemory.list-events-metadata-filter-value-over-256-rejected — both abort in `_wait_active` with "the space never reached ACTIVE; last status None".
