Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kinesis__lambda__logs.function-log-filter-to-stream-rejected-until-role-may-put-records
Issue-Key: iam__kinesis__lambda__logs.function-log-filter-to-stream-rejected-until-role-may-put-records|run#23|Timeout|assert (code, shaped) == ("InvalidParameterException", _NOT_PERMITTED), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 688c9d6ce53680c716d43ea9ddbe59fdce9569c3

# iam__kinesis__lambda__logs: the Kinesis-destination subscription-filter scenario never reaches a verdict — PutSubscriptionFilter's permission probe and the function's log delivery to the stream never settle

> _Note: this issue was identified against the code base at commit `688c9d6ce53680c716d43ea9ddbe59fdce9569c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1 — a CloudWatch Logs subscription filter pointing at a Kinesis stream neither refuses as AWS does nor delivers, so the scenario hangs (check: iam__kinesis__lambda__logs.function-log-filter-to-stream-rejected-until-role-may-put-records).
AWS: recorded behavior only. PutSubscriptionFilter validates the destination by delivering a test message with the supplied role, so while the role may not put records it is refused with InvalidParameterException and a message whose fixed text is "Could not deliver test message to specified Kinesis stream. User: <principal> is not authorized to perform: kinesis:PutRecord on resource: <stream> because no identity-based policy allows the kinesis:PutRecord action" — the variable parts are the role ARN taken from the request (<principal>) and the stream ARN taken from the request (<stream>); the same operation is also refused with "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." (fixed text, no variable part) while the stream is not ACTIVE. Once the role is allowed kinesis:PutRecord the filter is accepted, and the function's log events matching the pattern '"REPORT RequestId"' are then delivered to the stream as gzipped CloudWatch Logs records.
Emulator: the check is killed by the harness after 60 s with no verdict at all ('Error: Check timed out after 60.0s'), so neither the refusal nor the delivery can be graded. Hypothesis: the destination test-message probe is never performed (so the permission-dependent refusal never appears and the check waits for it), and/or log events are never delivered to the Kinesis destination once the filter is accepted, so the wait for the delivered records never resolves.
Why: a client wiring function logs to a Kinesis stream gets neither AWS's up-front, permission-grounded refusal (so a misconfigured role is silently accepted) nor the log records on the stream — the whole log-fan-out path is unobservable.
Fix: the logs PutSubscriptionFilter handler (destination validation via the test-message probe, including its InvalidParameterException texts) and the log-delivery path that writes matching events to a Kinesis destination.
Traces: the failing check below.

## Evidence
Replay detail for iam__kinesis__lambda__logs.function-log-filter-to-stream-rejected-until-role-may-put-records: 'Error: Check timed out after 60.0s' — the check produced no response-level verdict inside the harness budget. The check grades PutSubscriptionFilter's refusal text against the templates _NOT_PERMITTED ("Could not deliver test message to specified Kinesis stream. User: <principal> is not authorized to perform: kinesis:PutRecord on resource: <stream> because no identity-based policy allows the kinesis:PutRecord action") and _UNDELIVERABLE ("Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."), then waits for the function's '"REPORT RequestId"' events on the stream.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create a Kinesis stream and an IAM role trusted by logs that does NOT allow kinesis:PutRecord.
3. Call PutSubscriptionFilter on a Lambda function's log group with that stream as DestinationArn and that role — expect InvalidParameterException naming the role and the stream; observe what the emulator answers.
4. Grant kinesis:PutRecord to the role, re-put the filter, invoke the function, and read the stream for the gzipped CloudWatch Logs records of the matching REPORT events.
