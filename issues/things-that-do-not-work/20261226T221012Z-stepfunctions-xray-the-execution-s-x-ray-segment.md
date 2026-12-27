Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions__xray.start-execution-body-trace-header-places-a-standard-run-in-that-trace
Issue-Key: stepfunctions__xray.start-execution-body-trace-header-places-a-standard-run-in-that-trace|run#13|AssertionError|assert runs == {desc["executionArn"]}, (
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions com.amazonaws.xray#AWSXRay
Issue-Commit: 93851f42a2eed3ef9e2848a2332421c037702f0d

# stepfunctions__xray: the execution's X-Ray segment carries no `aws` block — `resource_arn` sits at the top level and holds the state-machine ARN instead of the execution ARN

> _Note: this issue was identified against the code base at commit `93851f42a2eed3ef9e2848a2332421c037702f0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Cause 1 of 1: a Standard execution of a tracing-enabled state machine publishes a segment whose AWS-resource identification is both in the wrong place and the wrong value.

AWS: Smithy — `TracingConfiguration$enabled` ("When set to `true`, X-Ray tracing is enabled"), `StartExecution$traceHeader` / `DescribeExecution$traceHeader` (shape `TraceHeader`, @length 0..256, @pattern `^\p{ASCII}*$`). The X-Ray SEGMENT DOCUMENT schema itself is not modelled, so for the document this is recorded behavior only: an X-Ray segment document carries an `aws` object — "information about the AWS resource on which your application served the request" — and `resource_arn` is a FIELD OF THAT `aws` OBJECT, holding "the ARN of the AWS resource running your application". For a Step Functions run that resource is the EXECUTION, so the `AWS::StepFunctions::StateMachine`-origin segment of a run carries `aws.resource_arn = <the execution ARN of the run this segment reports>` (the same ARN `StartExecution` returned and `DescribeExecution` reports as `executionArn`). The per-state subsegments beneath it do carry their own `aws` block — the emulator already gets that part right (`aws.operation` = `GetSamplingRules` / `GetCallerIdentity`, names `XRay` / `STS`), which is why only the segment-level block is at issue.

Emulator: the state-machine segment has NO `aws` member at all. `services/service-com-amazonaws-sfn-awsstepfunctions/src/state/xray_tracing.rs` builds the document with `"resource_arn": execution.state_machine_arn` as a TOP-LEVEL member of the segment, and puts the execution ARN only under `annotations.execution_arn`. So reading the documented location `aws.resource_arn` yields absent, and the one `resource_arn` that is present names the STATE MACHINE (`arn:<partition>:states:<region>:<account>:stateMachine:<name>`) rather than the execution (`arn:<partition>:states:<region>:<account>:execution:<stateMachineName>:<executionName>`). The replay fails on `assert runs == {desc["executionArn"]}` with `AssertionError: the state machine segment names 1 execution(s), not the one started with the caller's trace header` — the single collected value is the absent/non-execution one. Every other assertion of the check passes: the segment is present under the caller's `Root=` chain, `origin` is `AWS::StepFunctions::StateMachine`, `name` is the state machine name, and both Tasks' SDK subsegments are there.

Why: a client that reads a trace the documented way — segment `aws.resource_arn` — cannot attribute the segment to any resource, and a client that falls back to the misplaced top-level field attributes the run to the state machine. Two runs of the same state machine are then indistinguishable in the trace, so correlating a trace id back to one execution (the whole point of `StartExecution`'s `traceHeader`, and what the X-Ray console and service map key a Step Functions node's resource on) is impossible. Nothing is wrong with the run itself; only the trace is unusable for attribution.

Fix: the segment serializer for an execution's trace — `execution_segment` in `services/service-com-amazonaws-sfn-awsstepfunctions/src/state/xray_tracing.rs`. The segment document must carry an `aws` object whose `resource_arn` is `execution.arn` (the execution ARN), rather than a top-level `resource_arn` set to `execution.state_machine_arn`. The existing `annotations.execution_arn` is not a substitute: annotations are the filterable labels, not the resource identification.

