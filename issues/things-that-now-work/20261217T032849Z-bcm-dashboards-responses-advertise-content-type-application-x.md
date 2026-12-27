Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-catalog-get-dashboard
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-catalog-get-dashboard bcm-dashboards-catalog-list-dashboards
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$headers.content-type
Issue-Key: bcm-dashboards|ListDashboards|2xx->2xx|$headers.content-type
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# bcm-dashboards: responses advertise Content-Type application/x-amz-json-1.1 instead of the service's awsJson1_0 media type

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboard

## Description
Every modelled response of AWSBCMDashboardsService is serialized with the AWS JSON 1.1 media type even though the service speaks AWS JSON 1.0. The bodies themselves match the recordings; only the protocol media type advertised in the `Content-Type` response header is wrong, and it is wrong uniformly, so this is one defect in the service's awsJson response serializer rather than a per-operation bug. 2 causes, one per operation the corpus exercises.

Cause 1 of 2: GetDashboard response Content-Type (fixture bcm-dashboards-catalog-get-dashboard, step task#1; the same mismatch repeats on task#2..task#5 of that fixture).
  AWS: the service's Smithy model binds the awsJson1_0 protocol (Smithy: AWSBCMDashboardsService, version 2025-08-18, protocols [awsJson1_0], sdkId "BCM Dashboards", endpointPrefix bcm-dashboards). Under AWS JSON 1.0 the response — success or error — carries `Content-Type: application/x-amz-json-1.0`. GetDashboard returns 200 with the GetDashboardResponse document (arn, name, description, type, widgets, createdAt, updatedAt).
  Emulator: answers 200 with the correct body but sets `Content-Type: application/x-amz-json-1.1`.
  Why: a client that negotiates or validates the protocol media type (an AWS JSON 1.0 client, a strict proxy, a recorded-cassette matcher, or any middleware that selects a deserializer from Content-Type) sees a 1.1 response from a 1.0 endpoint. It either refuses the payload or picks the wrong protocol deserializer, so GetDashboard fails against the emulator while succeeding against AWS even though the JSON is byte-identical.
  Fix: the awsJson response serializer for this service — the single place that stamps the protocol media type on outgoing responses. It must derive the version from the service's bound protocol (awsJson1_0 -> application/x-amz-json-1.0) instead of defaulting to 1.1, and it must do so for error responses as well as success responses.

Cause 2 of 2: ListDashboards response Content-Type (fixture bcm-dashboards-catalog-list-dashboards, step task#1).
  AWS: same protocol binding (Smithy: AWSBCMDashboardsService protocols [awsJson1_0]); ListDashboards returns 200 with ListDashboardsResponse (dashboards, optional nextToken) under `Content-Type: application/x-amz-json-1.0`.
  Emulator: answers 200 with the correct body but sets `Content-Type: application/x-amz-json-1.1`.
  Why: identical client impact — the paginator's deserializer is chosen from a media type the endpoint should never emit, so a protocol-strict client cannot read the page it was served.
  Fix: same component as Cause 1; fixing the shared serializer closes both, and the ListDashboards path should be re-replayed to confirm the fix covers list/paginated operations too.

Not covered by the open bcm-dashboards issues 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md, 20261214T125153Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-echoes.md or 20261216T170432Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-drops.md: those concern @pattern/@range validation and ValidationException message wording, not the protocol media type of successful responses.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 87.8%, 6 mismatched steps of 49):

Cause 1 — fixture bcm-dashboards-catalog-get-dashboard step task#1, operation GetDashboard, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $headers.content-type: value_mismatch (expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1')
  divergence_key: service=bcm-dashboards|GetDashboard|status=200->200|keys=$headers.content-type
  affected (5 steps): bcm-dashboards-catalog-get-dashboard#task#1, #task#2, #task#3, #task#4, #task#5

Cause 2 — fixture bcm-dashboards-catalog-list-dashboards step task#1, operation ListDashboards, verdict mismatch:
  expected_status 200, actual_status 200
  detail: $headers.content-type: value_mismatch (expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1')
  divergence_key: service=bcm-dashboards|ListDashboards|status=200->200|keys=$headers.content-type
  affected (1 step): bcm-dashboards-catalog-list-dashboards#task#1

Model evidence (smithy_query service_info on services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json): "protocols": ["awsJson1_0"] — so the required response media type is application/x-amz-json-1.0 on every operation of this service, including the error responses (AccessDeniedException 403, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400, InternalServerException 500).

The fixed text here is the media type itself; there are no request- or state-derived variable parts in a Content-Type header, so the expected value is literally `application/x-amz-json-1.0` for every response of this service.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture bcm-dashboards-catalog-get-dashboard, step task#1 — a signed GetDashboard call (X-Amz-Target AWSBCMDashboardsService.GetDashboard) with a valid dashboard arn. Inspect the response headers: the status and JSON body match, but Content-Type is application/x-amz-json-1.1 where the recording has application/x-amz-json-1.0. Steps task#2..task#5 of the same fixture show it again.
3. Cause 2: replay fixture bcm-dashboards-catalog-list-dashboards, step task#1 — a ListDashboards call. Same header divergence on the 200 response.
4. After fixing the serializer, re-replay both fixtures (bcm-dashboards-catalog-get-dashboard#task#1 and bcm-dashboards-catalog-list-dashboards#task#1) and confirm both report application/x-amz-json-1.0.
