Issue-Source: trace-sweep-divergence
Issue-Trace: emr-serverless-error-paths
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-serverless-error-paths
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|$.message
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# EMR Serverless GetDashboardForJobRun answers an unknown jobRunId with 404 ResourceNotFoundException instead of 400 ValidationException

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboardForJobRun

## Description
Cause 1 of 1: GetDashboardForJobRun on a job run id that does not exist under the application is rejected with the wrong error class, the wrong HTTP status and a message whose fixed text is truncated.

AWS: for GetDashboardForJobRun with a well-formed but unknown jobRunId, the recorded response is HTTP 400 with the message "Job Run with given ID doesn't exist." — i.e. EMR Serverless classifies the unknown-job-run case for this operation as the modelled client error with httpError 400 (Smithy: com.amazonaws.emrserverless#ValidationException, errorKind client, httpError 400, required member `message` targeting String1024), not as com.amazonaws.emrserverless#ResourceNotFoundException (httpError 404), even though GetDashboardForJobRun models both (Smithy: GetDashboardForJobRun errors = InternalServerException 500, ResourceNotFoundException 404, ValidationException 400; http GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard). The recorded message is entirely fixed text with no variable part: the whole string "Job Run with given ID doesn't exist." including the terminating period, and notably NOT interpolating the requested jobRunId or applicationId. The status and error class here are taken from the recorded response; the error shapes and their httpError codes are from the model.

Emulator: answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and the message "Job Run with given ID doesn't exist" — the same sentence with its trailing period dropped. So three requirements diverge at once: the HTTP status (400 -> 404), the error code carried in x-amzn-errortype (ValidationException -> ResourceNotFoundException), and the error message's fixed text (missing the final '.').

Why: a client that branches on the error class sees the wrong branch. SDK retry/classification and user code that distinguishes "bad request" from "resource gone" (e.g. a console or polling loop that treats ResourceNotFoundException as a permanent 'job was reaped' signal, or that catches ValidationException to surface an input error) takes the opposite path against the emulator from the one it takes against AWS. Exact-string assertions on the message — the normal way to assert this error, since the message carries no request-derived values at all — fail on the missing period.

Fix: the GetDashboardForJobRun handler's job-run lookup / error mapping in the EMR Serverless service crate. The not-found path for this operation must raise the ValidationException shape (400) with the full fixed sentence rather than reusing the generic ResourceNotFoundException mapping shared by the other job-run reads. Note this is NOT the same defect as any currently open EMR Serverless issue: the open ones concern job-run execution and lifecycle (e.g. '20261024T013257Z-emr-serverless-job-runs-never-execute-the-submitted.md', '20261225T174451Z-emr-serverless-a-submitted-job-run-settles-terminally.md') and CancelJobRun validation ('20261220T162136Z-...canceljobrun-refuses-shutdowngraceperiodinseconds-0...'); none of them covers GetDashboardForJobRun's not-found error class.

Traces: fixture emr-serverless-error-paths, step task#6 (the only member of this cluster).

## Evidence
Replay divergence (verdict=mismatch, divergence_key service=emr-serverless|GetDashboardForJobRun|status=400->404|keys=$.message,$headers.x-amzn-errortype,status):
- status: expected 400, got 404
- $.message: expected "Job Run with given ID doesn't exist.", got "Job Run with given ID doesn't exist" (trailing period dropped from the fixed text; the message has no variable parts)
- $headers.x-amzn-errortype: got 'ResourceNotFoundException'; the recorded 400 corresponds to the modelled ValidationException (httpError 400)
Model: GetDashboardForJobRun errors = [InternalServerException(500), ResourceNotFoundException(404), ValidationException(400)]; ValidationException.message is required, String1024, pattern .*\S.*
Fixture/step: emr-serverless-error-paths#task#6 (affected_count=1).

## Steps to Reproduce
1. Create an EMR Serverless application and note its applicationId.
2. Issue GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard with a jobRunId that satisfies the input constraints (1-64 chars, ^[0-9a-z]+$) but names no existing job run of that application.
3. Observe the response status, the x-amzn-errortype header and the JSON `message`.
   Expected (AWS/recorded): HTTP 400, error type ValidationException, message "Job Run with given ID doesn't exist."
   Actual (emulator): HTTP 404, x-amzn-errortype: ResourceNotFoundException, message "Job Run with given ID doesn't exist" (no trailing period).
Equivalently: replay fixture emr-serverless-error-paths, step task#6.
