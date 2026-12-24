Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.put-function-scaling-config-then-capacity-provider-list-reflects
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.put-function-scaling-config-then-capacity-provider-list-reflects|_poll_until#23|TimeoutError|raise TimeoutError(f"Lambda managed-instances condition (last={last!r}): the run budget ended first; not graded")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: f1a60bc95e5651fb52e743146e3737e1383d6cf3

# lambda: GetFunctionScalingConfig never drops RequestedFunctionScalingConfig once the request is applied, so a managed-instances version never reports as settled

> _Note: this issue was identified against the code base at commit `f1a60bc95e5651fb52e743146e3737e1383d6cf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFunctionScalingConfig

## Description
ONE net-new root cause (Cause 1 of 1), grounded in one failing behavioral check of the lambda service. The check is not marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 1: an applied scaling request is never cleared from GetFunctionScalingConfig's RequestedFunctionScalingConfig, so the convergence signal never arrives.
Failing check id: lambda.put-function-scaling-config-then-capacity-provider-list-reflects.

AWS:      Smithy (services/service-com-amazonaws-lambda-awsgirapiservice): PutFunctionScalingConfig is PUT /2025-11-30/functions/{FunctionName}/function-scaling-config?Qualifier=, success 202, output FunctionState; GetFunctionScalingConfig is GET on the same URI, success 200, and GetFunctionScalingConfigResponse's members FunctionArn, AppliedFunctionScalingConfig and RequestedFunctionScalingConfig are all optional — RequestedFunctionScalingConfig is documented as 'The scaling configuration that was requested for the function', i.e. an outstanding request, not a copy of what is in force. Recorded behavior: after PutFunctionScalingConfig on a published version of a capacity-provider function, AWS converges to 200 with AppliedFunctionScalingConfig holding the requested floor/ceiling and RequestedFunctionScalingConfig ABSENT; its absence, not its equality with Applied, is how a client learns the change applied.
Emulator: GetFunctionScalingConfig converges to AppliedFunctionScalingConfig == the requested values but keeps RequestedFunctionScalingConfig populated with those same values indefinitely. The check polled the operation for 600 s and every read carried both members equal to {MinExecutionEnvironments: 1, MaxExecutionEnvironments: 2}. Status (200) and every other member match; the leftover member is the whole divergence.
Why:      every settle loop written against AWS ('poll GetFunctionScalingConfig until RequestedFunctionScalingConfig is gone') never terminates against the emulator, so a deploy or a drift display that waits for a scaling change to take effect hangs even though it already took effect, and a client can never tell an outstanding request from an applied one.
Fix:      the PutFunctionScalingConfig -> applied promotion in the function-scaling-config state, plus the GetFunctionScalingConfig handler/serializer that reads it: the requested configuration must be dropped when it is promoted to applied, instead of leaving both populated.
Related:  the open issue 20261224T064208Z-lambda-4-net-new-wire-causes-deletefunction-answers.md describes the same leftover member as its Cause 3 of 4 from the WIRE corpus (fixture lambda-function-scaling-config-published-version#task#18). It is open, it carries wire replay keys rather than this behavioral check id, and the replay report does not mark this check owned by it, so this behavioral check is not covered by it — closing one does not re-replay the other. The open issue 20261223T092349Z-lambda-getfunctionscalingconfig-omits-requestedfunctionscalingconfig-so-a-version-with.md asserts the opposite for a version that was never given a PutFunctionScalingConfig; the three must be reconciled in the same state transition.
Traces:   lambda.put-function-scaling-config-then-capacity-provider-list-reflects.

## Evidence
Behavioral suite replay against the emulator built from this checkout (3654/4305 passed, 84.9%; bootstrap_signal false).

[error] lambda.put-function-scaling-config-then-capacity-provider-list-reflects
  TimeoutError raised from the check's _poll_until at check line 134, called from run line 76:
  'Lambda managed-instances condition (last={... 'FunctionArn': 'arn:aws:lambda:<region>:<account>:function:<fn>:1', 'AppliedFunctionScalingConfig': {'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}, 'RequestedFunctionScalingConfig': {'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}}): the run budget ended first'
  The predicate being polled is `'RequestedFunctionScalingConfig' not in s`, over timeout_s=600.0 at 2 s intervals.
  Expected (recorded AWS): 200 whose body holds FunctionArn and AppliedFunctionScalingConfig {MinExecutionEnvironments: 1, MaxExecutionEnvironments: 2} and NO RequestedFunctionScalingConfig member.
  Actual: 200 whose body additionally holds RequestedFunctionScalingConfig {MinExecutionEnvironments: 1, MaxExecutionEnvironments: 2}, on every read for the whole 600 s.
  Everything before this point passed: the capacity provider reached Active, the function reported State=ActiveNonInvocable for $LATEST, PublishVersion succeeded, PutFunctionScalingConfig was accepted, and ListFunctionVersionsByCapacityProvider picked the published version up with no registration call. The function ARN, account, region and request id in the quoted body are per-run values and are not part of the requirement.

Model consulted: services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json — GetFunctionScalingConfig GET /2025-11-30/functions/{FunctionName}/function-scaling-config, 200, output {FunctionArn, AppliedFunctionScalingConfig, RequestedFunctionScalingConfig} all optional; PutFunctionScalingConfig PUT same URI, 202, output {FunctionState}.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point botocore at it.
2. Create a VPC/subnets/security group, an operator role and an execution role, then CreateCapacityProvider and wait for State=Active.
3. CreateFunction with a CapacityProviderConfig naming that provider; wait for the function to go active ($LATEST reports ActiveNonInvocable).
4. PublishVersion, then PutFunctionScalingConfig(FunctionName=<fn>, Qualifier='1', FunctionScalingConfig={'MinExecutionEnvironments': 1, 'MaxExecutionEnvironments': 2}).
5. Poll GetFunctionScalingConfig(FunctionName=<fn>, Qualifier='1') until RequestedFunctionScalingConfig is absent. Expect it to disappear once AppliedFunctionScalingConfig holds the requested values; observe it mirrored alongside Applied forever.
6. Re-replay lambda.put-function-scaling-config-then-capacity-provider-list-reflects; it must pass.
