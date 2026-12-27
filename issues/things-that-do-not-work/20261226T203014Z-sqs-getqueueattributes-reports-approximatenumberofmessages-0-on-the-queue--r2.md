Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: sqs|GetQueueAttributes|2xx->2xx|$
Issue-Related: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: 5b01af6cfaa048a957fdf98377aa6add54b3e898

# sqs GetQueueAttributes reports ApproximateNumberOfMessages 0 on the queue targeted by an eventbridgev2 subscriber

> _Note: this issue was identified against the code base at commit `5b01af6cfaa048a957fdf98377aa6add54b3e898`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueueAttributes

## Description
ONE cause on service token sqs (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#9, operation GetQueueAttributes).

Cause 1 of 1: GetQueueAttributes on the SQS queue that an EventBridge v2 subscriber names as its delivery target reports ApproximateNumberOfMessages '0' for the whole poll window (37 attempts, capped at 180s) after an event has been published to the subscribed bus, where the recording reports '1'. The queue never shows the delivered event, so no poller can ever observe it.

AWS: Smithy (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json, com.amazonaws.sqs#GetQueueAttributes): input { QueueUrl: String @required, AttributeNames: AttributeNameList (xmlName AttributeName, flattened) }; output GetQueueAttributesResult { Attributes: QueueAttributeMap (xmlName Attribute, flattened) }; errors InvalidAddress (404), InvalidAttributeName (400), InvalidSecurity (403), QueueDoesNotExist (400, awsQueryError AWS.SimpleQueueService.NonExistentQueue), RequestThrottled (403), UnsupportedOperation (400, awsQueryError AWS.SimpleQueueService.UnsupportedOperation). The operation itself answers correctly here (HTTP 200 with an Attributes map); what is wrong is the VALUE. ApproximateNumberOfMessages is documented as the number of messages available for retrieval from the queue, so it must be derived from the same stored message set ReceiveMessage reads. The cross-service leg — eventbridgev2 PutEvents on a bus that has a subscriber whose target is this queue, and that subscriber delivering the matched event to the queue — is recorded behavior only: the recording shows the event enqueued and then counted. The requirement is that an event a subscriber delivered to its SQS target queue is stored as an available message and is counted by the next GetQueueAttributes; the literal count '1' in this one recording is the number of events that recording published, not part of the template.

Emulator: answers HTTP 200 but with Attributes.ApproximateNumberOfMessages = '0'. Replay reports "$.Attributes.ApproximateNumberOfMessages: value_mismatch (expected '1', got '0')" and "$.Attributes.ApproximateNumberOfMessages: poll: not in ['1'] after 37 attempt(s)" with "$: poll capped at 180s" — the value never changes for the whole window, so this is not a timing artefact of a slow delivery.

Why: a client that provisions an EventBridge v2 subscriber with an SQS target and then waits on the queue depth sees a successful call reporting an empty queue forever. It cannot distinguish "the event has not arrived yet" from "the delivery was dropped", so every depth-driven wait, drain loop and autoscaling signal built on that queue blocks or scales to zero while every call reports success.

Fix: the eventbridgev2 subscriber-delivery path that must enqueue a matched event onto its SQS target queue (crate::state::subscriber_delivery in the eventbridgev2 service crate), and the sqs queue message state plus the GetQueueAttributes handler that derives ApproximateNumberOfMessages from it — the count must be computed from the same stored, available message set ReceiveMessage reads, so a delivered message is counted by one and returned by the other.

Hypothesis (neither the model nor the recording states it): this is very likely downstream of the eventbridgev2 leg of the SAME fixture — step task#4 (CreateEventBus) is refused HTTP 400 by this emulator, so the bus, its subscriber and the publish that should feed this queue may never exist, and 8 steps of this fixture are reported blocked. That refusal is filed separately in this same run as the eventbridgev2 CreateEventBus issue. Replay nonetheless reports THIS cluster as unowned (owned_by empty, stub_path empty): no open issue carries its replay key. After the CreateEventBus refusal is fixed this step must be re-replayed in its own right, and if ApproximateNumberOfMessages is still '0' the fault is in the subscriber delivery into SQS and in the attribute's derivation.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9.

Related open issues, named because they look similar and do NOT carry this step's replay key, so none of them closes it: 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md (the same attribute stuck at 0, but on the queue of the sesv2 configuration-set/SNS fixture, a different fixture and a different upstream leg), 20261221T155531Z-sqs-receivemessage-returns-an-empty-body-on-a.md (the sibling ReceiveMessage step task#10 of THIS fixture, which replay reports as owned by it and which is therefore not re-filed here) and 20261115T163456Z-cloudformation-cloudwatch-sns-sqs-a-deleted-queue-s-getqueueattributes-carries-the-legacy.md (the refusal wording for a deleted queue).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, "/__admin/health answered 200 and the :34721 data listener accepts"): 19 fixtures replayed, 212 steps — 201 passed, 3 mismatched, 0 errored, 8 blocked, score 94.8%, bootstrap_signal=false, 3 divergence clusters.

[mismatch] service=sqs, operation=GetQueueAttributes, fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#9, cluster of 1 (affected: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9), stub_path empty, owned_by empty:
  divergence_key: service=sqs|GetQueueAttributes|status=200->200|keys=$,$.Attributes.ApproximateNumberOfMessages
  expected_status 200, actual_status 200
  $: poll capped at 180s (expected {'Attributes': {'ApproximateNumberOfMessages': '1'}}, got {'Attributes': {'ApproximateNumberOfMessages': '0'}})
  $.Attributes.ApproximateNumberOfMessages: value_mismatch (expected '1', got '0')
  $.Attributes.ApproximateNumberOfMessages: poll: not in ['1'] after 37 attempt(s) (expected '1', got '0')

Expected (AWS, recorded): HTTP 200 whose Attributes map reports ApproximateNumberOfMessages equal to the number of events the subscriber delivered to the queue (one, in this recording).
Actual (emulator): HTTP 200 with ApproximateNumberOfMessages '0', unchanged across 37 polling attempts over the full 180s window.

Context in the same fixture: step task#4 (eventbridgev2 CreateEventBus) is refused HTTP 400 by the emulator (filed separately in this run), 8 steps of the fixture are reported blocked, and the sibling step task#10 (sqs ReceiveMessage) answers HTTP 200 with an empty body and is reported owned_by 20261221T155531Z-sqs-receivemessage-returns-an-empty-body-on-a.md.

Model evidence (smithy_query, services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): GetQueueAttributes input { QueueUrl @required, AttributeNames (xmlName AttributeName, flattened) }; output GetQueueAttributesResult { Attributes: QueueAttributeMap (xmlName Attribute, flattened) }; errors InvalidAddress/404, InvalidAttributeName/400, InvalidSecurity/403, QueueDoesNotExist/400 (AWS.SimpleQueueService.NonExistentQueue), RequestThrottled/403, UnsupportedOperation/400 (AWS.SimpleQueueService.UnsupportedOperation). No modeled error covers a delivered-but-uncounted message, so the divergence is purely in the attribute value the 200 carries.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs: its SQS setup (CreateQueue, GetQueueAttributes for the QueueArn, SetQueueAttributes with the policy allowing the EventBridge principal to sqs:SendMessage) replays as passing.
3. Fix or work around the upstream leg first: step task#4 (eventbridgev2 CreateEventBus) is currently refused HTTP 400, so the bus, its subscriber and the publish never happen. CreateEventBus must answer 200 with the CREATING bus, a subscriber targeting the queue must be created, and eventbridgev2 PutEvents must publish a matching event to that bus.
4. Step task#9: call sqs GetQueueAttributes on that queue with AttributeNames including ApproximateNumberOfMessages, polling as the fixture does. Observe '0' for the whole window where the recording reports the delivered event count.
5. Confirm the attribute's derivation independently of the cross-service leg: SendMessage directly to the same queue, then GetQueueAttributes and check ApproximateNumberOfMessages counts it; ReceiveMessage and DeleteMessage, then check the count drops back to '0'. The count and ReceiveMessage must agree because both read the same stored available-message set.
6. Confirm the delivery leg: with a subscriber whose target is the queue, publish one event to the bus and check the queue depth becomes 1 and ReceiveMessage returns the event body.
7. Re-replay eventbridgev2-subscriber-delivers-published-event-to-sqs#task#9 and confirm ApproximateNumberOfMessages reaches the recorded value within the poll window.
