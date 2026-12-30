Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-region-switch.get-plan-execution-returns-every-step-state-without-next-token arc-region-switch.get-plan-execution-max-results-out-of-range-rejected arc-region-switch.get-plan-execution-ignores-unissued-next-token arc-region-switch.list-plan-execution-events-unissued-next-token-rejected arc-region-switch.start-plan-execution-reused-client-token-conflict-rejected arc-region-switch.execution-report-delivered-to-plan-bucket
Issue-Shape-Id: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Key: arc-region-switch.get-plan-execution-returns-every-step-state-without-next-token|run#6|AssertionError|assert held == [(defined[0], "pendingApproval"), (defined[1], "notStarted"), (defined[2], "notStarted")], (
Issue-Key: arc-region-switch.get-plan-execution-max-results-out-of-range-rejected|run#6|AssertionError|assert names == list(_STEPS), f"GetPlanExecution maxResults={n} listed steps {names!r}"
Issue-Key: arc-region-switch|GetPlanExecution|IllegalArgumentException
Issue-Key: arc-region-switch.list-plan-execution-events-unissued-next-token-rejected|run#17|AssertionError|assert got == want, f"an unissued nextToken gave {got!r}, expected {want!r}"
Issue-Key: arc-region-switch.start-plan-execution-reused-client-token-conflict-rejected|run#13|AssertionError|assert got == (
Issue-Key: arc-region-switch.execution-report-delivered-to-plan-bucket|run#26|AssertionError|assert location.startswith(folder) and location.endswith(".pdf"), (
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Trace-Services: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# GetPlanExecution pages stepStates AWS never pages, ListPlanExecutionEvents token refusal is miscoded, the client-token conflict is misworded, and execution reports are delivered as bare-key JSON instead of s3:// PDFs

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlanExecution

## Description
Five net-new root causes in the arc-region-switch crate, found by six failing behavioral checks. They are independent defects and each needs its own fix; close all five before submitting.

Related but NOT covering: the open issue 20261228T142221Z-arc-region-switch-argument-state-validation-refusals-answer-with-illegalargumentexception-where.md reclassifies the same IllegalArgumentException-vs-ValidationException refusal for CreatePlan, ListPlanExecutions and UpdatePlanExecutionStep only; Cause 3 below is a FOURTH call site (ListPlanExecutionEvents) that issue does not name, and Cause 2 is not a code-classification defect at all (AWS makes no refusal there to reclassify).

