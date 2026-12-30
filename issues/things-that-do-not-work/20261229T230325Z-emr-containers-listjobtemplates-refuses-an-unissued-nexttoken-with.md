Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-containers.list-job-templates-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Key: emr-containers.list-job-templates-unissued-next-token-rejected|run#17|AssertionError|assert got == (400, "ValidationException", "Invalid NextToken Value"), (
Issue-Finder-Service: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Trace-Services: com.amazonaws.emrcontainers#AwsChicagoWebService
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# emr-containers: ListJobTemplates refuses an unissued nextToken with the wrong error message ('nextToken is not a valid pagination token' instead of 'Invalid NextToken Value')

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListJobTemplates

## Description
One net-new root cause in the emr-containers emulator, found by replaying the behavioral suite.

Cause 1 of 1: ListJobTemplates refuses a well-formed nextToken it never issued with the wrong error message.
Failing check: emr-containers.list-job-templates-unissued-next-token-rejected.

AWS: Smithy (services/service-com-amazonaws-emrcontainers-awschicagowebservice/smithy-model/com-amazonaws-emrcontainers-awschicagowebservice.json): ListJobTemplates is GET /jobtemplates, @paginated {inputToken: nextToken, outputToken: nextToken, items: templates, pageSize: maxResults}; input member `nextToken` targets NextToken (@length 1..1024, @pattern \S, bound as httpQuery 'nextToken'); its only client error is ValidationException at httpError 400. A syntactically valid nextToken that the service never issued is refused with HTTP 400, error code ValidationException and the message "Invalid NextToken Value". That message is entirely FIXED text — there is no variable part, and the offending token is deliberately not echoed back. This is the same refusal contract the sibling pagination operation ListJobRuns uses.

Emulator: the HTTP status (400) and the error code (ValidationException) are correct, but the message is 'nextToken is not a valid pagination token'. The positive controls in the same check pass: page one issues a nextToken of a legal length, that issued token pages through the remaining templates, and it still pages identically after the refusal — only the refusal wording diverges.

Why: the error message is part of the error contract. A client or test that matches on the refusal text (operator-facing logging, an assertion, or a branch that distinguishes 'token this service never issued' from other validation failures) does not match, and the emulator's wording suggests a different failure class (a malformed token) from the one AWS reports (a token this service did not issue). Callers that key off the message mis-handle broken pagination.

Fix: the nextToken decode/validation path of ListJobTemplates in the emr-containers service crate (the ListJobTemplates handler's pagination-token validation) — raise the modeled ValidationException with the exact message "Invalid NextToken Value" for a well-formed token the emulator did not issue, leaving the existing 400/ValidationException classification and the working issued-token paging untouched.

Related (does NOT cover this): open issue 20261128T011817Z-emr-containers-3-net-new-root-causes-job.md carries the identical wording defect for ListJobRuns as its Cause 2, but its replay key and trace ids name only emr-containers.list-job-runs-unissued-next-token-rejected; ListJobTemplates is a separate handler and a separate failing check, so it is filed here. A fixer should expect both token-validation paths to need the same correction.

Traces: emr-containers.list-job-templates-unissued-next-token-rejected.

## Evidence
Replay of behavioral suite simparity-behavioral-aws-v1 (emulator up and serving; emr-containers 22/28 checks passed, 6 failed — the other five are already filed/owned).

[mismatch] emr-containers.list-job-templates-unissued-next-token-rejected
  check_emr_containers_list_job_templates_unissued_next_token_rejected.py, line 84, in run
    assert got == (400, "ValidationException", "Invalid NextToken Value")
  AssertionError: expected 400 ValidationException 'Invalid NextToken Value', got (400, 'ValidationException', 'nextToken is not a valid pagination token')

  request: ListJobTemplates(createdAfter=<a timestamp ~2 minutes before the run>, maxResults=1, nextToken=<a token of the issued token's length that was never issued, e.g. 'Q'*len(issued)>)
  expected: HTTP 400, Error.Code 'ValidationException', Error.Message 'Invalid NextToken Value'
  actual:   HTTP 400, Error.Code 'ValidationException', Error.Message 'nextToken is not a valid pagination token'
  Status and code match; only the message diverges. Fixed text of the required message: the whole string 'Invalid NextToken Value' — no part of it is taken from the request or from state (the rejected token value is not echoed). The specific createdAfter timestamp, template ids and token length in any one run are per-run values, not requirements.

Passing positive controls in the same check (must keep passing): two CreateJobTemplate calls each answer an id matching ^[0-9a-z]{1,64}$; paging with maxResults=1 issues a nextToken of length 1..1024 and lists both new templates exactly once; the issued token pages to the same template before and after the refusal.

Model evidence: ListJobTemplates — GET /jobtemplates, paginated {inputToken: nextToken, outputToken: nextToken, items: templates, pageSize: maxResults}; nextToken -> NextToken @length 1..1024 @pattern \S; errors = {InternalServerException 500, ValidationException 400}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Create an IAM role trusted by emr-containers.amazonaws.com to use as the job template's executionRoleArn.
3. Call CreateJobTemplate twice (distinct names and clientTokens, jobTemplateData with that executionRoleArn, releaseLabel 'emr-6.15.0-latest' and a sparkSubmitJobDriver entryPoint).
4. Call ListJobTemplates(createdAfter=<a timestamp just before step 3>, maxResults=1) and keep the nextToken it issues; confirm following that token pages through both templates.
5. Call ListJobTemplates(createdAfter=<same>, maxResults=1, nextToken=<a never-issued token of the same length, e.g. 'Q'*len(issued)>). Expected HTTP 400, ValidationException, message 'Invalid NextToken Value'; observed the same status and code with message 'nextToken is not a valid pagination token'.
6. Re-replay emr-containers.list-job-templates-unissued-next-token-rejected to confirm the fix.
