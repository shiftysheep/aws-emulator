Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions__xray.start-execution-body-trace-header-places-a-standard-run-in-that-trace stepfunctions__xray.start-execution-body-trace-header-root-becomes-the-xray-trace-id stepfunctions__xray.start-execution-http-trace-header-wins-over-the-body-trace-header stepfunctions__xray.start-execution-trace-id-http-header-wins-over-the-body-trace-header stepfunctions__xray.start-execution-unsampled-trace-header-records-no-segment-until-sampled
Issue-Key: stepfunctions__xray.start-execution-body-trace-header-places-a-standard-run-in-that-trace|_run_traced#5|AssertionError|raise AssertionError(
Issue-Key: stepfunctions__xray.start-execution-body-trace-header-root-becomes-the-xray-trace-id|run#6|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions__xray.start-execution-http-trace-header-wins-over-the-body-trace-header|run#8|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions__xray.start-execution-trace-id-http-header-wins-over-the-body-trace-header|_start#11|AssertionError|raise AssertionError(
Issue-Key: stepfunctions__xray.start-execution-unsampled-trace-header-records-no-segment-until-sampled|_start#10|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions com.amazonaws.xray#AWSXRay
Issue-Commit: c9cb1dd612a8898acebccefc8a3333dbbdf5a958

# stepfunctions__xray: a Task state's optimized AWS SDK integration does not support the xray service, so every state machine calling arn:aws:states:::aws-sdk:xray:* fails with States.Runtime

> _Note: this issue was identified against the code base at commit `c9cb1dd612a8898acebccefc8a3333dbbdf5a958`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution (Task state with resource arn:aws:states:::aws-sdk:xray:getSamplingRules)

## Description
Cause 1 of 1: Step Functions' AWS SDK service integration (`arn:aws:states:::aws-sdk:<service>:<action>`) does not route to the xray service, so a Task state whose Resource is `arn:aws:states:::aws-sdk:xray:getSamplingRules` is never executed and the whole execution ends FAILED.

AWS: recorded behavior only for the integration routing itself — the Step Functions model has no per-service integration list; AWS Step Functions supports the AWS SDK integration for xray (the action maps onto the X-Ray GetSamplingRules API, which this emulator already implements and which the xray behavioral checks exercise directly). In the recording the state machine runs that Task to completion and the execution ends SUCCEEDED, after which the execution's X-Ray trace is asserted.

Emulator: the execution ends FAILED with error 'States.Runtime' and cause "state 'ReadSampling': 'arn:aws:states:::aws-sdk:xray:getSamplingRules' names an integration with 'xray', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it" — an emulator-authored message that is not AWS wording for any error class.

Why: every state machine that reads X-Ray through the AWS SDK integration fails outright, and because the execution never reaches a terminal success, all five trace-header-propagation behaviors these checks grade (body trace header starts the trace, HTTP X-Amzn-Trace-Id header wins over the body header, X-Ray trace id header wins over the body header, an unsampled root records no segment until sampled, a body root becoming the execution's X-Ray trace id) are unobservable — the trace-context precedence rules cannot be verified at all.

Fix: the Step Functions Task-state AWS SDK integration dispatcher — the service registry it resolves `aws-sdk:<service>` against must include xray and route the camelCased action (getSamplingRules) to the X-Ray operation handler.

Traces: all five stepfunctions__xray checks below; each fails on the same Task state 'ReadSampling'.

## Evidence
Expected: the execution with a Task whose Resource is `arn:aws:states:::aws-sdk:xray:getSamplingRules` runs that state and ends SUCCEEDED, so the trace-header assertions that follow can be graded.
Actual: AssertionError: the traced execution ended 'FAILED': 'States.Runtime' "state 'ReadSampling': 'arn:aws:states:::aws-sdk:xray:getSamplingRules' names an integration with 'xray', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it" — identical on all five checks.

## Steps to Reproduce
1. CreateStateMachine with tracingConfiguration.enabled=true and a Task state 'ReadSampling' whose Resource is `arn:aws:states:::aws-sdk:xray:getSamplingRules`.
2. StartExecution (with or without a trace header in the body or the HTTP headers).
3. DescribeExecution: status is FAILED with error States.Runtime and the cause above; AWS runs the state and the execution succeeds.