Traces: stepfunctions__xray.start-execution-body-trace-header-places-a-standard-run-in-that-trace.

## Evidence
Check: stepfunctions__xray.start-execution-body-trace-header-places-a-standard-run-in-that-trace [mismatch]

Failure:
  File "check_stepfunctions__xray_start_execution_body_trace_header_places_a_standard_run_in_that_trace.py", line 182, in run
    assert runs == {desc["executionArn"]}, (
  AssertionError: the state machine segment names 1 execution(s), not the one started with the caller's trace header

where the check collects
  runs = {d.get("aws", {}).get("resource_arn") for d in machine_segments}
over every BatchGetTraces segment document with origin == "AWS::StepFunctions::StateMachine".

Expected (AWS): the segment carries
  {"origin": "AWS::StepFunctions::StateMachine", "name": "<state machine name>",
   "aws": {"resource_arn": "arn:<partition>:states:<region>:<account>:execution:<stateMachineName>:<executionName>"}, ...}
i.e. aws.resource_arn == the executionArn StartExecution returned for this run. (Partition, region, account, machine name and execution name are values of the request and of the emulator's state; the structure — an `aws` object whose `resource_arn` is the EXECUTION ARN — is the requirement.)

Actual (emulator), from services/service-com-amazonaws-sfn-awsstepfunctions/src/state/xray_tracing.rs lines 201-220:
    let mut document = json!({
        "trace_id": root,
        "id": ...mint_span_id(),
        "name": state_machine_name(&execution.state_machine_arn),
        "start_time": started,
        "end_time": ended,
        "origin": STATE_MACHINE_ORIGIN,
        "resource_arn": execution.state_machine_arn,   // <-- top level, and the MACHINE arn
        "error": outcome.error,
        "throttle": outcome.throttle,
        "fault": outcome.fault,
        "annotations": { "execution_arn": execution.arn, "status": execution.status },
    });
No `aws` member is ever inserted on the segment (only `parent_id` and `subsegments` are added below), so `aws.resource_arn` reads as absent while a stray top-level `resource_arn` names the state machine.

Contrast: the per-state subsegments DO carry a correct `aws` block — the check's `_sdk_calls` filter (`sub.get("namespace") == "aws"`) and the `{"GetSamplingRules", "GetCallerIdentity"} <= {c["aws"]["operation"]}` wait both succeed, as does `names == {machine_name}`. Only the segment-level AWS block diverges.

## Steps to Reproduce
1. iam:CreateRole with a trust policy for states.amazonaws.com, and PutRolePolicy granting xray:PutTraceSegments, xray:PutTelemetryRecords, xray:GetSamplingRules, xray:GetSamplingTargets, sts:GetCallerIdentity.
2. stepfunctions:CreateStateMachine with type=STANDARD, tracingConfiguration={"enabled": true}, roleArn=<that role>, and a two-Task definition:
   ReadSampling -> Resource arn:aws:states:::aws-sdk:xray:getSamplingRules, Next Identify
   Identify     -> Resource arn:aws:states:::aws-sdk:sts:getCallerIdentity, End true
3. root = "1-<epoch seconds, 8 hex>-<24 hex>"; call stepfunctions:StartExecution(stateMachineArn=<arn>, traceHeader=f"Root={root};Sampled=1").
4. Poll stepfunctions:DescribeExecution until status != RUNNING; it reaches SUCCEEDED and reports traceHeader back. Note executionArn.
5. Call xray:BatchGetTraces(TraceIds=[root]) and json-decode each Segments[].Document.
6. Select the documents with origin == "AWS::StepFunctions::StateMachine" and read document["aws"]["resource_arn"].
   Expected: the executionArn from step 4.
   Observed: there is no "aws" member on the segment at all; a top-level "resource_arn" holds the stateMachineArn instead, and the executionArn appears only under annotations.execution_arn.
