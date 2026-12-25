Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: fc1d69ad76e0ab0036c12e82e27f598176405d80

# redshift__sqs: the EventBridge dead letter for an SQS rule target whose policy grants events.amazonaws.com nothing is stamped ERROR_CODE=NO_RESOURCE instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `fc1d69ad76e0ab0036c12e82e27f598176405d80`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### redshift__sqs` that is marked neither ALREADY FILED nor OWNED (the other two failures in that section are OWNED by 20261204T022259Z-redshift-sqs-a-withevent-true-data-api-statement.md). The open issue 20261224T142409Z-redshift-sqs-an-eventbridge-dead-letter-for-an.md describes the same behavior but does not carry this check's replay key, so the replay reports the check as unowned; this filing re-grounds it in the current replay — a fixer should close both together and MUST read the conflict note at the end.

Cause 1 of 1: when an EventBridge rule's SQS target queue EXISTS and is addressed correctly but its resource policy grants events.amazonaws.com nothing, the dead letter written to that target's DeadLetterConfig queue is classified as a missing-resource failure rather than a permission failure. Failing check id: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

AWS: an SQS rule target is authorized solely by the destination queue's resource policy (EventBridge assumes no role for it), and EventBridge stamps the dead letter it writes to the target's DeadLetterConfig queue with the message attributes ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): DeadLetterConfig$Arn -> ResourceArn, @length 1-1600, "The ARN of the SQS queue specified as the target for the dead-letter queue"; the structure doc points at eb-rule-event-delivery.html#eb-rule-dlq. The dead-letter attribute VALUES are not modelled — recorded behavior only: for a target queue that exists but authorizes the service nothing, the recording requires ERROR_CODE to be the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class reserved for a target that does not exist), ERROR_MESSAGE to be the refusal the unauthorized sqs:SendMessage produced, and RULE_ARN / TARGET_ARN to be the failing delivery's rule and target ARNs taken from state (per-run values that fill the template, not part of it). Smithy (sqs): SendMessage models QueueDoesNotExist with httpError 400 and awsQueryError code `AWS.SimpleQueueService.NonExistentQueue` — the not-found class — so attributing this failure to that error cannot describe an authorization refusal against a queue that exists. The check itself proves the queue existed throughout: after SetQueueAttributes grants that rule sqs:SendMessage, the very next matching event is delivered to that same queue.

Emulator: the dead letter does arrive on the DLQ with the right body and token and the right RULE_ARN (those assertions pass), but the attribute set carries ERROR_CODE='NO_RESOURCE'; the suite's assertion fails with "expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'". Companion checks of this same shape show the paired ERROR_MESSAGE as the SQS NonExistentQueue sentence ("The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)" — every word and every parenthesised Service / Status Code / Error Code / Proxy field is fixed text, only <id> is the per-run request id).

Why: ERROR_CODE and ERROR_MESSAGE are the only fields telling an operator or an automated redrive tool why a delivery failed. A consumer branching on NO_PERMISSIONS — the signal to grant the queue policy, and the commonest EventBridge->SQS misconfiguration — never fires, while one branching on NO_RESOURCE is sent to recreate a queue that exists and is addressed correctly. A client parsing the status/error-code pair out of ERROR_MESSAGE reads 400/AWS.SimpleQueueService.NonExistentQueue where AWS reports an authorization refusal.

Fix: EventBridge's rule-target delivery-failure path — the classifier that decides the dead-letter ERROR_CODE/ERROR_MESSAGE pair from the failed target send — together with the SQS SendMessage authorization refusal it records for a policy-less queue. The DLQ transport, the captured body and the RULE_ARN attribute are already correct.

CONFLICT a fixer MUST resolve — do NOT flip the classifier globally. The open issue 20261215T075416Z-events-s3-sqs-an-eventbridge-dlq-record-for.md requires the OPPOSITE pair (NO_RESOURCE with the NonExistentQueue sentence) for its own check, and the emulator currently answers NO_RESOURCE unconditionally. A discriminator keyed on whether the target queue exists (missing -> NO_RESOURCE) versus exists-but-unauthorized (-> NO_PERMISSIONS) is what is needed; a global flip only moves the failure to that other check, which is why earlier fixes of this classification kept regressing.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1), section `### redshift__sqs`, 37/40 passed.

[mismatch] redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
  File "check_redshift__sqs_sqs_dead_letter_queue_captures_failed_eventbridge_delivery_positive.py", line 61, in run
    assert error_code == "NO_PERMISSIONS", (...)
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'

Expected dead-letter message attributes for a rule target queue that exists and whose policy grants events.amazonaws.com nothing:
  ERROR_CODE    = 'NO_PERMISSIONS'  (fixed token)
  ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state (per-run values)
Actual:
  ERROR_CODE    = 'NO_RESOURCE'
  body/token and RULE_ARN = correct (the preceding assertions on those passed)

The queue is not missing: the check's final leg grants the target queue a policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage conditioned ArnEquals aws:SourceArn = the rule ARN and republishes the same event shape, which is then delivered to that very queue.

Smithy (eventbridge) DeadLetterConfig$Arn: target ResourceArn, @length 1-1600, "The ARN of the SQS queue specified as the target for the dead-letter queue." The dead-letter message attributes themselves are unmodelled — recorded behavior only.
Smithy (sqs) SendMessage errors: QueueDoesNotExist (httpError 400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), InvalidAddress (404, 'InvalidAddress'), InvalidSecurity (403), InvalidMessageContents (400), the KMS.* family, RequestThrottled (403), UnsupportedOperation (400, 'AWS.SimpleQueueService.UnsupportedOperation') — the not-found code cannot describe an authorization failure against a queue that exists.

Not requirements: the generated queue names and URLs, the rule name, the event tokens, message ids, request ids and the timings of any one run.

## Steps to Reproduce
1. git_clone the repo, let the behavioral suite build and boot the emulator, then re-replay redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

By hand:
2. CreateQueue twice: a DLQ and a rule target queue; leave the target queue with NO resource policy.
3. PutRule(Name=R, EventPattern={"source":["sim2real.dlqtest"],"detail-type":["DLQ Capture Test"]}, State='ENABLED').
4. SetQueueAttributes on the DLQ with a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on the DLQ ARN, conditioned ArnEquals aws:SourceArn = R's ARN.
5. PutTargets(Rule=R, Targets=[{Id:'1', Arn:<target queue arn>, DeadLetterConfig:{Arn:<dlq arn>}, RetryPolicy:{MaximumRetryAttempts:0, MaximumEventAgeInSeconds:60}}]).
6. PutEvents one entry with Source 'sim2real.dlqtest', DetailType 'DLQ Capture Test' and a token in Detail.
7. ReceiveMessage the DLQ with MessageAttributeNames=['All'] and read the dead letter's message attributes.
   Expected: ERROR_CODE='NO_PERMISSIONS' with the unauthorized-send refusal in ERROR_MESSAGE, RULE_ARN = R's ARN, TARGET_ARN = the target queue's ARN.
   Emulator: ERROR_CODE='NO_RESOURCE' (paired with the SQS NonExistentQueue sentence as ERROR_MESSAGE); body, token and RULE_ARN correct.
8. Confirm the policy-less target received nothing, then SetQueueAttributes granting the target queue the same events.amazonaws.com policy and PutEvents the same event shape again — the target now receives it, proving the queue existed and was addressed correctly all along.
