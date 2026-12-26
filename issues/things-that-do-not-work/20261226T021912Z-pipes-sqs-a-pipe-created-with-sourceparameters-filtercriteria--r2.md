Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
Issue-Key: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered|_collect#31|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 6e7fa626ab3412265c0a72d84e8096ee4def7b51

# pipes__sqs: a pipe created with SourceParameters.FilterCriteria still relays nothing to its SQS target, so the filter negative reaches no verdict

> _Note: this issue was identified against the code base at commit `6e7fa626ab3412265c0a72d84e8096ee4def7b51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
This issue has 1 cause; it must be closed before submitting. Resolved issue 20261217T153253Z-pipes-sqs-a-pipe-created-with-sourceparameters-filtercriteria.md carries this same check id and was marked fixed, but the check still does not reach a verdict in this run; a resolved issue does not cover a live failure, so it is filed again here with what this replay shows. The call is not refused — CreatePipe and DescribePipe answer normally — so this is a delivery gap, not a regressed refusal.

Cause 1 of 1: an SQS->SQS pipe created with SourceParameters.FilterCriteria reports CurrentState RUNNING but the matching source record never reaches the target queue, so the check spends its whole budget long-polling the target and is killed before the positive control is observed. Failing check: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#CreatePipe accepts SourceParameters.FilterCriteria, whose Filters is a FilterList (@length 0..5) of Filter{Pattern: EventPattern, @length max 4096, sensitive}, documented as "The collection of event patterns used to filter events", evaluated with EventBridge event-pattern semantics against the record envelope. The delivery itself is recorded behavior only: with SqsQueueParameters.BatchSize set and one filter {"body": {"kind": ["wanted"]}}, a pipe whose DescribePipe CurrentState is RUNNING consumes BOTH the matching and the non-matching source message, relays only the matching one, and the target message body is the SQS record envelope whose keys are exactly attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId and receiptHandle — body the source body verbatim as a string, messageId and md5OfBody equal to what SendMessage returned for the SOURCE message, eventSource "aws:sqs", eventSourceARN the SOURCE queue ARN, awsRegion the request region, messageAttributes lowercase-keyed (dataType/stringValue), md5OfMessageAttributes equal to SendMessage's MD5OfMessageAttributes, and attributes exactly ApproximateFirstReceiveTimestamp, ApproximateReceiveCount (the string "1" for a once-received record), SenderId and SentTimestamp; the target message carries no MessageAttributes of its own. The source queue then drains to ApproximateNumberOfMessages "0" and ApproximateNumberOfMessagesNotVisible "0", including the suppressed record.

Emulator: nothing observable arrives at the target. Replay reports `[mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered / Error: Check timed out after 60.0s`, with no frame, so not even the positive-control assertion ("the matching record must reach the pipe target") is evaluated, let alone the envelope, the suppression or the source-drain assertions. The harness's own check intentionally accepts a bare forwarded body as well as the envelope so that a wrong SHAPE fails loudly instead of timing out — a timeout therefore means no message of any shape was seen. Every other pipes__sqs check passes (14/15), so the plain SQS->SQS relay delivers; the configuration that distinguishes this one is FilterCriteria installed at CreatePipe. Hypothesis (the replay reached no stage, so the replay does not confirm it): the filter stage drops every polled record, or the record it evaluates the pattern against is not the envelope the pattern addresses via `body`.

Why: filtering at the pipe instead of in the consumer is the whole point of FilterCriteria. A client gets a pipe that reports CurrentState RUNNING, stores the criteria and returns no error, yet forwards nothing at all — indistinguishable from a dead pipe, with no status or error anywhere to explain it. The negative the feature is bought for (non-matching records suppressed but still consumed, so the source drains) is equally unobservable, and a client cannot tell a correct suppression from a total outage.

Fix: the Pipes data plane's filter stage for an SQS source — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs: the event pattern must be evaluated against the SQS record envelope the pipe builds at the polling end (so a `body` clause addresses the source message body parsed as JSON), a record matching any filter in the list must be relayed with that same envelope (eventSourceARN naming the SOURCE queue), and a record matching none must be dropped and deleted from the source rather than halting the batch. The CreatePipe handler already stores the criteria; the divergence is in the loop that consumes them.

Traces: pipes__sqs.pipe-filter-criteria-non-matching-not-delivered. Related open issues, named because a reader will find them and neither claimed this replay key: 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md covers FilterCriteria REPLACED by UpdatePipe on an already-running pipe, and 20261222T005020Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r6.md covers a CloudFormation-deployed pipe with a Lambda target; this one is a pipe created directly through the Pipes API with an SQS source and an SQS target.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): 229/243 passed; pipes__sqs 14/15 (the other fourteen SQS-source delivery checks pass, so the relay and the SQS/IAM/STS calls used here all work).

[mismatch] pipes__sqs.pipe-filter-criteria-non-matching-not-delivered
  Error: Check timed out after 60.0s   (no frame reported)

Setup the check performs: source queue (VisibilityTimeout=60) and target queue; role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on the source and sqs:SendMessage on the target; CreatePipe(Source=<src arn>, Target=<dst arn>, SourceParameters={'FilterCriteria': {'Filters': [{'Pattern': '{"body": {"kind": ["wanted"]}}'}]}, 'SqsQueueParameters': {'BatchSize': 10}}); DescribePipe polled to CurrentState RUNNING; then SendMessage of {"kind":"unwanted","marker":"suppressed"} and {"kind":"wanted","marker":"control"}, each with a String message attribute.
Expected: the "wanted" record arrives at the target as the SQS record envelope (keys attributes, awsRegion, body, eventSource, eventSourceARN, md5OfBody, md5OfMessageAttributes, messageAttributes, messageId, receiptHandle; body == the source body string; messageId == SendMessage's MessageId; md5OfBody == SendMessage's MD5OfMessageBody; eventSource == "aws:sqs"; eventSourceARN == the SOURCE queue ARN; attributes.ApproximateReceiveCount == "1"), the "unwanted" record never appears at the target under any shape or message id, and the source queue drains to zero visible and zero in-flight.
Actual: no message of any shape is received at the target within the check's window; the check is killed at the 60 s harness budget with no assertion evaluated.
Caveat for the fixer, not a requirement: this check's internal waits (240 s for RUNNING, 240 s for the control record, a 45 s idle drain, 180 s for the source to drain) exceed the 60 s harness cap, so confirm by hand or with the cap raised whether anything is delivered at all. Queue/role/pipe names, ARNs, message ids, MD5s, hosts, ports and timestamps are per-run values and examples only.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite); pipes__sqs.pipe-filter-criteria-non-matching-not-delivered fails with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above this check's own multi-minute budget): create two standard SQS queues, src (VisibilityTimeout=60) and dst, and an IAM role trusted by pipes.amazonaws.com allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on src and sqs:SendMessage on dst.
3. pipes:CreatePipe(Name, RoleArn=<the role>, Source=<src arn>, Target=<dst arn>, SourceParameters={'FilterCriteria': {'Filters': [{'Pattern': '{"body": {"kind": ["wanted"]}}'}]}, 'SqsQueueParameters': {'BatchSize': 10}}).
4. Poll pipes:DescribePipe until CurrentState == 'RUNNING'.
5. SendMessage to src twice: {"kind": "unwanted", "marker": "suppressed"} and {"kind": "wanted", "marker": "control"}, each with a String message attribute named probe.
6. Long-poll ReceiveMessage(dst, MaxNumberOfMessages=10, WaitTimeSeconds=5, MessageAttributeNames=['All']). The "wanted" record must arrive as the SQS record envelope described above; today nothing arrives — this is the defect.
7. Once it arrives, keep draining dst for a further idle window and confirm the "unwanted" record's body and its MessageId never appear there, then poll GetQueueAttributes(src) until ApproximateNumberOfMessages and ApproximateNumberOfMessagesNotVisible are both "0".
8. Re-replay pipes__sqs.pipe-filter-criteria-non-matching-not-delivered to confirm the fix.
