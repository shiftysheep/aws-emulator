Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue__iam__kinesisanalyticsv2__logs.deploy-kda-streaming-mode-on-zeppelin-runtime-rejected
Issue-Key: cloudformation__glue__iam__kinesisanalyticsv2__logs.deploy-kda-streaming-mode-on-zeppelin-runtime-rejected|run#24|AssertionError|assert got == _REJECTED, f"Application reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: c5d1f2ebfb8c8fa146937414899dd58af3edf4fa

# The CREATE_FAILED handler reason for a KDA application whose ApplicationMode does not fit its runtime omits the SDK-rendered service context suffix

> _Note: this issue was identified against the code base at commit `c5d1f2ebfb8c8fa146937414899dd58af3edf4fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This issue has 1 net-new root cause.

Cause 1 of 1 — the resource-handler failure reason stops at the service sentence and drops the `(Service: ...)` suffix the AWS SDK appends.
AWS: Smithy: CreateApplication declares InvalidArgumentException (HTTP 400) for a configuration the runtime does not accept. Recorded reason inside CloudFormation's `Resource handler returned message: "..." (RequestToken: <id>, HandlerErrorCode: InvalidRequest)` for ApplicationMode STREAMING on a ZEPPELIN runtime: `Invalid configuration provided. ApplicationMode '<mode>' is not applicable to runtime environment : <runtime> (Service: KinesisAnalyticsV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)` — the mode and runtime come from the request, the request id and attempt count are per-run, and everything else is fixed text.
Emulator: the reason is only `Invalid configuration provided. ApplicationMode 'STREAMING' is not applicable to runtime environment : ZEPPELIN-FLINK-3_0`; the HandlerErrorCode (InvalidRequest) and the leading sentence match, but the `(Service: KinesisAnalyticsV2, Status Code: 400, Request ID: <id>)` and `(SDK Attempt Count: <n>)` groups are missing.
Why: the suffix is how an operator attributes a stack failure to the downstream API call — service, HTTP status, error code and request id all come from it; stripped of it, a CloudFormation ResourceStatusReason cannot be correlated with the service call that produced it, and tooling that parses it finds nothing.
Fix: the CloudFormation resource handler for AWS::KinesisAnalyticsV2::Application — render a downstream refusal the way the AWS SDK renders it before storing it in ResourceStatusReason (same rendering the rest of the provisioner uses for other services).
Traces: cloudformation__glue__iam__kinesisanalyticsv2__logs.deploy-kda-streaming-mode-on-zeppelin-runtime-rejected.

## Evidence
Replayed the behavioral suite against the booted emulator: [mismatch] cloudformation__glue__iam__kinesisanalyticsv2__logs.deploy-kda-streaming-mode-on-zeppelin-runtime-rejected — AssertionError: Application reason ("Invalid configuration provided. ApplicationMode 'STREAMING' is not applicable to runtime environment : ZEPPELIN-FLINK-3_0", 'InvalidRequest'), expected ("Invalid configuration provided. ApplicationMode 'STREAMING' is not applicable to runtime environment : ZEPPELIN-FLINK-3_0 (Service: KinesisAnalyticsV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'InvalidRequest').

The reason was parsed out of the stack event with the standard pattern `Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)`, so the envelope and the handler error code are right and only the message body is short.

## Steps to Reproduce
1. Boot the emulator; point cloudformation and kinesisanalyticsv2 SDK clients at it.
2. CreateStack with an AWS::KinesisAnalyticsV2::Application whose RuntimeEnvironment is ZEPPELIN-FLINK-3_0 and whose ApplicationMode is STREAMING.
3. Wait for the stack to settle (CREATE_FAILED/ROLLBACK_COMPLETE) and read the application resource's CREATE_FAILED ResourceStatusReason.
4. Expect the message to end with `(Service: KinesisAnalyticsV2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)`; observe the bare sentence.
5. Re-replay the check in trace_ids.
