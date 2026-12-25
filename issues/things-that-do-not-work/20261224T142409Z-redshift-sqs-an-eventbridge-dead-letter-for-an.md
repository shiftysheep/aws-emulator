Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 42996883405deea271f613af3a6e5c912608e738

# redshift__sqs: an EventBridge dead letter for an SQS rule target that exists but grants events.amazonaws.com nothing is stamped ERROR_CODE=NO_RESOURCE / SQS NonExistentQueue instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `42996883405deea271f613af3a6e5c912608e738`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in the one failing check the suite lists under `### redshift__sqs` that is marked neither ALREADY FILED nor OWNED by an open issue (the two other failures in that section are OWNED by 20261204T022259Z-redshift-sqs-a-withevent-true-data-api-statement.md).

Cause 1 of 1: when an EventBridge rule's SQS target queue exists and is correctly addressed but its resource policy grants events.amazonaws.com nothing, the dead letter EventBridge writes to that target's DeadLetterConfig queue is classified as a MISSING-RESOURCE failure instead of a PERMISSION failure. Failing check id: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

AWS: EventBridge assumes no role for an SQS rule target — the send is authorized solely by the destination queue's resource policy — and stamps the dead letter it writes to the target's DeadLetterConfig queue with ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): Target$DeadLetterConfig -> DeadLetterConfig, DeadLetterConfig$Arn (ResourceArn, @length 1-1600) — "The ARN of the SQS queue specified as the target for the dead-letter queue"; the structure doc points at eb-rule-event-delivery.html#eb-rule-dlq. The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only: for a target queue that EXISTS but authorizes the service nothing, this recording requires ERROR_CODE = the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class for a target that does not exist), ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced, and RULE_ARN / TARGET_ARN taken from the failing delivery's rule and target in state (per-run values, not part of the requirement). Smithy (sqs): SendMessage models QueueDoesNotExist with httpError 400 and awsQueryError code `AWS.SimpleQueueService.NonExistentQueue` — the not-found class — so attributing this delivery failure to that error code reports a queue that is not missing as missing. The check's own repair leg proves the queue existed throughout: after SetQueueAttributes grants that rule sqs:SendMessage, the very next matching event is delivered to that same queue.

Emulator: the dead letter does arrive on the DLQ with the correct body and token, and RULE_ARN matches the rule, but the attribute set carries ERROR_CODE='NO_RESOURCE' (with, per the companion checks of this same shape, ERROR_MESSAGE='The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)' — every word and every parenthesised Service / Status Code / Error Code / Proxy field is fixed text, only <id> is the per-run request id).

Why: ERROR_CODE and ERROR_MESSAGE are the only fields that tell an operator or an automated redrive tool why a delivery failed. A consumer that branches on NO_PERMISSIONS — the signal to grant the queue policy, and the commonest EventBridge->SQS misconfiguration — never fires, while one that branches on NO_RESOURCE is sent to recreate a queue that exists and is addressed correctly, so triage, alarming and redrive all take the wrong branch. A client parsing the status/error-code pair out of the message also reads 400/AWS.SimpleQueueService.NonExistentQueue where AWS reports an authorization refusal.

Fix: EventBridge's rule-target delivery failure path that classifies a failed target send and fills the dead-letter ERROR_CODE / ERROR_MESSAGE attributes, together with the SQS SendMessage authorization refusal it records. The DLQ transport, the body and the RULE_ARN / TARGET_ARN attributes are already right.

CONFLICT a fixer MUST resolve — do NOT flip the classifier globally. The open issue 20261215T075416Z-events-s3-sqs-an-eventbridge-dlq-record-for.md requires the OPPOSITE pair (ERROR_CODE='NO_RESOURCE' with the NonExistentQueue sentence) for check events__s3__sqs.eventbridge-dlq-on-target-failure, and 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md requires NO_PERMISSIONS for elbv2__events__sqs.xsvc-elbv2-1-unpermitted-queue-target-routes-event-to-dead-letter-queue; the emulator currently answers NO_RESOURCE unconditionally, which is why this check and that elbv2 one fail together. A discriminator is needed; a global flip only moves the failure back to the events__s3__sqs check. Note also that several resolved issues claimed this exact classification fixed — most recently 20261222T110857Z-redshift-sqs-the-dead-letter-for-a-policy.md, and before it 20261208T123714Z, 20261120T233445Z, 20261120T050205Z and 20261103T130707Z — and the emulator answers NO_RESOURCE again, so the global-flip approach those fixes took is what keeps regressing.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), section `### redshift__sqs`.

[mismatch] redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
  File "check_redshift__sqs_sqs_dead_letter_queue_captures_failed_eventbridge_delivery_positive.py", line 61, in run
    assert error_code == "NO_PERMISSIONS", (...)
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'

Expected dead-letter message attributes for a rule target queue that exists and whose policy grants events.amazonaws.com nothing:
  ERROR_CODE    = 'NO_PERMISSIONS'   (fixed token)
  ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state
Actual:
  ERROR_CODE    = 'NO_RESOURCE'
  RULE_ARN and the captured body/token = correct (those assertions, at the lines above, passed)

The queue is not missing: the check's final leg grants the target queue a policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage conditioned on the rule ARN and republishes the same event shape, which is then delivered to that very queue.

Smithy (eventbridge) DeadLetterConfig$Arn: "The ARN of the SQS queue specified as the target for the dead-letter queue." (@length 1-1600). The dead-letter message attributes are unmodelled — recorded behavior only.
Smithy (sqs) SendMessage errors: QueueDoesNotExist (httpError 400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), InvalidAddress (404), InvalidMessageContents (400), InvalidSecurity (403), the KMS.* family, RequestThrottled (403), UnsupportedOperation (400) — so the not-found code cannot describe an authorization failure against a queue that exists.

Not requirements: the generated queue names and URLs, the rule name, the event tokens, message ids, request ids and timings of any one run.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

By hand:
2. CreateQueue twice: a DLQ and a rule target queue; leave the target queue with NO resource policy.
3. PutRule(Name=R, EventPattern={"source":["sim2real.dlqtest"],"detail-type":["DLQ Capture Test"]}, State='ENABLED').
4. SetQueueAttributes on the DLQ with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on the DLQ ARN, conditioned ArnEquals aws:SourceArn = R's ARN.
5. PutTargets(Rule=R, Targets=[{Id:'1', Arn:<target queue arn>, DeadLetterConfig:{Arn:<dlq arn>}, RetryPolicy:{MaximumRetryAttempts:0, MaximumEventAgeInSeconds:60}}]).
6. PutEvents one entry with Source 'sim2real.dlqtest', DetailType 'DLQ Capture Test' and a token in Detail.
7. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read the dead letter's attributes.
   Expected: ERROR_CODE='NO_PERMISSIONS' with the unauthorized-send refusal in ERROR_MESSAGE, RULE_ARN = R's ARN and TARGET_ARN = the target queue's ARN.
   Emulator: ERROR_CODE='NO_RESOURCE' (with the SQS NonExistentQueue sentence as ERROR_MESSAGE), RULE_ARN and body correct.
8. Confirm the policy-less target itself received nothing, then SetQueueAttributes granting the target queue the same events.amazonaws.com policy and PutEvents the same event shape again — the target now receives it, proving the queue existed and was addressed correctly all along.
