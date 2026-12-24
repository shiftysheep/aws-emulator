Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-conversation-event-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-conversation-event-lifecycle opensearchmemory-event-batch-get-scope-and-delete opensearchmemory-space-and-record-input-bounds opensearchmemory-create-space-extract-every-n-messages-bounds opensearchmemory-list-tags-resource-arn-length-bounds opensearchmemory-space-lifecycle opensearchmemory-untag-resource-tag-key-count-limit opensearchmemory-untag-tag-key-length-bounds
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|GetEvent|4xx->2xx|$.__type
Issue-Key: opensearchmemory|GetEvent|4xx->2xx|$.message
Issue-Key: opensearchmemory|GetEvent|4xx->2xx|$.resourceId
Issue-Key: opensearchmemory|GetEvent|4xx->2xx|$.resourceType
Issue-Key: opensearchmemory|GetEvent|4xx->2xx|status
Issue-Key: opensearchmemory|GetEvent|4xx->4xx|$.message
Issue-Key: opensearchmemory|GetEvent|4xx->4xx|$.resourceType
Issue-Key: opensearchmemory|GetEvent|4xx->4xx|status
Issue-Key: opensearchmemory|GetSpace|4xx->4xx|status
Issue-Key: opensearchmemory|GetSpace|4xx->4xx|$.message
Issue-Key: opensearchmemory|CreateSpace|4xx->4xx|$.message
Issue-Key: opensearchmemory|CreateSpace|4xx->4xx|status
Issue-Key: opensearchmemory|DeleteSpace|4xx->4xx|$.message
Issue-Key: opensearchmemory|DeleteSpace|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97

# Not-found and conflict refusals answer the modeled httpError status and emulator-authored messages instead of awsJson1_0's recorded 400, and a deleted event stays readable

