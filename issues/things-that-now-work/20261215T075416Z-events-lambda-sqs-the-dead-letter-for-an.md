Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__lambda__sqs.eventbridge-sqs-target-missing-queue-policy-dlq
Issue-Key: events__lambda__sqs.eventbridge-sqs-target-missing-queue-policy-dlq|run#20|AssertionError|assert (error_code, error_message) == ("NO_RESOURCE", expected_message), (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: aa2eccf705b86361bdeb94c2f2e35059750b710b

# events__lambda__sqs: the dead letter for an SQS target with no queue policy carries ERROR_CODE=NO_PERMISSIONS and a 403 AccessDenied message instead of NO_RESOURCE and SQS's NonExistentQueue sentence

> _Note: this issue was identified against the code base at commit `aa2eccf705b86361bdeb94c2f2e35059750b710b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in one failing check the suite lists under `events__lambda__sqs`.

Cause 1 of 1: when an EventBridge rule's SQS target has no resource policy, the dead letter EventBridge writes to the target's DeadLetterConfig queue is classified as a PERMISSION failure with a 403 AccessDenied message, where AWS classifies it as a MISSING-RESOURCE failure with SQS's 400 NonExistentQueue message. Failing check: events__lambda__sqs.eventbridge-sqs-target-missing-queue-policy-dlq (assertion at check line 89).

AWS: EventBridge assumes no role for an SQS rule target — the send is authorized solely by the destination queue's resource policy — and stamps the dead letter with ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): Target$DeadLetterConfig -> DeadLetterConfig — "Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)"; DeadLetterConfig$Arn — "The ARN of the SQS queue specified as the target for the dead-letter queue." The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. Smithy (sqs): SendMessage models InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), the KMS.* family, QueueDoesNotExist (httpError 400, awsQueryError `AWS.SimpleQueueService.NonExistentQueue`), RequestThrottled(403) and UnsupportedOperation(400) — no AccessDenied is modeled on SendMessage, so a 403/AccessDenied in SQS's name is not a refusal SQS can return. The recording requires, for a target queue that exists but authorizes events.amazonaws.com nothing:
  ERROR_CODE    = the fixed token `NO_RESOURCE`
  ERROR_MESSAGE = the fixed sentence `The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)` — all of it fixed text, including the parenthesised Service / Status Code / Error Code / Proxy fields; only `<id>` is the per-call request id of the failed send, a per-run value and not part of the requirement
  TARGET_ARN / RULE_ARN = the failing target's and rule's ARNs from state
The queue is not missing: the check's repair leg grants the queue policy and the next event is delivered to that very queue.

Emulator: the dead letter arrives with correct body and ARNs, but ERROR_CODE='NO_PERMISSIONS' and ERROR_MESSAGE='User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'.

Why: ERROR_CODE/ERROR_MESSAGE are the only signals telling an operator or a redrive tool why the delivery failed. A consumer branching on NO_RESOURCE never fires, and one parsing the status/code pair out of the message reads 403/AccessDenied where AWS reports 400/AWS.SimpleQueueService.NonExistentQueue.

Fix: the EventBridge rule-target delivery failure path that classifies a failed send and fills the dead-letter ERROR_CODE/ERROR_MESSAGE attributes, together with the SQS SendMessage authorization refusal it records.

CONFLICT a fixer MUST resolve — do NOT flip the classifier globally: elbv2__events__sqs.xsvc-elbv2-1-unpermitted-queue-target-routes-event-to-dead-letter-queue and redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive currently PASS and require the opposite pair (ERROR_CODE='NO_PERMISSIONS') for the same shape; see open issues 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md and 20261213T210549Z-redshift-sqs-a-custom-putevents-dead-lettered-for.md. A discriminator is needed, not a second global flip. Open issues 20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md and 20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md describe this same classification for other checks but do not carry this check's replay key.

Traces: events__lambda__sqs.eventbridge-sqs-target-missing-queue-policy-dlq (line 89).

## Evidence
Failing check events__lambda__sqs.eventbridge-sqs-target-missing-queue-policy-dlq, line 89:
  assert (error_code, error_message) == ("NO_RESOURCE", expected_message), (...)
  AssertionError: expected DLQ message attributes ERROR_CODE=NO_RESOURCE / ERROR_MESSAGE='The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)' for a target queue with no resource policy, got 'NO_PERMISSIONS' / 'User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'

(the queue ARN and Request ID in that output are per-run values; the fixed text is the sentence itself and the parenthesised Service / Status Code / Error Code / Proxy fields.)

Smithy (sqs) SendMessage errors: InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), KMS.*(400/403), QueueDoesNotExist(400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), RequestThrottled(403), UnsupportedOperation(400) — no AccessDenied.
Smithy (eventbridge) DeadLetterConfig$Arn: "The ARN of the SQS queue specified as the target for the dead-letter queue." The dead-letter message attributes are unmodelled — recorded behavior only.

## Steps to Reproduce
1. CreateQueue twice: a target queue left with NO resource policy and a DLQ.
2. SetQueueAttributes on the DLQ with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on the DLQ ARN.
3. PutRule on the default bus with EventPattern {"source":["sim2real.sqsdlqtest"],"detail-type":["Attempt"]}.
4. PutTargets with one target: {Id, Arn: <target queue arn>, DeadLetterConfig: {Arn: <dlq arn>}}.
5. PutEvents one matching entry.
6. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read the dead letter's attributes.
   Expected: ERROR_CODE='NO_RESOURCE' and ERROR_MESSAGE='The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)', with TARGET_ARN naming the unpermitted queue.
   Emulator: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence.
7. Confirm the target queue itself received nothing, then SetQueueAttributes granting events.amazonaws.com sqs:SendMessage and PutEvents again — the event is now delivered to that same queue.
