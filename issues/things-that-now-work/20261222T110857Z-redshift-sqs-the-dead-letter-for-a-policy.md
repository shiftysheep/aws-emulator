Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: c99a7fac7ae9a29a13a8120f2abae230d2707e05

# redshift__sqs: the dead letter for a policy-less SQS rule target is stamped ERROR_CODE=NO_RESOURCE instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `c99a7fac7ae9a29a13a8120f2abae230d2707e05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause of service `redshift__sqs`, grounded in one failing behavioral check.

Cause 1 of 1: when an EventBridge rule's SQS target exists but its resource policy grants events.amazonaws.com nothing, the dead letter written to the target's DeadLetterConfig queue classifies the failure as a MISSING RESOURCE rather than a PERMISSION failure. Failing check: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

AWS: EventBridge assumes no role for an SQS target — the send is authorized solely by the destination queue's resource policy — and records why the delivery failed on the dead letter. Smithy (eventbridge) Target$DeadLetterConfig / DeadLetterConfig$Arn model only the queue itself ("Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue"); the dead-letter MESSAGE ATTRIBUTES are unmodelled, so their values are recorded behavior only. The recording requires, for a target queue that EXISTS and authorizes the service nothing: ERROR_CODE = the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class AWS uses when the target does not exist), ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced, and RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs taken from state (per-run values, not part of the requirement). Smithy (sqs) SendMessage models QueueDoesNotExist with awsQueryError `AWS.SimpleQueueService.NonExistentQueue` and httpError 400 — the not-found class — so attributing this failure to that code reports an existing, correctly addressed queue as missing.

Emulator: the dead letter arrives with the right body and RULE_ARN, but ERROR_CODE reads `NO_RESOURCE`. The queue is demonstrably not missing: the check's repair leg grants that same queue a policy allowing the rule's ARN sqs:SendMessage and the next identical event is delivered to it.

Why: ERROR_CODE and ERROR_MESSAGE are the only fields telling an operator or an automated redrive tool why a delivery failed. A consumer branching on `NO_PERMISSIONS` — the signal to fix the queue policy — never fires, and one branching on `NO_RESOURCE` is sent to recreate a queue that exists, so triage, alarming and redrive all take the wrong branch for the commonest EventBridge->SQS misconfiguration.

Fix: EventBridge's target-delivery failure classifier and the dead-letter ERROR_CODE / ERROR_MESSAGE attributes it writes, together with the SQS SendMessage authorization refusal it records (the rule-target delivery component — RULE_ARN, the body and the dead letter itself are already right). CONFLICT a fixer must resolve before changing anything: two open issues require the OPPOSITE pair (NO_RESOURCE with the NonExistentQueue sentence) for other checks of the same misconfiguration — 20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md and 20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md — so flipping the single global classifier will merely move the failure; a discriminator is needed. Related OPEN issue 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md reports the identical divergence from the elbv2__events__sqs check and does not carry this check's replay key, so this one is reported here and should be re-replayed with it; 20261215T075416Z-events-lambda-sqs-the-dead-letter-for-an.md and 20261215T075416Z-ec2-events-sqs-an-ec2-state-change-event.md sit on the same classifier.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

## Evidence
Failing check redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive ([mismatch]):

  File "check_redshift__sqs_sqs_dead_letter_queue_captures_failed_eventbridge_delivery_positive.py", line 61, in run
    assert error_code == "NO_PERMISSIONS", (
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'

Setup: a target queue created with NO resource policy and a dead-letter queue granted the rule's ARN sqs:SendMessage; PutRule with pattern {"source": ["sim2real.dlqtest"], "detail-type": ["DLQ Capture Test"]}; PutTargets with the target queue plus DeadLetterConfig {Arn: <dlq arn>} and RetryPolicy {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}; one PutEvents carrying a token in its detail.

Expected dead-letter message attributes for a target queue that exists and authorizes events.amazonaws.com nothing:
  ERROR_CODE    = 'NO_PERMISSIONS'   (fixed token)
  ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state (per-run values)
Actual:
  ERROR_CODE    = 'NO_RESOURCE'
  RULE_ARN      = correct (that assertion passed), and the dead-lettered body carried the event's token

The assertions that the dead letter arrived at all, that it carries the original event detail and that RULE_ARN names the rule all passed before the ERROR_CODE assertion failed; the later repair leg (SetQueueAttributes granting the rule sqs:SendMessage, then an identical PutEvents reaching that queue) is what proves the queue existed and was addressed correctly throughout.

Smithy: eventbridge DeadLetterConfig$Arn models only the queue (the dead-letter attributes are unmodelled — recorded behavior only); sqs SendMessage models QueueDoesNotExist (400, awsQueryError AWS.SimpleQueueService.NonExistentQueue), i.e. the not-found class, not the authorization class.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateQueue twice: a dead-letter queue and a target queue; leave the TARGET with no resource policy and grant the DLQ a policy allowing Principal {"Service": "events.amazonaws.com"} sqs:SendMessage with Condition ArnEquals aws:SourceArn = the rule ARN.
3. PutRule (State ENABLED) with EventPattern {"source": ["sim2real.dlqtest"], "detail-type": ["DLQ Capture Test"]}; PutTargets with {Id: "1", Arn: <target queue arn>, DeadLetterConfig: {Arn: <dlq arn>}, RetryPolicy: {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}}.
4. PutEvents one entry with that Source/DetailType and a token in Detail.
5. ReceiveMessage the DLQ with MessageAttributeNames=['All'].
   Expected: ERROR_CODE='NO_PERMISSIONS' with the unauthorized-send refusal in ERROR_MESSAGE, RULE_ARN/TARGET_ARN naming the rule and target.
   Observed: ERROR_CODE='NO_RESOURCE'.
6. Confirm the policy-less target received nothing, then SetQueueAttributes granting the rule sqs:SendMessage and PutEvents the same kind of event again — it is delivered to that very queue, proving it existed all along.
7. Replay the check in trace_ids.
