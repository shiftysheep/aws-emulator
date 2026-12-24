Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$
Issue-Related: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: abda7a411b29ba86415803bad4eb694822a77f88

# sqs GetQueueAttributes reports ApproximateNumberOfMessages 0 on the queue an eventbridgev2 subscriber delivers to

> _Note: this issue was identified against the code base at commit `abda7a411b29ba86415803bad4eb694822a77f88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueueAttributes

## Description
ONE cause on service token sqs (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#9, operation GetQueueAttributes).

Cause 1 of 1: after an event has been published onto an EventBridge v2 bus whose subscriber targets an SQS queue, GetQueueAttributes on that queue answers HTTP 200 but reports ApproximateNumberOfMessages '0' for the whole polling window, where the recording reports '1'. The queue never accounts for the event the subscriber should have delivered to it.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json, com.amazonaws.sqs#GetQueueAttributes): input { QueueUrl (String, @required), AttributeNames (AttributeNameList, xmlName AttributeName, flattened) }; output GetQueueAttributesResult with the single member Attributes (QueueAttributeMap, xmlName Attribute, flattened), i.e. a map of attribute name to a STRING value — ApproximateNumberOfMessages is serialized as a decimal string, not a number. Modeled refusals are InvalidAddress (404), InvalidAttributeName (400), InvalidSecurity (403), QueueDoesNotExist (400, awsQueryError AWS.SimpleQueueService.NonExistentQueue), RequestThrottled (403) and UnsupportedOperation (400, awsQueryError AWS.SimpleQueueService.UnsupportedOperation). None of them covers 'a message was delivered to the queue but is not counted', so for a queue holding one available message the only correct answer is a 200 whose Attributes.ApproximateNumberOfMessages is the count of available messages — '1' once the delivered event is enqueued. The cross-service leg (eventbridgev2 CreateEventBus -> event source -> subscriber with an SQS target -> published event delivered to that queue) is recorded behavior only: the recording shows the published event becoming an available message on the target queue within the poll window. The requirement is that an event delivered by a subscriber to its SQS target is stored as an available message and is counted by the next GetQueueAttributes; the concrete queue name/URL, the message body and the timing of this one recording are per-run values and are not part of the requirement.

Emulator: answers HTTP 200 with Attributes.ApproximateNumberOfMessages '0' and never changes. Replay reports "$.Attributes.ApproximateNumberOfMessages: value_mismatch (expected '1', got '0')" and "$.Attributes.ApproximateNumberOfMessages: poll: not in ['1'] after 37 attempt(s)", with the poll capped at 180s — so this is not a timing flake inside the recorded window but a count that stays at zero for 37 attempts over the full 180s budget. No error and no other diverging member: the shape and the status are right, only the count is wrong.

Why: a client that consumes EventBridge v2 events by polling the depth of the subscriber's SQS target sees a permanently empty queue. Because the answer is a successful 200 with a well-formed Attributes map rather than a refusal, the consumer cannot distinguish 'no event yet' from 'the event was dropped': depth-based waits, autoscaling signals and consumer loops gated on ApproximateNumberOfMessages spin forever, and the whole event-driven workflow stalls with nothing to surface as an error.

Fix: the subscriber delivery path that must enqueue a published event as an available message on its SQS target, plus the SQS queue message state and the GetQueueAttributes handler in the sqs service crate that projects the counters out of it — ApproximateNumberOfMessages must be computed from the same stored message set that ReceiveMessage reads, so the two agree, and must be serialized as a decimal string.

Hypothesis (stated by neither the model nor the recording): this may be downstream of the eventbridgev2 leg of the SAME fixture — step task#4 (eventbridgev2 CreateEventBus) is refused HTTP 400 by the emulator and replay reports it owned by open issue 20261217T021529Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-http--r2.md — so the bus, its event source and its subscriber may never exist and nothing is ever published toward the queue. Replay nonetheless reports THIS cluster as unowned (owned_by empty, stub_path empty): no open issue carries its replay key. Once the CreateEventBus refusal is fixed this step must be re-replayed in its own right, and if the count is still '0' the fault is in the subscriber-to-SQS delivery and in the attribute-counting state.

Related open issues, named because they look similar and do NOT carry this step's replay key, so none of them closes it: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md (the same symptom on a DIFFERENT fixture — a queue subscribed to a sesv2 configuration-set delivery-event SNS topic), 20261218T020816Z-sqs-receivemessage-returns-an-empty-body-for-the.md (the ReceiveMessage side of that sesv2 fixture) and 20261217T021529Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-http--r2.md (the upstream create in this fixture, already owned and not re-filed here). The sibling ReceiveMessage step of THIS fixture (task#10) is likewise reported owned and is not re-filed.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, "/__admin/health answered 200 and the :42231 data listener accepts"): 19 fixtures replayed, 212 steps — 201 passed, 3 mismatched, 0 errored, 8 blocked, score 94.8%, bootstrap_signal=false, 3 divergence clusters.

[mismatch] service=sqs, operation=GetQueueAttributes, fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#9, cluster of 1 (affected: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9), stub_path empty, owned_by empty:
  divergence_key: service=sqs|GetQueueAttributes|status=200->200|keys=$,$.Attributes.ApproximateNumberOfMessages
  expected_status 200, actual_status 200
  $: poll capped at 180s (expected {'Attributes': {'ApproximateNumberOfMessages': '1'}}, got {'Attributes': {'ApproximateNumberOfMessages': '0'}})
  $.Attributes.ApproximateNumberOfMessages: value_mismatch (expected '1', got '0')
  $.Attributes.ApproximateNumberOfMessages: poll: not in ['1'] after 37 attempt(s) (expected '1', got '0')

Expected (AWS, recorded): HTTP 200 whose Attributes map reports ApproximateNumberOfMessages '1' — the one event the EventBridge v2 subscriber delivered to its SQS target, available on the queue. The '1' is the count of available messages, not a literal from this run.
Actual (emulator): HTTP 200, Attributes.ApproximateNumberOfMessages '0', unchanged across 37 polling attempts over the full 180s window.

Context in the same fixture: step task#4 (eventbridgev2 CreateEventBus) is refused HTTP 400 and is reported owned_by 20261217T021529Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-http--r2.md; step task#10 (sqs ReceiveMessage, empty body) is reported owned_by 20261218T020816Z-sqs-receivemessage-returns-an-empty-body-for-the.md. Neither is re-filed here and neither carries this GetQueueAttributes cluster's replay key.

Model evidence (smithy_query, services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): GetQueueAttributes input { QueueUrl @required, AttributeNames (xmlName AttributeName, flattened) }; output GetQueueAttributesResult { Attributes: QueueAttributeMap, xmlName Attribute, flattened } — string-valued attribute map; errors InvalidAddress/404, InvalidAttributeName/400, InvalidSecurity/403, QueueDoesNotExist/400 (AWS.SimpleQueueService.NonExistentQueue), RequestThrottled/403, UnsupportedOperation/400 (AWS.SimpleQueueService.UnsupportedOperation). ReceiveMessage's output is ReceiveMessageResult { Messages: MessageList, xmlName Message, flattened }, so the same stored message set must back both the count and the receive. No modeled error covers a delivered-but-uncounted message, so the divergence is purely in the attribute value.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs and let its setup run: the SQS queue for the subscriber target is created and its attributes/policy are set (these steps replay as passing), then eventbridgev2 CreateEventBus at step task#4 (currently refused 400 — owned by 20261217T021529Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-http--r2.md), the event source, the subscriber with that queue as its target, and the event publish.
3. Step task#9: call sqs GetQueueAttributes on the target queue with AttributeNames including ApproximateNumberOfMessages, polling as the fixture does. Observe HTTP 200 with Attributes.ApproximateNumberOfMessages '0' for every attempt (37 attempts / 180s) where the recording reports '1' once the published event is delivered.
4. While fixing, first make the upstream legs work (CreateEventBus must mint the bus, and the subscriber must accept an SQS target), then confirm the publish actually stores an available message on the target queue.
5. Confirm the counter is computed from stored messages rather than pinned at zero, independently of EventBridge: SendMessage directly to the same queue, then GetQueueAttributes and check ApproximateNumberOfMessages is the string '1'; ReceiveMessage and DeleteMessage it, then check the count returns to '0'. Cross-check that GetQueueAttributes and ReceiveMessage agree on the same stored set.
6. Re-replay eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9 and confirm the delivered event is counted within the poll window.
