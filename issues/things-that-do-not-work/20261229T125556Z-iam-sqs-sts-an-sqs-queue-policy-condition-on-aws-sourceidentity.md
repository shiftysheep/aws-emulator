Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sqs__sts.queue-policy-source-identity-condition-admits-chained-session-and-session-without-one-rejected
Issue-Key: iam__sqs__sts.queue-policy-source-identity-condition-admits-chained-session-and-session-without-one-rejected|_send_once_live#30|AssertionError|raise AssertionError(f"{who}: SendMessage refused for {budget_s:.0f}s, last {got!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sqs#AmazonSQS com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# An SQS queue policy condition on aws:SourceIdentity never admits the session that set it — SendMessage is denied for want of an identity-based policy

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
One cause.

Cause 1 of 1: the resource-based (queue) policy is not consulted when the caller is an assumed-role session, so an Allow conditioned on aws:SourceIdentity never grants the send.

AWS: a send by an assumed-role session is authorized by the UNION of identity-based and resource-based policy. A queue policy with Effect Allow for sqs:SendMessage conditioned on aws:SourceIdentity equal to the value the session set via AssumeRole(SourceIdentity=...) authorizes that session's SendMessage even with no identity-based grant; a chained session that carries the same source identity is admitted too, and a session without one is refused AccessDenied. Recorded behavior only; the recording shows the marked session's SendMessage succeeding.

Emulator: refuses the marked session for the whole propagation budget with AccessDenied and the message 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: sqs:sendmessage on resource: arn:aws:sqs:<region>:<account>:<queue> because no identity-based policy allows the sqs:sendmessage action' — i.e. it judges the call on the identity policy alone and never reaches the queue policy's SourceIdentity condition. Note the action is also rendered lower-case ("sqs:sendmessage"); AWS names the action in its modelled casing, "sqs:SendMessage".

Why: resource-policy-only access — the standard cross-account / delegated-session pattern for SQS — cannot work. Every workload that grants a queue to a session by queue policy is dead, and the misleading "no identity-based policy allows" reason sends an operator to fix the wrong policy.

Fix: the SendMessage authorization path — evaluate the queue's resource-based policy (including aws:SourceIdentity from the session) alongside the identity policy, and name the action with its modelled casing in the AccessDenied message.

Traces: iam__sqs__sts.queue-policy-source-identity-condition-admits-chained-session-and-session-without-one-rejected.

## Evidence
Expected (AWS): SendMessage by the session that set SourceIdentity succeeds under the queue policy's aws:SourceIdentity Allow.
Actual (emulator): refused for 10s, last ('AccessDenied', 'User: arn:aws:sts::000000000000:assumed-role/<role>/marked is not authorized to perform: sqs:sendmessage on resource: arn:aws:sqs:us-west-2:000000000000:<queue> because no identity-based policy allows the sqs:sendmessage action').

## Steps to Reproduce
1. Create a queue whose Policy allows sqs:SendMessage for the account's root with Condition StringEquals aws:SourceIdentity = "marked".
2. AssumeRole into a role with NO sqs permissions, passing SourceIdentity="marked".
3. Call SendMessage on the queue with those credentials: it is refused AccessDenied naming the absent identity-based policy.