> _Note: this issue was identified against the code base at commit `27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEvent, GetSpace, DeleteSpace, CreateSpace

## Description
Six net-new causes in the opensearchmemory emulator's refusal path: a deleted event is still served 200, and every absent-resource / name-conflict refusal carries the wrong HTTP status and an emulator-authored message. A fixer must close ALL SIX before submitting. Note: the open issue 20261216T225953Z-opensearchmemory-4-net-new-causes-clienttoken-conflict-and.md describes the space-not-found wording from the BEHAVIORAL suite; it carries no wire replay key for any step below, so it does not cover these and these are filed net-new. Closing them together is welcome, but the wire causes below must each be closed on their own evidence.

Cause 1 of 6 - DeleteEvent does not remove the event: a subsequent GetEvent answers 200 with the event body instead of refusing it (GetEvent).
AWS: Smithy: DeleteEvent returns the deleted eventId and models ResourceNotFoundException; GetEvent models ResourceNotFoundException. Recorded behavior: after DeleteEvent succeeds, GetEvent for that eventId is REFUSED - HTTP 400 with body `__type` = "com.amazonaws.services.opensearchmemory.exceptions#ResourceNotFoundException", `message` = "Event not found: spaceId=<spaceId>, eventId=<eventId>", `resourceId` = <the requested eventId>, `resourceType` = "Event". Fixed text: "Event not found: spaceId=", ", eventId="; variable parts: the spaceId and eventId taken from the request. resourceType is the fixed, capitalised type name "Event".
Emulator: answers HTTP 200 with the event still present - `__type`, `message`, `resourceId` and `resourceType` are all absent because no error is produced at all. The delete is not reflected in state (or the read path does not consult the deletion).
Why: a client that deletes an event and then verifies it is gone - or that relies on deletion for retention/erasure - sees the event survive. Any read-after-delete contract, and any erasure guarantee built on DeleteEvent, is silently broken.
Fix: the DeleteEvent handler's mutation of the event store (or the GetEvent handler's lookup, whichever fails to observe the tombstone) in the service's state module - not the serializer.
Traces: opensearchmemory-conversation-event-lifecycle#task#8 (cluster also covers opensearchmemory-event-batch-get-scope-and-delete#task#10).

Cause 2 of 6 - GetEvent for an event that never existed: wrong status, emulator-authored message, lowercased resourceType (GetEvent).
AWS: as Cause 1 - HTTP 400, ResourceNotFoundException, `message` = "Event not found: spaceId=<spaceId>, eventId=<eventId>", `resourceType` = "Event".
Emulator: HTTP 404 with `message` = "Event <eventId> doesn't exist in space <spaceId>." and `resourceType` = "event". Three divergences in one response: the status (404 instead of the recorded 400), the message template (emulator-authored wording that does not even contain the substring "not found"), and the resourceType casing ("event" instead of "Event").
Why: a client branching on HTTP status cannot distinguish this refusal class the way the recorded service presents it, one matching the documented message text never matches, and one keying off resourceType gets a token that differs from AWS's by case.
Fix: the GetEvent not-found refusal payload and the service's awsJson1_0 error-status mapping (see Cause 6).
Traces: opensearchmemory-conversation-event-lifecycle#task#6.

Cause 3 of 6 - GetSpace on an absent space answers 404 instead of 400 (GetSpace, teardown path where only the status is asserted).
AWS: Smithy: GetSpace models ResourceNotFoundException; recorded behavior for this service's refusals over awsJson1_0 is HTTP 400 with the error class in the body's `__type`.
Emulator: HTTP 404.
Why: a teardown or existence probe that treats 400 as "refused by the service" and 404 as a routing/endpoint failure misreads an absent space as a broken endpoint.
Fix: the service's awsJson1_0 error-status mapping (Cause 6).
Traces: opensearchmemory-conversation-event-lifecycle#teardown#11 (cluster also covers opensearchmemory-event-batch-get-scope-and-delete#teardown#12, opensearchmemory-space-and-record-input-bounds#teardown#13).

Cause 4 of 6 - GetSpace on an absent space: wrong status AND emulator-authored message (GetSpace).
AWS: HTTP 400, ResourceNotFoundException, `message` = "Space not found: <spaceId>" - fixed text "Space not found: " followed by the spaceId taken from the request.
Emulator: HTTP 404 with `message` = "Space <spaceId> doesn't exist."
Why: a client that classifies the refusal by message text (the phrase "not found" never appears in the emulator's text) or by status gets neither.
Fix: the shared space-not-found refusal payload in the service's state module as lifted by the GetSpace handler, plus the status mapping of Cause 6.
Traces: opensearchmemory-create-space-extract-every-n-messages-bounds#teardown#6 (cluster also covers opensearchmemory-list-tags-resource-arn-length-bounds#teardown#8, opensearchmemory-space-lifecycle#task#5, opensearchmemory-untag-resource-tag-key-count-limit#task#8, opensearchmemory-untag-tag-key-length-bounds#teardown#9).

Cause 5 of 6 - DeleteSpace on an already-deleted space: wrong status AND emulator-authored message (DeleteSpace).
AWS: Smithy: DeleteSpace is @idempotent and models ResourceNotFoundException. Recorded behavior: HTTP 400, ResourceNotFoundException, `message` = "Space not found: <spaceId>" - the same template as Cause 4.
Emulator: HTTP 404 with `message` = "Space <spaceId> doesn't exist."
Why: the delete-then-confirm flow a client runs cannot tell this refusal from a transport-level 404, and the message is text the service never emits.
Fix: as Cause 4, reached through the DeleteSpace handler.
Traces: opensearchmemory-space-lifecycle#task#6.

Cause 6 of 6 - CreateSpace with a name already in use: 409 instead of the recorded 400, and the conflict message is reworded (CreateSpace).
AWS: Smithy: CreateSpace models ConflictException; ConflictException's doc names "a space with the same name already exists" as one of its conditions. Recorded behavior: HTTP 400 with `__type` naming ConflictException and `message` = "A Space named '<name>' already exists in this account" - fixed text "A Space named '", "' already exists in this account", with the space name taken from the request, quoted, and the type token capitalised as "Space". There is no trailing " in this Region." clause and no final period.
Emulator: HTTP 409 with `message` = "A space named <name> already exists in this account in this Region." - lowercased type token, name not quoted, an extra region clause and a trailing period.
Why: a client retrying on 409 but not on 400 (or vice versa) takes the wrong branch, and the surfaced text differs from AWS's. Together with Causes 2-5 this is one systemic defect: the emulator maps every modeled client error to the shape's @httpError code (404 for ResourceNotFoundException, 409 for ConflictException), whereas the recorded awsJson1_0 service answers HTTP 400 for all of them and carries the class in the body's `__type`. Fixing the status mapping once closes the status half of Causes 2, 3, 4, 5 and 6; each message template still has to be corrected in its own refusal payload.
Fix: the service's awsJson1_0 error response mapping (status selection) plus the CreateSpace name-conflict refusal payload.
Traces: opensearchmemory-space-lifecycle#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true).

Cause 1 - fixture opensearchmemory-conversation-event-lifecycle, step task#8, GetEvent, verdict mismatch, expected 400 got 200:
  status: expected 400, got 200
  $.__type: missing (expected 'com.amazonaws.services.opensearchmemory.exceptions#ResourceNotFoundException', got None)
  $.message: missing (expected 'Event not found: spaceId=sp-000000000001, eventId=ev-000000000001', got None)
  $.resourceId: missing (expected 'ev-000000000001', got None)
  $.resourceType: missing (expected 'Event', got None)
  affected_count=2 (also opensearchmemory-event-batch-get-scope-and-delete#task#10)

Cause 2 - fixture opensearchmemory-conversation-event-lifecycle, step task#6, GetEvent, expected 400 got 404:
  status: expected 400, got 404
  $.message: expected 'Event not found: spaceId=sp-000000000001, eventId=ev-000000000001', got "Event ev-000000000001 doesn't exist in space sp-000000000001."
  $.resourceType: expected 'Event', got 'event'

Cause 3 - fixture opensearchmemory-conversation-event-lifecycle, step teardown#11, GetSpace: status: expected 400, got 404 (affected_count=3)

Cause 4 - fixture opensearchmemory-create-space-extract-every-n-messages-bounds, step teardown#6, GetSpace, expected 400 got 404:
  $.message: expected 'Space not found: sp-000000000001', got "Space sp-000000000001 doesn't exist."  (affected_count=5)

Cause 5 - fixture opensearchmemory-space-lifecycle, step task#6, DeleteSpace, expected 400 got 404:
  $.message: expected 'Space not found: sp-000000000001', got "Space sp-000000000001 doesn't exist."

Cause 6 - fixture opensearchmemory-space-lifecycle, step task#3, CreateSpace, expected 400 got 409:
  $.message: expected "A Space named 'sim2real-probe-osm-059717c1' already exists in this account", got 'A space named sim2real-probe-osm-059717c1 already exists in this account in this Region.'

The identifiers sp-000000000001, ev-000000000001 and sim2real-probe-osm-059717c1 are this run's values filling the message templates; the templates' fixed text and the HTTP status are the requirement.

## Steps to Reproduce
Cause 1: CreateSpace, poll GetSpace until ACTIVE, CreateEvent in it, then DeleteEvent(spaceId, eventId). Call GetEvent(spaceId, eventId): the emulator answers HTTP 200 with the event body; the recorded service answers HTTP 400 ResourceNotFoundException with message "Event not found: spaceId=<spaceId>, eventId=<eventId>", resourceId=<eventId>, resourceType="Event".

Cause 2: In an ACTIVE space, call GetEvent(spaceId, eventId=<an id that was never created>). The emulator answers 404 with "Event <eventId> doesn't exist in space <spaceId>." and resourceType "event" instead of 400 / "Event not found: spaceId=<spaceId>, eventId=<eventId>" / "Event".

Causes 3 and 4: Call GetSpace(spaceId=<an id of a deleted or never-created space>). The emulator answers HTTP 404 with "Space <spaceId> doesn't exist." instead of HTTP 400 with "Space not found: <spaceId>".

Cause 5: CreateSpace, wait for ACTIVE, DeleteSpace, then DeleteSpace again for the same id. The emulator answers HTTP 404 with "Space <spaceId> doesn't exist." instead of HTTP 400 with "Space not found: <spaceId>".

Cause 6: CreateSpace(name=N) and wait for ACTIVE, then CreateSpace(name=N) again with a fresh clientToken. The emulator answers HTTP 409 with 'A space named N already exists in this account in this Region.' instead of HTTP 400 with "A Space named 'N' already exists in this account".
