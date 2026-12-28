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
Issue-Commit: 2913ee797aaf6616de498cc5a937470cd758ca45

# EMR Serverless GetDashboardForJobRun returns 400 ValidationException instead of 404 ResourceNotFoundException for a missing job run

> _Note: this issue was identified against the code base at commit `2913ee797aaf6616de498cc5a937470cd758ca45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboardForJobRun

## Description
Cause 1 of 1: GetDashboardForJobRun misclassifies the "job run does not exist" refusal — it answers with the wrong HTTP status, the wrong error shape (hence the wrong x-amzn-errortype header), and an error message that does not match AWS's text.

AWS: GetDashboardForJobRun (GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard) models exactly three errors (Smithy: GetDashboardForJobRun errors = InternalServerException (500, server), ResourceNotFoundException (404, client), ValidationException (400, client)). A request whose applicationId/jobRunId satisfy the modeled input constraints (Smithy: applicationId and jobRunId are @httpLabel, @required, @length min 1 max 64, @pattern ^[0-9a-z]+$) but which names a job run that does not exist in the application is a lookup failure, not an input-constraint failure: AWS answers HTTP 404 with ResourceNotFoundException (Smithy doc: "The specified resource was not found."), restJson1 so the error shape is carried in the x-amzn-errortype header as ResourceNotFoundException, and the body's required `message` member (Smithy: ResourceNotFoundException.message -> String1024, @required, @length 1..1024, @pattern .*\S.*). The recorded response gives that message as the fixed text "Job Run with given ID doesn't exist" — the whole string is fixed text for this error class, with NO trailing period and NO interpolated values (the recording's applicationId/jobRunId appear nowhere in it). ValidationException (Smithy doc: "The input fails to satisfy the constraints specified by an Amazon Web Services service.") is reserved for inputs that violate those constraints and is not what a well-formed id for an absent run produces.

Emulator: for the same step the emulator answers HTTP 400 with x-amzn-errortype: ValidationException and body message "Job Run with given ID doesn't exist." — the correct error text but with a trailing '.' appended, attached to the wrong error shape and the wrong status. So three requirements diverge at once: status 404 -> 400, error code ResourceNotFoundException -> ValidationException, and the message's fixed text gains a trailing period.

Why: a client cannot tell "this job run is gone" from "your request was malformed". AWS SDKs map the response by the x-amzn-errortype header, so SDK callers catch ValidationException where they wrote a ResourceNotFoundException handler, and the modeled 404 branch never runs: `except ResourceNotFoundException` / `catch (ResourceNotFoundException)` around a dashboard fetch for a run that has aged out or was never created falls through and surfaces as an unhandled validation error. Retry and control-flow logic keyed on 404-vs-400 (treat 404 as "stop polling, the run is gone", treat 400 as "fix the request and never retry") inverts. Code matching on the exact message string also misses because of the extra period.

Fix: the GetDashboardForJobRun handler's job-run lookup path in the emr-serverless service crate — the not-found branch must raise the modeled ResourceNotFoundException (404, x-amzn-errortype: ResourceNotFoundException) rather than ValidationException (400), and emit the message as the exact fixed text "Job Run with given ID doesn't exist" with no trailing punctuation. Input-constraint rejection (length/pattern/attempt range) must stay on ValidationException/400; only the existence check moves.

Traces: emr-serverless-get-dashboard-for-job-run-refusal-edges#task#3 (the only member of this cluster; replay reports status: expected 404, got 400; $.message value_mismatch expected "Job Run with given ID doesn't exist", got "Job Run with given ID doesn't exist."; $headers.x-amzn-errortype shape_mismatch, got 'ValidationException'). No open emr-serverless issue covers this operation — the closest open items (20261220T162136Z CancelJobRun shutdownGracePeriodInSeconds=0 ValidationException, and the job-run lifecycle issues 20261024T013257Z / 20261225T174451Z) concern other operations and do not carry this replay key.

## Evidence
Fixture emr-serverless-get-dashboard-for-job-run-refusal-edges, step task#3, operation GetDashboardForJobRun (GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard).

Expected (AWS / recording):
  HTTP 404
  x-amzn-errortype: ResourceNotFoundException
  {"message": "Job Run with given ID doesn't exist"}

Actual (emulator):
  HTTP 400
  x-amzn-errortype: ValidationException
  {"message": "Job Run with given ID doesn't exist."}

Replay detail, verbatim:
  status: expected 404, got 400
  $.message: value_mismatch (expected "Job Run with given ID doesn't exist", got "Job Run with given ID doesn't exist.")
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Model grounding: Smithy GetDashboardForJobRun errors = {InternalServerException 500, ResourceNotFoundException 404, ValidationException 400}; ResourceNotFoundException.message is @required String1024 (@length 1..1024, @pattern .*\S.*). Message breakdown: "Job Run with given ID doesn't exist" is entirely fixed text for this error class — no request- or state-derived variable parts — so the emulator's trailing '.' is itself a divergence.

## Steps to Reproduce
1. Boot the emulator and replay fixture emr-serverless-get-dashboard-for-job-run-refusal-edges.
2. At step task#3, issue GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard against an existing application with a jobRunId that satisfies the modeled constraints (1..64 chars, ^[0-9a-z]+$) but names no job run in that application.
3. Observe the response status, the x-amzn-errortype header and the body message.
4. Expected: 404 with x-amzn-errortype: ResourceNotFoundException and {"message": "Job Run with given ID doesn't exist"}. Observed: 400 with x-amzn-errortype: ValidationException and {"message": "Job Run with given ID doesn't exist."}.
