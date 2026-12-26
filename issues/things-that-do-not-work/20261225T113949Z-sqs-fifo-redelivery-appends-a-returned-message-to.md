Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-fifo-group-order-across-batch-sends-and-visibility-changes
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-fifo-group-order-across-batch-sends-and-visibility-changes
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Attributes.ApproximateReceiveCount
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Body
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].MD5OfBody
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 8eb3c1405ef12f61447e3dd9b45c29d8194bec46

# sqs FIFO redelivery appends a returned message to the tail of its message group instead of its head

> _Note: this issue was identified against the code base at commit `8eb3c1405ef12f61447e3dd9b45c29d8194bec46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Cause 1 of 1: FIFO message-group order is not preserved when a received message is returned to the queue (visibility timeout reduced to 0 via ChangeMessageVisibility / expired), so a later ReceiveMessage on the same MessageGroupId serves the group out of send order.

AWS: in a FIFO queue Amazon SQS preserves the exact send order of messages within one MessageGroupId, and a message that becomes visible again is redelivered at the HEAD of its group — no message sent later in that group is delivered until the returned message is deleted or redelivered. The recorded response shows exactly that: after the first message of group A was received once and made visible again, the next ReceiveMessage returns the group in send order starting with the returned message (Body 'A1' with Attributes.ApproximateReceiveCount '2', then 'A2', then 'A3' each with ApproximateReceiveCount '1'), each with the MD5OfBody of its own body. Smithy: ReceiveMessage/ChangeMessageVisibility are modeled with no ordering traits, so for the ordering rule this is recorded behavior only (the per-group FIFO guarantee is stated in the Amazon SQS Developer Guide, not in the model); the status is 200 on both sides and no error is involved.

Emulator: ReceiveMessage returns the group rotated — the returned message is served LAST instead of first. Replay of sqs-fifo-group-order-across-batch-sends-and-visibility-changes#task#6 got Messages[0].Body 'A2' (MD5OfBody 'c6bdf6f6...'), Messages[1].Body 'A3' ('6593d7b1...'), Messages[2].Body 'A1' ('27f237e6...'), with ApproximateReceiveCount '1' on Messages[0] and '2' on Messages[2], where AWS returns 'A1'/'A2'/'A3' with ApproximateReceiveCount '2'/'1'/'1'. The MD5OfBody and ApproximateReceiveCount differences are not independent faults: each value correctly accompanies its own body, so they diverge only because the bodies are in the wrong positions. The emulator is evidently moving a re-visible message to the back of the group's queue rather than reinserting it at its original position.

Why: a FIFO consumer relies on the per-group ordering guarantee as its only concurrency control — it processes a group strictly in sequence and expects a redelivered message to block the rest of its group until it is deleted. Against this emulator a redelivered message is overtaken by messages sent after it, so a client that reduces visibility to retry a message (or that lets a visibility timeout lapse) silently processes the group out of order and, for ordering-dependent workloads (state machines keyed by group, ledger/CDC appliers), applies later updates before the earlier one it is still retrying. Tests that assert FIFO redelivery ordering pass against AWS and fail here.

Fix: the SQS queue state / ReceiveMessage handler for FIFO queues — the structure that holds per-MessageGroupId message order must reinsert a message whose visibility lapsed or was set to 0 at its original (head) position in the group rather than pushing it to the tail, and must keep the group blocked behind the oldest undeleted message. ApproximateReceiveCount and MD5OfBody need no separate change.

Traces: sqs-fifo-group-order-across-batch-sends-and-visibility-changes#task#6 (ReceiveMessage, 200 vs 200, body/order mismatch).

Related but NOT covering this: open issue 20261109T185037Z-sqs-7-net-new-causes-redrive-move-task-identity.md mentions FIFO batch and receive counts, and 20261220T171101Z-sqs-multi-fault-attribute-refusals-name-the-wrong.md owns the attribute-refusal clusters; neither carries this fixture/step, so this divergence is unowned.

## Evidence
Fixture sqs-fifo-group-order-across-batch-sends-and-visibility-changes, step task#6, ReceiveMessage, expected HTTP 200 / actual HTTP 200.

Expected (AWS recording):
  Messages[0].Body = 'A1', MD5OfBody = '27f237e6b7f96587b6202ff3607ad88a', Attributes.ApproximateReceiveCount = '2'
  Messages[1].Body = 'A2', MD5OfBody = 'c6bdf6f65f3845da9085e9ae5790b494'
  Messages[2].Body = 'A3', MD5OfBody = '6593d7b12fd418cdb35bbf438de72f66', Attributes.ApproximateReceiveCount = '1'

Actual (emulator):
  Messages[0].Body = 'A2', MD5OfBody = 'c6bdf6f65f3845da9085e9ae5790b494', Attributes.ApproximateReceiveCount = '1'
  Messages[1].Body = 'A3', MD5OfBody = '6593d7b12fd418cdb35bbf438de72f66'
  Messages[2].Body = 'A1', MD5OfBody = '27f237e6b7f96587b6202ff3607ad88a', Attributes.ApproximateReceiveCount = '2'

The three bodies are the same set in both responses; only their order within the message group differs, with the previously-received message (receive count 2) last instead of first. The body strings and digests above are this recording's sample values — the requirement is positional: the re-visible message of a MessageGroupId precedes every message sent after it, and each returned element carries the MD5OfBody and ApproximateReceiveCount of the body in that position.

## Steps to Reproduce
1. Create a FIFO queue (ContentBasedDeduplication off, explicit MessageDeduplicationId).
2. Send, in order, three messages to the SAME MessageGroupId (bodies A1, A2, A3) using batch sends.
3. ReceiveMessage to take the group's first message (A1); note its ReceiptHandle.
4. Call ChangeMessageVisibility on that ReceiptHandle with VisibilityTimeout 0 so the message becomes visible again (and let any other in-flight message of the group return as well).
5. ReceiveMessage with MaxNumberOfMessages 3 and MessageSystemAttributeNames including ApproximateReceiveCount.
6. AWS returns A1, A2, A3 in that order with ApproximateReceiveCount 2, 1, 1. The emulator returns A2, A3, A1 — the returned message is appended to the tail of its message group.

Replay: replay_wire_corpus, fixture sqs-fifo-group-order-across-batch-sends-and-visibility-changes, step task#6.
