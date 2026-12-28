Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-performance-monitor-target-swap-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-performance-monitor-target-swap-lifecycle
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|CreatePerformanceMonitor|2xx->2xx|$.monitorArn
Issue-Key: networkflowmonitor|CreatePerformanceMonitor|2xx->2xx|$.monitorStatus
Issue-Key: networkflowmonitor|GetPerformanceMonitor|2xx->2xx|$.createdAt
Issue-Key: networkflowmonitor|GetPerformanceMonitor|2xx->2xx|$.modifiedAt
Issue-Key: networkflowmonitor|GetMonitorScopeSuggestions|2xx->4xx|$.accountsToAdd
Issue-Key: networkflowmonitor|GetMonitorScopeSuggestions|2xx->4xx|status
Issue-Key: networkflowmonitor|GetQueryResultsPerformanceMonitor|2xx->2xx|$.fields[*]
Issue-Key: networkflowmonitor|GetPerformanceMonitor|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# Performance-monitor lifecycle responses diverge: wrong ARN resource type, wrong create status, epoch timestamps, missing query fields, scope-suggestions 404 and SDK-decorated not-found message

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePerformanceMonitor

## Description
Replaying the NetworkFlowMonitor performance-monitor lifecycle fixture against the emulator produces five independent divergences, all in the performance-monitor family of operations (create -> get -> scope suggestions -> query -> delete/not-found). They share a root theme: the performance-monitor resource is modelled and serialized differently from the real service, so a client that drives the documented lifecycle cannot complete it. There are FIVE causes to close; they are numbered below and each names its own fixture and step.

Cause 1 of 5: CreatePerformanceMonitor mints the wrong ARN resource type and the wrong initial status.
  AWS: Smithy (com.amazonaws.networkflowmonitor, 2023-04-19, restJson1): CreatePerformanceMonitor POST /performance-monitors, http code 201; output members monitorArn (MonitorArn, required, pattern ^arn:.*$) and monitorStatus (MonitorStatus, required, enum PENDING|ACTIVE|INACTIVE|ERROR|DELETING); awsService.arnNamespace = "networkflowmonitor". The model does not spell out the ARN resource-type segment or the status a freshly created monitor carries, so: recorded behavior only - the recording shows the ARN resource type rendered as the single unhyphenated token `performancemonitor` (arn:aws:networkflowmonitor:<region>:<account>:performancemonitor/<monitorName>), i.e. the URI path segment `performance-monitors` is NOT the ARN resource type, and shows monitorStatus = ACTIVE in the 201 response.
  Emulator: returns 201 (status matches) but with monitorArn whose resource type is the hyphenated `performance-monitor` (.../performance-monitor/<monitorName>) and monitorStatus = PENDING.
  Why: the ARN is the resource's identity. Every downstream call that takes a MonitorArn (GetMonitorScopeSuggestions' monitorArn query parameter, ListTagsForResource/TagResource/UntagResource' resourceArn label) is keyed on it, and a client that stores or constructs the ARN in AWS' form cannot address the monitor the emulator created, while one that round-trips the emulator's form builds ARNs real AWS rejects. The PENDING status makes a client that waits for ACTIVE before issuing queries (the documented gate) spin forever against the emulator.
  Fix: the CreatePerformanceMonitor handler's ARN construction (the resource-type segment must not be derived from the HTTP path segment) and its initial-state construction in the performance-monitor state module.
  Traces: networkflowmonitor-performance-monitor-target-swap-lifecycle#task#5.

Cause 2 of 5: performance-monitor timestamps are serialized as epoch seconds instead of ISO-8601 strings.
  AWS: Smithy: GetPerformanceMonitorOutput.createdAt and .modifiedAt both target com.amazonaws.networkflowmonitor#Iso8601Timestamp (timestamp, required); the same shape backs CreatePerformanceMonitorOutput and GetMonitorScopeSuggestionsOutput.updatedAt. The shape name and the recording agree: recorded behavior only - the recorded responses carry these members as ISO-8601 date-time STRINGS, not numbers, so this service overrides the restJson1 epoch-seconds default for this shape.
  Emulator: emits JSON numbers - e.g. createdAt and modifiedAt serialized as floating-point epoch seconds (values of the shape 1797472899.58, 1797472900.08).
  Why: a client decoding these members as a string (or any SDK whose model says the wire form is a date-time string) fails to parse the response, so GetPerformanceMonitor is unusable even though its status is 200. The divergence is in the member TYPE, not in the instant each recording happened to capture.
  Fix: the timestamp serializer for Iso8601Timestamp-targeted members in the networkflowmonitor response serializers - the format must be applied per-shape, so it also reaches CreatePerformanceMonitor's and GetMonitorScopeSuggestions' timestamps, not only GetPerformanceMonitor's.
  Traces: networkflowmonitor-performance-monitor-target-swap-lifecycle#task#6 (also task#8).

