Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-lineage-event-read-and-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-lineage-event-read-and-delete
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|DeleteLineageEvent|2xx->2xx|$.processingStatus
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: d837a6d8f0474694de93a31601230ec4ee3e4b51

# datazone DeleteLineageEvent reports processingStatus SUCCESS instead of DELETE_PENDING

> _Note: this issue was identified against the code base at commit `d837a6d8f0474694de93a31601230ec4ee3e4b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLineageEvent

## Description
DeleteLineageEvent acknowledges the deletion request with the lineage event's *existing* processing status rather than with the status that marks the event as pending deletion. 1 net-new cause is filed here.

Cause 1 of 1 — DeleteLineageEvent returns processingStatus "SUCCESS" where AWS returns "DELETE_PENDING".
AWS: Smithy DeleteLineageEvent (DELETE /v2/domains/{domainIdentifier}/lineage/events/{identifier}, http code 200) returns output members id, domainId and processingStatus, targeting the enum LineageEventProcessingStatus. The on-disk model enumerates only REQUESTED | PROCESSING | SUCCESS | FAILED, so the delete-pending value is recorded behavior only: the recorded 200 response to the delete carries processingStatus "DELETE_PENDING", i.e. the delete is accepted and the event is queued for asynchronous removal, and the status reported is the state of the *deletion*, not the state of the earlier ingestion. (AWS enums are open, so a value outside the published list is expected on the wire.)
Emulator: answers 200 but with processingStatus "SUCCESS" — the value the event already carried from its successful ingestion — so the delete response is indistinguishable from a read of a healthy, still-present event.
Why: a client that polls on processingStatus to learn whether a lineage event is being purged sees a terminal SUCCESS and concludes the event was never scheduled for deletion (or that the delete completed with no pending work), so compliance/purge workflows report the wrong state. Combined with the event still being readable, nothing in the response tells the client a deletion is in flight.
Fix: the DeleteLineageEvent handler must set the response's processingStatus to the delete-pending state when it accepts the request, rather than echoing the stored ingestion status from lineage state.
Related: the open issue "datazone lineage events and graph queries use the wrong payload type edges and deletion semantics" (20261209T121748Z-datazone-lineage-events-and-graph-queries-use-the.md) covers GetLineageEvent's media type, the read-after-delete 404 and QueryGraph; it does NOT carry this step's replay key (its Issue-Step is task#6 and its delete cause is keyed on task#8's GetLineageEvent), so this delete-response divergence is filed separately. The open stub issue 20261207T233119Z-datazone-deletelineageevent-stub.md covers the operation's absence, not this response value.
Traces: datazone-lineage-event-read-and-delete#task#7.

## Evidence
Replay of simparity-wire-aws-v1, fixture datazone-lineage-event-read-and-delete, step task#7 (DeleteLineageEvent, expected status 200, actual status 200):
  "$.processingStatus: value_mismatch (expected 'DELETE_PENDING', got 'SUCCESS')"
Cluster affected_count 1 (datazone-lineage-event-read-and-delete#task#7). No stub_path and no owning open issue for this cluster.
Model: DeleteLineageEvent output = { id: LineageEventIdentifier, domainId: DomainId, processingStatus: LineageEventProcessingStatus }; enum values REQUESTED, PROCESSING, SUCCESS, FAILED (DELETE_PENDING is recorded-only, enum is open).

## Steps to Reproduce
1. Create a DataZone domain and POST a lineage event (PostLineageEvent) into it; it reaches processingStatus SUCCESS.
2. DELETE /v2/domains/{domainId}/lineage/events/{eventId} (DeleteLineageEvent).
3. Inspect the 200 response body: the emulator returns processingStatus "SUCCESS"; AWS returns "DELETE_PENDING".
4. Replay fixture datazone-lineage-event-read-and-delete step task#7.
