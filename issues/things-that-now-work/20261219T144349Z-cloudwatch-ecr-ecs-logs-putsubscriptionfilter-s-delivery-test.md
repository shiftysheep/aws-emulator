Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
Issue-Key: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver|run#17|AssertionError|assert bad_msg.startswith(prefix) and bad_msg.endswith(suffix), (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# cloudwatch__ecr__ecs__logs: PutSubscriptionFilter's delivery-test refusal for a role without kinesis:PutRecord regressed to the stream-state sentence instead of AWS's IAM authorization message (1 cause)

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
REOPENS 20261212T120140Z-cloudwatch-ecr-ecs-logs-putsubscriptionfilter-s-test-delivery.md: its fix left the call refused. The refusal itself (HTTP 400 / InvalidParameterException) is what AWS does here, but the message that fix was closed on has regressed to the wrong sentence, so this is the same cause coming back rather than a new defect. Related open issue 20261215T203040Z-kinesis-lambda-logs-putsubscriptionfilter-s-delivery-test-refusal.md describes the SAME surface in the OPPOSITE direction (it asserts the stream-state sentence is the requirement and the authorization sentence is the defect); it does not carry this check's replay key, and the suite marks this check neither OWNED nor ALREADY FILED. The two requirements cannot both hold: this check records a real AWS response whose authorization clause names a per-call assumed-role session, which only a recording of real CloudWatch Logs produces, so the authorization message is the behavior to serve for the no-kinesis:PutRecord class and the stream-state sentence must be reserved for a destination stream that is genuinely not ACTIVE.

ONE root cause, grounded in 1 failing check.

Cause 1 of 1: the PutSubscriptionFilter destination delivery-test refusal composes the generic "stream is not ACTIVE" sentence for a delivery role that has no kinesis:PutRecord grant, so the refusal names no principal, no action and no resource. Failing check for this cause: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

