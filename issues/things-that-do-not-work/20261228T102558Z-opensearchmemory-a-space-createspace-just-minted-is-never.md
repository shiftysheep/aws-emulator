Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.list-events-metadata-filter-value-over-256-rejected opensearchmemory.list-events-sixteen-metadata-filters-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.list-events-metadata-filter-value-over-256-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Key: opensearchmemory.list-events-sixteen-metadata-filters-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: def61fb5080a8d85df7bed64fb27e3b8d11882a0

# opensearchmemory: a space CreateSpace just minted is never resolvable by GetSpace, so CREATING -> ACTIVE is never observable

> _Note: this issue was identified against the code base at commit `def61fb5080a8d85df7bed64fb27e3b8d11882a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSpace

## Description
Cause 1 of 1: a space created by CreateSpace never becomes observable through GetSpace — every GetSpace on the spaceId CreateSpace just returned answers ResourceNotFoundException for the whole polling window, so the space never reports CREATING, never reports ACTIVE, and every ACTIVE-gated data-plane flow behind it is unreachable. Failing checks: opensearchmemory.list-events-metadata-filter-value-over-256-rejected, opensearchmemory.list-events-sixteen-metadata-filters-rejected.

AWS: Smithy (services/service-com-amazonaws-opensearchmemory-opensearchmemory/smithy-model/com-amazonaws-opensearchmemory-opensearchmemory.json) — CreateSpace returns CreateSpaceResponse whose required `status` member is documented as "The status of the space: CREATING", and the operation doc states "The operation returns before provisioning finishes, with status CREATING. Call GetSpace until the status is ACTIVE, and then use the space. If provisioning fails, the status becomes FAILED and statusReason says why." GetSpace is documented as "Returns a space's configuration and status", with required `status` (SpaceStatus, one of ACTIVE | CREATING | DELETED | DELETING | FAILED | UPDATING) and `spaceId` (pattern ^sp-[a-f0-9]{12}$). GetSpace models ResourceNotFoundException (HTTP 404) only for "The specified resource doesn't exist". So after a successful CreateSpace, AWS answers GetSpace on that spaceId with a 200 carrying CREATING, and then ACTIVE once provisioning completes; a short not-found window right after the create is tolerated by the caller, but a permanent one is not.

Emulator: CreateSpace succeeds — it returns a spaceId that matches ^sp-[a-f0-9]{12}$, so the check's id assertion passes — but every subsequent GetSpace with that exact spaceId is refused. The only refusal the check's poll loop swallows is code ResourceNotFoundException, and the loop ran to its deadline with `status` still never assigned, so the emulator answered HTTP 404 ResourceNotFoundException (message template "Space not found: <spaceId>", resourceId = the spaceId from the request, resourceType = "space" — see crate::state::space_not_found) on every poll and never once answered a 200 with a status member. The replay therefore ends in `AssertionError: the space never reached ACTIVE; last status None` — not "last status 'CREATING'", which is what a merely slow transition would produce.

Hypothesis (not stated by the model or by the recording): the space record CreateSpace inserts is not the record GetSpace looks up at the instant the poll runs — either the store the two operations reach is not the same shared store for these requests, or the record is purged out from under the create. The settle path reads correctly on its face (crate::state::TRANSITION_SPAN is 3 s and PendingSpaceChange targets SpaceStatus::Active, and crate::state::ComAmazonawsOpensearchmemoryOpensearchmemoryState::settle_due only drops a record whose pending target is Deleted), so the divergence is in how the created record is reached, not in the CREATING -> ACTIVE arithmetic. The filed requirement is the observed behavior, not this hypothesis.

Why: a client follows exactly the sequence CreateSpace's own documentation prescribes — create, then poll GetSpace until ACTIVE — and is told the space it was just handed an id for does not exist. The id is valid and well-formed, so the client cannot distinguish "wrong id" from "not provisioned yet"; retrying is pointless because the 404 never clears, and the ACTIVE precondition every event and memory operation of this service carries (Space::accepts_events requires SpaceStatus::Active) can never be satisfied. Every waiter, every CloudFormation-style provisioning loop and every SDK poller built on this service hangs until its own timeout and then reports the resource as missing.

Fix: the lookup/storage seam shared by CreateSpace and GetSpace — the create must leave a record that the read path resolves on the very next request, and GetSpace must answer the stored record (status CREATING, then ACTIVE after the transition span) instead of the space_not_found refusal for an id this store minted.

Traces: opensearchmemory.list-events-metadata-filter-value-over-256-rejected and opensearchmemory.list-events-sixteen-metadata-filters-rejected, both of which fail in their shared `_wait_active` helper immediately after a CreateSpace whose returned spaceId they have already validated. Relevant handlers: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/create_space.rs lines 194-326 and .../src/ops/get_space.rs lines 169-196, with the status machinery in .../src/state.rs lines 74 (TRANSITION_SPAN), 334-353 (Space::settle), 490-502 (settle_due) and 604-610 (space_not_found).

## Evidence
Expected (AWS): after a successful CreateSpace that returns spaceId sp-<12 hex>, GetSpace(spaceId=<that id>) answers HTTP 200 with required members spaceId, arn, name, createdAt and status, where status is CREATING and then becomes ACTIVE once provisioning finishes.

Actual (emulator): every GetSpace(spaceId=<the id CreateSpace just returned>) answers HTTP 404 ResourceNotFoundException. Fixed text of the message: "Space not found: "; variable part: the spaceId taken from the request. The refusal also carries resourceId = that spaceId and resourceType = "space". No 200 with any status value was ever observed, for the entire polling window of the check.

Replay output, both checks, identical:
  File "check_opensearchmemory_list_events_metadata_filter_value_over_256_rejected.py", line 104, in run
    _wait_active(ctx, osm, space_id)
  File "...", line 47, in _wait_active
    raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
  AssertionError: the space never reached ACTIVE; last status None

`last status None` is the discriminating detail: the poll assigns `status` from GetSpace's `status` member on any 2xx and swallows only code ResourceNotFoundException, so None means no GetSpace in the window returned a body at all. A space stuck mid-transition would have reported `last status 'CREATING'`.

## Steps to Reproduce
1. CreateSpace(name=<a name matching ^[a-zA-Z][a-zA-Z0-9 _-]*$>, tags=[{key: "sim2real", value: <any>}], clientToken=<fresh uuid4>).
2. Note the returned spaceId; it matches ^sp-[a-f0-9]{12}$ and the response reports status CREATING.
3. Call GetSpace(spaceId=<that spaceId>) repeatedly, a couple of seconds apart.
4. Observe every call answering HTTP 404 ResourceNotFoundException "Space not found: <spaceId>" instead of a 200 reporting CREATING and then ACTIVE. The 404 never clears, so no ACTIVE-gated call (CreateEvent, ListEvents) on the space is ever reachable.

Equivalently, replay either grounded check: opensearchmemory.list-events-metadata-filter-value-over-256-rejected or opensearchmemory.list-events-sixteen-metadata-filters-rejected.
