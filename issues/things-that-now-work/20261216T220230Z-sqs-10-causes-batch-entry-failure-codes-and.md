Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.change-message-visibility-batch-deleted-message-entry-fails-alone-rejected sqs.content-based-fifo-empty-dedup-id-rejected-without-falling-back-to-the-hash sqs.create-queue-malformed-redrive-allow-policy-rejected sqs.custom-attribute-type-label-with-a-disallowed-character-rejected sqs.fifo-delete-message-batch-released-handle-entry-fails-alone-rejected sqs.fifo-dlq-redrive-returns-a-group-to-its-fifo-source-in-order-as-new-messages sqs.fifo-redrive-into-its-source-within-the-deduplication-window-delivers-fresh-copies sqs.queue-that-is-its-own-dead-letter-queue-keeps-an-exhausted-message-receivable sqs.shared-dead-letter-queue-redrive-returns-each-message-to-its-own-source sqs.trace-id-request-header-becomes-aws-trace-header-attribute
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.change-message-visibility-batch-deleted-message-entry-fails-alone-rejected|run#19|AssertionError|assert rows == want, f"Failed rows {rows!r}, expected {want!r}"
Issue-Key: sqs.content-based-fifo-empty-dedup-id-rejected-without-falling-back-to-the-hash|run#9|AssertionError|assert batched == ("InvalidParameterValue", _RULE), (
Issue-Key: sqs.create-queue-malformed-redrive-allow-policy-rejected|_error#11|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: sqs.custom-attribute-type-label-with-a-disallowed-character-rejected|run#7|AssertionError|assert got == want, f"a DataType label holding #x1 gave {got!r}, expected {want!r}"
Issue-Key: sqs.fifo-delete-message-batch-released-handle-entry-fails-alone-rejected|run#21|AssertionError|assert rows == want, f"Failed rows {rows!r}, expected {want!r}"
Issue-Key: sqs.fifo-dlq-redrive-returns-a-group-to-its-fifo-source-in-order-as-new-messages|run#23|AssertionError|assert counts == ["1", "1", "1"], f"redriven messages report receive counts {counts!r}"
Issue-Key: sqs.fifo-redrive-into-its-source-within-the-deduplication-window-delivers-fresh-copies|run#13|AssertionError|assert m["MessageId"] not in originals.values(), (
Issue-Key: sqs.queue-that-is-its-own-dead-letter-queue-keeps-an-exhausted-message-receivable|run#16|AssertionError|assert source == arn, f"the exhausted message names source {source!r}, expected {arn!r}"
Issue-Key: sqs|StartMessageMoveTask|AWS.SimpleQueueService.UnsupportedOperation
Issue-Key: sqs.trace-id-request-header-becomes-aws-trace-header-attribute|run#18|AssertionError|assert got == _HEADER, f"{body!r} arrived with AWSTraceHeader {got!r}, expected the request header"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# sqs: 10 causes — batch-entry failure codes and messages, un-refused attribute values, redrive identity and receive counts, missing DeadLetterQueueSourceArn, shared-DLQ move tasks and the trace-id header

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeMessageVisibilityBatch / DeleteMessageBatch / SendMessageBatch / CreateQueue / SendMessage / StartMessageMoveTask

## Description
Ten root causes in SQS. The open issues 20261209T162225Z-sqs-6-causes-in-queue-url-addressing-addpermission.md and 20261109T185037Z-sqs-7-net-new-causes-redrive-move-task-identity.md cover other causes in these areas and carry none of the replay keys below.

Cause 1 of 10: the ChangeMessageVisibilityBatch failure entry for a deleted message uses the wrong message.
AWS: Smithy: ChangeMessageVisibilityBatch returns Failed as BatchResultErrorEntry (Id/Code/SenderFault/Message). Recorded behaviour: an entry naming a receipt handle of an already-deleted message fails alone with Code `ReceiptHandleIsInvalid`, SenderFault true, and Message `Message does not exist or is not available for visibility timeout change` — fully fixed text, the handle is not echoed.
Emulator: the Message is `The input receipt handle "<the whole base64 handle>" is not a valid receipt handle.` — a different sentence that echoes the handle.
Why: a client that branches on the failure message (deleted vs. malformed handle) mis-classifies the entry.
Fix: the ChangeMessageVisibilityBatch entry-failure message in the SQS handler.
Traces: sqs.change-message-visibility-batch-deleted-message-entry-fails-alone-rejected.

Cause 2 of 10: an empty MessageDeduplicationId on a content-based FIFO queue is refused with the wrong message.
AWS: recorded behaviour only for the text (InvalidParameterValue, 400). A SendMessageBatch entry with an empty MessageDeduplicationId is refused with `MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length` — and the empty value must not fall back to the content hash.
Emulator: the message is `Value  for parameter MessageDeduplicationId is invalid. Reason: MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length.` — wrapped in the `Value <v> for parameter <p> is invalid. Reason: ...` frame AWS does not use for this error and with a trailing period.
Fix: the SendMessage/SendMessageBatch MessageDeduplicationId validation message.
Traces: sqs.content-based-fifo-empty-dedup-id-rejected-without-falling-back-to-the-hash.

