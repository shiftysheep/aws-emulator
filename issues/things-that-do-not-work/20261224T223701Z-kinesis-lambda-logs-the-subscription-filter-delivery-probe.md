Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record
Issue-Key: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record|run#21|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: a7c07355f8e806a465227d25e46d06001ac8a3e5

# kinesis__lambda__logs: the subscription-filter delivery-probe refusal on a function log group carries an IAM-denial message instead of AWS's "Check if the given Kinesis stream is in ACTIVE state."

> _Note: this issue was identified against the code base at commit `a7c07355f8e806a465227d25e46d06001ac8a3e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: on a Lambda function's /aws/lambda/<fn> log group, PutSubscriptionFilter's refusal for a delivery role lacking kinesis:PutRecord uses emulator-authored IAM prose rather than AWS's fixed delivery-probe sentence. Failing check ids: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record.

AWS: before creating a subscription filter, CloudWatch Logs pushes a test message through roleArn to destinationArn. If that put fails — including when the role CloudWatch Logs assumes holds no kinesis:PutRecord on the stream — the call is refused with InvalidParameterException (Smithy: PutSubscriptionFilter declares InvalidParameterException, client error, HTTP 400) and the all-fixed message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." The message has no variable parts: the principal, the action and the resource are never interpolated (recorded behavior only for the underlying cause). The filter is not attached, and once the grant exists the identical call succeeds.

Emulator: code and HTTP status are correct, but the message continues past the first sentence with an invented authorization report: "... User: arn:aws:sts::<account>:assumed-role/<feed-role>/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:<region>:<account>:stream/<stream> because no identity-based policy allows the kinesis:PutRecord action". The account id, role name, region and stream name are substituted from the request and emulator state; AWS emits none of them here.

Why: a client cannot tell this delivery-probe refusal apart from a real AccessDenied, and any tooling that matches AWS's documented sentence (retry-until-IAM-propagates loops, CDK/CFN error mapping, operator runbooks) fails to recognise it. It also discloses principal and resource detail AWS intentionally withholds from this error class.

Fix: the CloudWatch Logs PutSubscriptionFilter handler's destination delivery-probe error path (the Kinesis-destination branch that formats the InvalidParameterException). Emit the fixed sentence verbatim for every probe failure and drop all request/state interpolation; keep the current refuse-without-attaching semantics.

Traces: kinesis__lambda__logs.function-group-subscription-rejected-while-feed-role-lacks-put-record — stream + logs.amazonaws.com-trusted feed role with no kinesis policy + /aws/lambda/<fn> group, then PutSubscriptionFilter; the check stopped at the message comparison (line 161), so the later grant/delivery assertions in that check were never reached and may hide further defects.

## Evidence
Expected (AWS): ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.') with HTTP 400 and no filter attached to the log group.
Actual (emulator): ('InvalidParameterException', 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-kp-feed-f5a8f2e6b1ad/CloudWatchLogsSubscriptionDelivery is not authorized to perform: kinesis:PutRecord on resource: arn:aws:kinesis:us-west-2:000000000000:stream/sim2real-xsvc-kp-36961b785d2b because no identity-based policy allows the kinesis:PutRecord action').
The entire required message is fixed text. The account id, assumed-role name, region and stream name in the actual message are per-run values from the request/state and are not part of any AWS template for this error.
Assertion: check_kinesis__lambda__logs_function_group_subscription_rejected_while_feed_role_lacks_put_record.py line 161 — "the filter was refused with (...)".

## Steps to Reproduce
1. iam CreateRole(feed) trusting logs.amazonaws.com (sts:AssumeRole), no kinesis permissions attached.
2. kinesis CreateStream(S, ShardCount=1); wait stream_exists; take StreamARN from DescribeStreamSummary.
3. logs CreateLogGroup('/aws/lambda/<fn>').
4. logs PutSubscriptionFilter(logGroupName='/aws/lambda/<fn>', filterName=F, filterPattern='', destinationArn=<StreamARN>, roleArn=<feed arn>).
5. Inspect Error.Message: it appends the 'User: ... is not authorized to perform: kinesis:PutRecord ...' text instead of ending with 'Check if the given Kinesis stream is in ACTIVE state.'