AWS: Smithy (com-amazonaws-cloudwatchlogs-logs-20140328, PutSubscriptionFilter) — input logGroupName (required, length 1-512, pattern ^[\.\-_/#A-Za-z0-9]+$), filterName (required, length 1-512, pattern ^[^:*]*$), filterPattern (required, length 0-1024), destinationArn and roleArn optional; modelled errors AccessDeniedException, InvalidOperationException, InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException, ThrottlingException (all client, httpError 400, defaulted) and ServiceUnavailableException (server, 500). The model carries no message text, so the sentence below is recorded behavior only. CloudWatch Logs validates a Kinesis destination synchronously at PutSubscriptionFilter time: it assumes the given roleArn and puts a test record on the stream. When that role's identity-based policy does not allow kinesis:PutRecord on the stream, the call is refused HTTP 400 with Error.Code InvalidParameterException and the message

  "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<session-name> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action"

Fixed text of that message: "Could not deliver test message to specified Kinesis stream. User: ", then " is not authorized to perform: kinesis:PutRecord on resource: ", then " because no identity-based policy allows the kinesis:PutRecord action". Variable parts, taken from the request and from emulator state: <account-id> (the caller's account), <role-name> (the last path element of the request's roleArn), <session-name> (the per-call assumed-role session CloudWatch Logs opens for the test delivery — a per-run value, not part of the requirement, which is why the check asserts only the prefix and suffix around it) and <stream-arn> (the request's destinationArn). The refused filter must also not be attached to the log group.

Emulator: the status and the error code are right (400 / InvalidParameterException) but the message is "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." for a stream that IS ACTIVE and a role that simply holds no kinesis:PutRecord grant. The authorization clause is absent entirely — no assumed-role principal, no action, no resource ARN, no "because no identity-based policy allows ..." tail. The check's positive control (an identical filter whose role IS granted kinesis:PutRecord on its own stream) is accepted and delivers, so the emulator does evaluate the grant well enough to decide the refusal; only the composed message diverges.

Why: the message is the only signal a client gets, and it points at the wrong cause. An operator or IaC tool wiring a subscription filter is told to check the stream's state — which is ACTIVE — and is never told that the delivery role is missing kinesis:PutRecord on that specific stream ARN, so the real remedy (attaching the policy) is never found. Automation and runbooks that key off the "is not authorized to perform: kinesis:PutRecord" clause to repair the role's policy never fire, and log-streaming pipelines stay silently unwired. It also makes the two distinct InvalidParameterException classes (unauthorised delivery role vs. a destination stream that is not ACTIVE) indistinguishable.

Fix: the logs PutSubscriptionFilter handler's destination validation — the test-delivery branch that evaluates the roleArn's identity-based policy against kinesis:PutRecord on the destinationArn must compose the authorization-denial message (the fixed text above, with the account id, role name, assumed-role session name and stream ARN filled in from the request and state) and must emit the ACTIVE-state sentence only when the destination stream is genuinely not ACTIVE. Guard the regression with both legs of the check so the wording does not flip back.

Traces: cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator: 390/530 passed (73.6%), 102 mismatched, 38 errored, bootstrap_signal false. Service heading cloudwatch__ecr__ecs__logs: 11/15 (73%), 1 failed (3 unloadable).

  #### [mismatch] cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver
  AssertionError: PutSubscriptionFilter must say 'Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/'<session>' is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action', got 'Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state.'

Expected (AWS): HTTP 400, Error.Code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account-id>:assumed-role/<role-name>/<session-name> is not authorized to perform: kinesis:PutRecord on resource: <stream-arn> because no identity-based policy allows the kinesis:PutRecord action".
Actual (emulator): HTTP 400, Error.Code InvalidParameterException, message "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state."
Fixed text vs. values: the sentence "Could not deliver test message to specified Kinesis stream. User: " / " is not authorized to perform: kinesis:PutRecord on resource: " / " because no identity-based policy allows the kinesis:PutRecord action" is the fixed template; the account id, the generated role name, the generated stream name/ARN and the assumed-role session name are per-run values filling it (the check deliberately asserts prefix+suffix only, since the session name is per call). The defect is the missing authorization clause, not any of those values.
Smithy consulted: logs-20140328 PutSubscriptionFilter input members/constraints and its modelled error set (InvalidParameterException, client, httpError 400 defaulted); the model states no message text, so the sentence is recorded behavior only.
Positive control in the same check passes: a second stream plus a role granted kinesis:PutRecord on it is accepted and the log event is delivered, so the emulator's grant evaluation reaches the right verdict and only the message text diverges.

## Steps to Reproduce
1. kinesis CreateStream (ShardCount=1) and wait until ACTIVE; note its StreamARN.
2. iam CreateRole trusting logs.amazonaws.com for sts:AssumeRole, with NO inline or attached policy — the role has no kinesis:PutRecord grant.
3. logs CreateLogGroup (default STANDARD class).
4. logs PutSubscriptionFilter(logGroupName=<group>, filterName=<name>, filterPattern="", destinationArn=<streamArn>, roleArn=<unpermitted role arn>).
5. Observe the refusal. Expected: HTTP 400 InvalidParameterException whose message starts "Could not deliver test message to specified Kinesis stream. User: arn:aws:sts::<account>:assumed-role/<role-name>/" and ends " is not authorized to perform: kinesis:PutRecord on resource: <streamArn> because no identity-based policy allows the kinesis:PutRecord action". Observed: "Could not deliver test message to specified Kinesis stream. Check if the given Kinesis stream is in ACTIVE state." although the stream is ACTIVE. Also confirm the refused filter is not attached to the log group (DescribeSubscriptionFilters).
6. Positive control (must keep passing): repeat with a second stream and a role granted kinesis:PutRecord on it — PutSubscriptionFilter is accepted and a PutLogEvents event arrives on that stream.
7. Re-replay cloudwatch__ecr__ecs__logs.logs-subscription-filter-without-permission-does-not-deliver to confirm the fix.
