Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__launch-wizard.create-deployment-for-absent-workload-rejected-and-recorded-with-its-error
Issue-Key: cloudtrail__launch-wizard.create-deployment-for-absent-workload-rejected-and-recorded-with-its-error|run#7|KeyError|read_id = read["ResponseMetadata"]["RequestId"]
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# launch-wizard responses carry no x-amzn-RequestId, so ResponseMetadata.RequestId is absent on every call

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkloads

## Description
Cause 1 of 1: Launch Wizard's HTTP responses omit the request-id header, so botocore builds a ResponseMetadata with no RequestId for Launch Wizard calls.

AWS: Launch Wizard is an AWS JSON/REST service (Smithy: ListWorkloads POST /listWorkloads, 200; GetWorkload POST /getWorkload, 200). Every AWS response — success or error — carries the service's request id in the `x-amzn-RequestId` response header, which botocore surfaces as `ResponseMetadata.RequestId`. This is the identifier a caller correlates with CloudTrail's `requestID` field for the same call; the recording the check replays correlates a ListWorkloads and a refused CreateDeployment with CloudTrail event history by exactly that id. The model states no per-operation header, so: recorded behavior only for the header name, which the recording shows present on both the 200 and the 4xx.

Emulator: the response headers of a Launch Wizard call are only `content-type`, `content-length` and `date` — no `x-amzn-RequestId`. The replay shows it twice: `read["ResponseMetadata"]["RequestId"]` after a successful `list_workloads(maxResults=10)` raises `KeyError: 'RequestId'`, and a sibling check's captured 200 GetWorkload response quotes `'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '766', 'date': '...'}, 'RetryAttempts': 0}` with no request id anywhere. Status codes and bodies are otherwise correct; only the header is missing.

Why: a client cannot obtain the request id of a Launch Wizard call. Any code that logs `ResponseMetadata['RequestId']` for support correlation, retry bookkeeping, or — as here — joining an API call to its CloudTrail event record, raises KeyError instead of reading an id. It also means every Launch Wizard call is unjoinable to its audit record, because the two sides share no identifier.

Fix: the Launch Wizard response serializer / HTTP envelope that builds the outgoing response for every operation (success and error alike) must mint a request id per request and emit it as the `x-amzn-RequestId` header, with a distinct value per request — the check asserts the ListWorkloads id and the CreateDeployment id differ.

Traces: cloudtrail__launch-wizard.create-deployment-for-absent-workload-rejected-and-recorded-with-its-error (errored at the ListWorkloads RequestId read, before any CloudTrail assertion was reached, so nothing beyond the missing header is claimed here).

## Evidence
Expected: a 200 ListWorkloads response carries `x-amzn-RequestId`, so `read["ResponseMetadata"]["RequestId"]` yields a non-empty id, and the request id of a subsequent (refused) CreateDeployment differs from it.

Actual: `File "check_cloudtrail__launch_wizard_create_deployment_for_absent_workload_rejected_and_recorded_with_its_error.py", line 78, in run / read_id = read["ResponseMetadata"]["RequestId"] / KeyError: 'RequestId'`.

Corroborating capture from a sibling check (successful GetWorkload, 200): `'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '766', 'date': 'Tue, 29 Dec 2026 13:47:22 GMT'}, 'RetryAttempts': 0}` — header set contains no request id.

## Steps to Reproduce
1. Call launch-wizard ListWorkloads(maxResults=10) against the emulator with botocore.
2. Read response["ResponseMetadata"]["RequestId"] -> KeyError (AWS returns an id).
3. Inspect response["ResponseMetadata"]["HTTPHeaders"] -> only content-type, content-length, date; no x-amzn-RequestId.
4. Repeat with any refused Launch Wizard call (e.g. CreateDeployment for an absent workload) and inspect exc.response["ResponseMetadata"] -> no RequestId either.