Cause 3 of 10: CreateQueue accepts a malformed RedriveAllowPolicy.
AWS: Smithy: CreateQueue models InvalidAttributeValue (400). Recorded behaviour: a RedriveAllowPolicy that is not a well-formed policy (for example an empty object) is refused with InvalidAttributeValue 400 and the queue is not created — a following GetQueueUrl answers AWS.SimpleQueueService.NonExistentQueue 400 `The specified queue does not exist.`
Emulator: the create returned HTTP 200 with a QueueUrl, so a queue exists with an attribute value AWS rejects.
Fix: the CreateQueue/SetQueueAttributes RedriveAllowPolicy validation.
Traces: sqs.create-queue-malformed-redrive-allow-policy-rejected.

Cause 4 of 10: a DataType label containing a disallowed character is refused as an unknown type prefix.
AWS: recorded behaviour only for the text (InvalidParameterValue, 400). A message attribute whose DataType is a legal prefix with a custom label containing a character outside the XML set is refused with `Message (user) attribute '<name>' type contains invalid binary character '#x1'. You must use only the following sets of supported characters: #x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF].` — the variable parts are the attribute name (from the request) and the offending character.
Emulator: it answers the unrelated `The type of message (user) attribute '<name>' is invalid. You must use only the following supported type prefixes: Binary, Number, String.` — blaming the prefix, which is valid.
Fix: the SendMessage message-attribute DataType validation — distinguish an unknown prefix from an illegal character in a custom label.
Traces: sqs.custom-attribute-type-label-with-a-disallowed-character-rejected.

Cause 5 of 10: the DeleteMessageBatch failure entry for a released handle has the wrong code and message.
AWS: Smithy: DeleteMessageBatch returns Failed as BatchResultErrorEntry. Recorded behaviour: an entry naming a superseded (released) receipt handle fails alone with Code `ReceiptHandleIsInvalid`, SenderFault true and Message `The receipt handle has expired` — fixed text, no handle echoed.
Emulator: Code `InvalidParameterValue` and Message `Value <the base64 handle> for parameter ReceiptHandle is invalid. Reason: The receipt handle has expired.`
Fix: the DeleteMessageBatch entry-failure classification and message.
Traces: sqs.fifo-delete-message-batch-released-handle-entry-fails-alone-rejected.

Cause 6 of 10: redriven messages keep their accumulated receive count.
AWS: recorded behaviour only. A message returned to its FIFO source by a dead-letter-queue redrive is a new message: its ApproximateReceiveCount starts again at 1.
Emulator: the redriven messages report ApproximateReceiveCount ['2','2','2'].
Why: a consumer's maxReceiveCount budget is already partly spent on arrival, so a redriven message is dead-lettered sooner than AWS would dead-letter it.
Fix: the message-move/redrive path's per-message state reset.
Traces: sqs.fifo-dlq-redrive-returns-a-group-to-its-fifo-source-in-order-as-new-messages.

Cause 7 of 10: a redriven message keeps its original MessageId.
AWS: recorded behaviour only. A message redriven into its source within the deduplication window is delivered as a fresh copy with a new MessageId (while a producer's resend under a live MessageDeduplicationId is answered with the original send's MessageId and is not enqueued).
Emulator: the redriven message came back carrying its original MessageId.
Why: a consumer deduplicating on MessageId drops the redriven copy as already-seen, losing the message the redrive was meant to recover.
Fix: the message-move/redrive path's identity minting.
Traces: sqs.fifo-redrive-into-its-source-within-the-deduplication-window-delivers-fresh-copies.

Cause 8 of 10: a message dead-lettered into the queue that is its own dead-letter queue carries no DeadLetterQueueSourceArn.
AWS: recorded behaviour only. A message that exhausts maxReceiveCount on a queue that is its own dead-letter queue stays receivable and its copy reports the DeadLetterQueueSourceArn attribute naming that queue's ARN.
Emulator: the attribute reads None.
Why: a consumer cannot tell a dead-lettered message from a live one, which on a self-DLQ queue is the only signal available.
Fix: the dead-letter move path's attribute population (DeadLetterQueueSourceArn), including the self-DLQ case.
Traces: sqs.queue-that-is-its-own-dead-letter-queue-keeps-an-exhausted-message-receivable.

