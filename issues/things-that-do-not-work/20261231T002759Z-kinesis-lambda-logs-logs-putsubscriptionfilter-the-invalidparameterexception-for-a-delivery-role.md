Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record
Issue-Key: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record|run#21|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 46b57964f8e6e86703eea7f5efc82212ec6615c5

# logs PutSubscriptionFilter: the InvalidParameterException for a delivery role that cannot put records relays an IAM authorization sentence instead of AWS's fixed "Check if the given Kinesis stream is in ACTIVE state." text

> _Note: this issue was identified against the code base at commit `46b57964f8e6e86703eea7f5efc82212ec6615c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: PutSubscriptionFilter's refusal message, when the roleArn handed to CloudWatch Logs cannot write to the Kinesis destination, is emulator-authored and discloses the IAM denial.

AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328): PutSubscriptionFilter takes logGroupName/filterName/filterPattern (required), destinationArn and roleArn, returns Unit, and models InvalidParameterException as a client error with httpError 400. The model says nothing about message text, so the message is recorded behavior only: when Logs assumes the supplied roleArn and its test record cannot be delivered to the Kinesis stream, the call is refused HTTP 400 / InvalidParameterException with the message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." Both sentences are FIXED text — this message has no variable parts at all; AWS deliberately does not name the principal, the action or the resource here, and the filter is not attached.

Emulator: the call is refused with the right code (InvalidParameterException) but the message is "Could not deliver test message to specified Kinesis stream. User: <assumed-role-session-arn> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action". The first sentence matches; the second is the raw IAM/Kinesis authorization denial substituted for AWS's fixed "Check if the given Kinesis stream is in ACTIVE state." sentence, with the role-session ARN and stream ARN interpolated from the request and state.

Why: a client that matches this message to tell an inactive/unreachable stream apart from anything else gets text AWS never sends, so the branch never fires; equally, code that treats the presence of an "is not authorized to perform" sentence as an IAM-layer error will mis-route a Logs parameter refusal. The emulator also discloses the calling principal and the exact denied action/resource on a call where AWS withholds them.

Fix: the logs PutSubscriptionFilter handler's destination test-delivery validation — any delivery failure against a Kinesis destination (including an authorization refusal returned by Kinesis) must be collapsed onto AWS's fixed second sentence rather than relaying the downstream denial text. The refusal's code (InvalidParameterException), its 400 status and the fact that the filter stays unattached are already right; only the message body diverges.

Traces: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record (mismatch) — the check asserts (code, message) == ("InvalidParameterException", "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.") and the emulator returned the authorization sentence instead. The same check then grants kinesis:PutRecord to the role and expects the retried PutSubscriptionFilter to succeed, so the fix must keep the positive path working.

## Evidence
Expected (AWS): HTTP 400, code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." — entirely fixed text; the refused filter is not attached to the log group.

Actual (emulator): HTTP 400, code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<feed-role>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream> because no identity-based policy allows the kinesis:PutRecord action". (The ARNs/names shown are this run's generated values filling the template, not part of the requirement.)

Replay assertion: check_kinesis__lambda__logs_function_group_subscription_rejected_while_feed_role_lacks_put_record.py line 161 — `assert (code, message) == ("InvalidParameterException", expected)` where expected = "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."

## Steps to Reproduce
1. Create a Kinesis stream with one shard and wait for it to become ACTIVE; note its StreamARN.
2. Create an IAM role trusted by logs.amazonaws.com (the subscription-delivery feed role) with NO kinesis:PutRecord permission attached.
3. Create a CloudWatch Logs log group.
4. Call logs:PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern="", destinationArn=<stream ARN>, roleArn=<feed role ARN>).
5. Observe the refusal: AWS answers InvalidParameterException with "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."; the emulator answers InvalidParameterException with the "User: ... is not authorized to perform: kinesis:PutRecord ..." sentence in place of the second sentence.
6. Confirm the filter is not attached (DescribeSubscriptionFilters on the group), then attach an inline policy granting kinesis:PutRecord on the stream to the feed role and retry step 4 — it must now succeed.
