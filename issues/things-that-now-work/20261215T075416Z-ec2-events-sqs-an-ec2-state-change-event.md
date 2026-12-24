Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__events__sqs.xsvc-ec2-1-state-change-transformed-delivery-while-rejected-target-dead-letters
Issue-Key: ec2__events__sqs.xsvc-ec2-1-state-change-transformed-delivery-while-rejected-target-dead-letters|run#38|AssertionError|assert got_attrs.get("ERROR_CODE") == "NO_RESOURCE", (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: aa2eccf705b86361bdeb94c2f2e35059750b710b

# ec2__events__sqs: an EC2 state-change event dead-lettered for a target queue that grants EventBridge nothing is stamped ERROR_CODE=NO_PERMISSIONS instead of NO_RESOURCE

> _Note: this issue was identified against the code base at commit `aa2eccf705b86361bdeb94c2f2e35059750b710b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in one failing check the suite lists under `ec2__events__sqs`.

Cause 1 of 1: when one rule fans an EC2 Instance State-change Notification to a permitted target and to a target queue that grants EventBridge nothing, the dead letter written for the rejected target is classified as a PERMISSION failure instead of the MISSING-RESOURCE failure AWS records. Failing check: ec2__events__sqs.xsvc-ec2-1-state-change-transformed-delivery-while-rejected-target-dead-letters (assertion at check line 116).

AWS: EventBridge assumes no role for an SQS rule target — the send is authorized solely by the destination queue's resource policy — and stamps the dead letter it writes to the target's DeadLetterConfig queue with ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): Target$DeadLetterConfig -> DeadLetterConfig / DeadLetterConfig$Arn — "The ARN of the SQS queue specified as the target for the dead-letter queue."; Target$RetryPolicy -> RetryPolicy{MaximumRetryAttempts @range 0..185, MaximumEventAgeInSeconds @range 60..86400}. The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. Smithy (sqs): SendMessage models QueueDoesNotExist (httpError 400, awsQueryError `AWS.SimpleQueueService.NonExistentQueue`) and no AccessDenied at all, so a 403/AccessDenied in SQS's name is not a refusal SQS can return. For a target queue that exists but authorizes events.amazonaws.com nothing, the recording requires ERROR_CODE = the fixed token `NO_RESOURCE` and ERROR_MESSAGE = SQS's fixed NonExistentQueue sentence `The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)` (all fixed text except the per-run request id), with RULE_ARN / TARGET_ARN naming the failing delivery's rule and target from state.

Emulator: the dead letter is produced for every state the permitted sibling received, carries the original untransformed envelope and the correct RULE_ARN / TARGET_ARN, but ERROR_CODE='NO_PERMISSIONS' and ERROR_MESSAGE='User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <rejecting queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'.

Why: ERROR_CODE/ERROR_MESSAGE are the only fields that tell an operator or an automated redrive tool why a delivery failed. A consumer branching on NO_RESOURCE never fires, and one parsing the status/error-code pair out of the message reads 403/AccessDenied where AWS reports 400/AWS.SimpleQueueService.NonExistentQueue, so triage, alarming and redrive take the wrong branch on the fan-out failure path.

Fix: the EventBridge rule-target delivery failure path that classifies a failed target send and fills the dead-letter ERROR_CODE/ERROR_MESSAGE attributes, together with the SQS SendMessage authorization refusal it records. The dead-lettering itself, the untransformed body and the ARN attributes are already right.

CONFLICT a fixer MUST resolve — do NOT flip the classifier globally: elbv2__events__sqs.xsvc-elbv2-1-unpermitted-queue-target-routes-event-to-dead-letter-queue and redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive currently PASS and require ERROR_CODE='NO_PERMISSIONS' for the same misconfiguration shape (open issues 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md, 20261213T210549Z-redshift-sqs-a-custom-putevents-dead-lettered-for.md). A discriminator is needed, not a second global flip.

Traces: ec2__events__sqs.xsvc-ec2-1-state-change-transformed-delivery-while-rejected-target-dead-letters (line 116).

## Evidence
Failing check ec2__events__sqs.xsvc-ec2-1-state-change-transformed-delivery-while-rejected-target-dead-letters, line 116:
  assert got_attrs.get("ERROR_CODE") == "NO_RESOURCE", (...)
  AssertionError: a queue that grants EventBridge nothing is dead-lettered with ERROR_CODE 'NO_RESOURCE'; got {'ERROR_MESSAGE': 'User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <rejecting queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)', 'ERROR_CODE': 'NO_PERMISSIONS', 'RULE_ARN': 'arn:aws:events:<region>:<account>:rule/<rule>', 'TARGET_ARN': '<rejecting queue ARN>'}

The assertions before it passed: the permitted sibling target received exactly the rendered InputTemplate, the DLQ holds the ORIGINAL untransformed event for every state the sibling received, and RULE_ARN/TARGET_ARN name the rule and the rejecting target. Only the failure classification diverges.

Expected: ERROR_CODE='NO_RESOURCE' with SQS's NonExistentQueue sentence 'The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)' — all fixed text except the per-run Request ID.
Actual: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence naming sqs:sendmessage on the rejecting queue ARN (a per-run value that has no place in this message class).

Smithy (sqs) SendMessage errors: InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), KMS.*(400/403), QueueDoesNotExist(400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), RequestThrottled(403), UnsupportedOperation(400) — no AccessDenied is modeled on SendMessage.

## Steps to Reproduce
1. Create a VPC/subnet and RunInstances one t3.micro; wait for 'running'.
2. CreateQueue three times: a transformed-delivery target, a rejecting target left with NO resource policy, and a DLQ; SetQueueAttributes granting the rule sqs:SendMessage on the first and the DLQ only.
3. PutRule on the default bus with pattern {"source":["aws.ec2"],"detail-type":["EC2 Instance State-change Notification"],"detail":{"instance-id":[<instance>]}}.
4. PutTargets with two targets: {Id: tx, Arn: <permitted queue>, InputTransformer: ...} and {Id: rej, Arn: <rejecting queue>, DeadLetterConfig: {Arn: <dlq arn>}, RetryPolicy: {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}}.
5. StopInstances and wait for 'stopped' so state-change events are published.
6. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read each dead letter's attributes.
   Expected: ERROR_CODE='NO_RESOURCE' with SQS's NonExistentQueue sentence.
   Emulator: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence.
7. Confirm the rejecting queue itself received nothing.
