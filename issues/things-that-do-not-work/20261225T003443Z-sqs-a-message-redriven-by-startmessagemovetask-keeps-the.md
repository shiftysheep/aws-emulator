Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.message-move-task-redrive-assigns-new-message-id-and-sent-timestamp
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.message-move-task-redrive-assigns-new-message-id-and-sent-timestamp|run#30|AssertionError|assert moved_sent_ts != dlq_sent_ts, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: c1c2f570dbfb40a992e2211ddc48793770563bf8

# sqs: a message redriven by StartMessageMoveTask keeps the dead-letter copy's SentTimestamp instead of being re-stamped when it is re-sent to the destination queue

> _Note: this issue was identified against the code base at commit `c1c2f570dbfb40a992e2211ddc48793770563bf8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMessageMoveTask

## Description
ONE root cause (Cause 1 of 1), grounded in the single failing behavioral check under the suite heading `### sqs` that this run's replay report marks neither "ALREADY FILED" nor "OWNED by" (the eight siblings under that heading are OWNED by 20261109T185037Z-sqs-7-net-new-causes-redrive-move-task-identity.md, 20261111T110051Z-sqs-2-net-new-causes-createqueue-publishes-a.md and 20261121T000000Z-sqs-3-causes-left-open-anonymous-sendmessage-trace-header-and-invalid-action.md and were skipped).

PER-SERVICE BOOTSTRAP GATE: get_bootstrap_status() reports `pending: []` — nothing is pending — and services/service-com-amazonaws-sqs-amazonsqs is in the bootstrapped set and answering: the emulator served CreateQueue, GetQueueAttributes, SendMessage, ReceiveMessage, ChangeMessageVisibility, StartMessageMoveTask, ListMessageMoveTasks and DeleteMessage in this check. Filed as a fidelity finding, not a bootstrap gap.

Named so a fixer does not re-diagnose it: the open issue 20261109T185037Z-sqs-7-net-new-causes-redrive-move-task-identity.md touches message-move-task identity and owns several sibling checks under this heading, but it does not carry THIS check's replay key and the replay report does not mark this check as owned by it, so it does not cover this cause.

Cause 1 of 1 — when a message move task redrives a message from a dead-letter queue back to its source queue, the destination copy is enqueued carrying the dead-letter copy's SentTimestamp verbatim instead of a SentTimestamp stamped at the moment it is re-sent. The sibling identity attribute is already right: the redriven copy's MessageId differs from the dead-letter copy's (that assertion passes), so only the timestamp is carried over. Failing check id: sqs.message-move-task-redrive-assigns-new-message-id-and-sent-timestamp.

AWS:      Smithy (com.amazonaws.sqs#AmazonSQS) documents the attribute on ReceiveMessage.MessageSystemAttributeNames: "SentTimestamp – Returns the time the message was sent to the queue (epoch time in milliseconds)" — it is the time the message was sent to THE queue it is being received from, not a property carried with the payload. StartMessageMoveTask (required SourceArn, optional DestinationArn and MaxNumberOfMessagesPerSecond; output TaskHandle; errors InvalidAddress/404, InvalidSecurity/403, RequestThrottled/403, ResourceNotFoundException/404, UnsupportedOperation as AWS.SimpleQueueService.UnsupportedOperation/400) redrives by RE-SENDING each message to the destination queue, so the destination copy is a new send: recorded behavior is that it carries a freshly minted MessageId and a SentTimestamp equal to the move time, which differs from the dead-letter copy's SentTimestamp (the copy's own arrival on the dead-letter queue). ListMessageMoveTasks reports the task reaching Status COMPLETED.

Emulator: the move task completes (Status COMPLETED) and the redriven message reappears on the source queue with the right Body and a NEW MessageId, but ReceiveMessage with MessageSystemAttributeNames=['All'] reports Attributes.SentTimestamp identical to the value the dead-letter copy carried — both read back as the same epoch-millisecond value in the replay. Hypothesis (neither the model nor the recording states it): the move path copies the stored message envelope into the destination queue and re-mints only the MessageId, leaving the envelope's SentTimestamp (and whatever else travels with it) untouched instead of re-stamping the envelope as a fresh send.

Why:      SentTimestamp is the only clock a consumer has for a message's age, and every age-based behavior reads it: dwell-time and end-to-end latency metrics, age-based alarming and routing, "drop anything older than N" guards, and the reasoning behind queue-age dashboards. Against this emulator a message that was redriven seconds ago presents as being as old as its entire dead-letter sojourn, so age guards discard messages they should process, latency metrics report the DLQ dwell as processing latency, and a consumer cannot distinguish a fresh redrive from a message that has been stuck for hours. The redriven copy also becomes self-inconsistent: a brand-new MessageId paired with a timestamp that predates it.

Fix:      the message-move-task redrive path in the sqs crate's state — enqueueing a moved message on the destination queue must go through the same send path a SendMessage takes, stamping SentTimestamp at move time (and resetting the per-queue receive bookkeeping the same way), rather than cloning the source message's envelope and re-minting the MessageId alone.

Traces:   sqs.message-move-task-redrive-assigns-new-message-id-and-sent-timestamp — run (check source line 165, the `assert moved_sent_ts != dlq_sent_ts` the report prints). The epoch value in the recording, the queue names and the body token are per-run values filling the template, not part of the requirement.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving; bootstrap_signal false — 2094/2245 passed, 93.3%; Mismatched 119, Errored 32, Skipped 0). Per-service line for the heading: `sqs` lists 9 failures, 8 of them OWNED by open issues and skipped.

