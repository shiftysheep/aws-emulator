Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-dashboard-error-paths
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-dashboard-error-paths bcm-dashboards-dashboard-lifecycle bcm-dashboards-update-dashboard-replaces-widgets-completely bcm-dashboards-dashboard-widget-variety bcm-dashboards-scheduled-report-errors-and-pagination
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|GetDashboard|4xx->4xx|$headers.content-type
Issue-Key: bcm-dashboards|UpdateDashboard|4xx->4xx|$headers.content-type
Issue-Key: bcm-dashboards|UpdateDashboard|2xx->2xx|$headers.content-type
Issue-Key: bcm-dashboards|DeleteDashboard|2xx->2xx|$headers.content-type
Issue-Key: bcm-dashboards|GetResourcePolicy|2xx->2xx|$headers.content-type
Issue-Key: bcm-dashboards|GetScheduledReport|4xx->4xx|$headers.content-type
Issue-Key: bcm-dashboards|DeleteScheduledReport|4xx->4xx|$headers.content-type
Issue-Key: bcm-dashboards|ListScheduledReports|2xx->2xx|$headers.content-type
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 33403ec241413a5f2f63c73077308028ee0221a9

# bcm-dashboards responses announce Content-Type application/x-amz-json-1.0 where every recording carries application/x-amz-json-1.1

