Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-fifo-dead-letter-move-attributes-and-standard-redrive
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-fifo-dead-letter-move-attributes-and-standard-redrive
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Attributes.MessageDeduplicationId
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: a11699c703780f11a3f0026330549dc66b2c71ed

# sqs: ReceiveMessage on a FIFO dead-letter queue reports a content-derived MessageDeduplicationId instead of the message's own deduplication id

> _Note: this issue was identified against the code base at commit `a11699c703780f11a3f0026330549dc66b2c71ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
One net-new root cause in the emulator's SQS FIFO dead-letter path, grounded in the wire replay of fixture `sqs-fifo-dead-letter-move-attributes-and-standard-redrive`.

=== Cause 1 of 1: a message received from a FIFO dead-letter queue carries a recomputed (content-derived) MessageDeduplicationId rather than the deduplication id the message was sent with ===

AWS: Smithy models the value as the `MessageDeduplicationId` system attribute of `ReceiveMessage` output (`ReceiveMessage.MessageSystemAttributeNames` -> `MessageSystemAttributeList`; `Messages[*].Attributes` carries it) and as the optional input member `SendMessage.MessageDeduplicationId`. Smithy: SendMessage.MessageDeduplicationId documentation — "You may provide a MessageDeduplicationId explicitly"; "If the queue has ContentBasedDeduplication set, your MessageDeduplicationId overrides the generated one"; "Amazon SQS uses a SHA-256 hash to generate the MessageDeduplicationId using the body of the message" ONLY in the case where no explicit id is supplied and ContentBasedDeduplication is enabled; and "The MessageDeduplicationId is available to the consumer of the message (this can be useful for troubleshooting delivery issues)". So the deduplication id is a property OF THE MESSAGE, fixed at send time: it is the producer-supplied token when one was supplied, and only otherwise the lower-case-hex SHA-256 of the body. For what the value is after a dead-letter redrive/move, this is recorded behavior only: the recording shows that a message delivered from the FIFO dead-letter queue is returned with the SAME deduplication id it carried on the source queue — a value in the producer's own token form, not a digest. Status is 200 on both sides; no error is involved.

Emulator: for the same step the emulator answers 200 but reports `Messages[0].Attributes.MessageDeduplicationId` as a 64-character lower-case hexadecimal digest (a content hash of the body), which does not match the recorded value's form at all. Replay detail: `$.Messages[0].Attributes.MessageDeduplicationId: value_mismatch (expected '<shaped-not-asserted>', got '27a17546f64eeda85f5cf9bea2b60c1457da4b5371d68beb5ae099b8ff626ddb')` — the expected side is the recording's per-run deduplication token, which the corpus shapes because it varies per run; the actual side is a fixed-form 64-hex digest, i.e. a value of a different class, not merely a different run's token. Hypothesis: the dead-letter / message-move path does not carry the stored deduplication id onto the copy it enqueues on the dead-letter queue, so the ReceiveMessage attribute projection falls back to deriving one from the body hash as if ContentBasedDeduplication were resolving an absent id.

Why: AWS documents the deduplication id as the consumer's handle for troubleshooting delivery, and consumers use it exactly that way — idempotency ledgers, replay/duplicate detection, audit trails and DLQ triage all key the redriven message back to the original send by its MessageDeduplicationId. Against this emulator the id a consumer reads off a dead-lettered message is a value the producer never issued and cannot be found in its own records, so correlation between the original send and the dead-lettered copy breaks silently (status is 200, nothing fails) and duplicate-suppression keyed on that id treats every redriven message as a new, unrelated one.

Fix: the SQS dead-letter / message-move state transition plus the ReceiveMessage system-attribute projection — the deduplication id stored on a message at send time must travel with the message when it is moved to (or redriven from) the dead-letter queue and be emitted verbatim, and the body-hash derivation must be used only where the model says it applies (no explicit id supplied and ContentBasedDeduplication enabled on the queue at send time), never as a fallback at receive time.

Traces: sqs-fifo-dead-letter-move-attributes-and-standard-redrive#task#8 (the only member of this cluster).

Related but NOT covering it: open issue 20261225T164233Z-sqs-4-causes-fifo-message-groups-are-not.md, Cause 3, is the inverse symptom on a plain FIFO queue (a content-derived id is never stored, so ReceiveMessage reports NO MessageDeduplicationId) and carries only behavioral check ids; open issues 20261225T121129Z-lambda-sqs-a-fifo-sqs-event-source-mapping.md and 20261225T164233Z-cloudformation-sqs-a-cloudformation-deployed-contentbaseddeduplication-fifo-queue.md are the missing-id symptom on the Lambda event-source-mapping record and on a CloudFormation-deployed queue. None of them covers a dead-lettered message being given a recomputed id in place of its own, and none carries this fixture's replay key.

## Evidence
Fixture sqs-fifo-dead-letter-move-attributes-and-standard-redrive, step task#8, operation ReceiveMessage, verdict mismatch.

Expected (recording, HTTP 200): Messages[0].Attributes.MessageDeduplicationId = the deduplication id the message was sent with — a per-run producer token, shaped by the corpus because its concrete characters differ per run ('<shaped-not-asserted>').
Actual (emulator, HTTP 200): Messages[0].Attributes.MessageDeduplicationId = '27a17546f64eeda85f5cf9bea2b60c1457da4b5371d68beb5ae099b8ff626ddb' — a 64-character lower-case hex digest of the message body.

The quoted digest is one run's value and is not itself a requirement; the requirement is that the attribute reproduce the deduplication id fixed at send time for that message. Status, headers and every other member of the response matched (status 200 -> 200; the divergence key is $.Messages[0].Attributes.MessageDeduplicationId only), which localises the defect to the value carried through the dead-letter move, not to the receive serializer's shape.

Model citations: Smithy ReceiveMessage.MessageSystemAttributeNames (MessageSystemAttributeList) and Messages[*].Attributes expose MessageDeduplicationId; Smithy SendMessage.MessageDeduplicationId documentation states an explicit id overrides the generated one, that the SHA-256-of-body derivation applies only when no explicit id is supplied and ContentBasedDeduplication is set, and that "The MessageDeduplicationId is available to the consumer of the message".

## Steps to Reproduce
1. Create a FIFO dead-letter queue and a FIFO source queue whose RedrivePolicy targets it (maxReceiveCount small, e.g. 1).
2. SendMessage to the source queue with a MessageGroupId and an EXPLICIT MessageDeduplicationId of your own (e.g. a producer token distinct from any hash of the body).
3. Receive the message from the source queue enough times (or let the visibility timeout lapse) that it exceeds maxReceiveCount and is dead-lettered; alternatively drive the move explicitly.
4. ReceiveMessage from the dead-letter queue with MessageSystemAttributeNames=['All'] (or ['MessageDeduplicationId']).
5. Inspect Messages[0].Attributes.MessageDeduplicationId. AWS returns the id supplied in step 2. The emulator returns a 64-character lower-case hex SHA-256 digest derived from the body instead.

Replay: replay fixture sqs-fifo-dead-letter-move-attributes-and-standard-redrive, step task#8.
