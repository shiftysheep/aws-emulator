Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-fifo-group-order-after-out-of-order-release-and-dedup
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-fifo-group-order-after-out-of-order-release-and-dedup sqs-fifo-group-order-by-release-time-timeout-and-late-send sqs-fifo-deduplication-groups-and-send-refusals sqs-fifo-queue-attribute-type-change-and-dead-letter-type-refusals sqs-fifo-set-queue-attributes-refusal-precedence-peel sqs-fifo-dead-letter-move-attributes-and-standard-redrive
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Body
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].MD5OfBody
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$.Attributes.DeduplicationScope
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$.Attributes.FifoThroughputLimit
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Attributes.MessageDeduplicationId
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4680371faf9cf08582b146c48ee5d1ccf5c9056

# sqs: FIFO delivery order, throughput attributes and deduplication ids diverge

> _Note: this issue was identified against the code base at commit `e4680371faf9cf08582b146c48ee5d1ccf5c9056`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Three independent root causes in the FIFO surface. Each must be closed before this issue is submitted. Model evidence cited from services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json.

--- Cause 1 of 3: a FIFO message group is re-delivered in the wrong order after a visibility release ---
AWS: Smithy: ReceiveMessage returns a MessageList whose Message carries Body and MD5OfBody; FIFO ordering is the queue type's defining guarantee (the FifoQueue attribute is in QueueAttributeName and the SQS FIFO contract is strict in-group ordering). Recorded behavior: when the first message of a group is released back (visibility timeout changed to 0 / expiring) and then re-received, delivery resumes at the group's current head — after the recorded release-and-redeliver sequence the next receive returns the SECOND body of the group, not the first again, and MD5OfBody is the MD5 of whatever body is returned.
Emulator: returns the first body again — expected Body 'b' (MD5 92eb5ffee6ae2fec3ad71c777531578f), got Body 'a' (MD5 0cc175b9c0f1b6a831c399e269772661) — so the group's head pointer does not advance across an out-of-order release, and the same message is served twice while a later one is withheld. 5 steps across two ordering fixtures.
Why: strict in-group ordering is the only reason to use a FIFO queue. A consumer that releases a message and polls again receives a duplicate and never reaches the next message in the group, so an ordered pipeline stalls or double-processes; every consumer written against FIFO semantics is wrong here.
Fix: the FIFO group state in the receive path — the per-group in-flight/head bookkeeping that decides which message of a group is next after a release or visibility expiry.
Traces: sqs-fifo-group-order-after-out-of-order-release-and-dedup#task#10 (also #task#11 and sqs-fifo-group-order-by-release-time-timeout-and-late-send#task#12, #task#15, #task#18).

--- Cause 2 of 3: GetQueueAttributes omits DeduplicationScope and FifoThroughputLimit on a FIFO queue ---
AWS: Smithy: QueueAttributeName enumerates DeduplicationScope and FifoThroughputLimit alongside FifoQueue. Recorded behavior: a GetQueueAttributes on a FIFO queue returns both attributes with their defaults — DeduplicationScope 'queue' and FifoThroughputLimit 'perQueue' — whether or not they were ever set.
Emulator: returns 200 but both members are absent from the Attributes map. 3 steps across three FIFO fixtures.
Why: a client that reads back a FIFO queue's configuration to decide whether high-throughput mode is on (the perQueue/perMessageGroupId pair) gets no value at all and cannot distinguish "default" from "unsupported"; infrastructure tools that diff desired against actual attributes see a permanent drift.
Fix: the GetQueueAttributes projection for FIFO queues (and the CreateQueue/SetQueueAttributes state that should seed the two defaults).
Traces: sqs-fifo-deduplication-groups-and-send-refusals#task#18 (also sqs-fifo-queue-attribute-type-change-and-dead-letter-type-refusals#task#11, sqs-fifo-set-queue-attributes-refusal-precedence-peel#task#10).

--- Cause 3 of 3: a received message's MessageDeduplicationId is a 64-hex content digest instead of the id the message carries ---
AWS: recorded behavior only (the model types the attribute as a string and says nothing about its content). The recording shows the MessageDeduplicationId system attribute returned on receive is the message's own deduplication id — the value the sender supplied, preserved unchanged, including across a move to the dead-letter queue. The replay's shape assertion on that attribute fails against the emulator's value.
Emulator: returns a 64-character lowercase hex digest (a content hash of the body) in that attribute instead of the id the recording shows.
Why: a consumer that correlates a received message with the dedup id its producer chose (an idempotency key, an upstream event id) cannot match it, and the attribute no longer identifies anything the sender knows about.
Fix: the message state's deduplication-id field and the ReceiveMessage attribute projection — return the stored MessageDeduplicationId rather than recomputing a content digest, and preserve it when a message is moved to a dead-letter queue.
Traces: sqs-fifo-dead-letter-move-attributes-and-standard-redrive#task#8.

## Evidence
Wire corpus replay (simparity-wire-aws-v1): 969/1129 steps passed, 159 mismatched. None of the three clusters below carries a stub_path or an owned_by.

Cause 1 — [mismatch] sqs-fifo-group-order-after-out-of-order-release-and-dedup#task#10, ReceiveMessage, status 200 -> 200, 5 affected steps:
  $.Messages[0].Body: expected 'b', got 'a'
  $.Messages[0].MD5OfBody: expected '92eb5ffee6ae2fec3ad71c777531578f', got '0cc175b9c0f1b6a831c399e269772661'
  (The single-character bodies are this fixture's payloads; the requirement is that the receive after the release returns the group's NEXT message, with MD5OfBody consistent with the body returned.)

Cause 2 — [mismatch] sqs-fifo-deduplication-groups-and-send-refusals#task#18, GetQueueAttributes, status 200 -> 200, 3 affected steps:
  $.Attributes.FifoThroughputLimit: missing (expected 'perQueue', got None)
  $.Attributes.DeduplicationScope: missing (expected 'queue', got None)

Cause 3 — [mismatch] sqs-fifo-dead-letter-move-attributes-and-standard-redrive#task#8, ReceiveMessage, status 200 -> 200:
  $.Messages[0].Attributes.MessageDeduplicationId: value_mismatch (expected the recorded message's own dedup id, shape-asserted; got '27a17546f64eeda85f5cf9bea2b60c1457da4b5371d68beb5ae099b8ff626ddb' — a 64-hex content digest)

The body characters and the digest quoted are this run's values; the requirements are the ordering guarantee, the presence and default values of the two FIFO attributes, and that the dedup id returned is the one the message carries.

## Steps to Reproduce
1. git clone the repo and let the wire harness build and boot the emulator.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1 — re-replay sqs-fifo-group-order-after-out-of-order-release-and-dedup#task#10 and #task#11 (and sqs-fifo-group-order-by-release-time-timeout-and-late-send#task#12/#task#15/#task#18): send two messages to one MessageGroupId, receive the first, release it (ChangeMessageVisibility 0 or let it time out), then receive again — the receive must return the group's next message, not the one just released.
4. Cause 2 — re-replay sqs-fifo-deduplication-groups-and-send-refusals#task#18: GetQueueAttributes with AttributeNames All on a FIFO queue; Attributes must contain DeduplicationScope='queue' and FifoThroughputLimit='perQueue'.
5. Cause 3 — re-replay sqs-fifo-dead-letter-move-attributes-and-standard-redrive#task#8: send with an explicit MessageDeduplicationId, let the message land on the dead-letter queue, then receive it requesting the MessageDeduplicationId system attribute — the value returned must be the id the send supplied, not a content digest.
