Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifybackend.list-backend-jobs-filters-leave-listing-unchanged amplifybackend.list-backend-jobs-unknown-status-filter-rejected
Issue-Shape-Id: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Key: amplifybackend.list-backend-jobs-filters-leave-listing-unchanged|run#17|AssertionError|assert not wrong, f"listings that differ from the one job {job_id!r}: {wrong!r}"
Issue-Key: amplifybackend.list-backend-jobs-unknown-status-filter-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, got {result!r}")
Issue-Finder-Service: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Trace-Services: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Commit: 9bed58119196917d53d39273fbe5d8c50694abad

# AmplifyBackend ListBackendJobs: JobId/Operation/Status filters narrow the listing instead of being ignored, and an unknown Status is not refused

> _Note: this issue was identified against the code base at commit `9bed58119196917d53d39273fbe5d8c50694abad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBackendJobs

## Description
Two root causes in the AmplifyBackend ListBackendJobs handler. Each is a separate fix; both must be closed before submitting.

NOTE ON AN EXISTING ISSUE: the open issue 20261022T142056Z-amplifybackend-createbackend-createbackendauth-getbackendjob-error-contract-wrong-status.md concerns CreateBackend/CreateBackendAuth/GetBackendJob error contracts and does NOT cover ListBackendJobs; neither cause below is carried by it.

=== Cause 1 of 2: the optional JobId / Operation / Status members are applied as real filters, so a non-matching value answers an empty page where AWS answers the environment's whole job list ===
AWS: recorded behavior only. Smithy models ListBackendJobs (POST /backend/{AppId}/job/{BackendEnvironmentName}) with AppId and BackendEnvironmentName as required @httpLabel __strings and JobId (jsonName 'jobId'), Operation (jsonName 'operation'), Status (jsonName 'status') and MaxResults (__integerMin1Max25) as optional body members; the docs say Operation and Status 'filter the list of response objects', but the model constrains none of their values. The recording shows that real AmplifyBackend does NOT narrow the answer by any of these three: for one environment holding exactly one COMPLETED CreateBackend job, every one of {no filter, Status=COMPLETED, Status=FAILED, Operation=CreateBackend, Operation=RemoveAllBackends, JobId=<that job>, JobId=<a uuid never issued>} answers HTTP 200 with that same single job. The requirement is therefore: given a valid (AppId, BackendEnvironmentName) and a Status/Operation/JobId value the service accepts, the response is the environment's full job page regardless of whether any job matches the value.
Emulator: filters the records on all three members (services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/list_backend_jobs.rs lines 209-231 chain one `.filter()` per member against `job.job_id` / `job.operation` / `job.status`), so Status=FAILED, Operation=RemoveAllBackends and JobId=<never issued> each answer HTTP 200 with Jobs: [] while the environment holds a job.
Why: a client that passes a filter to poll or to narrow a view sees an empty job list and concludes the job — or the whole environment's history — does not exist, while against AWS the same call returns the job. Polling loops that filter by Status never settle, and code that asserts a job is absent by filtering for it gets a false negative that real AWS never produces.
Fix: the operation's handler — drop the per-member narrowing from ListBackendJobs' record selection so the answer is scoped by (AppId, BackendEnvironmentName) alone (and by the pagination window), with Status/Operation/JobId accepted and not applied.
Traces: amplifybackend.list-backend-jobs-filters-leave-listing-unchanged.

=== Cause 2 of 2: a Status value outside the service's set is answered 200 instead of refused with 400 ValidationException ===
AWS: recorded behavior only (the model types Status as a bare __string with no @enum, so the value set is not modelled). The recording shows real AmplifyBackend validating the Status filter against the case-sensitive set {FAILED, COMPLETED, RUNNING, PENDING} and refusing anything outside it — both a value that is no status at all ('NOT_A_STATUS') and the lowercase spelling of a listed one ('completed') — with error code `ValidationException` and message "An error occurred while processing your request: status must be one of FAILED, COMPLETED, RUNNING, PENDING". That whole sentence is FIXED text — it names the member ('status') and enumerates the accepted set, and interpolates nothing from the request — so it is part of the requirement, not an example. HTTP status is the client-refusal class the operation models for malformed input, BadRequestException/400. A listed status (Status=COMPLETED) is answered normally, so the validation gates only the value.
Emulator: accepts any string. list_backend_jobs.rs validates nothing before the `job.status == status` comparison at lines 225-230, so Status='NOT_A_STATUS' and Status='completed' are answered HTTP 200 with body {"Jobs": []} (recorded: HTTPStatusCode 200, content-type 'application/json; charset=utf-8').
Why: a caller that mistypes or lowercases a status gets a successful empty listing instead of the refusal naming the legal set, so a typo is read as 'no jobs in this state' and silently mis-drives the logic; code branching on ValidationException to correct the value never sees the error and never corrects it. Once Cause 1 is fixed the 200 becomes even more misleading, since the unknown value would then be silently ignored rather than refused.
Fix: the operation's input validation in the same handler — reject a present Status outside the case-sensitive set {FAILED, COMPLETED, RUNNING, PENDING} before any record lookup, via the modelled BadRequestException (HTTP 400) carrying the `ValidationException` code and the fixed message above, and leave the stored jobs untouched (the check confirms the environment still lists its job after the refusal).
Traces: amplifybackend.list-backend-jobs-unknown-status-filter-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: amplifybackend 18/20 passed, both failures on ListBackendJobs.

Cause 1 — check amplifybackend.list-backend-jobs-filters-leave-listing-unchanged [mismatch]:
  AssertionError: listings that differ from the one job '<jobId>': {'Status=FAILED': [], 'Operation=RemoveAllBackends': [], 'JobId=never issued': []}
  expected: every listing — no filter, Status=COMPLETED, Status=FAILED, Operation=CreateBackend, Operation=RemoveAllBackends, JobId=<own>, JobId=<unissued uuid> — answers [<the environment's one CreateBackend job>]
  actual:   the three non-matching filters answer [] (HTTP 200, Jobs: []); the matching ones answer the job.

Cause 2 — check amplifybackend.list-backend-jobs-unknown-status-filter-rejected [mismatch]:
  AssertionError: expected a refusal, got {'ResponseMetadata': {'HTTPStatusCode': 200, ...'content-type': 'application/json; charset=utf-8'...}, 'Jobs': []}
  expected: ClientError with Error.Code 'ValidationException' and Error.Message 'An error occurred while processing your request: status must be one of FAILED, COMPLETED, RUNNING, PENDING' for Status='NOT_A_STATUS' and for Status='completed'
  actual:   HTTP 200 with an empty Jobs list for both.
  Control in the same check: Status='COMPLETED' correctly answers the one job, so only the unknown-value path diverges.

Source: services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/list_backend_jobs.rs:209-231 (the three narrowing `.filter()` calls; no Status value check anywhere in the handler).
Model citations (services/service-com-amazonaws-amplifybackend-amplifybackend/smithy-model/com-amazonaws-amplifybackend-amplifybackend.json): ListBackendJobs POST /backend/{AppId}/job/{BackendEnvironmentName}, code 200; input AppId/BackendEnvironmentName required httpLabel __string, JobId/Operation/Status optional __string (no enum, no pattern), MaxResults __integerMin1Max25; errors BadRequestException(400), GatewayTimeoutException(504), NotFoundException(404), TooManyRequestsException(429). No `ValidationException` shape exists in the model, so that code is recorded behavior only.

## Steps to Reproduce
Boot the emulator and, with an Amplify app registered:

1. CreateBackend(AppId, AppName, BackendEnvironmentName=<lowercase-letters env>) and poll GetBackendJob until the job reports Status=COMPLETED, Operation=CreateBackend.
2. Cause 1 — call ListBackendJobs(AppId, BackendEnvironmentName) seven times: with no filter; Status='COMPLETED'; Status='FAILED'; Operation='CreateBackend'; Operation='RemoveAllBackends'; JobId=<the job id>; JobId=<a uuid never issued>. Every call must answer the one job. Observe that Status='FAILED', Operation='RemoveAllBackends' and the unissued JobId each answer HTTP 200 with Jobs: [].
3. Cause 2 — call ListBackendJobs(AppId, BackendEnvironmentName, Status='NOT_A_STATUS') and again with Status='completed'. Each must be refused HTTP 400 with code 'ValidationException' and message 'An error occurred while processing your request: status must be one of FAILED, COMPLETED, RUNNING, PENDING'. Observe HTTP 200 with Jobs: [] instead. Then call ListBackendJobs with no filter and confirm the environment still lists its job (state must be untouched by the refusal).
