Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.get-function-scaling-config-default-when-unset
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.get-function-scaling-config-default-when-unset|_poll_scaling_config#11|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 8337eca6af8a50042d40570b3efbc019dd48602c

# lambda: GetFunctionScalingConfig omits RequestedFunctionScalingConfig, so a version with no PutFunctionScalingConfig never reports the service-managed default

> _Note: this issue was identified against the code base at commit `8337eca6af8a50042d40570b3efbc019dd48602c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFunctionScalingConfig

## Description
One root cause, grounded in the single net-new failing check under the `lambda` heading. It is not marked ALREADY FILED or OWNED in the replay report, and the only neighbouring record, 20261209T162038Z-lambda-capacity-provider-and-scaling-config-fields-are.md, is resolved — a resolved issue never covers a failure.

Cause 1 of 1: the GetFunctionScalingConfig response is serialized without RequestedFunctionScalingConfig.
AWS:      Smithy: lambda GetFunctionScalingConfig, GET /2025-11-30/functions/{FunctionName}/function-scaling-config?Qualifier=, success 200; GetFunctionScalingConfigResponse members are FunctionArn, AppliedFunctionScalingConfig (FunctionScalingConfig) and RequestedFunctionScalingConfig (FunctionScalingConfig). Recorded behavior: on a Managed Instances version that was never given a PutFunctionScalingConfig, AWS answers 200 carrying BOTH configurations — RequestedFunctionScalingConfig holds the service-managed default (minimum 3 execution environments, no maximum) beside the applied one.
Emulator: 200 whose body carries only FunctionArn and AppliedFunctionScalingConfig ({"MinExecutionEnvironments": 3}); the RequestedFunctionScalingConfig member is absent from the response entirely.
Why:      a client reads RequestedFunctionScalingConfig to learn what was asked for versus what is in force — for example to decide whether a PutFunctionScalingConfig is still needed, or to show drift between requested and applied scaling. Against the emulator that member is missing, so a reader either KeyErrors or concludes no scaling configuration was ever requested, when AWS reports the service-managed default.
Fix:      the GetFunctionScalingConfig handler/serializer — it must emit RequestedFunctionScalingConfig, defaulting to the service-managed configuration (minimum 3 execution environments, no maximum) when no PutFunctionScalingConfig was ever made for that version.
Traces:   lambda.get-function-scaling-config-default-when-unset

## Evidence
Check lambda.get-function-scaling-config-default-when-unset:
  Expected: GetFunctionScalingConfig on a Managed Instances version with no PutFunctionScalingConfig returns RequestedFunctionScalingConfig (service-managed default: 3 minimum, no maximum) alongside AppliedFunctionScalingConfig.
  Actual:   HTTP 200, body keys ['AppliedFunctionScalingConfig', 'FunctionArn'] — "GetFunctionScalingConfig response missing RequestedFunctionScalingConfig"; AppliedFunctionScalingConfig == {'MinExecutionEnvironments': 3}.
  (The FunctionArn and RequestId in the recorded response are per-run values and are not part of the requirement; the missing member is.)

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Create a Managed Instances Lambda function, publish a version, and do NOT call PutFunctionScalingConfig.
3. Call GetFunctionScalingConfig(FunctionName=<fn>, Qualifier=<version>) and inspect the response members: AWS returns both AppliedFunctionScalingConfig and RequestedFunctionScalingConfig; the emulator returns only FunctionArn and AppliedFunctionScalingConfig.
