Issue-Source: trace-sweep-divergence
Issue-Trace: emr-serverless-get-dashboard-for-job-run-refusal-edges
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-serverless-get-dashboard-for-job-run-refusal-edges
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|$.message
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 35180a3f9cfeca4e864c56a3a64747697943dd2b

# EMR Serverless GetDashboardForJobRun returns 400 ValidationException instead of 404 ResourceNotFoundException for an unknown job run

> _Note: this issue was identified against the code base at commit `35180a3f9cfeca4e864c56a3a64747697943dd2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboardForJobRun

## Description
Cause 1 of 1: GetDashboardForJobRun misclassifies a reference to a job run that does not exist as an input-validation failure, and appends a period to the error message.

AWS: GetDashboardForJobRun models three errors (Smithy: GetDashboardForJobRun.errors = InternalServerException (500), ResourceNotFoundException (404), ValidationException (400); ResourceNotFoundException @error("client") @httpError(404), doc "The specified resource was not found."; ValidationException @error("client") @httpError(400), doc "The input fails to satisfy the constraints specified by an Amazon Web Services service."). A jobRunId that satisfies the modelled input constraints (ApplicationId/JobRunId @length 1..64, @pattern ^[0-9a-z]+$) but names no job run under the application is a missing resource, not a malformed input, so AWS answers HTTP 404 with x-amzn-errortype ResourceNotFoundException. The recorded response carries the message "Job Run with given ID doesn't exist" — the whole string is fixed text for this error class, with NO trailing period; it interpolates nothing from the request.

Emulator: answers HTTP 400 with x-amzn-errortype "ValidationException" and $.message "Job Run with given ID doesn't exist." — the correct error prose but with a trailing '.' appended, under the wrong error shape and the wrong status.

Why: a client cannot distinguish "this job run is gone" from "your request was malformed". SDK error handling and retry/branch logic keyed on ResourceNotFoundException (the shape every AWS SDK maps from x-amzn-errortype) never matches, so catch/ignore-if-absent idioms fall through and surface a ValidationException to the caller, while code that treats 400 as a non-retryable client bug reports a bogus input error for a perfectly well-formed dashboard request. The extra '.' also breaks any exact message assertion.

Fix: the GetDashboardForJobRun handler's job-run lookup path in the emr-serverless service crate — the not-found branch must raise the service's ResourceNotFoundException (404, x-amzn-errortype ResourceNotFoundException) rather than falling into the ValidationException branch, and must emit the message without the trailing period. The input-constraint check (length/pattern on applicationId/jobRunId) is the only path that should produce ValidationException/400.

Traces: emr-serverless-get-dashboard-for-job-run-refusal-edges#task#3 (same cluster also covers the step reported under affected).

## Evidence
Fixture emr-serverless-get-dashboard-for-job-run-refusal-edges, step task#3 (GetDashboardForJobRun for a syntactically valid but nonexistent jobRunId):
  status: expected 404, got 400
  $.message: expected "Job Run with given ID doesn't exist", got "Job Run with given ID doesn't exist." (trailing period added)
  $headers.x-amzn-errortype: expected the ResourceNotFoundException shape, got 'ValidationException'
Smithy model (services/service-com-amazonaws-emrserverless-awstoledowebservice): GetDashboardForJobRun errors = [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400]; ResourceNotFoundException httpError 404; ValidationException httpError 400.
Replay verdict: mismatch, divergence_key service=emr-serverless|GetDashboardForJobRun|status=404->400|keys=$.message,$headers.x-amzn-errortype,status (affected_count 1).

## Steps to Reproduce
1. Create an EMR Serverless application in the emulator and note its applicationId.
2. Call GetDashboardForJobRun with GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard using a jobRunId that is well-formed (1-64 chars, ^[0-9a-z]+$) but was never started for that application.
3. Observed: HTTP 400, x-amzn-errortype: ValidationException, body {"message":"Job Run with given ID doesn't exist."}.
4. Expected (AWS): HTTP 404, x-amzn-errortype: ResourceNotFoundException, body {"message":"Job Run with given ID doesn't exist"}.
Or simply replay fixture emr-serverless-get-dashboard-for-job-run-refusal-edges, step task#3.
