Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-event-batch-get-scope-and-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-event-batch-get-scope-and-delete opensearchmemory-event-metadata-and-session-length-limits
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|BatchGetEvent|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 9e0013117787721ffb8e22e858ad1796ef691b48

# BatchGetEvent duplicate eventIds refusal uses the generic constraint sentence instead of the service's duplicate message

> _Note: this issue was identified against the code base at commit `9e0013117787721ffb8e22e858ad1796ef691b48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetEvent

## Description
One net-new cause in the opensearchmemory emulator's BatchGetEvent input validation. The refusal class and HTTP status are correct (ValidationException, HTTP 400); what diverges is the message text.

Cause 1 of 1 - BatchGetEvent eventIds duplicate detection renders the generic uniqueItems constraint sentence instead of the service's own duplicate-specific message (BatchGetEvent).
AWS: Smithy: BatchGetEvent.eventIds is @required, targets BatchGetEventIdList with @length min 1 max 10 and @uniqueItems true; BatchGetEvent models ValidationException (errorKind client, httpError 400). For a duplicate entry the recorded response is HTTP 400 with the message template "eventIds must not contain duplicates: <duplicate eventId>" - the fixed text is "eventIds must not contain duplicates: " and the only variable part is the duplicated id value, taken verbatim from the request's eventIds list. Note that this is NOT the "1 validation error detected: ..." framework the same service uses for length/enum/pattern violations: the duplicate check on this member has its own sentence (recorded behavior is the authority for that distinction; the model states only the @uniqueItems trait).
Emulator: answers HTTP 400 with "1 validation error detected: Value '<duplicate eventId>' at 'eventIds' failed to satisfy constraint: Member must have unique values" - it routes the uniqueItems violation through the generic Smithy-constraint message formatter, so both the fixed text and the shape of the sentence are wrong.
Why: a client that matches, logs or surfaces the refusal never sees AWS's duplicate sentence; code keying on the message prefix ("eventIds must not contain duplicates") to retry after de-duplicating the batch does not fire, and the message a user sees is not the one AWS produces for this condition.
Fix: BatchGetEvent's input validation - the duplicate/uniqueItems check on eventIds must emit the member-specific message rather than delegating to the shared ValidationException constraint-message formatter.
Traces: opensearchmemory-event-batch-get-scope-and-delete#task#7 (cluster also covers opensearchmemory-event-metadata-and-session-length-limits#task#7).

Related but NOT covering this cause: open issue 20261217T171113Z-opensearchmemory-validationexception-messages-render-the-offending-value-wrongly-synthesized.md covers how the VALUE clause is rendered inside the "1 validation error detected: ..." template for length/enum members. This cause is different: for the eventIds duplicate check AWS does not use that template at all.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true). Cluster verdict=mismatch, status 400 -> 400, affected_count=2; only $.message diverges (the error type and status match).

opensearchmemory-event-batch-get-scope-and-delete#task#7 (BatchGetEvent):
  expected: "eventIds must not contain duplicates: ev-000000000002"
  actual:   "1 validation error detected: Value 'ev-000000000002' at 'eventIds' failed to satisfy constraint: Member must have unique values"

The id 'ev-000000000002' is the fixture's probe input filling the template's one variable slot - the requirement is the fixed text "eventIds must not contain duplicates: " followed by the duplicated id from the request, not that specific id.

Divergence key: service=opensearchmemory|BatchGetEvent|status=400->400|keys=$.message. This cluster carries no stub_path and no owned_by, i.e. it is not covered by any open issue.

## Steps to Reproduce
1. CreateSpace and wait for the space to become ACTIVE; CreateEvent twice so two events exist in the space.
2. Call BatchGetEvent(spaceId=<the ACTIVE space>, eventIds=[<eventA>, <eventB>, <eventB>]) so one eventId appears twice (the list stays within the max length of 10).
3. The emulator answers HTTP 400 ValidationException with "1 validation error detected: Value '<eventB>' at 'eventIds' failed to satisfy constraint: Member must have unique values"; AWS answers HTTP 400 with "eventIds must not contain duplicates: <eventB>".
Replay: fixture opensearchmemory-event-batch-get-scope-and-delete, step task#7 (also opensearchmemory-event-metadata-and-session-length-limits#task#7).