Cause 9 of 10: StartMessageMoveTask refuses a dead-letter queue that serves more than one source.
AWS: recorded behaviour only (UnsupportedOperation is modelled, awsQueryError AWS.SimpleQueueService.UnsupportedOperation 400). A move task with no DestinationArn over a dead-letter queue shared by two sources returns each message to its own source queue — the per-message source is recorded on the message, so the task is accepted.
Emulator: `An error occurred (AWS.SimpleQueueService.UnsupportedOperation) when calling the StartMessageMoveTask operation: The source queue is the dead-letter queue of 2 queues, so the original source queue of each message is not determined: name the queue to move the messages to in DestinationArn.`
Why: the standard shared-DLQ recovery (redrive everything back to wherever it came from) is impossible; the client must guess a single destination and misroute messages.
Fix: the StartMessageMoveTask handler — resolve each message's own source from its recorded DeadLetterQueueSourceArn instead of refusing when the DLQ has several sources.
Traces: sqs.shared-dead-letter-queue-redrive-returns-each-message-to-its-own-source.

Cause 10 of 10: an X-Ray trace id carried as a request header does not become the message's AWSTraceHeader.
AWS: recorded behaviour only. A SendMessage whose HTTP request carries the trace-id header arrives with the AWSTraceHeader system attribute set to that header's value; an explicit AWSTraceHeader message system attribute wins over the header, and a send with neither arrives without the attribute.
Emulator: the message arrived with AWSTraceHeader None.
Why: traces break for every SDK that propagates the trace context in the request header rather than as an explicit attribute — the consumer cannot join its segment to the producer's.
Fix: the SendMessage handler's trace-header ingestion — adopt the request's trace-id header as AWSTraceHeader when no explicit system attribute is given.
Traces: sqs.trace-id-request-header-becomes-aws-trace-header-attribute.

## Evidence
1: Failed rows [('after-delete', 'ReceiptHandleIsInvalid', True, 'The input receipt handle "<handle>" is not a valid receipt handle.')]; expected [('after-delete', 'ReceiptHandleIsInvalid', True, 'Message does not exist or is not available for visibility timeout change')].
2: got ('InvalidParameterValue', 'Value  for parameter MessageDeduplicationId is invalid. Reason: MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length.'); expected ('InvalidParameterValue', 'MessageDeduplicationId can only include alphanumeric and punctuation characters. 1 to 128 in length').
3: expected ('InvalidAttributeValue', <refusal>, 400) and no queue; actual CreateQueue returned 200 with a QueueUrl.
4: got ('InvalidParameterValue', "The type of message (user) attribute 'kind' is invalid. You must use only the following supported type prefixes: Binary, Number, String."); expected ('InvalidParameterValue', "Message (user) attribute 'kind' type contains invalid binary character '#x1'. You must use only the following sets of supported characters: #x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF].").
5: Failed rows [('superseded', 'InvalidParameterValue', True, 'Value <handle> for parameter ReceiptHandle is invalid. Reason: The receipt handle has expired.')]; expected [('superseded', 'ReceiptHandleIsInvalid', True, 'The receipt handle has expired')].
6: redriven messages report receive counts ['2', '2', '2']; expected ['1', '1', '1'].
7: AssertionError: 'entry-alpha' came back with its original MessageId; a redriven message is a new message.
8: AssertionError: the exhausted message names source None, expected 'arn:aws:sqs:us-west-2:000000000000:sim2real-selfdlq-<id>'.
9: botocore.errorfactory.UnsupportedOperation: ... The source queue is the dead-letter queue of 2 queues, so the original source queue of each message is not determined: name the queue to move the messages to in DestinationArn. — expected the task to be accepted and each message returned to its own source.
10: AssertionError: 'header-only' arrived with AWSTraceHeader None, expected the request header.

## Steps to Reproduce
1. Receive a message, DeleteMessage it, then ChangeMessageVisibilityBatch with that handle plus a live sibling; read the Failed entry's Message.
2. SendMessageBatch to a content-based-deduplication FIFO queue with one entry whose MessageDeduplicationId is ''.
3. CreateQueue with Attributes={'RedriveAllowPolicy': '{}'}.
4. SendMessage with a message attribute whose DataType is 'String.<label containing #x1>'.
5. Receive a FIFO message twice so the first handle is superseded, then DeleteMessageBatch with the superseded handle and a live sibling.
6/7. Dead-letter a FIFO group, StartMessageMoveTask back to the source, then receive: ApproximateReceiveCount is 2 and the MessageId is the original.
8. Create a queue whose RedrivePolicy names itself, exhaust maxReceiveCount, then receive with AttributeNames=['All'] — no DeadLetterQueueSourceArn.
9. Point two source queues at one dead-letter queue, dead-letter a message from each, then StartMessageMoveTask(SourceArn=<the DLQ>) with no DestinationArn.
10. SendMessage over HTTP with the trace-id request header set and no AWSTraceHeader system attribute, then receive with AttributeNames=['All'].
