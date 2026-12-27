Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-dashboard-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-dashboard-lifecycle bcm-dashboards-dashboard-widget-variety bcm-dashboards-update-dashboard-replaces-widgets-completely bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$headers.content-type
Issue-Key: bcm-dashboards|ListDashboards|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 2f9fd113f0d630b817f00d042b0b889eba7a1a96

# bcm-dashboards response wire fidelity: JSON content-type header and maxResults range-violation message

> _Note: this issue was identified against the code base at commit `2f9fd113f0d630b817f00d042b0b889eba7a1a96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboard

## Description
Bundled WIRE divergences replayed from the simparity-wire-aws-v1 corpus against the bcm-dashboards emulator. TWO distinct root causes, each with its own failing fixture step; BOTH must be closed before this issue is submitted. Neither is covered by the open behavioral issue 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md (that issue's causes are CreateDashboard @pattern enforcement, the CreateDashboard widgets @length message, the GetDashboard/UpdateDashboard not-found message templates, and CreateScheduledReport idempotency - none of them is the response content-type header or the ListDashboards maxResults @range message).

=== Cause 1 of 2: successful responses carry the wrong AWS-JSON content-type header ===
AWS: recorded behavior only. The on-disk Smithy model (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json; smithy_query query=service_info) declares protocols [awsJson1_0] for com.amazonaws.bcmdashboards#AWSBCMDashboardsService (version 2025-08-18), but the recorded AWS responses for this service set 'Content-Type: application/x-amz-json-1.1' on the HTTP 200 response. The recording is the wire truth for what the emulator must emit; the header is a fixed, per-service constant (no per-run value in it), so the model/recording conflict must be resolved in favour of the recording for response serialization. Hypothesis: the service fronts its awsJson1_0 operations with a 1.1-labelled JSON serializer, as some newer Smithy-based AWS services do.
Emulator: every replayed success answers with 'Content-Type: application/x-amz-json-1.0'. Status (200) and body shape match; only the header diverges, consistently, on every GetDashboard response in the corpus (6 steps across 3 fixtures - see Traces).
Why: a client that dispatches on the response media type (a strict protocol test, a proxy, a non-AWS HTTP client, or any component asserting the service's advertised JSON protocol version) sees a different protocol version than production announces, so content negotiation and recorded-vs-live response comparison both break against the emulator.
Fix: the service's awsJson response serializer / the content-type header the protocol layer stamps on bcm-dashboards responses - the response media type for this service must be application/x-amz-json-1.1 for successes (and consistently for its error responses).
Traces: bcm-dashboards-dashboard-lifecycle#task#2 (representative), plus the cluster members bcm-dashboards-dashboard-lifecycle#task#4, bcm-dashboards-dashboard-widget-variety#task#2, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#2, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#4.

=== Cause 2 of 2: ListDashboards maxResults @range ValidationException message inserts the rejected value, which AWS omits ===
AWS: Smithy - ListDashboards.maxResults targets MaxResults, @range min 1 max 100, @default 20; ListDashboards models ValidationException (HTTP 400). Recorded behavior for the message: a maxResults above the modeled range is refused at HTTP 400 with code ValidationException and message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". Fixed text of this error class: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have value less than or equal to ". Variable parts taken from the request and the model: the member name ('maxResults') and the modeled range bound (100). The rejected value itself does NOT appear in this service's range-violation message - there is no "Value '<n>'" segment.
Emulator: status 400 and code ValidationException are CORRECT, but the message is "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" - i.e. the boundary validator renders the offending request value ('101' in the replayed step; whatever integer the caller sent in general) into the value position that AWS leaves empty for @range violations.
Why: the message is a requirement of the error class, and clients and test suites that string-compare or regex-parse ValidationException messages (including any that assert the absence of input echo) diverge from production on every out-of-range page size. Message-only divergence, hence LOW on its own.
Fix: the shared boundary constraint-violation message formatter for this service (the layer that refuses maxResults before ListDashboards::handle runs - see the handler note at services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:9-10 and 178-179, which documents that @range 1..100 is enforced at the boundary) - a @range violation must render the member name and the bound but NOT the rejected value.
Traces: bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 49 steps, 43 passed, 6 mismatched, score 87.8%). Both clusters are verdict=mismatch, with no stub_path and no owned_by.

Cause 1 - fixture bcm-dashboards-dashboard-lifecycle, step task#2, operation GetDashboard, expected_status 200 / actual_status 200:
  detail: $headers.content-type: value_mismatch (expected 'application/x-amz-json-1.1', got 'application/x-amz-json-1.0')
  divergence_key: service=bcm-dashboards|GetDashboard|status=200->200|keys=$headers.content-type
  affected (5 more steps): bcm-dashboards-dashboard-lifecycle#task#2, bcm-dashboards-dashboard-lifecycle#task#4, bcm-dashboards-dashboard-widget-variety#task#2, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#2, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#4
  Expected: Content-Type: application/x-amz-json-1.1
  Actual:   Content-Type: application/x-amz-json-1.0

Cause 2 - fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1, operation ListDashboards, expected_status 400 / actual_status 400:
  detail: $.message: value_mismatch
  Expected message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual message:   "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  (HTTP 400 and error code ValidationException matched; divergence_key: service=bcm-dashboards|ListDashboards|status=400->400|keys=$.message)

## Steps to Reproduce
Boot the emulator and point an AWS client (or raw HTTP client) at the bcm-dashboards endpoint.

Cause 1: create_dashboard(name=<valid name>, widgets=[<=20 widgets]) then get_dashboard(arn=<the minted arn>) and inspect the RAW response headers (e.g. botocore event hook on before-parse, or curl with the awsJson target header X-Amz-Target: AWSBCMDashboardsService.GetDashboard). Expect 'Content-Type: application/x-amz-json-1.1'; observe 'application/x-amz-json-1.0'. Same on the GetDashboard calls after an UpdateDashboard (fixtures bcm-dashboards-dashboard-widget-variety, bcm-dashboards-update-dashboard-replaces-widgets-completely).

Cause 2: list_dashboards(maxResults=101) (any value above the modeled max 100). Expect HTTP 400, code ValidationException, message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"; observe the same status and code but the message with the rejected value spliced in as "Value '101' at 'maxResults' ...".

Or simply re-replay the two fixtures: bcm-dashboards-dashboard-lifecycle#task#2 and bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1.
