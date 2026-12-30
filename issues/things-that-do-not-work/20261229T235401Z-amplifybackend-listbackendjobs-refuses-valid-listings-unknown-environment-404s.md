Issue-Source: trace-sweep-divergence
Issue-Trace: amplifybackend-list-backend-jobs-max-results-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifybackend-list-backend-jobs-max-results-bounds
Issue-Shape-Id: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|$.appId
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|$.backendEnvironmentName
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|$.jobs
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|$.maxResults
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|status
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|$headers.content-type
Issue-Key: amplifybackend|ListBackendJobs|2xx->4xx|$headers.etag
Issue-Key: amplifybackend|ListBackendJobs|4xx->4xx|$.code
Issue-Key: amplifybackend|ListBackendJobs|4xx->4xx|$.message
Issue-Key: amplifybackend|ListBackendJobs|4xx->4xx|$headers.content-type
Issue-Key: amplifybackend|ListBackendJobs|4xx->4xx|$headers.etag
Issue-Finder-Service: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Trace-Services: com.amazonaws.amplifybackend#AmplifyBackend
Issue-Commit: deddbcabfdb0924307012d8625a2d590b0d41eba

# AmplifyBackend ListBackendJobs refuses valid listings: unknown environment 404s and MaxResults capped at 25

> _Note: this issue was identified against the code base at commit `deddbcabfdb0924307012d8625a2d590b0d41eba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBackendJobs

## Description
Three root causes, 3 wire divergence clusters in one fixture, all on ListBackendJobs: the emulator refuses listings AWS answers successfully, and where it does refuse it states the wrong bound. Each cause is a separate fix; all three must be closed.

NOTE ON EXISTING ISSUES: the open issue 20261229T131939Z-amplifybackend-listbackendjobs-jobid-operation-status-filters-narrow-the.md concerns the JobId/Operation/Status FILTER semantics and the unknown-Status refusal, and carries no wire replay key for these steps (the replay reported owned_by=[] for all three clusters here); none of the causes below are covered by it. 20261022T142056Z-...-error-contract-wrong-status.md covers the missing `code` member and the envelope headers for other operations only.

=== Cause 1 of 3: a listing for an app/environment with no backend is refused 404 where AWS answers 200 with an empty page ===
AWS: recorded behavior only for the absent-environment case — Smithy binds ListBackendJobs to POST /backend/{AppId}/job/{BackendEnvironmentName}, code 200, with AppId and BackendEnvironmentName required @httpLabel strings. The recording shows a registered app whose named backend environment holds nothing answering HTTP 200 with an empty job list and echoing the request's identity: jobs [], appId <the request's appId>, backendEnvironmentName <the request's environment>, maxResults <the effective page size, 50 when the request named 50>. Note that appId, backendEnvironmentName and maxResults are NOT in the modelled output shape (which declares only jobs and nextToken), so those three output members are recorded behavior only — but they are present in every recorded success on this operation. 'No jobs for this address' is an empty page, not a missing resource.
Emulator: HTTP 404 — services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/list_backend_jobs.rs:188-195 turns a missing backend record for the app into a modelled NotFoundException with the emulator's own sentence 'Backend for app <appId> does not exist.' — and even on the success path (same file, lines 287-290) the output carries only jobs/nextToken, so appId, backendEnvironmentName and maxResults would still be missing once the 404 is fixed.
Why: a client enumerating an environment's job history cannot distinguish 'no jobs yet' from 'this environment does not exist'; a poller that starts before the first job exists gets a hard 404 and aborts where AWS hands it an empty page it can keep polling. Clients that read appId/backendEnvironmentName/maxResults back off the response (to confirm which address and page size the service used) see those members absent.
Fix: ListBackendJobs' handler — serve an empty page for a registered app whose environment holds no job records instead of refusing with NotFoundException, and populate the appId/backendEnvironmentName/maxResults members the service echoes on every success.
Traces: amplifybackend-list-backend-jobs-max-results-bounds#task#2.

=== Cause 2 of 3: MaxResults=100 is refused 400 where AWS accepts it — the service's real bound is 1..100, not the modelled 1..25 ===
AWS: Smithy types MaxResults as __integerMin1Max25 (@range min 1 max 25), but the recording shows real AmplifyBackend ACCEPTING maxResults=100: HTTP 200 with jobs [], appId, backendEnvironmentName and maxResults 100 echoed back. The service's own validation message (Cause 3) states the rule explicitly as 'between 1 and 100', so the enforced bound is 1..100 and the model's max of 25 is stale. Any value in 1..100 must be accepted and echoed.
Emulator: HTTP 400 — the modelled @range{1,25} is enforced by the generated input schema before the handler runs (list_backend_jobs.rs:174-181 documents exactly that assumption and uses 25 as its default page size), so every request in 26..100 is rejected and the success body's jobs/appId/backendEnvironmentName/maxResults never materialise.
Why: a caller that pages at any size above 25 — a perfectly legal request against AWS — gets a hard client error instead of its page, so pagination code tuned against the real service breaks outright on the emulator rather than degrading.
Fix: ListBackendJobs' input validation — relax the MaxResults acceptance window to 1..100 (overriding the stale modelled @range for this operation) so values in 26..100 reach the handler and are used as the page size and echoed in the response.
Traces: amplifybackend-list-backend-jobs-max-results-bounds#task#3.

=== Cause 3 of 3: an out-of-range MaxResults is refused with the wrong message, wrong bound and no error code ===
AWS: recorded behavior only — a MaxResults outside the accepted window is refused with HTTP 400, error code `ValidationException` and message 'An error occurred while processing your request: Max results has to be a positive integer between 1 and 100.' That sentence is FIXED text: it names the member in prose and states the bound, and interpolates neither the rejected value nor anything else from the request, so the whole sentence is the requirement. The response carries Content-Type 'application/json; charset=utf-8' and an ETag header (body-derived value, presence only).
Emulator: HTTP 400 (status class right) but the generated range check reports "An error occurred while processing your request: 1 validation error detected: Value '<value>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 25" — a different template, with the rejected value interpolated from the request and the WRONG limit (25 instead of 100) — with no `code` member in the body, Content-Type 'application/json' (no charset) and no ETag.
Why: the refusal tells the caller the wrong legal range, so a client that reads the bound out of the message retries at 25 and permanently under-pages; and with no `code` member nothing can branch on 'ValidationException' to correct the value.
Fix: ListBackendJobs' input validation, together with the service's restJson1 error channel — emit the service's own fixed out-of-range sentence with the 1..100 bound, carry the `ValidationException` code in the body, and set the service's Content-Type/ETag headers.
Traces: amplifybackend-list-backend-jobs-max-results-bounds#task#4 (cluster also covers task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1 (67 steps, 34 passed, 33 mismatched, score 50.7%). All three clusters reported stub_path="" and owned_by=[].

Cause 1 — fixture amplifybackend-list-backend-jobs-max-results-bounds, step task#2, ListBackendJobs:
  expected: HTTP 200, $.jobs [], $.maxResults 50, $.appId 'd1d3j1xtajsuql', $.backendEnvironmentName 'stagingenv'
  actual:   HTTP 404; $.jobs, $.maxResults, $.appId, $.backendEnvironmentName all missing (the recorded appId/env values are this run's identifiers; the requirement is that the response echoes the REQUEST's values)

Cause 2 — same fixture, step task#3, ListBackendJobs with maxResults=100:
  expected: HTTP 200, $.jobs [], $.maxResults 100, $.appId, $.backendEnvironmentName echoed
  actual:   HTTP 400; all four members missing; $headers.content-type 'application/json' (expected 'application/json; charset=utf-8'); $headers.etag missing

Cause 3 — same fixture, step task#4 (cluster also contains task#5), ListBackendJobs with maxResults out of range (recorded instance: 101), status 400 expected and 400 actual:
  expected: $.message 'An error occurred while processing your request: Max results has to be a positive integer between 1 and 100.'; $.code 'ValidationException'; $headers.content-type 'application/json; charset=utf-8'; $headers.etag present
  actual:   $.message "An error occurred while processing your request: 1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 25"; $.code missing; $headers.content-type 'application/json'; $headers.etag missing

Source: services/service-com-amazonaws-amplifybackend-amplifybackend/src/ops/list_backend_jobs.rs:174-181 (comment asserting the runtime has already refused anything outside 1..25), :188-195 (the 'Backend for app <appId> does not exist.' NotFoundException), :287-290 (output built with jobs/next_token only), :294-299 (DEFAULT_MAX_RESULTS = 25).
Model citations: ListBackendJobs POST /backend/{AppId}/job/{BackendEnvironmentName} code 200; MaxResults target __integerMin1Max25 range{min:1,max:25}; output shape declares only Jobs (jsonName 'jobs') and NextToken; errors BadRequestException(400)/GatewayTimeoutException(504)/NotFoundException(404)/TooManyRequestsException(429). No `code` member and no `ValidationException` shape in the model, so that code is recorded behavior only.

## Steps to Reproduce
Boot the emulator and replay fixture amplifybackend-list-backend-jobs-max-results-bounds:

1. setup — CreateApp for the fixture's app id so the app is registered.
2. Cause 1, task#2 — POST /backend/{appId}/job/{env} (ListBackendJobs) with maxResults=50 for an environment that holds no jobs. Expect HTTP 200 with jobs: [] and appId/backendEnvironmentName/maxResults echoed. Observe HTTP 404 'Backend for app <appId> does not exist.'
3. Cause 2, task#3 — the same call with maxResults=100. Expect HTTP 200 with maxResults 100 echoed. Observe HTTP 400 from the modelled @range{1,25} check.
4. Cause 3, task#4 and task#5 — the same call with maxResults above the real bound (e.g. 101). Expect HTTP 400 with code 'ValidationException' and the message 'An error occurred while processing your request: Max results has to be a positive integer between 1 and 100.' Observe the '1 validation error detected ... less than or equal to 25' message, with no `code` member, Content-Type without charset and no ETag.
5. Sanity check the boundary after fixing: maxResults 1, 25, 26 and 100 must all be accepted and echoed; 0 and 101 must be refused with the fixed sentence above.