Cause 3 of 5: GetMonitorScopeSuggestions answers 404 for a monitor that exists.
  AWS: Smithy: GetMonitorScopeSuggestions GET /monitor-scope-suggestions, default http code 200; input monitorArn (MonitorArn, required, httpQuery "monitorArn"); output status (ScopeCoverageStatus, required, enum COMPLETE|INCOMPLETE|PENDING|STALE) and accountsToAdd (AccountToAddList, required); ResourceNotFoundException is modelled at 404 and documented as "The request specifies a resource that doesn't exist." The recording shows 200 with accountsToAdd present as an EMPTY list (a monitor whose scope needs no additional accounts still returns the required member, empty, rather than an error).
  Emulator: returns 404 and no body members at all - accountsToAdd is absent (reported missing: expected [], got None).
  Why: a monitor the client just created and read back is reported as nonexistent, so scope-suggestion polling aborts the lifecycle. A required output member that is empty must still be serialized; collapsing "nothing to suggest" into ResourceNotFoundException teaches clients to treat an empty result as a fatal error.
  Fix: the GetMonitorScopeSuggestions handler - its monitorArn lookup against performance-monitor/monitor state (note Cause 1: an ARN whose resource type does not match what the lookup parses is a likely contributor, but the empty-list-vs-404 response shape must be fixed regardless), and its serializer must always emit the required accountsToAdd.
  Hypothesis: the lookup parses the ARN's resource-type segment and therefore misses monitors created with the other spelling; the 404 may disappear once Cause 1 is fixed, but the handler must still return 200 with an empty accountsToAdd when there is nothing to add.
  Traces: networkflowmonitor-performance-monitor-target-swap-lifecycle#task#9.

Cause 4 of 5: GetQueryResultsPerformanceMonitor omits the required `fields` column schema.
  AWS: Smithy: GetQueryResultsPerformanceMonitor GET /performance-monitors/{monitorName}/queries/{queryId}/results, default code 200; output fields (QueryFields, REQUIRED) and data (QueryData, required). QueryFields is documented as "Generic column-based result format. Column names are returned in 'fields', row data in 'data'. This allows different QueryTypes to return different schemas without needing separate API operations"; each QueryField is a structure with required `name` and required `type`. Recorded behavior shows the performance-monitor query schema as 14 columns, in order: local_az_id/varchar, local_region/varchar, remote_az_id/varchar, remote_region/varchar, remote_service_type/varchar, flow_type/varchar, bytes_in/bigint, bytes_out/bigint, traffic_volume/bigint, impact_score/double, impact_level/varchar, rtt_ms_avg/double, rtt_ms_p95/double, subnet_paths/json.
  Emulator: returns 200 but every element of `fields` is absent (fields[0]..fields[13] all reported missing, got None) - the required column schema is not emitted.
  Why: the response is explicitly column-based: `data` rows are positional and are meaningless without `fields` to name and type the columns. A client cannot map any returned row to a column, and SDKs that enforce the required member fail to deserialize. This is a defect in the emitted SCHEMA (the column names/types the query type defines), not in the row values of one recording.
  Fix: the GetQueryResultsPerformanceMonitor handler/serializer - it must emit the QueryField list for the performance-monitor query type alongside `data`.
  Traces: networkflowmonitor-performance-monitor-target-swap-lifecycle#task#15.

Cause 5 of 5: the ResourceNotFoundException message is reworded and carries SDK-side decoration on the wire.
  AWS: Smithy: GetPerformanceMonitor errors include ResourceNotFoundException (client error, httpError 404) with a single optional `message` member. Status and code are right in the emulator (404); the message text is the divergence. Recorded behavior: the wire message is exactly `Monitor [<monitorArn>] does not exist` - fixed text `Monitor [` ... `] does not exist`, with the one variable part being the monitor ARN taken from the request/state. Nothing else belongs in it.
  Emulator: returns `Monitor [<monitorArn>] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: 1)`. Two defects: the fixed text is contracted to "doesn't exist" instead of "does not exist", and the trailing `(Service: ..., Status Code: ..., Request ID: ...) (SDK Attempt Count: 1)` is the AWS SDK's client-side exception rendering, which a server never puts in the `message` field - the emulator has baked it into the serialized body.
  Why: clients and tests that match on the error message see a different string, and any client that re-renders the error gets the SDK decoration twice. The per-run request id inside that suffix is not itself the finding; the finding is that the suffix is on the wire at all and that the fixed text differs.
  Fix: the ResourceNotFoundException message formatter used by the performance-monitor handlers - emit only the templated sentence with the ARN substituted, and stop appending the SDK-style service/status/request-id/attempt-count tail to serialized error bodies.
  Traces: networkflowmonitor-performance-monitor-target-swap-lifecycle#task#17.