> _Note: this issue was identified against the code base at commit `33403ec241413a5f2f63c73077308028ee0221a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboard

## Description
Every response this service serves — success and error alike — is stamped with the protocol media type `application/x-amz-json-1.0`, while every recorded AWS response in the corpus carries `application/x-amz-json-1.1`. The bodies and statuses match the recordings; only the `Content-Type` response header diverges, and it diverges uniformly across operations and across both 2xx and 4xx responses, so this is ONE defect in the service's shared awsJson response serializer (the component that stamps the media type), surfacing once per operation/status pair the corpus exercises. 8 causes.

IMPORTANT for the fixer — this header has oscillated. The model-derived value and the recorded value disagree: the Smithy model binds `awsJson1_0` (smithy_query service_info on services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json -> "protocols": ["awsJson1_0"], version 2025-08-18, endpointPrefix bcm-dashboards), but the recorded wire bytes from AWS — which are what a client actually receives and what this corpus asserts — are `application/x-amz-json-1.1` on all 9 fixtures replayed here. The recordings are the wire truth, so the required value is `application/x-amz-json-1.1`. The resolved issue 20261023T081740Z-bcm-dashboards-responses-carry-content-type-application-x.md recorded the same direction. The currently OPEN issue 20261217T032849Z-bcm-dashboards-responses-advertise-content-type-application-x.md asserts the OPPOSITE (that 1.0 is required, from the model alone) and owns only the GetDashboard-200 replay key; it does NOT cover the causes below and, if closed as written, re-introduces exactly this divergence. Resolve the two by the recordings, not by the protocol trait, and stop flipping the default: derive the stamped media type from the recorded wire behavior of this service.

There is no request- or state-derived variable part in a Content-Type header, so for every cause below the required header value is literally `application/x-amz-json-1.1` and the emulator's value is literally `application/x-amz-json-1.0`.

Cause 1 of 8: GetDashboard error response (fixture bcm-dashboards-dashboard-error-paths, step task#1; also bcm-dashboards-dashboard-lifecycle#teardown#6).
  AWS: recorded behavior only for the media type — the recorded GetDashboard failure answers HTTP 400 with the modelled client error document under `Content-Type: application/x-amz-json-1.1`. (Smithy: GetDashboard errors ValidationException httpError 400, ResourceNotFoundException 404, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500.)
  Emulator: answers 400 with the matching error body but sets `Content-Type: application/x-amz-json-1.0`.
  Why: a client or proxy that selects its deserializer from the response media type, or validates it against the endpoint's recorded protocol, sees a media type AWS never emits for this endpoint and either refuses the payload or decodes it with the wrong protocol reader — so the error a caller must branch on is unreadable even though the JSON is byte-identical.
  Fix: the service's awsJson response serializer — the single place that stamps the protocol media type on outgoing responses — on the ERROR path as well as the success path.
  Traces: bcm-dashboards-dashboard-error-paths#task#1, bcm-dashboards-dashboard-lifecycle#teardown#6.

Cause 2 of 8: UpdateDashboard error response (fixture bcm-dashboards-dashboard-error-paths, step task#2).
  AWS: recorded behavior only — the recorded UpdateDashboard refusal answers 400 under `Content-Type: application/x-amz-json-1.1` (Smithy: UpdateDashboard errors include ValidationException httpError 400).
  Emulator: answers 400 with the matching body but `Content-Type: application/x-amz-json-1.0`.
  Why: same client impact as Cause 1, on the write path.
  Fix: same serializer component as Cause 1.
  Traces: bcm-dashboards-dashboard-error-paths#task#2.

Cause 3 of 8: UpdateDashboard success response (fixture bcm-dashboards-dashboard-lifecycle, step task#3).
  AWS: recorded behavior only — UpdateDashboard returns 200 with UpdateDashboardResponse (`arn`, required) under `Content-Type: application/x-amz-json-1.1`.
  Emulator: 200 with the correct body, `Content-Type: application/x-amz-json-1.0`.
  Why: a protocol-strict client cannot read the ARN it needs for the rest of the lifecycle.
  Fix: same serializer component, success path.
  Traces: bcm-dashboards-dashboard-lifecycle#task#3, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#3.

Cause 4 of 8: DeleteDashboard success response (fixture bcm-dashboards-dashboard-lifecycle, step teardown#5).
  AWS: recorded behavior only — DeleteDashboard returns 200 with DeleteDashboardResponse (`arn`, required) under `Content-Type: application/x-amz-json-1.1`.
  Emulator: 200 with the correct body, `Content-Type: application/x-amz-json-1.0`.
  Why: teardown of a resource cannot be confirmed by a client that validates the media type.
  Fix: same serializer component.
  Traces: bcm-dashboards-dashboard-lifecycle#teardown#5, bcm-dashboards-dashboard-widget-variety#teardown#4.

Cause 5 of 8: GetResourcePolicy success response (fixture bcm-dashboards-dashboard-widget-variety, step task#3).
  AWS: recorded behavior only — GetResourcePolicy returns 200 with GetResourcePolicyResponse (`resourceArn`, `policyDocument`, both required) under `Content-Type: application/x-amz-json-1.1`.
  Emulator: 200 with the correct body, `Content-Type: application/x-amz-json-1.0`.
  Why: same impact; the policy document is served under a media type the endpoint never uses.
  Fix: same serializer component.
  Traces: bcm-dashboards-dashboard-widget-variety#task#3.

Cause 6 of 8: GetScheduledReport error response (fixture bcm-dashboards-scheduled-report-errors-and-pagination, step task#6).
  AWS: recorded behavior only — the recorded GetScheduledReport failure answers 400 under `Content-Type: application/x-amz-json-1.1` (Smithy: GetScheduledReport errors ValidationException 400, ResourceNotFoundException 404).
  Emulator: 400 with the matching body, `Content-Type: application/x-amz-json-1.0`.
  Why: same impact as Cause 1, on the scheduled-report read path.
  Fix: same serializer component, error path.
  Traces: bcm-dashboards-scheduled-report-errors-and-pagination#task#6.

Cause 7 of 8: DeleteScheduledReport error response (fixture bcm-dashboards-scheduled-report-errors-and-pagination, step task#7).
  AWS: recorded behavior only — the recorded DeleteScheduledReport refusal answers 400 under `Content-Type: application/x-amz-json-1.1`.
  Emulator: 400 with the matching body, `Content-Type: application/x-amz-json-1.0`.
  Why: same impact as Cause 1, on the scheduled-report delete path.
  Fix: same serializer component, error path.
  Traces: bcm-dashboards-scheduled-report-errors-and-pagination#task#7.

Cause 8 of 8: ListScheduledReports success/paginated response (fixture bcm-dashboards-scheduled-report-errors-and-pagination, step task#8).
  AWS: recorded behavior only — ListScheduledReports returns 200 with ListScheduledReportsResponse (`scheduledReports` required, optional `nextToken`) under `Content-Type: application/x-amz-json-1.1` (Smithy: paginated inputToken/outputToken nextToken, pageSize maxResults, items scheduledReports).
  Emulator: 200 with the correct page body, `Content-Type: application/x-amz-json-1.0`.
  Why: a paginator whose deserializer is chosen from the media type cannot read the page or its cursor, so iteration stops against the emulator while it succeeds against AWS.
  Fix: same serializer component; re-replay the paginated path too, since it is served by the same stamp.
  Traces: bcm-dashboards-scheduled-report-errors-and-pagination#task#8, #task#9, #task#10.

NOT bundled here: the GetDashboard-200 cluster (bcm-dashboards-dashboard-lifecycle#task#2 and 4 further steps) is reported as owned by the open issue 20261217T032849Z-bcm-dashboards-responses-advertise-content-type-application-x.md, which already carries that replay key — but note that issue states the required value backwards, per the paragraph above.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 49 steps, 30 passed, 19 mismatched, score 61.2%, emulator_up true (/__admin/health answered 200), bootstrap_signal false. 10 divergence clusters, 9 of them this Content-Type stamp.

Every cause reports the same detail string, differing only in operation and status:
  detail: $headers.content-type: value_mismatch (expected 'application/x-amz-json-1.1', got 'application/x-amz-json-1.0')

Cause 1 — fixture bcm-dashboards-dashboard-error-paths step task#1, operation GetDashboard, verdict mismatch; expected_status 400, actual_status 400;
  divergence_key: service=bcm-dashboards|GetDashboard|status=400->400|keys=$headers.content-type
  affected (2): bcm-dashboards-dashboard-error-paths#task#1, bcm-dashboards-dashboard-lifecycle#teardown#6

Cause 2 — fixture bcm-dashboards-dashboard-error-paths step task#2, UpdateDashboard, mismatch; 400 -> 400;
  divergence_key: service=bcm-dashboards|UpdateDashboard|status=400->400|keys=$headers.content-type
  affected (1): bcm-dashboards-dashboard-error-paths#task#2

Cause 3 — fixture bcm-dashboards-dashboard-lifecycle step task#3, UpdateDashboard, mismatch; 200 -> 200;
  divergence_key: service=bcm-dashboards|UpdateDashboard|status=200->200|keys=$headers.content-type
  affected (2): bcm-dashboards-dashboard-lifecycle#task#3, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#3

Cause 4 — fixture bcm-dashboards-dashboard-lifecycle step teardown#5, DeleteDashboard, mismatch; 200 -> 200;
  divergence_key: service=bcm-dashboards|DeleteDashboard|status=200->200|keys=$headers.content-type
  affected (2): bcm-dashboards-dashboard-lifecycle#teardown#5, bcm-dashboards-dashboard-widget-variety#teardown#4

Cause 5 — fixture bcm-dashboards-dashboard-widget-variety step task#3, GetResourcePolicy, mismatch; 200 -> 200;
  divergence_key: service=bcm-dashboards|GetResourcePolicy|status=200->200|keys=$headers.content-type
  affected (1): bcm-dashboards-dashboard-widget-variety#task#3

Cause 6 — fixture bcm-dashboards-scheduled-report-errors-and-pagination step task#6, GetScheduledReport, mismatch; 400 -> 400;
  divergence_key: service=bcm-dashboards|GetScheduledReport|status=400->400|keys=$headers.content-type
  affected (1): bcm-dashboards-scheduled-report-errors-and-pagination#task#6

Cause 7 — fixture bcm-dashboards-scheduled-report-errors-and-pagination step task#7, DeleteScheduledReport, mismatch; 400 -> 400;
  divergence_key: service=bcm-dashboards|DeleteScheduledReport|status=400->400|keys=$headers.content-type
  affected (1): bcm-dashboards-scheduled-report-errors-and-pagination#task#7

Cause 8 — fixture bcm-dashboards-scheduled-report-errors-and-pagination step task#8, ListScheduledReports, mismatch; 200 -> 200;
  divergence_key: service=bcm-dashboards|ListScheduledReports|status=200->200|keys=$headers.content-type
  affected (3): #task#8, #task#9, #task#10

Already-owned cluster, not re-filed: service=bcm-dashboards|GetDashboard|status=200->200|keys=$headers.content-type, owned_by 20261217T032849Z-bcm-dashboards-responses-advertise-content-type-application-x.md (affected: bcm-dashboards-dashboard-lifecycle#task#2, #task#4, bcm-dashboards-dashboard-widget-variety#task#2, bcm-dashboards-update-dashboard-replaces-widgets-completely#task#2, #task#4).

Model evidence: smithy_query service_info -> {"service": "AWSBCMDashboardsService", "version": "2025-08-18", "protocols": ["awsJson1_0"], "sdk_id": "BCM Dashboards", "endpointPrefix": "bcm-dashboards"}. The protocol trait says 1.0; all 9 replayed recordings say 1.1. The corpus is the wire truth for a header's bytes.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture bcm-dashboards-dashboard-error-paths, step task#1 — a signed GetDashboard (X-Amz-Target AWSBCMDashboardsService.GetDashboard) that the recording answers with HTTP 400. Status and body match; `Content-Type` comes back application/x-amz-json-1.0 where the recording has application/x-amz-json-1.1.
3. Cause 2: same fixture, step task#2 (UpdateDashboard, 400). Cause 3: bcm-dashboards-dashboard-lifecycle#task#3 (UpdateDashboard, 200). Cause 4: bcm-dashboards-dashboard-lifecycle#teardown#5 (DeleteDashboard, 200). Cause 5: bcm-dashboards-dashboard-widget-variety#task#3 (GetResourcePolicy, 200). Cause 6: bcm-dashboards-scheduled-report-errors-and-pagination#task#6 (GetScheduledReport, 400). Cause 7: same fixture #task#7 (DeleteScheduledReport, 400). Cause 8: same fixture #task#8 (ListScheduledReports, 200).
4. In each case inspect only the response headers — the JSON body and the status already agree with the recording.
5. Fix the single media-type stamp in the service's awsJson response serializer so both success and error responses advertise application/x-amz-json-1.1, then re-replay all 8 bindings listed above (dashboard-error-paths#task#1 and #task#2, dashboard-lifecycle#task#3 and #teardown#5, dashboard-widget-variety#task#3, scheduled-report-errors-and-pagination#task#6, #task#7 and #task#8) and confirm every one reports application/x-amz-json-1.1 before submitting. Do not close this by changing the recordings or by re-deriving the header from the awsJson1_0 protocol trait.
