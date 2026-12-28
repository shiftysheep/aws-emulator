Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-conversation-event-lifecycle
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-conversation-event-lifecycle opensearchmemory-create-event-message-count-limit opensearchmemory-event-batch-get-scope-and-delete opensearchmemory-event-metadata-and-session-length-limits
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|CreateEvent|2xx->2xx|$.event.eventTimestamp
Issue-Key: opensearchmemory|GetEvent|2xx->2xx|$.event.eventTimestamp
Issue-Key: opensearchmemory|ListEvents|2xx->2xx|$.events[*].eventTimestamp
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97

# eventTimestamp is serialized as an epoch-seconds number instead of the modeled date-time string on CreateEvent, GetEvent and ListEvents

> _Note: this issue was identified against the code base at commit `27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvent, GetEvent, ListEvents

## Description
Three net-new causes in the opensearchmemory emulator, all one wire-shape family: every response member whose target is the EventTimestamp shape is emitted as a JSON number (epoch seconds with a fractional part) instead of the RFC-3339 date-time string the model binds. A fixer must close ALL THREE before submitting.

Cause 1 of 3 - CreateEvent response member $.event.eventTimestamp.
AWS: Smithy: CreateEvent output member `event` targets EventDetail; EventDetail.eventTimestamp is @required, targets EventTimestamp and carries @timestampFormat("date-time"). The service protocol is awsJson1_0 (service OpenSearchMemory, version 2026-08-24, endpointPrefix/arnNamespace `osm`). Under awsJson1_0 a timestamp member defaults to epoch-seconds, so the explicit @timestampFormat("date-time") on this shape is exactly the instruction to serialize it as an RFC-3339 date-time STRING (e.g. "2026-08-24T11:03:33Z"), not a number. EventDetail.eventTimestamp's own doc states the value is "the value supplied, or the time the request was received", so the VALUE may legitimately be the server clock when the request omits eventTimestamp - the divergence is the JSON type/format, not the instant.
Emulator: the member is serialized as a bare JSON number with sub-second precision (the replay saw 1797527013.742 where a date-time string was required). The instant itself is a per-run clock value and is not the requirement; the number-instead-of-string rendering is.
Why: a client decoding this response against the published model expects a date-time string. An SDK or a hand-written client that parses the member as a string (or validates it against the model's timestamp format) fails outright or silently stores a wrong instant, and anything that round-trips the value back into eventTimestampBefore/eventTimestampAfter on ListEvents sends a shape the service would refuse.
Fix: the service's awsJson1_0 response serializer for timestamp members - it must honour @timestampFormat("date-time") on the EventTimestamp shape rather than falling back to the protocol's epoch-seconds default. One serializer change covers all three causes; the handlers themselves are not at fault.
Traces: opensearchmemory-conversation-event-lifecycle#task#3 (plus the cluster's other members: opensearchmemory-create-event-message-count-limit#task#5, opensearchmemory-event-batch-get-scope-and-delete#task#4, opensearchmemory-event-metadata-and-session-length-limits#task#3 and #task#4).

Cause 2 of 3 - GetEvent response member $.event.eventTimestamp.
AWS: Smithy: GetEvent output member `event` targets Event; Event.eventTimestamp is @required, targets EventTimestamp, @timestampFormat("date-time"), documented as "The time the event occurred." Same awsJson1_0 protocol, so the same RFC-3339 date-time string is required on the wire.
Emulator: emits the same epoch-seconds JSON number on the read path.
Why: the create-then-read round trip a client performs returns a value it cannot parse as the modeled type on either leg.
Fix: same serializer path as Cause 1, reached through the GetEvent handler's Event projection.
Traces: opensearchmemory-conversation-event-lifecycle#task#4 (cluster also covers opensearchmemory-create-event-message-count-limit#task#6).

Cause 3 of 3 - ListEvents response member $.events[*].eventTimestamp.
AWS: Smithy: ListEvents output member `events` targets EventSummaryList of EventSummary; EventSummary.eventTimestamp is @required, targets EventTimestamp, @timestampFormat("date-time"). ListEvents is @paginated and sortable by time, so the summary's timestamp is the field clients page and order on.
Emulator: every element's eventTimestamp is the same epoch-seconds JSON number.
Why: a client paging or time-filtering a session's events cannot decode the only ordering key the summary carries.
Fix: same serializer path as Cause 1, reached through the ListEvents handler's EventSummary projection.
Traces: opensearchmemory-conversation-event-lifecycle#task#5 (cluster also covers opensearchmemory-event-metadata-and-session-length-limits#task#9).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200).

Cause 1 - fixture opensearchmemory-conversation-event-lifecycle, step task#3, operation CreateEvent, verdict mismatch, status 200 -> 200:
  $.event.eventTimestamp: value_mismatch (expected '<shaped-not-asserted>', got 1797527013.742)
  affected_count=5: opensearchmemory-conversation-event-lifecycle#task#3, opensearchmemory-create-event-message-count-limit#task#5, opensearchmemory-event-batch-get-scope-and-delete#task#4, opensearchmemory-event-metadata-and-session-length-limits#task#3, opensearchmemory-event-metadata-and-session-length-limits#task#4

Cause 2 - fixture opensearchmemory-conversation-event-lifecycle, step task#4, operation GetEvent, status 200 -> 200:
  $.event.eventTimestamp: value_mismatch (expected '<shaped-not-asserted>', got 1797527013.742)
  affected_count=2 (also opensearchmemory-create-event-message-count-limit#task#6)

Cause 3 - fixture opensearchmemory-conversation-event-lifecycle, step task#5, operation ListEvents, status 200 -> 200:
  $.events[0].eventTimestamp: value_mismatch (expected '<shaped-not-asserted>', got 1797527013.742)
  affected_count=2 (also opensearchmemory-event-metadata-and-session-length-limits#task#9)

Expected wire type for all three: a JSON string in RFC-3339 date-time form, per @timestampFormat("date-time") on com.amazonaws.opensearchmemory#EventTimestamp and on the EventDetail/Event/EventSummary members that target it. Actual wire type: JSON number (epoch seconds, fractional). The literal 1797527013.742 is this run's clock and is NOT part of the requirement.

## Steps to Reproduce
1. CreateSpace a space and poll GetSpace until status is ACTIVE.
2. CreateEvent(spaceId=<that id>, actorId=<actor>, sessionId=<session>, payload=<a conversational payload>) - optionally supplying eventTimestamp. Inspect the response body: $.event.eventTimestamp comes back as a JSON number such as 1797527013.742 instead of a quoted RFC-3339 date-time string.
3. GetEvent(spaceId=<that id>, eventId=<the returned eventId>): $.event.eventTimestamp is again a JSON number.
4. ListEvents(spaceId=<that id>, actorId=<actor>, sessionId=<session>): every $.events[i].eventTimestamp is a JSON number.
In all three the member is modeled with @timestampFormat("date-time") and must be serialized as a date-time string.
