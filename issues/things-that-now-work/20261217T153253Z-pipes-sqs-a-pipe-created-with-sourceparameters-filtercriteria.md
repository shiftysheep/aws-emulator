Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
Issue-Key: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered|_collect#31|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: d20d75a97716a8fdab75f33e5fa7bb1db3da4582

# pipes__sqs: a pipe created with SourceParameters.FilterCriteria never relays the matching SQS record to its SQS target

> _Note: this issue was identified against the code base at commit `d20d75a97716a8fdab75f33e5fa7bb1db3da4582`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One root cause in the Pipes data plane for an SQS source carrying FilterCriteria. The open issue 20261216T220230Z-lambda-pipes-sqs-a-cloudformation-deployed-pipe-with.md describes the same symptom for a CloudFormation-provisioned pipe with a Lambda target, and the open issue 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md covers only re-installing FilterCriteria through UpdatePipe on an already-RUNNING pipe; neither carries this check's replay key, and this one is a pipe created directly through the Pipes API with an SQS source and an SQS target, so it is filed here.

Cause 1 of 1: a pipe whose SourceParameters.FilterCriteria matches a source record never delivers that record to its target queue.
AWS: Smithy: CreatePipe takes SourceParameters.FilterCriteria, a structure whose member Filters is a FilterList of @length min 0 / max 5 Filter structures, each with a Pattern (EventPattern, @length max 4096, sensitive), documented as "The collection of event patterns used to filter events" and evaluated with EventBridge event-pattern semantics. Recorded behavior: with SqsQueueParameters.BatchSize set and a single filter whose pattern is {"body": {"kind": ["wanted"]}}, a pipe in CurrentState RUNNING consumes both the matching and the non-matching message from the source queue, relays ONLY the matching one, and the target message body is the SQS record envelope whose keys are exactly attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId and receiptHandle — with body the source body verbatim as a string, messageId and md5OfBody equal to what SendMessage returned for the source message, eventSource "aws:sqs", eventSourceARN the SOURCE queue ARN, awsRegion the request region, messageAttributes lowercase-keyed (dataType/stringValue), and attributes exactly ApproximateFirstReceiveTimestamp, ApproximateReceiveCount (the string "1" for a once-received record), SenderId and SentTimestamp. The source queue then drains to ApproximateNumberOfMessages 0 and ApproximateNumberOfMessagesNotVisible 0.
Emulator: nothing ever arrives on the target queue. The check polls the target with long-polling ReceiveMessage and was killed at the harness budget ("Check timed out after 60.0s") before the positive control — the MATCHING record — was ever seen, so the envelope assertions were never reached. Other pipes__sqs checks pass (14/15), so the SQS->SQS relay works when no FilterCriteria is configured; installing FilterCriteria at CreatePipe makes the pipe inert.
Why: a client that filters at the pipe instead of in its consumer gets a pipe reporting CurrentState RUNNING that forwards nothing at all. Both the positive case (matching records are relayed, wrapped in the SQS record envelope) and the negative case it is paid for (non-matching records suppressed yet consumed) become indistinguishable from a pipe that is simply dead, with no error anywhere to say why.
Fix: the Pipes relay loop for an SQS source — specifically the FilterCriteria evaluation applied to a polled SQS record (event-pattern matching against the record envelope's `body`, not against the raw message, and a filter list that matches nothing must drop the record rather than halt the batch) and the envelope construction at the polling end so eventSourceARN names the source queue. The CreatePipe handler in the Pipes service crate (services/service-com-amazonaws-pipes-pipes) stores the criteria; the divergence is in the loop that consumes them.
Traces: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

## Evidence
Expected: within the check's wait the target queue receives exactly one message, whose JSON body is the SQS record envelope for the matching source message (keys attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId, receiptHandle; body == the source body string; messageId == SendMessage's MessageId; md5OfBody == SendMessage's MD5OfMessageBody; eventSource == "aws:sqs"; eventSourceARN == the source queue ARN; attributes.ApproximateReceiveCount == "1"), the non-matching message never appears at the target, and the source queue drains to zero visible and zero in-flight.
Actual: no message of any shape reaches the target queue; the check was terminated with 'Check timed out after 60.0s' while still waiting for the matching record, so neither the delivery assertions nor the suppression assertions could be evaluated. Check id: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

## Steps to Reproduce
1. Create two standard SQS queues, src (VisibilityTimeout 60) and dst, and an IAM role trusted by pipes.amazonaws.com allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on src and sqs:SendMessage on dst.
2. pipes:CreatePipe with Source=<src ARN>, Target=<dst ARN>, RoleArn=<the role>, SourceParameters={'FilterCriteria': {'Filters': [{'Pattern': '{"body": {"kind": ["wanted"]}}'}]}, 'SqsQueueParameters': {'BatchSize': 10}}.
3. Poll pipes:DescribePipe until CurrentState is RUNNING.
4. SendMessage to src twice: body {"kind": "unwanted", "marker": "suppressed"} and body {"kind": "wanted", "marker": "control"}, each with a String message attribute.
5. Long-poll ReceiveMessage on dst — the matching record never arrives (expected: one message carrying the SQS record envelope for the "wanted" body; the "unwanted" one must never arrive, yet src must still drain to ApproximateNumberOfMessages 0 / ApproximateNumberOfMessagesNotVisible 0).
