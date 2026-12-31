Issue-Source: trace-sweep-divergence
Issue-Trace: internetmonitor-internet-event-id-errors
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: internetmonitor-internet-event-id-errors internetmonitor-list-tags-resource-arn-pattern
Issue-Shape-Id: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Key: internetmonitor|GetInternetEvent|4xx->4xx|status
Issue-Related: 20261229T140650Z-internetmonitor-input-validation-answers-generic-badrequestexception-invalid-request.md
Issue-Finder-Service: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Trace-Services: com.amazonaws.internetmonitor#InternetMonitor20210603
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# internetmonitor not-found responses use the wrong error class and message text

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInternetEvent

## Description
When a well-formed identifier names something that does not exist, the emulator either reports it as a validation failure or words the not-found message differently from AWS. This issue bundles 2 causes - both must be closed.

Cause 1 of 2: GetInternetEvent treats an absent-but-valid event id as invalid input.
AWS: Smithy GetInternetEvent.EventId targets InternetEventId with @pattern ^[a-zA-Z0-9-]+$ - a UUID satisfies it, so the request is well-formed and the outcome is a lookup miss, not a validation failure. Recorded response: HTTP 404, code 'ResourceNotFoundException' (modeled in this service with @httpError 404), message 'No item found for eventId=<eventId>' - fixed text 'No item found for eventId=' plus the event id taken verbatim from the request path.
Emulator: HTTP 400, code 'ValidationException', message 'resourceID is invalid: internet-event/<eventId>' - it re-casts a miss as a malformed id and exposes an internal 'internet-event/<id>' resource-key form that is not part of the API.
Why: 404/ResourceNotFoundException and 400/ValidationException mean opposite things to a caller: the first says retry with a different id or wait for the event to appear, the second says the id can never work. A client polling for an internet event, or branching on a typed not-found, takes the wrong path - and a 400 is not retried while a transient lookup miss would be.
Fix: GetInternetEvent's handler/state lookup - validate the id against the modeled pattern only, and raise the 404 not-found error with AWS's message when the pattern holds but no event exists.
Traces: internetmonitor-internet-event-id-errors#task#2.

Cause 2 of 2: ListTagsForResource's not-found message is not AWS's text.
AWS: Smithy ListTagsForResource models NotFoundException (@httpError 404, member `message`) for a monitor ARN that resolves to nothing. Recorded response: 404 with message 'Resource was not found' - that text is entirely fixed for this error class; no ARN, name or id is interpolated.
Emulator: 404 (status correct) with message 'No resource found with the ARN <resource ARN>.' - a different sentence, plus a trailing period and the request's ARN echoed back.
Why: the status is right, so this is purely a fidelity defect, but tests and operators that assert on or log AWS's wording see a different string, and the emulator leaks the request ARN into a message AWS keeps value-free.
Fix: the not-found error message for the internetmonitor tagging operations (ListTagsForResource) in that service's error serializer.
Traces: internetmonitor-list-tags-resource-arn-pattern#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 2 mismatch clusters (2 steps):
1. internetmonitor-internet-event-id-errors#task#2 GetInternetEvent: expected status 404, $.code 'ResourceNotFoundException', $.message 'No item found for eventId=624c0d3a-9e08-4f16-870c-299a7925f7de'; got status 400, $.code 'ValidationException', $.message 'resourceID is invalid: internet-event/624c0d3a-9e08-4f16-870c-299a7925f7de' (the id shown is that run's value; the requirement is the template, not the literal uuid).
2. internetmonitor-list-tags-resource-arn-pattern#task#2 ListTagsForResource: expected 404 $.message 'Resource was not found'; got 404 $.message 'No resource found with the ARN arn:aws:internetmonitor:us-west-2:000000000000:monitor/sim2real-probe-internetmonitor-absent-a8769cd1.' (host/account/monitor-name in that string are per-run values; the divergence is the sentence itself).
Model consulted: services/service-com-amazonaws-internetmonitor-internetmonitor20210603/smithy-model/com-amazonaws-internetmonitor-internetmonitor20210603.json (InternetEventId @pattern ^[a-zA-Z0-9-]+$; ResourceNotFoundException @httpError 404; NotFoundException @httpError 404 on the tagging operations).

## Steps to Reproduce
Boot the emulator and replay trace set simparity-wire-aws-v1, or issue the calls directly:
1. GET /v20210603/InternetEvents/<a syntactically valid id, e.g. a uuid, that was never created> -> expect 404 ResourceNotFoundException 'No item found for eventId=<that id>'; emulator answers 400 ValidationException 'resourceID is invalid: internet-event/<that id>'.
2. GET /tags/<url-encoded ARN of a monitor that does not exist> -> expect 404 with message exactly 'Resource was not found'; emulator answers 404 with 'No resource found with the ARN <arn>.'
