Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records
Issue-Key: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records|run#22|AssertionError|assert got == expected, f"a filter whose role may not put records answered {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 4fb3a595e6ec79f4761a8999c4c37289565a6155

# logs PutSubscriptionFilter with a Kinesis destination: the InvalidParameterException message relays the downstream IAM authorization denial instead of AWS's fixed 'Check if the given Kinesis stream is in ACTIVE state.' sentence

> _Note: this issue was identified against the code base at commit `4fb3a595e6ec79f4761a8999c4c37289565a6155`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: when the roleArn handed to CloudWatch Logs cannot put records to the Kinesis destination, PutSubscriptionFilter is refused with the right code but a message the emulator composes from the Kinesis authorization denial.

Note: the open issue 20261231T002759Z-kinesis-lambda-logs-logs-putsubscriptionfilter-the-invalidparameterexception-for-a-delivery-role.md describes the same defect under the kinesis__lambda__logs service heading and carries only that heading's check in its replay key; it does not carry this check, so this one is filed separately. A fixer closing either should re-replay both.

AWS: Smithy (services/service-com-amazonaws-cloudwatchlogs-logs-20140328): PutSubscriptionFilter takes logGroupName/filterName/filterPattern (required) plus destinationArn and roleArn, returns Unit, and models InvalidParameterException as a client error with httpError 400. The model fixes no message text, so the text is recorded behavior only: when Logs assumes the supplied roleArn and its test record cannot be delivered to the Kinesis stream, the call is refused HTTP 400 / InvalidParameterException with the message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." Both sentences are FIXED text — the message has no variable parts; AWS deliberately names neither the principal, the action nor the resource, and the filter is not attached to the log group.

Emulator: the code (InvalidParameterException) and the first sentence are right, but the second sentence is replaced by the raw authorization denial: "User: <assumed-role-session-arn> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action", with the role-session ARN and stream ARN interpolated from the request and emulator state.

Why: a client that matches this message to tell an unreachable/inactive destination apart from other parameter problems never matches, so that branch does not fire; conversely, code that treats an "is not authorized to perform" sentence as an IAM-layer failure will mis-route what AWS reports as a Logs parameter refusal. The emulator also discloses the calling principal and the exact denied action/resource on a call where AWS withholds them.

Fix: the logs PutSubscriptionFilter handler's destination test-delivery validation — collapse any delivery failure against a Kinesis destination, including an authorization refusal returned by Kinesis, onto AWS's fixed second sentence rather than relaying the downstream denial. The 400 status, the InvalidParameterException code and the fact that the refused filter stays unattached are already correct; only the message body diverges, and the positive path (retry succeeding once the role is granted kinesis:PutRecord) must keep working.

Traces: kinesis__logs.kinesis-subscription-filter-rejected-until-role-may-put-records (mismatch).

## Evidence
Expected (AWS): HTTP 400, code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." — entirely fixed text; DescribeSubscriptionFilters on the group then lists nothing.

Actual (emulator), verbatim from the replay (check line 115): ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-sfk-c8e62ddd2b2e/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:us-west-2:000000000000:stream/sim2real-xsvc-sfk-3bc41b5b2523 because no identity-based policy allows the kinesis:PutRecord action').

Fixed vs. variable: AWS's message is 100% fixed text. In the emulator's message the role-session ARN and the stream ARN are values taken from the request and state — the account id, region, role name and stream name shown are this run's generated values and are not part of any requirement.

## Steps to Reproduce
1. Create a Kinesis stream (ShardCount 1, PROVISIONED) and wait for it to become ACTIVE; note its StreamARN.
2. Create an IAM role trusted by logs.amazonaws.com with NO kinesis:PutRecord permission.
3. Create a CloudWatch Logs log group and a log stream in it.
4. Call logs:PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern="", destinationArn=<stream ARN>, roleArn=<role ARN>).
5. Compare the refusal: AWS answers HTTP 400 InvalidParameterException "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."; the emulator substitutes the "User: ... is not authorized to perform: kinesis:PutRecord ..." sentence.
6. Confirm DescribeSubscriptionFilters on the group returns an empty list, then attach an inline policy granting kinesis:PutRecord on the stream to the role and retry step 4 — it must succeed and the filter must then be listed.
