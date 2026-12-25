Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-conversation-event-lifecycle
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-conversation-event-lifecycle opensearchmemory-space-and-record-input-bounds
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|DeleteEvent|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 264aab65c582d0e3d8f420ce4cad2c075876eb5a

# DeleteEvent not-found refusal answers HTTP 404 instead of awsJson1_0's recorded 400

> _Note: this issue was identified against the code base at commit `264aab65c582d0e3d8f420ce4cad2c075876eb5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEvent

## Description
One net-new cause in the opensearchmemory emulator's DeleteEvent refusal path: deleting an event that is not present is refused with the wrong HTTP status.

Cause 1 of 1 - DeleteEvent for an event id that does not exist in the space answers HTTP 404 instead of the recorded HTTP 400 (DeleteEvent).
AWS: Smithy (services/service-com-amazonaws-opensearchmemory-opensearchmemory): DeleteEvent takes required spaceId (pattern ^sp-[a-f0-9]{12}$) and required eventId (@length 1..128) and models AccessDeniedException(403), InternalServerException(500), ResourceNotFoundException(httpError 404), ThrottlingException(429), ValidationException(400). The modeled @httpError on ResourceNotFoundException is 404, but the RECORDED wire behavior of this awsJson1_0 service is HTTP 400 with the error class carried in the body's `__type` (recorded behavior only for the status; the model states only the error shape). The recorded response body for this refusal matched the emulator's byte-for-byte in replay, so the only requirement that diverges here is the status line: HTTP 400, with `__type` naming the ResourceNotFoundException class and a message whose variable parts (spaceId, eventId) come from the request.
Emulator: answers HTTP 404 for the same request - it maps the modeled @httpError of ResourceNotFoundException straight onto the HTTP status instead of using awsJson1_0's 400.
Why: a client that treats HTTP 400 as "the service refused this request" and HTTP 404 as a routing/endpoint failure (no such API, wrong endpoint, wrong path) misclassifies a deleted-or-absent event as a broken endpoint and will not retry or branch the way it does against AWS. SDK error handling that keys the class off the body's `__type` only after accepting the status class is likewise skewed.
Fix: the service's awsJson1_0 error-response status mapping as reached through the DeleteEvent handler's not-found refusal - the status selection, not the serializer's body or the message template (the message already matches).
Traces: opensearchmemory-conversation-event-lifecycle#task#9 (cluster also covers opensearchmemory-space-and-record-input-bounds#task#11).

Note on overlap: the open issue 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md describes the SAME systemic status mapping for GetEvent, GetSpace, DeleteSpace and CreateSpace, but it carries no replay key for DeleteEvent and the replay reports this cluster as unowned, so it is filed net-new. Fixing that issue's status mapping once will very likely close this one too, but this cause must be closed on its own evidence (re-replay the step named under Traces).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, bootstrap_signal=false).

fixture opensearchmemory-conversation-event-lifecycle, step task#9, operation DeleteEvent, verdict mismatch:
  status: expected 400, got 404
  divergence_key: service=opensearchmemory|DeleteEvent|status=400->404|keys=status
  affected_count=2 (also opensearchmemory-space-and-record-input-bounds#task#11)
  owned_by: (none) - no open issue carries this replay key
  stub_path: (none) - the operation is implemented

No body key diverged: `__type`, `message` and the resource identification in the refusal body all matched the recording. The HTTP status is the whole divergence. The identifiers in that fixture (sp-000000000001, ev-000000000001) are this run's values filling the refusal's message template; the status is the requirement.

## Steps to Reproduce
1. CreateSpace and poll GetSpace until the space is ACTIVE.
2. CreateEvent in that space and note the returned eventId.
3. DeleteEvent(spaceId, eventId) - this succeeds.
4. DeleteEvent(spaceId, eventId) again for the same (now absent) eventId, or DeleteEvent with an eventId that was never created in that space.

Expected (recorded AWS): HTTP 400 with the ResourceNotFoundException class in the body's `__type`.
Actual (emulator): HTTP 400 is replaced by HTTP 404; the body is correct.
