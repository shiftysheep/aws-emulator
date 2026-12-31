Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-reads-back-and-is-gone-after-stack-delete cloudformation__kinesisanalyticsv2.deploy-flink-delete-snapshot-with-a-mismatched-creation-timestamp-rejected cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-of-an-application-not-running-rejected
Issue-Key: cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-reads-back-and-is-gone-after-stack-delete|stack_outputs#31|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__kinesisanalyticsv2.deploy-flink-delete-snapshot-with-a-mismatched-creation-timestamp-rejected|run#32|AssertionError|assert code == "InvalidArgumentException" and message.startswith(
Issue-Key: cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-of-an-application-not-running-rejected|run#31|AssertionError|assert got == _REFUSED, f"handler reason {got!r}, expected {_REFUSED!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523
Issue-Commit: c5d1f2ebfb8c8fa146937414899dd58af3edf4fa

# cloudformation__kinesisanalyticsv2: 3 net-new causes — a stack Output is served without OutputValue, and the DeleteApplicationSnapshot / CreateApplicationSnapshot refusals carry emulator-authored text

> _Note: this issue was identified against the code base at commit `c5d1f2ebfb8c8fa146937414899dd58af3edf4fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
This bundle has 3 net-new root causes. All three must be closed before submitting. (The open issues 20261222T191105Z-kinesisanalyticsv2-5-net-new-causes-createsnapshot-skips-the.md and 20261226T150106Z-kinesisanalyticsv2-createsnapshot-refusing-a-name-held-by-a.md cover other snapshot causes and do not carry these replay keys.)

Cause 1 of 3 — DescribeStacks returns a stack Output entry with no OutputValue member.
AWS: Smithy: CloudFormation Output members OutputKey, OutputValue, Description, ExportName; for a settled stack every declared Output is returned with both OutputKey and OutputValue populated (recorded behavior for the value's presence — the model marks neither member required).
Emulator: for the stack that declares the KDA application's snapshot outputs, DescribeStacks returns an Outputs entry that has no OutputValue key at all, so reading o["OutputValue"] raises KeyError.
Why: every client that indexes stack outputs by key (the AWS CLI, CDK, SAM, any `aws cloudformation describe-stacks --query Stacks[0].Outputs`) breaks on a missing OutputValue instead of receiving the value, and an output cannot be consumed downstream.
Fix: the DescribeStacks serializer / the stack engine's output resolution for this stack's outputs — an output that is present must carry its resolved value, and one that cannot be resolved must not be emitted as a half-populated entry.
Traces: cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-reads-back-and-is-gone-after-stack-delete.

Cause 2 of 3 — DeleteApplicationSnapshot's creation-timestamp-mismatch refusal is reworded.
AWS: Smithy: DeleteApplicationSnapshot takes required ApplicationName, SnapshotName and SnapshotCreationTimestamp and declares InvalidArgumentException (HTTP 400). Recorded message for a timestamp that does not match the snapshot's: it begins `Snapshot '<SnapshotName>'` and ends ` has a different creation timestamp than the one provided. Please call DescribeSnapshot to fetch the current creation timestamp.` — the only variable part is the snapshot name taken from the request; the rest is fixed text.
Emulator: same error code (InvalidArgumentException) but the message reads `The snapshot with name: '<SnapshotName>' has a different creation timestamp than the one you provided. Please call DescribeSnapshot to fetch the valid creation timestamp.` — three divergences in fixed text: the `The snapshot with name:` prefix instead of `Snapshot`, `the one you provided` instead of `the one provided`, and `the valid creation timestamp` instead of `the current creation timestamp`.
Why: a client that matches on the refusal text (or a test asserting it) sees a message AWS never emits; the message is a requirement of the error class, not decoration.
Fix: the DeleteApplicationSnapshot handler's validation message in the kinesisanalyticsv2 service.
Traces: cloudformation__kinesisanalyticsv2.deploy-flink-delete-snapshot-with-a-mismatched-creation-timestamp-rejected.

Cause 3 of 3 — the CREATE_FAILED resource-handler reason for a snapshot of a non-RUNNING application carries only the bare sentence, without the SDK-rendered service context.
AWS: Smithy: CreateApplicationSnapshot declares InvalidApplicationConfigurationException (HTTP 400). Recorded reason surfaced by CloudFormation inside `Resource handler returned message: "..." (RequestToken: <id>, HandlerErrorCode: InvalidRequest)`: `Application is not in Running state. Please retry when the application is running. Response body: {"__type":"InvalidApplicationConfigurationException"} (Service: Kinesis Analytics V2; Operation: CreateSnapshot; Status Code: 400; Error Code: InvalidApplicationConfigurationException; Request ID: <id>)` — fixed text apart from the request id.
Emulator: the handler reason is only `Application is not in Running state. Please retry when the application is running.` (HandlerErrorCode InvalidRequest is correct). The `Response body: {"__type":...}` fragment and the `(Service: ...; Operation: ...; Status Code: ...; Error Code: ...; Request ID: ...)` suffix the AWS SDK appends are absent.
Why: operators and tooling read the service, operation, status code and error code out of that suffix to attribute a stack failure to the downstream call; without it a CloudFormation failure cannot be traced to the KDA refusal that caused it.
Fix: the CloudFormation resource handler that calls CreateApplicationSnapshot — render the downstream refusal the way the SDK does before putting it in ResourceStatusReason.
Traces: cloudformation__kinesisanalyticsv2.deploy-flink-enhanced-snapshot-of-an-application-not-running-rejected.

## Evidence
Replayed the behavioral suite against the booted emulator: service cloudformation__kinesisanalyticsv2 4/7, 3 failed, none owned by an open issue's replay key.

Cause 1: [error] ...deploy-flink-enhanced-snapshot-reads-back-and-is-gone-after-stack-delete — KeyError: 'OutputValue' raised by `return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}` on the DescribeStacks response.

Cause 2: [mismatch] ...deploy-flink-delete-snapshot-with-a-mismatched-creation-timestamp-rejected — AssertionError: DeleteSnapshot with a later creation time answered ('InvalidArgumentException', "The snapshot with name: 'sim2real-xsvc-flinkts-snap-<id>' has a different creation timestamp than the one you provided. Please call DescribeSnapshot to fetch the valid creation timestamp."); expected a message starting `Snapshot '<name>'` and ending ` has a different creation timestamp than the one provided. Please call DescribeSnapshot to fetch the current creation timestamp.`

Cause 3: [mismatch] ...deploy-flink-enhanced-snapshot-of-an-application-not-running-rejected — AssertionError: handler reason ('Application is not in Running state. Please retry when the application is running.', 'InvalidRequest'), expected ('Application is not in Running state. Please retry when the application is running. Response body: {"__type":"InvalidApplicationConfigurationException"} (Service: Kinesis Analytics V2; Operation: CreateSnapshot; Status Code: 400; Error Code: InvalidApplicationConfigurationException; Request ID: <id>)', 'InvalidRequest').

## Steps to Reproduce
1. Boot the emulator; point cloudformation and kinesisanalyticsv2 SDK clients at it.
2. CreateStack with an AWS::KinesisAnalyticsV2::Application (FLINK runtime, ApplicationSnapshotConfiguration SnapshotsEnabled=true, SnapshotMode ENHANCED_SNAPSHOTS) and Outputs naming the application; wait for CREATE_COMPLETE and call DescribeStacks — expect every Outputs entry to carry OutputKey and OutputValue, observe an entry with no OutputValue (cause 1).
3. StartApplication, wait for RUNNING, CreateApplicationSnapshot, DescribeApplicationSnapshot to read SnapshotCreationTimestamp, then DeleteApplicationSnapshot with that timestamp + 1 second — compare the InvalidArgumentException message with AWS's wording (cause 2).
4. With the application not in RUNNING state, provision/update the stack so CreateApplicationSnapshot is called and read the resource's UPDATE/CREATE_FAILED ResourceStatusReason — compare with the SDK-rendered message above (cause 3).
5. Re-replay the checks in trace_ids.
