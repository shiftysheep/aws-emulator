Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.create-guardrail-reused-client-token-changed-input-rejected bedrock.create-prompt-router-reused-client-token-changed-input-rejected bedrock.prompt-optimization-job-reused-client-token-new-name-rejected bedrock.evaluation-job-identical-token-replay-rejected-as-kms-conflict bedrock.automated-reasoning-test-case-reused-token-other-body-rejected bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job bedrock.create-model-invocation-job-duplicate-name-rejected bedrock.create-prompt-optimization-job-client-token-replay-returns-same-job-arn bedrock.create-prompt-router-replayed-client-token-returns-same-router bedrock.create-model-invocation-job-token-replay-returns-the-first-job bedrock.list-evaluation-jobs-item-matches-get-evaluation-job bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job bedrock.stop-model-invocation-job-bare-job-id-rejected bedrock.stop-already-stopped-prompt-optimization-job-rejected bedrock.prompt-optimization-more-than-ten-templates-rejected bedrock.prompt-optimization-steering-criteria-over-five-rejected bedrock.prompt-optimization-template-over-twenty-variables-rejected bedrock.prompt-optimization-template-with-lambda-metric-and-steering-criteria-rejected bedrock.stop-completed-batch-inference-job-rejected bedrock.prompt-optimization-input-file-over-size-limit-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.create-guardrail-reused-client-token-changed-input-rejected|_refusal#7|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {out!r}")
Issue-Key: bedrock.create-prompt-router-reused-client-token-changed-input-rejected|_refusal#10|AssertionError|raise AssertionError(f"the request was accepted where a refusal was expected: {out!r}")
Issue-Key: bedrock.prompt-optimization-job-reused-client-token-new-name-rejected|run#11|AssertionError|raise AssertionError(
Issue-Key: bedrock.evaluation-job-identical-token-replay-rejected-as-kms-conflict|run#10|AssertionError|raise AssertionError(f"the identical replay was accepted: {replay!r}")
Issue-Key: bedrock.automated-reasoning-test-case-reused-token-other-body-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call answered {sorted(result)!r}")
Issue-Key: bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job|run#18|AssertionError|assert second != first, "the request with a changed jobName returned the first job's ARN"
Issue-Key: bedrock.create-model-invocation-job-duplicate-name-rejected|_refusal#13|AssertionError|raise AssertionError("expected a refusal, but the create succeeded and returned a job")
Issue-Key: bedrock.create-prompt-optimization-job-client-token-replay-returns-same-job-arn|run#15|AssertionError|assert (code == "ConflictException" and message.startswith("Job with name '")
Issue-Key: bedrock.create-prompt-router-replayed-client-token-returns-same-router|run#16|AssertionError|assert got == expected, f"identical input under a new token: expected {expected!r}, got {got!r}"
Issue-Key: bedrock.create-model-invocation-job-token-replay-returns-the-first-job|_wait#17|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.list-evaluation-jobs-item-matches-get-evaluation-job|_wait#14|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job|_wait#17|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last read {last!r}")
Issue-Key: bedrock.stop-model-invocation-job-bare-job-id-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: bedrock.stop-already-stopped-prompt-optimization-job-rejected|run#18|AssertionError|assert message.startswith("Job ") and message.endswith(suffix), (
Issue-Key: bedrock.prompt-optimization-more-than-ten-templates-rejected|_error#11|AssertionError|raise AssertionError(f"the job was expected to be refused but was created: {result!r}")
Issue-Key: bedrock.prompt-optimization-steering-criteria-over-five-rejected|_error#11|AssertionError|raise AssertionError(f"the job was expected to be refused but was created: {result!r}")
Issue-Key: bedrock.prompt-optimization-template-over-twenty-variables-rejected|_error#11|AssertionError|raise AssertionError(f"the job was expected to be refused but was created: {result!r}")
Issue-Key: bedrock.prompt-optimization-template-with-lambda-metric-and-steering-criteria-rejected|run#16|AssertionError|raise AssertionError("a template with two evaluation methods was accepted")
Issue-Key: bedrock.stop-completed-batch-inference-job-rejected|run#12|AssertionError|assert ended == "Completed", f"the batch job ended {ended!r}, not Completed"
Issue-Key: bedrock|PutObject|413
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Bedrock client-token idempotency, duplicate-name conflicts and job lifecycle/limits diverge (10 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAdvancedPromptOptimizationJob

## Description
Ten net-new root causes in the Bedrock control plane around idempotency tokens, name conflicts, job state machines and request limits. All ten must be closed before submitting.

Cause 1 of 10: a reused client token with changed parameters is accepted.
AWS: replaying a create with the SAME client token but a different request body is refused - CreatePromptRouter answers ValidationException "The client token was already used with different parameters."; CreateEvaluationJob answers ConflictException "The request with same token already exist. You can't submit same request with [KmsKeyId] fields changed." (the bracketed member list is the set of members that differ, taken from the request); CreateGuardrail answers ConflictException; CreateAdvancedPromptOptimizationJob and CreateAutomatedReasoningPolicyTestCase refuse the replay rather than minting a second resource (recorded behavior for the latter three).
Emulator: each of those replays is accepted - HTTP 202 with a new guardrailId, HTTP 200 with a new promptRouterArn/jobArn, and a new ['policyArn','testCaseId'] - so the token is not stored with the request it was first used for.
Why: a client retrying with an edited body silently creates duplicate resources instead of being told its token is already bound, and loses the at-most-once guarantee it is paying for.
Fix: the shared client-token store used by these create handlers (record the token with a digest of the first request and compare on replay).
Traces: bedrock.create-guardrail-reused-client-token-changed-input-rejected, bedrock.create-prompt-router-reused-client-token-changed-input-rejected, bedrock.prompt-optimization-job-reused-client-token-new-name-rejected, bedrock.evaluation-job-identical-token-replay-rejected-as-kms-conflict, bedrock.automated-reasoning-test-case-reused-token-other-body-rejected

Cause 2 of 10: CreateModelInvocationJob treats the token as decisive when the job name changed.
AWS: reusing clientRequestToken under a DIFFERENT jobName starts a second, distinct job and returns a new jobArn.
Emulator: returns the first job's ARN, so the second job never exists.
Why: a client that reuses a token across logically different submissions loses one of its jobs without any error.
Fix: CreateModelInvocationJob handler's token/replay comparison.
Traces: bedrock.create-model-invocation-job-token-reused-under-another-name-starts-a-second-job

Cause 3 of 10: duplicate job names are accepted.
AWS: a second CreateModelInvocationJob with a jobName already in use is refused, and CreateAdvancedPromptOptimizationJob with a taken jobName under a FRESH client token is refused with ConflictException "Job with name '<jobName>' already exists" (fixed text; <jobName> is the request's name).
Emulator: both are accepted and a second job is created under the same name.
Why: name uniqueness is a contract clients build on (they look jobs up by name); the emulator lets two jobs share a name, so by-name reads become ambiguous.
Fix: CreateModelInvocationJob / CreateAdvancedPromptOptimizationJob name-uniqueness check in the job state.
Traces: bedrock.create-model-invocation-job-duplicate-name-rejected, bedrock.create-prompt-optimization-job-client-token-replay-returns-same-job-arn

Cause 4 of 10: CreatePromptRouter's duplicate-name refusal has the wrong code and message.
AWS: ConflictException "A router named <promptRouterName> already exists: <routerId>." - fixed text with the requested name and the existing router's id.
Emulator: ValidationException "Failed to create the resource because the prompt router with name <promptRouterName> already exists."
Why: ConflictException is retry-classified differently from ValidationException, and the existing router's id (which lets a client adopt it) is missing.
Fix: CreatePromptRouter conflict handling.
Traces: bedrock.create-prompt-router-replayed-client-token-returns-same-router

Cause 5 of 10: stopped jobs never reach a terminal status.
AWS: after StopModelInvocationJob / StopEvaluationJob a job passes through Stopping and settles in Stopped, and ListModelInvocationJobs / ListEvaluationJobs then agree with the Get on status.
Emulator: GetModelInvocationJob and GetEvaluationJob keep reporting status 'Stopping' indefinitely; the checks exhausted their budget with the job still Stopping.
Why: any client or waiter that blocks on a terminal state hangs forever, and dependent cleanup (delete after stop) can never run.
Fix: the model-invocation-job and evaluation-job state machines (Stopping -> Stopped transition).
Traces: bedrock.create-model-invocation-job-token-replay-returns-the-first-job, bedrock.list-evaluation-jobs-item-matches-get-evaluation-job, bedrock.list-model-invocation-jobs-item-matches-get-model-invocation-job

Cause 6 of 10: StopModelInvocationJob accepts a bare job id.
AWS: jobIdentifier must be the job ARN; a bare 12-character job id is refused.
Emulator: HTTP 200 with an empty body, i.e. the stop is applied.
Why: a client that passes an id where AWS demands an ARN passes here and fails against AWS.
Fix: StopModelInvocationJob input validation.
Traces: bedrock.stop-model-invocation-job-bare-job-id-rejected

Cause 7 of 10: the already-stopped message for prompt-optimization jobs is wrong.
AWS: StopAdvancedPromptOptimizationJob on a job already in Stopped is refused with the message "Job <jobArn> cannot be stopped because it is in Stopped status" - fixed text with the job ARN and the current status from state.
Emulator: "Advanced prompt optimization job: <jobArn> is already in a stopped state."
Why: clients matching the status-transition message cannot recognise the refusal.
Fix: StopAdvancedPromptOptimizationJob handler error text.
Traces: bedrock.stop-already-stopped-prompt-optimization-job-rejected

Cause 8 of 10: CreateAdvancedPromptOptimizationJob enforces none of its request limits.
AWS refuses each of these with ValidationException: more than ten prompt templates - "Number of prompt templates (<count>) exceeds limit of 10"; more than five steering criteria on an entry - "Entry <i> steeringCriteria count (<count>) exceeds limit of 5"; more than twenty input variables in a template - "Entry <i> inputVariables count (<count>) exceeds limit of 20"; and two evaluation methods on one entry - "Entry <i> must provide at most one of: steeringCriteria, customLLMJConfig, evaluationMetricLambdaArn". In each message the fixed text is the sentence; the entry index and counts come from the request.
Emulator: all four are accepted with HTTP 200 and a jobArn.
Why: jobs AWS would reject are started here, so a client never learns its request is over quota until it runs for real.
Fix: CreateAdvancedPromptOptimizationJob request validation.
Traces: bedrock.prompt-optimization-more-than-ten-templates-rejected, bedrock.prompt-optimization-steering-criteria-over-five-rejected, bedrock.prompt-optimization-template-over-twenty-variables-rejected, bedrock.prompt-optimization-template-with-lambda-metric-and-steering-criteria-rejected

Cause 9 of 10: a batch inference job over a valid input ends Failed.
AWS: a CreateModelInvocationJob whose input JSONL and output prefix are readable/writable runs to Completed, and stopping a Completed job is then refused.
Emulator: the job ends 'Failed' with the failure message "No model runs in this Amazon Bedrock Runtime emulator, so it serves no embedding inference for <modelId>.", so the Completed state and its stop-refusal are unreachable.
Why: every batch-inference success path is untestable and clients see a terminal Failed for well-formed work.
Fix: the model-invocation-job execution stage (the inference the job performs per record).
Traces: bedrock.stop-completed-batch-inference-job-rejected

Cause 10 of 10: S3 PutObject refuses a 50 MiB body with HTTP 413.
AWS: a single PutObject accepts an object far larger than 50 MiB (the service limit for one PUT is 5 GiB), which is how the over-the-limit prompt-optimization input is staged before CreateAdvancedPromptOptimizationJob is expected to refuse it.
Emulator: PutObject of a 50 MiB+1 body answers HTTP 413 "Request Entity Too Large", so the Bedrock-side size refusal is never reached.
Why: any client staging a large input object through the emulator is refused by the object store itself, which no AWS size rule justifies.
Fix: the PutObject handler's request-body size cap in the S3 emulator.
Traces: bedrock.prompt-optimization-input-file-over-size-limit-rejected

## Evidence
Cause 1: create-guardrail-reused-client-token-changed-input-rejected - HTTP 202, guardrailId 0000019dufnh; create-prompt-router-reused-client-token-changed-input-rejected - HTTP 200, promptRouterArn .../0000018y9alp, expected ('ValidationException', 'The client token was already used with different parameters.'); evaluation-job-identical-token-replay-rejected-as-kms-conflict - HTTP 202, jobArn .../00000146q32m, expected ('ConflictException', "The request with same token already exist. You can't submit same request with [KmsKeyId] fields changed."); prompt-optimization-job-reused-client-token-new-name-rejected - HTTP 200, jobArn .../0000015mr9u0; automated-reasoning-test-case-reused-token-other-body-rejected - answered ['policyArn', 'testCaseId'].
Cause 2: "the request with a changed jobName returned the first job's ARN".
Cause 3: create-model-invocation-job-duplicate-name-rejected - "expected a refusal, but the create succeeded and returned a job"; create-prompt-optimization-job-client-token-replay-returns-same-job-arn - a fresh clientToken over the same jobName answered ('accepted', 'another jobArn'), expected ConflictException "Job with name '<name>' already exists".
Cause 4: got ('ValidationException', 'Failed to create the resource because the prompt router with name <name> already exists.'), expected ('ConflictException', 'A router named <name> already exists: <routerId>.').
Cause 5: GetModelInvocationJob/GetEvaluationJob last read status 'Stopping' after the stop in all three checks ("the job reaching Stopped did not happen within ...").
Cause 6: StopModelInvocationJob(jobIdentifier=<bare 12-char id>) returned HTTP 200 with an empty body.
Cause 7: got 'Advanced prompt optimization job: <jobArn> is already in a stopped state.', expected 'Job <jobArn> cannot be stopped because it is in Stopped status'.
Cause 8: all four over-limit requests returned HTTP 200 with a jobArn; expected ValidationException with 'Number of prompt templates (11) exceeds limit of 10', 'Entry 0 steeringCriteria count (6) exceeds limit of 5', 'Entry 0 inputVariables count (21) exceeds limit of 20', 'Entry 0 must provide at most one of: steeringCriteria, customLLMJConfig, evaluationMetricLambdaArn'.
Cause 9: "the batch job ended 'Failed', not Completed".
Cause 10: botocore.exceptions.ClientError: An error occurred (413) when calling the PutObject operation: Request Entity Too Large (body = 50*1024*1024 + 1 bytes).

## Steps to Reproduce
Cause 1: create a guardrail / prompt router / prompt-optimization job / evaluation job / automated-reasoning test case with a client token, then repeat the call with the same token and a changed body.
Cause 2: CreateModelInvocationJob with clientRequestToken=T and name A, then the same token with name B.
Cause 3: CreateModelInvocationJob twice with the same jobName; CreateAdvancedPromptOptimizationJob twice with the same jobName and different clientTokens.
Cause 4: CreatePromptRouter with a name, then CreatePromptRouter with the same name and a fresh token.
Cause 5: start a model-invocation job and an evaluation job, Stop each, then poll Get* for a terminal status.
Cause 6: CreateModelInvocationJob, then StopModelInvocationJob with the bare 12-character id instead of the ARN.
Cause 7: CreateAdvancedPromptOptimizationJob, stop it, wait for Stopped, then stop it again.
Cause 8: CreateAdvancedPromptOptimizationJob with 11 templates / 6 steering criteria / 21 input variables / both steeringCriteria and evaluationMetricLambdaArn on entry 0.
Cause 9: CreateModelInvocationJob over a valid records.jsonl and poll GetModelInvocationJob to a terminal status.
Cause 10: s3.put_object with a 52,428,801-byte body.
