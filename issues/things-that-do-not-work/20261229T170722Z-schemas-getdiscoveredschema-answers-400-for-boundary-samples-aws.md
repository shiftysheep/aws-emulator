Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-discover-event-length-maximum-and-one-over-both-inferred
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-discover-event-length-maximum-and-one-over-both-inferred schemas-discover-events-count-ten-eleven-and-empty
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|GetDiscoveredSchema|2xx->4xx|$.Content
Issue-Key: schemas|GetDiscoveredSchema|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# schemas GetDiscoveredSchema answers 400 for boundary samples AWS infers a schema from

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDiscoveredSchema

## Description
Cause 1 of 1: GetDiscoveredSchema refuses a sample at the edge of its modeled Events bounds, where AWS still performs the inference and answers 200.
  AWS: Smithy: GetDiscoveredSchema (POST /v1/discover, success 200) takes Events -> __listOfGetDiscoveredSchemaVersionItemInput with @length(min 1, max 10) whose member GetDiscoveredSchemaVersionItemInput carries @length(min 1, max 100000), and returns Content (__string). For the boundary samples these two fixtures send — an event at the per-event maximum and one byte past it, and a sample at the ten-event maximum and one event past it — the recording shows AWS does NOT refuse: it returns HTTP 200 with the inferred document in Content, e.g. {"openapi":"3.0.0","info":{"version":"1.0.0","title":"Event"},"paths":{},"components":{"schemas":{"Event":{"type":"object","required":["note"],"properties":{"note":{"type":"string"}}}}}}. Recorded behavior only for the boundary handling itself: the model states the bounds, the recording states that these samples are accepted and inferred. (The empty-sample case IS refused by AWS, with BadRequestException — filed separately.)
  Emulator: HTTP 400 with no Content member at all, for both fixtures' boundary step, so the client gets a refusal instead of a document.
  Hypothesis: the length bounds are applied as an exclusive/strict server-side gate (the request is refused before the handler's own inference runs, the handler's modeled refusals in services/service-com-amazonaws-schemas-schemas/src/ops/get_discovered_schema.rs being limited to an unparsable event, a non-object event and MAX_INFERRED_SCHEMAS), whereas AWS admits the boundary sample and infers from it.
  Why: schema discovery is the whole point of this operation and a caller batching a sample at the documented maximum (10 events, 100000 bytes each) is using it exactly as documented. Against the emulator that caller gets a 400 and no document, so discovery-driven code paths — generating a schema from a captured batch, then registering it — cannot run at all at the sizes AWS supports, and the failure is indistinguishable from a genuinely malformed request.
  Fix: GetDiscoveredSchema's input validation for this service — the bound applied to Events and to each Events entry before `handle` runs — must admit the samples AWS admits and leave the refusals to the handler's modeled BadRequestException paths.
  Traces: schemas-discover-event-length-maximum-and-one-over-both-inferred#task#2 and schemas-discover-events-count-ten-eleven-and-empty#task#2 (one cluster, status 200 -> 400).

No open issue covers this operation's request acceptance; the open schemas issues concern response framing, the AWS-managed CloudTrail document, ListSchemas seeding and the TagResource stub.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true).

Divergence cluster service=schemas|GetDiscoveredSchema|status=200->400|keys=$.Content,status — representative schemas-discover-event-length-maximum-and-one-over-both-inferred#task#2, also affecting schemas-discover-events-count-ten-eleven-and-empty#task#2:
  status: expected 200, got 400
  $.Content: missing (expected '{"openapi":"3.0.0","info":{"version":"1.0.0","title":"Event"},"paths":{},"components":{"schemas":{"Event":{"type":"object","required":["note"],"properties":{"note":{"type":"string"}}}}}}', got None)

Model evidence (smithy_query, services/service-com-amazonaws-schemas-schemas/smithy-model/com-amazonaws-schemas-schemas.json): GetDiscoveredSchema input Events -> __listOfGetDiscoveredSchemaVersionItemInput, length {min 1, max 10}, member length {min 1, max 100000}; output Content: __string; http {method POST, uri /v1/discover, code 200}.

Source evidence: services/service-com-amazonaws-schemas-schemas/src/ops/get_discovered_schema.rs:49-55 states the sample bounds are enforced by the framework before the handler runs, and the handler's own BadRequestException paths (lines 760-817) cover only an unparsable Type, an unparsable event, a non-object event and MAX_INFERRED_SCHEMAS — none of which the recorded boundary sample trips.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. POST /v1/discover (GetDiscoveredSchema) with Type=OpenApi3 and the boundary sample the fixture sends — an Events entry at the per-event maximum/one byte over it (fixture schemas-discover-event-length-maximum-and-one-over-both-inferred, step task#2), and the ten/eleven-event sample (fixture schemas-discover-events-count-ten-eleven-and-empty, step task#2).
4. Expect HTTP 200 with Content carrying the inferred OpenAPI 3.0 document for the sampled event; observe HTTP 400 with no Content.