None of the open networkflowmonitor issues cover these: 20261208T030747Z-networkflowmonitor-createmonitor-validation.md is about CreateMonitor region validation, 20261214T134429Z-networkflowmonitor-listmonitors-maintainability.md and 20261215T010056Z-networkflowmonitor-listperformancemonitors-pagination.md are about listing cursors, and the two 20261216T144058Z issues concern GetQueryStatus*/StopQuery* top-contributors owners and UpdateScope scopeId errors.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 57 steps, 51 passed, 6 mismatched, score 89.5%). All six mismatched steps are networkflowmonitor, clustered into the five causes above.

Cause 1 - fixture networkflowmonitor-performance-monitor-target-swap-lifecycle step task#5, CreatePerformanceMonitor, expected 201 / actual 201:
  $.monitorArn: expected 'arn:aws:networkflowmonitor:us-west-2:000000000000:performancemonitor/sim2real-probe-nfm-pm-114ff5fe', got 'arn:aws:networkflowmonitor:us-west-2:000000000000:performance-monitor/sim2real-probe-nfm-pm-114ff5fe' (the generated monitor name is environment-specific; the divergence is the resource-type segment 'performancemonitor' vs 'performance-monitor')
  $.monitorStatus: expected 'ACTIVE', got 'PENDING'

Cause 2 - step task#6 (cluster also covers task#8), GetPerformanceMonitor, expected 200 / actual 200:
  $.createdAt: expected a shaped (ISO-8601 string) value, got the JSON number 1797472899.5800753
  $.modifiedAt: expected a shaped (ISO-8601 string) value, got the JSON number 1797472900.0800753

Cause 3 - step task#9, GetMonitorScopeSuggestions:
  status: expected 200, got 404
  $.accountsToAdd: expected [] (present, empty), got None (member absent)

Cause 4 - step task#15, GetQueryResultsPerformanceMonitor, expected 200 / actual 200:
  $.fields[0]..$.fields[13] all missing. Expected, in order: {'name':'local_az_id','type':'varchar'}, {'name':'local_region','type':'varchar'}, {'name':'remote_az_id','type':'varchar'}, {'name':'remote_region','type':'varchar'}, {'name':'remote_service_type','type':'varchar'}, {'name':'flow_type','type':'varchar'}, {'name':'bytes_in','type':'bigint'}, {'name':'bytes_out','type':'bigint'}, {'name':'traffic_volume','type':'bigint'}, {'name':'impact_score','type':'double'}, {'name':'impact_level','type':'varchar'}, {'name':'rtt_ms_avg','type':'double'}, {'name':'rtt_ms_p95','type':'double'}, {'name':'subnet_paths','type':'json'}. Got None for each.

Cause 5 - step task#17, GetPerformanceMonitor, expected 404 / actual 404:
  $.message: expected 'Monitor [<arn>] does not exist', got "Monitor [<arn>] doesn't exist (Service: NetworkFlowMonitor, Status Code: 404, Request ID: <uuid>) (SDK Attempt Count: 1)". The ARN and the request id are per-run values; the fixed text and the presence of the SDK tail are the divergence.

Model citations: smithy_query on services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json - CreatePerformanceMonitor (code 201; monitorArn/monitorStatus/createdAt/modifiedAt all required), GetPerformanceMonitor (ResourceNotFoundException httpError 404), GetMonitorScopeSuggestions (status + accountsToAdd required, 200), GetQueryResultsPerformanceMonitor (fields + data required), shapes Iso8601Timestamp, MonitorStatus (PENDING|ACTIVE|INACTIVE|ERROR|DELETING), QueryFields/QueryField, ResourceNotFoundException, ScopeCoverageStatus; service_info awsService.arnNamespace = networkflowmonitor.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus simparity-wire-aws-v1; all five causes are in fixture networkflowmonitor-performance-monitor-target-swap-lifecycle.
3. Cause 1 - replay step task#5: POST /performance-monitors with a monitorName and one target; inspect the 201 body's monitorArn resource-type segment (expect .../performancemonitor/<monitorName>) and monitorStatus (expect ACTIVE).
4. Cause 2 - replay step task#6 (and task#8): GET /performance-monitors/{monitorName}; inspect createdAt/modifiedAt - they must be ISO-8601 date-time strings, not JSON numbers.
5. Cause 3 - replay step task#9: GET /monitor-scope-suggestions?monitorArn=<the ARN from step 3>; expect 200 with a required accountsToAdd member (empty list when there is nothing to add) and a status enum, not 404.
6. Cause 4 - replay step task#15: start a performance-monitor query, then GET /performance-monitors/{monitorName}/queries/{queryId}/results; expect the required fields list naming and typing all 14 result columns alongside data.
7. Cause 5 - replay step task#17: GET /performance-monitors/{monitorName} for a deleted/nonexistent monitor; expect 404 ResourceNotFoundException whose message is exactly 'Monitor [<monitorArn>] does not exist' with no SDK-rendered (Service: ..., Status Code: ..., Request ID: ...) (SDK Attempt Count: ...) tail.