#### [mismatch] sqs.message-move-task-redrive-assigns-new-message-id-and-sent-timestamp
  File "run.py", line 462, in <lambda> -> body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_sqs_message_move_task_redrive_assigns_new_message_id_and_sent_timestamp.py", line 165, in run -> assert moved_sent_ts != dlq_sent_ts,
  AssertionError: the redriven message kept the DLQ copy's SentTimestamp '1798157904869' instead of being assigned a new one ('1798157904869')

Sequence that produced it (from the check source the report prints): sqs:CreateQueue a DLQ; sqs:CreateQueue a source queue with VisibilityTimeout=1 and RedrivePolicy {deadLetterTargetArn: <dlq arn>, maxReceiveCount: 1}; sqs:SendMessage a marked body; sqs:ReceiveMessage once and let the 1 s visibility timeout lapse so the next receive exceeds maxReceiveCount and the message lands on the DLQ; read the DLQ copy's MessageId and Attributes.SentTimestamp; sqs:ChangeMessageVisibility(VisibilityTimeout=0) to release it; sqs:StartMessageMoveTask(SourceArn=<dlq arn>, DestinationArn=<source arn>); poll sqs:ListMessageMoveTasks until Status COMPLETED (it does reach COMPLETED); sqs:ReceiveMessage on the source with MessageSystemAttributeNames=['All'].

Legs that PASSED and make the failure meaningful: the DLQ copy carried the expected Body; the move task ended COMPLETED; the redriven message reappeared on the source with the expected Body; and `moved_msg['MessageId'] != dlq_message_id` held, so the emulator DOES mint a new MessageId for the moved copy.

Expected (AWS): the redriven copy's Attributes.SentTimestamp is the epoch-millisecond time the move task re-sent it to the destination queue, and therefore differs from the dead-letter copy's SentTimestamp.
Actual (emulator): both read back as the identical epoch-millisecond value — the destination copy carries the dead-letter copy's SentTimestamp unchanged (the literal 1798157904869 is this run's clock value, not part of the requirement).

## Steps to Reproduce
1. git_clone the repo, then run_behavioral_suite (it builds and boots the emulator).
2. Re-replay the check id in trace_ids: sqs.message-move-task-redrive-assigns-new-message-id-and-sent-timestamp.
3. Or drive it by hand: sqs:CreateQueue a dead-letter queue, read its QueueArn.
4. sqs:CreateQueue a source queue with Attributes VisibilityTimeout=1 and RedrivePolicy {"deadLetterTargetArn": "<dlq arn>", "maxReceiveCount": 1}; read its QueueArn.
5. sqs:SendMessage a distinctive body to the source queue; sqs:ReceiveMessage it once without deleting; wait for the 1 s visibility timeout to lapse and receive again so the redrive policy moves it to the dead-letter queue.
6. sqs:ReceiveMessage on the dead-letter queue with --message-system-attribute-names All and record the copy's MessageId and Attributes.SentTimestamp; then sqs:ChangeMessageVisibility on it with VisibilityTimeout=0.
7. sqs:StartMessageMoveTask --source-arn <dlq arn> --destination-arn <source arn>; poll sqs:ListMessageMoveTasks --source-arn <dlq arn> until Status is COMPLETED.
8. sqs:ReceiveMessage on the SOURCE queue with --message-system-attribute-names All.
   Expected: the message's MessageId differs from the dead-letter copy's AND its Attributes.SentTimestamp differs from the dead-letter copy's — it is the epoch-millisecond time of the move.
   Actual: the MessageId is new, but Attributes.SentTimestamp is byte-for-byte the dead-letter copy's value.
