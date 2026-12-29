Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.sqs-fifo-esm-record-carries-group-dedup-and-sequence-number
Issue-Key: lambda__sqs.sqs-fifo-esm-record-carries-group-dedup-and-sequence-number|run#14|AssertionError|assert attrs.get("MessageDeduplicationId") == want["dedup"], (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0c7885523fa126d97358f2abcb2cad7d75707c17

# lambda__sqs: a FIFO SQS event-source-mapping record omits MessageDeduplicationId, so a content-based deduplication id never reaches the consumer

> _Note: this issue was identified against the code base at commit `0c7885523fa126d97358f2abcb2cad7d75707c17`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendMessage

## Description
Cause 1 of 1: the `attributes` map of an SQS event-source-mapping record delivered to a Lambda handler carries no `MessageDeduplicationId` for a message sent to a FIFO queue with `ContentBasedDeduplication="true"` and no explicit deduplication id. Failing check id: lambda__sqs.sqs-fifo-esm-record-carries-group-dedup-and-sequence-number.

AWS: Smithy (com-amazonaws-sqs-amazonsqs) SendMessageRequest.MessageDeduplicationId documents, for FIFO queues: "If you aren't able to provide a MessageDeduplicationId and you enable ContentBasedDeduplication for your queue, Amazon SQS uses a SHA-256 hash to generate the MessageDeduplicationId using the body of the message (but not the attributes of the message)", and "The MessageDeduplicationId is available to the consumer of the message (this can be useful for troubleshooting delivery issues)." So for every FIFO message the service holds a deduplication id — the one the sender supplied, or, when the sender supplied none on a ContentBasedDeduplication queue, the lowercase hex SHA-256 of the message body bytes — and that id is surfaced to the consumer. In a Lambda SQS event-source-mapping record it is surfaced as the `MessageDeduplicationId` entry of the record's `attributes` map, alongside `MessageGroupId` and `SequenceNumber` (recorded behavior: both of those are present and correct in this emulator, the check's assertions on them passed; only the deduplication id is absent).

Emulator: for the same message, `attributes.get("MessageDeduplicationId")` is absent — the replay reports `MessageDeduplicationId None != '<sha256-hex-of-body>'` (the expected value is the 64-character lowercase hex SHA-256 of that message's body; the literal digest in the replay output is that one run's body hash and is not part of the requirement). The emulator either never derives and stores a content-based deduplication id at SendMessage time, or derives it but never copies it into the event-source-mapping record's attributes map.

Why: a consumer that keys idempotency, dedup-window troubleshooting or exactly-once bookkeeping off `record.attributes.MessageDeduplicationId` — the documented way to recover the id SQS actually deduplicated on, and the only way to see the generated id at all, since SendMessage does not return it — reads None against real AWS's SHA-256 value. Handlers that compare the id against a store of processed ids silently treat every FIFO message as new; handlers that dereference the value raise where real AWS gives a string.

Fix: the SQS SendMessage handler's FIFO deduplication-id derivation (compute the SHA-256 hex of the message body when ContentBasedDeduplication is enabled and no MessageDeduplicationId is supplied, and persist it on the stored message) together with the Lambda event-source-mapping record builder that populates the SQS record's `attributes` map, which must emit `MessageDeduplicationId` for FIFO sources exactly as it already emits `MessageGroupId` and `SequenceNumber`.

Not covered by any open issue: 20261222T110857Z-lambda-sqs-an-sqs-event-source-mapping-s.md concerns ReportBatchItemFailures redrive, 20261109T185037Z-lambda-sqs-3-net-new-causes-dotnet-go-java-ruby.md concerns runtime families, async destinations and a FIFO mapping's MaximumBatchingWindow — none of them names the record's deduplication-id attribute, and this check is not marked OWNED or ALREADY FILED in the replay report.

Traces: lambda__sqs.sqs-fifo-esm-record-carries-group-dedup-and-sequence-number (verdict: mismatch).

## Evidence
Failing check: [mismatch] lambda__sqs.sqs-fifo-esm-record-carries-group-dedup-and-sequence-number

Replay detail:
  File "check_lambda__sqs_sqs_fifo_esm_record_carries_group_dedup_and_sequence_number.py", line 76, in run
    assert attrs.get("MessageDeduplicationId") == want["dedup"], (
  AssertionError: <messageId>: MessageDeduplicationId None != '<64-hex sha256 of the message body>'

Expected (AWS): for a message sent with MessageGroupId and no MessageDeduplicationId to a FIFO queue created with FifoQueue=true and ContentBasedDeduplication=true, the Lambda event-source-mapping record's attributes map contains MessageDeduplicationId = hex(SHA-256(message body)). The fixed part of the requirement is the attribute name and that it is populated; the value is derived from the request's body bytes (or is the sender-supplied id when one was given).

Actual (emulator): the attributes map has no MessageDeduplicationId entry at all (lookup yields None), while the same record's MessageGroupId and SequenceNumber entries are present and match the values SendMessage reported — the check's earlier assertions on those two passed.

## Steps to Reproduce
1. Create a FIFO queue with FifoQueue="true", ContentBasedDeduplication="true", VisibilityTimeout="60", and a second standard queue to use as a sink.
2. Create an execution role allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the FIFO queue and sqs:SendMessage on the sink, then a Python function whose handler forwards json.dumps(event["Records"]) to the sink.
3. CreateEventSourceMapping(EventSourceArn=<fifo queue arn>, FunctionName=<fn>, BatchSize=10).
4. SendMessage to the FIFO queue with MessageGroupId=<group> and NO MessageDeduplicationId.
5. Receive from the sink and read the forwarded record's attributes map.
6. Observe attributes["MessageDeduplicationId"] is missing; AWS returns the lowercase hex SHA-256 of the message body sent in step 4 (MessageGroupId and SequenceNumber are present in both).
