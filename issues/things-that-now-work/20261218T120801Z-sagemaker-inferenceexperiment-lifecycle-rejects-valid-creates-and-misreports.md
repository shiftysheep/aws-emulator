Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-inference-experiment-against-missing-endpoint-error
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-inference-experiment-against-missing-endpoint-error sagemaker-inference-experiment-error-paths
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateInferenceExperiment|2xx->4xx|status
Issue-Key: sagemaker|DeleteInferenceExperiment|4xx->4xx|$.__type
Issue-Key: sagemaker|DeleteInferenceExperiment|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.Arn
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.CreationTime
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.EndpointMetadata
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.LastModifiedTime
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.ModelVariants
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.Name
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.RoleArn
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.Schedule
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.ShadowModeConfig
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.Status
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.StatusReason
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|$.Type
Issue-Key: sagemaker|DescribeInferenceExperiment|2xx->4xx|status
Issue-Key: sagemaker|DeleteInferenceExperiment|2xx->4xx|status
Issue-Key: sagemaker|DeleteInferenceExperiment|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4

# SageMaker InferenceExperiment lifecycle rejects valid creates and misreports errors

> _Note: this issue was identified against the code base at commit `64ad23ce675d5bcdcecb9d27bdf2de2d2b3492a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInferenceExperiment

## Description
This issue bundles SIX causes in the SageMaker inference-experiment surface. Causes 2-5 are downstream of cause 1 (the experiment is never created, so every later call 404s), but each is a separate assertion that must be re-replayed before this issue is closed; cause 6 is an independent message-wording defect on a genuinely absent experiment. No existing open issue covers any of them (a keyword search for 'inference-experiment' returns none).

Cause 1 of 6: CreateInferenceExperiment refuses a create whose EndpointName names an endpoint that is not yet serving.
AWS: Smithy: CreateInferenceExperiment input requires Name, Type, RoleArn, EndpointName, ModelVariants and ShadowModeConfig; its only modeled errors are ResourceInUse and ResourceLimitExceeded - there is no modeled error for an endpoint that cannot be reached, and nothing in the model requires EndpointName to resolve to a live endpoint at create time. Recorded behavior: the create is accepted with HTTP 200 and returns InferenceExperimentArn, and the experiment enters Status 'Creating' (Smithy: InferenceExperimentStatus = Creating|Created|Updating|Running|Starting|Stopping|Completed|Cancelled), later settling in 'Cancelled' with StatusReason 'Failed to fetch endpoint runtime details with reason: timed out after maximum retries'. Hypothesis: the emulator pre-validates endpoint existence at create time, which AWS defers to the asynchronous experiment state machine.
Emulator: answers HTTP 400 to the same request, so no inference experiment is recorded at all.
Why: a client that creates a shadow-mode experiment while its endpoint is still coming up gets a hard client error instead of an experiment ARN, so it cannot model the create-then-poll flow AWS implements; the failure also surfaces as a client-side 400 rather than as a terminal experiment status it can inspect.
Fix: the CreateInferenceExperiment handler and its input validation (the endpoint-existence precondition belongs in the asynchronous experiment state machine, not in create-time validation), plus the inference-experiment state that should record the Creating -> Cancelled transition with the StatusReason above.
Traces: fixture sagemaker-inference-experiment-against-missing-endpoint-error step setup#2 (expected status 200, got 400).

Cause 2 of 6: DeleteInferenceExperiment has no status guard and reports the wrong error class for an experiment that is still Creating.
AWS: Smithy: DeleteInferenceExperiment models ConflictException and ResourceNotFound. Recorded behavior: deleting an experiment whose Status is 'Creating' returns HTTP 400 with __type 'ValidationException' and message 'Cannot delete InferenceExperiment with status Creating.' - the fixed text is 'Cannot delete InferenceExperiment with status ' + '.', and the only variable part is the experiment's current Status value taken from state.
Emulator: returns HTTP 400 with __type 'ResourceNotFound' and Message 'Could not find inference experiment "<name>".' - wrong error type and wrong message, because no experiment exists to guard.
Why: a client cannot distinguish 'delete is not allowed yet, retry when the experiment leaves Creating' from 'this experiment does not exist'; the first is retryable, the second is terminal, and the emulator collapses them.
Fix: the DeleteInferenceExperiment handler - add the status precondition that refuses deletion of a non-terminal experiment with ValidationException and the message above.
Traces: fixture sagemaker-inference-experiment-against-missing-endpoint-error step task#3.

Cause 3 of 6: DescribeInferenceExperiment cannot see the experiment and so never reports its terminal state.
AWS: Smithy: DescribeInferenceExperiment returns required Arn, Name, Type, Status, EndpointMetadata and ModelVariants, plus optional Schedule, StatusReason, RoleArn, ShadowModeConfig, CreationTime and LastModifiedTime; its only modeled error is ResourceNotFound. Recorded behavior: HTTP 200 carrying the experiment record, with Status polling to 'Cancelled' and StatusReason 'Failed to fetch endpoint runtime details with reason: timed out after maximum retries' once the endpoint lookup gives up; EndpointMetadata echoes the EndpointName from the create request and ModelVariants echoes the submitted variants and their InfrastructureConfig.
Emulator: answers HTTP 400 with __type 'ResourceNotFound' and Message 'Could not find inference experiment "<name>".' for the whole polling window, so every output member is absent.
Why: a client polling for the experiment's outcome sees a not-found error forever instead of a terminal status and reason, so it cannot tell a failed experiment from a mistyped name.
Fix: the inference-experiment state (the record must exist once created) and the DescribeInferenceExperiment serializer that projects it.
Traces: fixture sagemaker-inference-experiment-against-missing-endpoint-error step task#4.

Cause 4 of 6: the same DescribeInferenceExperiment poll in teardown never reaches a terminal status.
AWS: as cause 3 - HTTP 200 with Status in ('Cancelled','Completed') once the experiment settles.
Emulator: HTTP 400 ResourceNotFound for the full poll (the poll was capped after 13 attempts with Status never set).
Why: teardown cannot wait for the experiment to settle before deleting it, so a client's cleanup path diverges from AWS's.
Fix: as cause 3.
Traces: fixture sagemaker-inference-experiment-against-missing-endpoint-error step teardown#5.

Cause 5 of 6: DeleteInferenceExperiment on the experiment it created fails instead of succeeding.
AWS: Smithy: DeleteInferenceExperiment returns HTTP 200 with the required InferenceExperimentArn for an experiment in a terminal state.
Emulator: HTTP 400 (ResourceNotFound), because the experiment was never recorded.
Why: cleanup of a created experiment fails, leaving a client unable to complete the lifecycle it started.
Fix: as cause 1/3 - the experiment must exist in state so delete can succeed and return its ARN.
Traces: fixture sagemaker-inference-experiment-against-missing-endpoint-error step teardown#6.

Cause 6 of 6: DeleteInferenceExperiment's not-found message does not use AWS's wording.
AWS: Smithy: ResourceNotFound carries a single Message member (FailureReason, max 1024) and is returned with HTTP 400. Recorded behavior for an experiment that genuinely does not exist: Message 'InferenceExperiment <name> not found for account <accountId>' - the fixed text is 'InferenceExperiment ' + ' not found for account ', with the experiment name taken from the request and the 12-digit account id from the caller's identity; there is no trailing period and the name is not quoted.
Emulator: same HTTP 400 and __type 'ResourceNotFound', but Message 'Could not find inference experiment "<name>".' - different fixed text, name quoted, account id omitted.
Why: clients and tests that match on AWS's not-found wording (and operators who expect the account id in the message) read the emulator's error as a different failure.
Fix: the DeleteInferenceExperiment handler's not-found error construction.
Traces: fixture sagemaker-inference-experiment-error-paths steps task#2 and task#3 (both DeleteInferenceExperiment on an absent experiment).

## Evidence
Cause 1 - sagemaker-inference-experiment-against-missing-endpoint-error#setup#2, CreateInferenceExperiment: expected status 200, actual 400.
Cause 2 - ...#task#3, DeleteInferenceExperiment: expected $.__type 'ValidationException' and $.message 'Cannot delete InferenceExperiment with status Creating.'; actual __type 'ResourceNotFound', Message 'Could not find inference experiment "sim2real-probe-sagemaker-infexp-95d1c3cc".'
Cause 3 - ...#task#4, DescribeInferenceExperiment: expected status 200 with Arn/Name/Status='Cancelled'/StatusReason='Failed to fetch endpoint runtime details with reason: timed out after maximum retries'/Type='ShadowMode'/RoleArn/EndpointMetadata/ModelVariants/ShadowModeConfig/Schedule/CreationTime/LastModifiedTime; actual status 400 {'__type':'ResourceNotFound','Message':'Could not find inference experiment "...".'} and every member missing.
Cause 4 - ...#teardown#5, DescribeInferenceExperiment: expected status 200 with Status in ['Cancelled','Completed']; actual 400 ResourceNotFound, poll capped at 180s after 13 attempts with no Status.
Cause 5 - ...#teardown#6, DeleteInferenceExperiment: expected status 200, actual 400.
Cause 6 - sagemaker-inference-experiment-error-paths#task#2 (and task#3), DeleteInferenceExperiment: expected $.Message 'InferenceExperiment sim2real-probe-sagemaker-no-such-experiment-ca772e28 not found for account 000000000000'; actual 'Could not find inference experiment "sim2real-probe-sagemaker-no-such-experiment-ca772e28".' (status 400 on both sides).
Names, ARNs and the account id above are this recording's values filling the message templates described in the description; they are not themselves requirements.

## Steps to Reproduce
1. Replay fixture sagemaker-inference-experiment-against-missing-endpoint-error: step setup#2 calls CreateInferenceExperiment (Type ShadowMode, two ModelVariants, ShadowModeConfig sampling 10%) naming an EndpointName that is not serving - AWS answers 200 with an InferenceExperimentArn, the emulator answers 400.
2. Step task#3 calls DeleteInferenceExperiment while the experiment is still Creating - expect ValidationException 'Cannot delete InferenceExperiment with status Creating.'
3. Steps task#4 and teardown#5 poll DescribeInferenceExperiment - expect 200 and Status settling to Cancelled with StatusReason 'Failed to fetch endpoint runtime details with reason: timed out after maximum retries'.
4. Step teardown#6 calls DeleteInferenceExperiment on the settled experiment - expect 200 with InferenceExperimentArn.
5. Replay fixture sagemaker-inference-experiment-error-paths steps task#2/task#3: DeleteInferenceExperiment for a name that was never created - expect 400 ResourceNotFound with Message 'InferenceExperiment <name> not found for account <accountId>'.