Cause 1 of 5 — GetPlanExecution trims stepStates to maxResults, so a read never reports the whole execution.
AWS: recorded behavior only, and it contradicts the model. Smithy: GetPlanExecution carries @paginated{inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: stepStates} and maxResults is GetPlanExecutionStepStatesMaxResults, range 1..100, default 100 — but the recording shows AWS returns EVERY step state of the execution whatever maxResults says, and issues NO nextToken: a three-step execution read with maxResults=1 still answers all three stepStates, in workflow order, and the response carries no nextToken member at all. The modeled pagination trait is inert for this operation's step states.
Emulator: pages the pinned step list and returns only the first page — a three-step execution read with maxResults=1 answers a single stepStates entry (the first step) and a nextToken.
Why: a client that reads an execution's progress with any maxResults below the step count sees only a prefix of the workflow and concludes the later steps do not exist; it also sees a nextToken AWS never sends, so a paginator written against AWS loops over pages real AWS does not produce, or a client that does not paginate silently drops steps.
Fix: the GetPlanExecution handler must project the execution's full step_states into the response and omit nextToken, instead of calling the shared page_after/page_size pagination helpers on them.
Traces: arc-region-switch.get-plan-execution-returns-every-step-state-without-next-token (read [('ApproveA','pendingApproval')] where all three steps were expected), arc-region-switch.get-plan-execution-max-results-out-of-range-rejected (maxResults=1 listed ['ApproveA']; the check's later maxResults 0/101 bound assertions never ran, so whether those refusals also diverge is unverified here).

Cause 2 of 5 — GetPlanExecution refuses a nextToken it never issued, where AWS ignores it.
AWS: recorded behavior only. Because AWS does not actually page stepStates (Cause 1), a nextToken value the service never issued is simply IGNORED: GetPlanExecution answers it with exactly the same body as a read with no token — same executionId, planArn, executionState, executionAction and the same full stepStates list — and again no nextToken member. The operation models only AccessDeniedException (403) and ResourceNotFoundException (404); no 400 is expected on this path at all.
Emulator: fails the call with error code IllegalArgumentException, HTTP 400, message "Failed to decrypt or deserialize the token: <nextToken>" ("Failed to decrypt or deserialize the token: " fixed text, trailing value copied from the request's nextToken).
Why: a client that carries a token forward from an unrelated read, or retries with a stale marker, gets a hard 400 where AWS answers the execution; the call is refused rather than merely mis-shaped, so no progress can be read at all. Note this is NOT fixed by re-coding the error as ValidationException — AWS raises no error here.
Fix: the GetPlanExecution handler must not validate or honour input.next_token (drop the next_token_key decode on this path) once stepStates is unpaginated.
Traces: arc-region-switch.get-plan-execution-ignores-unissued-next-token (botocore.errorfactory.IllegalArgumentException on GetPlanExecution).

Cause 3 of 5 — ListPlanExecutionEvents refuses an unissued nextToken with the wrong error code.
AWS: recorded behavior only (the model declares only AccessDeniedException 403 and ResourceNotFoundException 404 for ListPlanExecutionEvents, and nextToken is an unconstrained String). A page token the service never issued is refused with error code ValidationException, HTTP 400, message "Failed to decrypt or deserialize the token: <nextToken>" — "Failed to decrypt or deserialize the token: " is fixed text and the trailing value is the rejected nextToken copied verbatim from the request.
Emulator: refuses with the right status and the right message but error code IllegalArgumentException.
Why: a pagination loop that distinguishes a malformed or expired page marker (ValidationException -> restart the walk) from other 400s cannot classify the refusal, and generic retry wrappers treat the unrecognised code as retryable.
Fix: the ListPlanExecutionEvents handler's token-decode refusal path (the shared next_token_key error mapping as that operation uses it) must emit a ValidationException-coded 400.
Traces: arc-region-switch.list-plan-execution-events-unissued-next-token-rejected (got ('IllegalArgumentException', 'Failed to decrypt or deserialize the token: …'), expected ('ValidationException', same message)).

Cause 4 of 5 — StartPlanExecution's client-token ConflictException message is not AWS's sentence.
AWS: recorded behavior only for the wording; Smithy: StartPlanExecution.clientToken is @idempotencyToken, and ConflictException (httpError 409) is documented "The client token was already used with different client request parameters…". Reusing a clientToken with any different request parameter is refused with code ConflictException and the message "The clientToken '<clientToken>' was already used with different request parameters." — the fixed text is "The clientToken '" … "' was already used with different request parameters.", including the single quotes around the token and the terminating period; the only variable part is the clientToken value copied from the request.
Emulator: returns ConflictException (correct code and 409) with the message "The client token <clientToken> was already used with different request parameters" — "client token" as two words instead of the member name clientToken, no quotes around the token, and no trailing period.
Why: the message is part of the contract; a client or operator tooling that matches, logs or asserts on AWS's sentence (or extracts the quoted token from it) does not recognise the emulator's, and the rest of the idempotency contract the check exercises after this point — one execution kept in ListPlanExecutions, the first execution's comment unchanged, a new token starting a new execution once the first ends — is never verified.
Fix: the StartPlanExecution handler's client-token fingerprint-mismatch branch, where the ConflictException message is formatted.
Traces: arc-region-switch.start-plan-execution-reused-client-token-conflict-rejected.

Cause 5 of 5 — a generated execution report is delivered as a bare-key JSON object instead of an s3:// PDF named for the account, plan and execution.
AWS: recorded behavior only (Smithy: S3ReportOutput.s3ObjectKey is an unconstrained String documented "The S3 object key where the generated report is stored", and ReportConfiguration says Region switch "automatically generates a report after each plan execution"). For a plan whose reportConfiguration names bucketPath "<bucket>/<prefix>", the report of a completed execution is reported in generatedReportDetails[0].reportOutput.s3ReportOutput.s3ObjectKey as a FULL S3 URI of the form "s3://<bucket>/<prefix>/ExecutionReport-<accountId>-<planId>-<executionId with '/' replaced by '-'>-<suffix>.pdf" — fixed text "s3://", the configured bucket and prefix, the literal "ExecutionReport-", then the account id, the plan id portion of the plan ARN after ":plan/", and the execution id with its slash turned into a hyphen, all taken from the request and the plan's own configuration — and the object actually present at that key in the configured bucket is a PDF (its body begins with the bytes "%PDF-").
Emulator: reports a bare object key with no "s3://<bucket>/" prefix, built as "<prefix>/<plan name>/<executionId>.json" — the plan NAME instead of the ExecutionReport-<account>-<planId>-<execution> stem, and a ".json" document written with media type application/json instead of a PDF.
Why: a client that reads s3ReportOutput.s3ObjectKey and hands it to an S3 URI consumer, or parses the bucket out of it, gets a value that is not a URI and names no bucket; one that derives the account/plan/execution from the file name finds the plan's display name instead; and one that opens the delivered object as a PDF (the format AWS delivers) cannot read it.
Fix: the execution-report destination/key construction and the report document's serialization in the crate's execution-report state module — the key stem and extension, the s3:// URI returned in S3ReportOutput, and the document format written to the bucket.
Traces: arc-region-switch.execution-report-delivered-to-plan-bucket.

## Evidence
Cause 1:
  check arc-region-switch.get-plan-execution-returns-every-step-state-without-next-token
  expected: stepStates == [(step1,'pendingApproval'), (step2,'notStarted'), (step3,'notStarted')] for a read at maxResults=1
  actual:   AssertionError: at maxResults=1 the held execution read [('ApproveA', 'pendingApproval')], expected all three steps in workflow order
  check arc-region-switch.get-plan-execution-max-results-out-of-range-rejected
  expected: GetPlanExecution maxResults=1 lists every step of the execution
  actual:   AssertionError: GetPlanExecution maxResults=1 listed steps ['ApproveA']
  Source: services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/get_plan_execution.rs lines 208 and 229-236 (crate::state::page_size(Some(input.max_results)) + crate::state::page_after over execution.step_states), and line 262 returning next_token.
  Model: smithy_query(query="operation", operation="GetPlanExecution") -> paginated {inputToken nextToken, outputToken nextToken, pageSize maxResults, items stepStates}; errors only AccessDeniedException 403, ResourceNotFoundException 404.

Cause 2:
  check arc-region-switch.get-plan-execution-ignores-unissued-next-token
  expected: get_plan_execution(planArn=…, executionId=…, nextToken="page-marker-this-execution-never-issued") returns the SAME body as the read with no token and carries no nextToken
  actual:   botocore.errorfactory.IllegalArgumentException: An error occurred (IllegalArgumentException) when calling the GetPlanExecution operation: Failed to decrypt or deserialize the token: page-marker-this-execution-never-issued
  Source: get_plan_execution.rs lines 197-207 (crate::state::next_token_key(...).map_err(... IllegalArgumentException ...)).

Cause 3:
  check arc-region-switch.list-plan-execution-events-unissued-next-token-rejected
  expected: ('ValidationException', 'Failed to decrypt or deserialize the token: page-marker-this-execution-never-issued')
  actual:   ('IllegalArgumentException', 'Failed to decrypt or deserialize the token: page-marker-this-execution-never-issued')
  Status (400) and message match AWS; only the error code/shape diverges.

Cause 4:
  check arc-region-switch.start-plan-execution-reused-client-token-conflict-rejected
  expected: ("ConflictException", "The clientToken '<token>' was already used with different request parameters.")
  actual:   ('ConflictException', 'The client token <token> was already used with different request parameters')
  Source: services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/start_plan_execution.rs lines 291-301 (format!("The client token {token} was already used with different request parameters")).
  Model: smithy_query(query="shape", shape="ConflictException") -> httpError 409, members message/resourceId/resourceType.

Cause 5:
  check arc-region-switch.execution-report-delivered-to-plan-bucket
  expected: generatedReportDetails[0].reportOutput.s3ReportOutput.s3ObjectKey starts with "s3://<configured bucket>/<configured prefix>/", the file name starts "ExecutionReport-<account>-<planId>-<executionId with / -> ->-", the key is listable in the bucket, and the object body starts b"%PDF-"
  actual:   AssertionError: the report location 'switch-reports/<plan name>/<region>/<hex>.json' is not a PDF under 's3://<bucket>/switch-reports/' — a bare key, named for the plan, with a .json extension.
  Source: services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state/execution_reports.rs line 327 (key: format!("{prefix}{}/{}.json", plan.name, execution.execution_id)), line 255 (s3_object_key: Some(key.to_string()) — the bare key, no s3:// URI) and line 63 (REPORT_MEDIA_TYPE = "application/json"); the crate's own unit test at lines 626-665 asserts the "<prefix>/<plan>/<region>/<hex>.json" form.
  Note: the per-run bucket/plan/role names and the hex execution ids in the recorded strings are generated per environment and are not part of the requirement; the URI form, the name stem and the PDF format are.

## Steps to Reproduce
Setup used by causes 1-4: boot the emulator, point botocore at the arc-region-switch endpoint, create an IAM role the service can assume, then create an activePassive plan over two DISTINCT Regions whose activate workflow has three ManualApproval steps (ApproveA, ApproveB, ApproveC, timeoutMinutes=60), start an activate execution of it and wait until GetPlanExecution reports executionState 'pendingManualApproval'.

1. Cause 1: call get_plan_execution(planArn=<arn>, executionId=<eid>, maxResults=1). Only the first stepStates entry comes back and the response carries a nextToken; AWS answers all three step states in workflow order and no nextToken. Repeat with maxResults=100 for the contrast.
2. Cause 2: call get_plan_execution(planArn=<arn>, executionId=<eid>, nextToken="page-marker-this-execution-never-issued"). The call raises IllegalArgumentException 400 "Failed to decrypt or deserialize the token: page-marker-this-execution-never-issued"; AWS returns the same body as the token-less read.
3. Cause 3: call list_plan_execution_events(planArn=<arn>, executionId=<eid>, nextToken="page-marker-this-execution-never-issued"). Read ClientError.response["Error"]["Code"]: it is "IllegalArgumentException"; AWS returns "ValidationException" with the identical message.
4. Cause 4: create a plan with one ManualApproval step, call start_plan_execution(planArn=<arn>, targetRegion=<region>, action="activate", comment="first request", clientToken=<tok>), then call it again with the SAME clientToken but comment="second request". The ConflictException message reads "The client token <tok> was already used with different request parameters"; AWS words it "The clientToken '<tok>' was already used with different request parameters.".
5. Cause 5: create an S3 bucket and a role allowed s3:PutObject on it, create an activePassive plan with one ManualApproval step and reportConfiguration={"reportOutput":[{"s3Configuration":{"bucketPath":"<bucket>/switch-reports","bucketOwner":<account>}}]}, start an activate execution, approve the step, wait for executionState 'completed', then poll get_plan_execution until generatedReportDetails is non-empty. Read generatedReportDetails[0]["reportOutput"]["s3ReportOutput"]["s3ObjectKey"]: it is a bare "switch-reports/<plan name>/<executionId>.json" key, not "s3://<bucket>/switch-reports/ExecutionReport-<account>-<planId>-<execution>-….pdf", and the stored object is a JSON document rather than one beginning b"%PDF-".
6. Re-replay: arc-region-switch.get-plan-execution-returns-every-step-state-without-next-token, arc-region-switch.get-plan-execution-max-results-out-of-range-rejected, arc-region-switch.get-plan-execution-ignores-unissued-next-token, arc-region-switch.list-plan-execution-events-unissued-next-token-rejected, arc-region-switch.start-plan-execution-reused-client-token-conflict-rejected, arc-region-switch.execution-report-delivered-to-plan-bucket.
