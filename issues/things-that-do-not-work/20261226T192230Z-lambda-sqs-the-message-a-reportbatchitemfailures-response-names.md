Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue
Issue-Key: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue|_collect#22|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# lambda__sqs: the message a ReportBatchItemFailures response names is still never redriven to the queue's dead-letter target

> _Note: this issue was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: with an SQS event source mapping configured for `ReportBatchItemFailures`, the message the handler names in `batchItemFailures` never reaches the source queue's `deadLetterTargetArn`, so the partial-batch-failure contract is unobservable end to end. The resolved issue 20261218T024749Z-lambda-sqs-a-message-a-handler-names-in.md carried exactly this check id and concluded that the chain holds and that the remaining gap is the recorded check's own wait budget; this replay shows the check still failing with the same assertion, and a resolved issue does not cover a failing check, so it is re-filed here rather than left unreported. This is NOT a refusal: CreateQueue, SendMessageBatch, CreateFunction and CreateEventSourceMapping all succeed, so there is no status, error code or message to quote — the divergence is an absent effect.

AWS: CreateEventSourceMapping models `FunctionResponseTypes` (enum value `ReportBatchItemFailures`) beside `EventSourceArn`, `BatchSize` and `FunctionName`; `POST /2015-03-31/event-source-mappings`, success 202. With that response type enabled, Lambda reads the handler's returned `batchItemFailures`: every record NOT named is deleted from the queue, and every record that IS named is left on the queue so its visibility timeout lapses and it is received again. The source queue's own `RedrivePolicy` (`deadLetterTargetArn`, `maxReceiveCount`) then applies on that next receive: once the receive count passes `maxReceiveCount` the message is moved to the dead-letter target, keeping its `Body` and `MessageAttributes` verbatim and carrying the system attribute `DeadLetterQueueSourceArn` naming the source queue. An `itemIdentifier` that is empty, or that names no message in the batch, makes the whole response malformed and Lambda fails the ENTIRE batch, so every message in it is redriven the same way. (AWS docs: Reporting batch item failures; Amazon SQS dead-letter queues. The redrive effect itself is recorded behavior only — the model states none of it.)

Emulator: the well-formed twin's named failure never appears in its dead-letter queue within the check's polling budget — the dead-letter queue is read as empty, not as holding the wrong message or a copy missing its attributes. Hypothesis: either the named record is deleted along with the rest of the batch, or it is released without the receive that `RedrivePolicy` counts, so the redrive is never triggered; alternatively the whole chain settles later than any client would wait.

Why: a client relying on AWS's behavior loses poison-message isolation. `ReportBatchItemFailures` exists so a handler can succeed on most of a batch and have only the bad records retried and eventually dead-lettered. Here the reported failure is neither visibly retried nor dead-lettered, so DLQ-depth alarms never fire, drain-the-DLQ runbooks have nothing to drain, and a real poison-message regression is indistinguishable from correct operation.

Fix: the Lambda SQS event-source-mapping poller — the component that applies the function's `ReportBatchItemFailures` response to the polled batch (delete the unnamed records, release the named ones so their receive is counted, and treat an empty or unmatched `itemIdentifier` as a whole-batch failure) — together with the SQS queue state that counts receives, applies `RedrivePolicy` and stamps `DeadLetterQueueSourceArn` on the moved copy. If the behavior is already present, the remaining work is making it observable within a client-scale wait rather than only in an in-process test.

The requirement is not any particular queue name, message id, body token or tracer value — those are per-run values. It is that (a) a named `itemIdentifier` leaves its message on the source queue while the unnamed records are deleted, (b) `RedrivePolicy` moves that message to `deadLetterTargetArn` once `maxReceiveCount` is passed, (c) the redriven copy preserves `Body` and `MessageAttributes` and reports `DeadLetterQueueSourceArn` = the source queue ARN, and (d) an empty or unmatched `itemIdentifier` fails the whole batch so every message in it is redriven the same way.

Traces: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue

## Evidence
Expected (AWS): after the ESM delivers the two-message batch from the "wellformed" queue (VisibilityTimeout 15, RedrivePolicy maxReceiveCount "1") and the handler returns {"batchItemFailures": [{"itemIdentifier": "<messageId of the reject- message>"}]}, the accept- message is deleted and the reject- message is left on the queue; with maxReceiveCount=1 it is redriven to the dead-letter queue, where a receive yields exactly one message whose Body is the reject- body, whose MessageAttributes.tracer is {"StringValue": "r-<token>", "DataType": "String"} and whose Attributes.DeadLetterQueueSourceArn is the source queue's ARN. The "malformed" twin, whose handler returns an empty itemIdentifier, redrives BOTH of its messages the same way.

Actual (emulator), from this replay:

  AssertionError: dead-letter queue held [], still missing ['reject-wellformed-2f82c6c3edcf']

raised in _collect (line 143) from run line 253 of check_lambda__sqs_sqs_esm_empty_item_identifier_in_a_partial_batch_response_fails_the_whole_batch_into_the_dead_letter_queue.py. No HTTP status, error code or message is produced on this path — all control-plane and data-plane calls succeeded — so the divergence is the absent redrive.

Fixed vs variable: the fixed requirement is that the named failure be redriven to deadLetterTargetArn once maxReceiveCount is passed, carrying its Body and MessageAttributes unchanged and DeadLetterQueueSourceArn = the source queue ARN, and that an empty itemIdentifier redrive the whole batch. The queue names, the bodies (reject-wellformed-<token>), the tracer values (r-<token>) and the message ids in any single run are per-run values filling that template.

## Steps to Reproduce
Replay the behavioral suite and re-run exactly the check id in trace_ids.

Manually:
1. Create two dead-letter queues, then two source queues each with Attributes={"VisibilityTimeout": "15", "RedrivePolicy": {"deadLetterTargetArn": <its DLQ arn>, "maxReceiveCount": "1"}} — call them <base>-malformed and <base>-wellformed.
2. Create an execution role trusting lambda.amazonaws.com granting sqs:ReceiveMessage, sqs:DeleteMessage, sqs:GetQueueAttributes on both source queues plus basic log permissions.
3. Create a python3.12 function (Timeout 5, env MALFORMED_SOURCE=<base>-malformed) whose handler returns {"batchItemFailures": [{"itemIdentifier": ""}]} when a record's eventSourceARN ends with :<base>-malformed, and otherwise names the messageId of every record whose body starts with "reject-". Wait for State=Active.
4. SendMessageBatch two messages to each source queue: body reject-<label>-<token> with MessageAttributes.tracer = r-<token>, and body accept-<label>-<token> with tracer = a-<token>.
5. CreateEventSourceMapping(FunctionName=..., EventSourceArn=<source queue arn>, BatchSize=10, FunctionResponseTypes=["ReportBatchItemFailures"]) for each source queue.
6. Poll <base>-wellformed-dlq with receive_message(MessageAttributeNames=['All'], AttributeNames=['All']). AWS delivers exactly the reject-wellformed-<token> message with its tracer intact and DeadLetterQueueSourceArn naming <base>-wellformed; the emulator leaves the queue empty.
7. Poll <base>-malformed-dlq the same way and expect BOTH of its messages, each with its own tracer and DeadLetterQueueSourceArn.
