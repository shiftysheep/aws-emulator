Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__s3__sqs.eventbridge-dlq-on-target-failure
Issue-Key: events__s3__sqs.eventbridge-dlq-on-target-failure|run#19|AssertionError|assert dlq_attrs.get("ERROR_CODE", {}).get("StringValue") == "NO_RESOURCE", (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: aa2eccf705b86361bdeb94c2f2e35059750b710b

# events__s3__sqs: an EventBridge DLQ record for an unpermitted SQS target is stamped ERROR_CODE=NO_PERMISSIONS/403 AccessDenied instead of NO_RESOURCE/400 NonExistentQueue

> _Note: this issue was identified against the code base at commit `aa2eccf705b86361bdeb94c2f2e35059750b710b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in one failing check the suite lists under `events__s3__sqs`.

Cause 1 of 1: the dead letter EventBridge writes when a custom-bus rule's SQS target does not authorize events.amazonaws.com is classified as a PERMISSION failure instead of a MISSING-RESOURCE failure. Failing check: events__s3__sqs.eventbridge-dlq-on-target-failure (assertion at check line 112).

AWS: EventBridge assumes no role for an SQS rule target — the send is authorized solely by the destination queue's resource policy — and stamps the dead letter it writes to the target's DeadLetterConfig queue with ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): Target$DeadLetterConfig -> DeadLetterConfig / DeadLetterConfig$Arn — "The ARN of the SQS queue specified as the target for the dead-letter queue." The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. Smithy (sqs): SendMessage models no AccessDenied at all (InvalidAddress 404, InvalidMessageContents 400, InvalidSecurity 403, the KMS.* family, QueueDoesNotExist 400 with awsQueryError `AWS.SimpleQueueService.NonExistentQueue`, RequestThrottled 403, UnsupportedOperation 400), so a 403/AccessDenied in SQS's name is not a refusal SQS can return. For a target queue that exists but authorizes the service nothing the recording requires ERROR_CODE = the fixed token `NO_RESOURCE`, ERROR_MESSAGE = SQS's fixed NonExistentQueue sentence `The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)` (all fixed text; only `<id>` is the per-call request id, a per-run value), and RULE_ARN / TARGET_ARN taken from the failing delivery's rule and target in state.

Emulator: the dead letter arrives on the DLQ with the correct body, RULE_ARN and TARGET_ARN, but ERROR_CODE='NO_PERMISSIONS' and ERROR_MESSAGE='User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'.

Why: a consumer or redrive tool that branches on NO_RESOURCE — the documented symptom of the commonest EventBridge->SQS misconfiguration — never fires, and one that parses the status/error-code pair out of the message reads 403/AccessDenied where AWS reports 400/AWS.SimpleQueueService.NonExistentQueue, so failure triage takes the wrong branch.

Fix: the EventBridge rule-target delivery failure path that classifies a failed target send and fills the dead letter's ERROR_CODE/ERROR_MESSAGE attributes, together with the SQS SendMessage authorization refusal it records. The DLQ transport, body and ARN attributes are already right.

CONFLICT a fixer MUST resolve — do NOT flip the classifier globally: elbv2__events__sqs.xsvc-elbv2-1-unpermitted-queue-target-routes-event-to-dead-letter-queue and redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive currently PASS and require ERROR_CODE='NO_PERMISSIONS' for the same misconfiguration shape (open issues 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md and 20261213T210549Z-redshift-sqs-a-custom-putevents-dead-lettered-for.md were filed when the emulator answered NO_RESOURCE unconditionally). A discriminator is needed; a second global flip only moves the failure back.

Traces: events__s3__sqs.eventbridge-dlq-on-target-failure (line 112).

## Evidence
Failing check events__s3__sqs.eventbridge-dlq-on-target-failure, line 112:
  assert dlq_attrs.get("ERROR_CODE", {}).get("StringValue") == "NO_RESOURCE", (...)
  AssertionError: expected ERROR_CODE=NO_RESOURCE on the DLQ message, got {'ERROR_MESSAGE': {'StringValue': 'User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)', 'DataType': 'String'}, 'RULE_ARN': {'StringValue': 'arn:aws:events:<region>:<account>:rule/<bus>/<rule>', 'DataType': 'String'}, 'TARGET_ARN': {'StringValue': '<target queue ARN>', 'DataType': 'String'}, 'ERROR_CODE': {'StringValue': 'NO_PERMISSIONS', 'DataType': 'String'}}

Expected dead-letter attributes for a target queue that exists and authorizes events.amazonaws.com nothing:
  ERROR_CODE    = 'NO_RESOURCE'  (fixed token)
  ERROR_MESSAGE = 'The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)'  (all fixed text except the per-run Request ID)
  RULE_ARN / TARGET_ARN = correct in the emulator already

Smithy (sqs) SendMessage errors include QueueDoesNotExist (400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue') and no AccessDenied, so the emulator's 403/AccessDenied pair cannot come from SQS.

## Steps to Reproduce
1. CreateEventBus; CreateQueue twice — a rule target queue left with no policy allowing events.amazonaws.com, and a DLQ whose Policy allows Principal {"Service":"events.amazonaws.com"} sqs:SendMessage conditioned on the rule ARN.
2. PutRule on that bus; PutTargets with the target queue plus DeadLetterConfig {Arn: <dlq arn>}.
3. Cause a matching event to be published to the bus (the check drives it through an S3 notification).
4. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read the dead letter's attributes.
   Expected: ERROR_CODE='NO_RESOURCE' and ERROR_MESSAGE = SQS's NonExistentQueue sentence (Status Code 400 / AWS.SimpleQueueService.NonExistentQueue).
   Emulator: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence naming sqs:sendmessage on the target queue ARN.
5. Grant the target queue the policy and republish — delivery succeeds to that same queue, proving it existed all along.
