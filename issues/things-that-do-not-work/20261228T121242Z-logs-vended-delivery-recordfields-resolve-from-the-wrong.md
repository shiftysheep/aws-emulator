Issue-Source: trace-sweep-divergence
Issue-Trace: logs-agentcore-traj-rewire-delivery-for-deleted-runtime
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-agentcore-traj-rewire-delivery-for-deleted-runtime logs-insights-pointer-log-record-readback logs-log-group-query-discovery logs-transformer-parse-to-ocsf-vpc-flow-record
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|CreateDelivery|2xx->2xx|$.delivery.recordFields[*]
Issue-Key: logs|GetDelivery|2xx->2xx|$.delivery.recordFields[*]
Issue-Key: logs|GetLogRecord|2xx->2xx|$.logRecord.@logStreamId
Issue-Key: logs|StartQuery|4xx->4xx|$.message
Issue-Key: logs|TestTransformer|2xx->2xx|$.transformedLogs[*].transformedEventMessage
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: aa1c4ad8685768758808838e3194aeb8e3406bfe

# logs vended-delivery recordFields resolve from the wrong configuration template, plus three response-shape divergences

> _Note: this issue was identified against the code base at commit `aa1c4ad8685768758808838e3194aeb8e3406bfe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDelivery

## Description
5 net-new causes in the logs emulator: a delivery's recordFields are resolved from the wrong configuration template on both write and read-back, GetLogRecord emits a system field in the wrong form, a MalformedQueryException message carries SDK client-side decoration on the wire, and TestTransformer emits OCSF members in the wrong order.

Cause 1 of 5 - CreateDelivery fills recordFields from the wrong configuration template. Fixture logs-agentcore-traj-rewire-delivery-for-deleted-runtime, step task#5 (cluster also covers task#6).
  AWS: CreateDelivery returns delivery -> Delivery, whose recordFields echo the delivery's effective field list; when the request omits recordFields the service fills them from the configuration template matching the delivery source's (service, logType, resourceType) and the destination type, in that template's defaultDeliveryConfigValues.recordFields order. Smithy: CreateDelivery input {deliverySourceName @required @length 1..60 @pattern ^[\w-]*$, deliveryDestinationArn @required, recordFields -> RecordFields @length 0..128, fieldDelimiter @length 0..5, s3DeliveryConfiguration, tags}, output delivery -> Delivery; errors AccessDeniedException/ConflictException/ResourceNotFoundException/ServiceQuotaExceededException/ThrottlingException/ValidationException (400), ServiceUnavailableException (500). The specific field vocabulary and its order is recorded behavior only (it comes from the configuration-template catalog). For this delivery AWS returns 19 recordFields, which from index 2 run account_id, request_id, session_id, span_id, trace_id, service_name, operation, request_payload, response_payload, resource, attributes, timeUnixNano, severityNumber, severityText, body, traceId, spanId.
  Emulator: HTTP 200 with a 21-entry recordFields list that from index 2 runs request_id, trace_id, span_id, operation_name, operation_type, start_time, end_time, duration_ms, account_id, request, response, resource, attributes, timeUnixNano, severityNumber, severityText, body, traceId, spanId - i.e. it substitutes a DIFFERENT template's field set (the bedrock-agentcore workload-identity one: operation_name/operation_type/start_time/end_time/duration_ms/request/response in place of session_id/service_name/operation/request_payload/response_payload), two entries longer, and so reports extra elements at indices [19] and [20].
  Why: a client reads delivery.recordFields back to learn which columns its destination will receive, and an IaC tool diffs them to decide whether to update the delivery. Getting a longer list of different field names means the client provisions a destination schema that does not match the delivered records, and the diff never converges - every subsequent plan shows drift against the field list it asked for.
  Fix: the CreateDelivery handler's recordFields defaulting - the lookup that maps the delivery source's (service, logType, resourceType, deliveryDestinationType) to a configuration template must select the matching template and copy its defaultDeliveryConfigValues.recordFields in order, instead of falling back to a single hard-coded field set.

Cause 2 of 5 - GetDelivery reads back the same wrong recordFields. Fixture logs-agentcore-traj-rewire-delivery-for-deleted-runtime, step task#7.
  AWS: GetDelivery (input id @required @length 1..64 @pattern ^[0-9A-Za-z]+$, output delivery -> Delivery) returns the stored delivery unchanged, so its recordFields are the 19 AWS wrote at create time.
  Emulator: HTTP 200 echoing the same 21-entry, wrongly-ordered list as cause 1 at $.delivery.recordFields[2]..[20], which confirms the wrong field set was PERSISTED and not merely mis-serialised on the create response.
  Why: the defect is durable - re-reading the delivery never corrects it, so any reconciliation loop keeps the wrong schema.
  Fix: the delivery state record written by CreateDelivery (the stored recordFields), not the GetDelivery serializer - once cause 1 writes the right list this read-back follows.

Cause 3 of 5 - GetLogRecord emits @logStreamId as a UUID. Fixture logs-insights-pointer-log-record-readback, step task#7.
  AWS: GetLogRecord (input logRecordPointer @required, unmask default false; output logRecord -> LogRecord, a map) returns the record's fields including the @-prefixed system fields. @logStreamId is a long decimal log-stream identifier string, not a hyphenated UUID - the field vocabulary and value form are recorded behavior only (not modeled in Smithy). The fixture asserts the field's SHAPE rather than a literal (expected '<shaped-not-asserted>'), because the id itself is per-run.
  Emulator: HTTP 200 with $.logRecord.@logStreamId = '103169cc-4fd5-4546-8e81-ba4e8ccd1ada' - a hyphenated 8-4-4-4-12 UUID, which is a different form from the decimal id AWS serves. The divergence is the FORM, not the per-run value.
  Why: a client that parses @logStreamId as an integral stream id, or that uses it as a key joining Insights results back to a stream, fails to parse or mis-joins.
  Fix: the GetLogRecord handler's system-field population (the component that mints the log-stream id it reports), so @logStreamId is emitted in AWS's decimal-string form.

Cause 4 of 5 - StartQuery's MalformedQueryException message carries SDK client-side decoration. Fixture logs-log-group-query-discovery, step task#6.
  AWS: StartQuery refuses an unparseable queryString with MalformedQueryException (httpError 400; Smithy lists it alongside InvalidParameterException, LimitExceededException, ResourceNotFoundException and ServiceUnavailableException). The wire `message` is the bare parser diagnostic naming the offending token and its position in the submitted queryString; it NEVER contains a '(Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: ...)' trailer - that trailer is composed CLIENT-side by the AWS Java SDK from the response metadata and is not part of the serialised body. The fixture asserts the message's shape (expected '<shaped-not-asserted>') because the offending token and position are request-derived.
  Emulator: HTTP 400 with $.message = 'unexpected symbol found | at line 1 and position 105 (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: ae20d7a0-8715-47be-b239-70272550cd6e; Proxy: null)'. Breaking the message down: the variable parts legitimately derived from the request are the offending symbol ('|') and the line/position (computed from queryString); the whole parenthesised ' (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <uuid>; Proxy: null)' suffix is FIXED text the emulator adds that AWS does not serialise at all. The request id inside it is per-run and not itself the finding - the finding is that the suffix is on the wire in the first place.
  Why: a client that surfaces or log-matches the service message sees the SDK trailer twice (once embedded, once appended by its own SDK), and any consumer parsing the message to extract the offending token and position hits the trailer instead of end-of-string.
  Fix: the logs error serializer / the StartQuery handler's MalformedQueryException construction - the exception's `message` must carry only the parser diagnostic, with service name, status code, error code and request id conveyed by the response's error code field and headers rather than concatenated into the message. The existing open issue 20261225T020606Z-logs-startquery-the-over-cap-datefloor-bin-period concerns a DIFFERENT StartQuery message (the over-cap bin-period refusal's wording) and does not cover this trailer.

Cause 5 of 5 - TestTransformer emits OCSF members in the wrong order. Fixture logs-transformer-parse-to-ocsf-vpc-flow-record, step task#1 (cluster also covers task#2).
  AWS: TestTransformer (input transformerConfig @required -> Processors @length 1..20, logEventMessages @required -> TestEventMessages @length 1..50; output transformedLogs -> TransformedLogs; errors InvalidOperationException/InvalidParameterException 400, ServiceUnavailableException 500) returns transformedLogs[].transformedEventMessage as a JSON STRING. For a parseToOCSF processor over a VPC flow record, that string's object members appear in AWS's documented OCSF emission order - within the `cloud` object: provider, then account, then region, then zone. The exact text is recorded behavior only.
  Emulator: HTTP 200 with $.transformedLogs[0].transformedEventMessage whose `cloud` object is serialised as {"account":{...},"region":null,"zone":null,"provider":"AWS"} instead of {"provider":"AWS","account":{...},"region":null,"zone":null}. The member VALUES match; only the key order differs, and because the field is a JSON string the whole value compares unequal.
  Why: TestTransformer is the documented way to validate a transformer before PutTransformer, and clients compare the transformed message as text against a golden OCSF record. A reordered `cloud` object fails that comparison, so a correct transformer looks broken.
  Fix: the TestTransformer handler's parseToOCSF serializer - it must emit OCSF object members in the fixed declaration order rather than whatever order its intermediate map iterates in.

## Evidence
Cause 1 - CreateDelivery, fixture logs-agentcore-traj-rewire-delivery-for-deleted-runtime step task#5 (affects task#5, task#6). Expected HTTP 200, got HTTP 200; $.delivery.recordFields diverges from index 2 on:
  [2] expected 'account_id', got 'request_id'
  [3] expected 'request_id', got 'trace_id'
  [4] expected 'session_id', got 'span_id'
  [5] expected 'span_id', got 'operation_name'
  [6] expected 'trace_id', got 'operation_type'
  [7] expected 'service_name', got 'start_time'
  [8] expected 'operation', got 'end_time'
  [9] expected 'request_payload', got 'duration_ms'
  [10] expected 'response_payload', got 'account_id'
  [11] expected 'resource', got 'request'
  [12] expected 'attributes', got 'response'
  [13] expected 'timeUnixNano', got 'resource'
  [14] expected 'severityNumber', got 'attributes'
  [15] expected 'severityText', got 'timeUnixNano'
  [16] expected 'body', got 'severityNumber'
  [17] expected 'traceId', got 'severityText'
  [18] expected 'spanId', got 'body'
  [19] extra: expected None, got 'traceId'
  [20] extra: expected None, got 'spanId'
(19 expected entries vs 21 served.)

Cause 2 - GetDelivery, same fixture step task#7. Expected HTTP 200, got HTTP 200 with the identical $.delivery.recordFields[2]..[20] divergence, proving the wrong list is persisted.

Cause 3 - GetLogRecord, fixture logs-insights-pointer-log-record-readback step task#7. Expected HTTP 200, got HTTP 200; $.logRecord.@logStreamId: expected '<shaped-not-asserted>' (a decimal log-stream id), got '103169cc-4fd5-4546-8e81-ba4e8ccd1ada' - a hyphenated UUID, the wrong form.

Cause 4 - StartQuery, fixture logs-log-group-query-discovery step task#6. Expected HTTP 400, got HTTP 400; $.message: expected '<shaped-not-asserted>' (the bare parser diagnostic), got 'unexpected symbol found | at line 1 and position 105 (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: ae20d7a0-8715-47be-b239-70272550cd6e; Proxy: null)'. The parenthesised trailer is fixed text AWS does not serialise; '|' and 'line 1 / position 105' are the request-derived parts.

Cause 5 - TestTransformer, fixture logs-transformer-parse-to-ocsf-vpc-flow-record step task#1 (affects task#1, task#2). Expected HTTP 200, got HTTP 200; $.transformedLogs[0].transformedEventMessage differs only in member order inside `cloud`: expected '..."cloud":{"provider":"AWS","account":{"uid":"000000000000"},"region":null,"zone":null},...', got '..."cloud":{"account":{"uid":"000000000000"},"region":null,"zone":null,"provider":"AWS"},...'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture logs-agentcore-traj-rewire-delivery-for-deleted-runtime step task#5 - CreateDelivery for the agentcore trajectory delivery source - and compare the returned $.delivery.recordFields (order and length) against the recording.
3. Cause 2: replay the same fixture step task#7 - GetDelivery on the id returned above - and compare $.delivery.recordFields again; it repeats the same divergence, so the wrong list was stored.
4. Cause 3: replay fixture logs-insights-pointer-log-record-readback step task#7 - GetLogRecord with the pointer from the preceding Insights result - and inspect the form of $.logRecord.@logStreamId (UUID vs decimal id).
5. Cause 4: replay fixture logs-log-group-query-discovery step task#6 - StartQuery with an unparseable queryString - and read the 400 body's $.message; the '(Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: null)' trailer should not be there.
6. Cause 5: replay fixture logs-transformer-parse-to-ocsf-vpc-flow-record step task#1 - TestTransformer with a parseToOCSF vpcFlow processor - and compare $.transformedLogs[0].transformedEventMessage as text; the `cloud` object's member order diverges.
