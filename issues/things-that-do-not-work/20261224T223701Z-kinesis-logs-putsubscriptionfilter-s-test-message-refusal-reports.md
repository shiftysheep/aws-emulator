Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records
Issue-Key: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records|run#22|AssertionError|assert got == expected, f"a filter whose role may not put records answered {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: a7c07355f8e806a465227d25e46d06001ac8a3e5

# kinesis__logs: PutSubscriptionFilter's test-message refusal reports an IAM authorization sentence instead of AWS's "Check if the given Kinesis stream is in ACTIVE state."

> _Note: this issue was identified against the code base at commit `a7c07355f8e806a465227d25e46d06001ac8a3e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: the InvalidParameterException message PutSubscriptionFilter returns when the delivery role may not kinesis:PutRecord to the destination stream is emulator-authored IAM-denial prose, not AWS's fixed sentence. Failing check ids: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records.

AWS: PutSubscriptionFilter synchronously puts a test message through the supplied roleArn to the destinationArn before it creates the filter. When that put is refused for any reason — including the assumed role holding no kinesis:PutRecord on the stream — CloudWatch Logs refuses the whole call with InvalidParameterException (Smithy: PutSubscriptionFilter errors include InvalidParameterException, client error, HTTP 400) and a message that is entirely fixed text with no variable parts: "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." AWS deliberately does not leak the principal, the resource ARN, or the denied action into this message; the underlying authorization detail is recorded behavior only and is never part of the wording. No filter is attached when the call is refused.

Emulator: the status (400) and the error code (InvalidParameterException) are right, but the message is rewritten as an STS/IAM denial: "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream-name> because no identity-based policy allows the kinesis:PutRecord action". Only the first sentence matches AWS; everything from "User:" onward is emulator-invented, and it interpolates the account id, the generated role name, the region and the generated stream name — values AWS never puts in this message.

Why: a client (or a CDK/Terraform/console workflow) that keys off this refusal to distinguish "stream not ready / delivery probe failed" from a genuine IAM AccessDenied sees a message no AWS SDK or runbook matches. Anything asserting on, logging, or parsing AWS's documented sentence breaks, and operators are pointed at an IAM diagnosis AWS never emits for this error class, while the emulator additionally discloses principal and resource detail that AWS withholds.

Fix: in the CloudWatch Logs PutSubscriptionFilter handler's destination-delivery probe — the branch that builds the InvalidParameterException after the test-message put to a Kinesis destination fails. It must emit the fixed sentence "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." for every delivery-probe failure, with no request- or state-derived substitutions, and keep refusing without attaching the filter (that part already matches).

Traces: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records — creates a PROVISIONED stream, a logs.amazonaws.com-trusted role with no kinesis policy, then PutSubscriptionFilter; the refusal's code matched and only the message diverged. Related but not covering: open issue 20261127T103003Z-iam-kinesis-kms-logs-putsubscriptionfilter-to-a-cmk.md concerns a CMK-grant case that is wrongly ACCEPTED, not this message wording.

## Evidence
Expected (AWS): ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.'), HTTP 400, and DescribeSubscriptionFilters lists no filter.
Actual (emulator): ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-sfk-268ee7d5ad7f/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:us-west-2:000000000000:stream/sim2real-xsvc-sfk-45668d2d3616 because no identity-based policy allows the kinesis:PutRecord action').
Fixed text required: the whole message. Values shown above that are NOT part of the template and must not appear at all: the account id, the assumed-role name, the region and the stream name (per-run values from the request/state).
Assertion: check_kinesis__logs_kinesis_subscription_filter_rejected_until_role_may_put_records.py line 115 — "a filter whose role may not put records answered (...), expected (...)".

## Steps to Reproduce
1. kinesis CreateStream(StreamName=S, ShardCount=1, StreamModeDetails={StreamMode: PROVISIONED}); wait stream_exists; read StreamARN from DescribeStreamSummary.
2. iam CreateRole(R) trusting logs.amazonaws.com via sts:AssumeRole, with NO inline/attached policy granting kinesis:PutRecord.
3. logs CreateLogGroup(G) and CreateLogStream(G, 'source').
4. logs PutSubscriptionFilter(logGroupName=G, filterName=F, filterPattern='', destinationArn=<StreamARN>, roleArn=<R arn>).
5. Observe the ClientError: code is InvalidParameterException (correct) but Message carries the 'User: ... is not authorized to perform: kinesis:PutRecord ...' continuation instead of 'Check if the given Kinesis stream is in ACTIVE state.'
