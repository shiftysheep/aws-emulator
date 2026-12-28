Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.CreationTime
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.EventBusArn
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.Name
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.State
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|$.StorageConfiguration
Issue-Key: eventbridgev2|CreateEventBus|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: 5b01af6cfaa048a957fdf98377aa6add54b3e898

# eventbridgev2 CreateEventBus refuses a valid create with HTTP 400 instead of returning the CREATING bus

> _Note: this issue was identified against the code base at commit `5b01af6cfaa048a957fdf98377aa6add54b3e898`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
ONE cause on service token eventbridgev2 (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4, operation CreateEventBus).

Cause 1 of 1: CreateEventBus for a brand-new event bus whose request states a well-formed Name and a StorageConfiguration inside the modelled range is refused with HTTP 400 and no output members at all, where the recording returns HTTP 200 and the newly minted bus. Because the bus is never minted, every later step of the fixture that addresses it is blocked (8 blocked steps in this replay) and the end-to-end EventBridge v2 -> SQS delivery the fixture exercises never happens.

AWS: Smithy (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json, com.amazonaws.eventbridgev2#CreateEventBus): input { Name: EventBusName @required @length(1,256) @pattern(^[A-Za-z0-9][\.\-_A-Za-z0-9]*$), Description @length(0,512), EncryptionConfiguration, StorageConfiguration { RetentionPeriodInDays: @range(1,365) }, Tags: TagMap @length(max 200), ClientToken @idempotencyToken @length(1,64) @pattern(^[\u0021-\u007E]+$) }; output CreateEventBusResponse { EventBusArn @pattern(^arn:aws...:events:<region>:<account>:event-busv2\/<name>\/[a-z0-9]{25}$), Name, Description, EncryptionConfiguration, StorageConfiguration: StorageConfigurationOutput { RetentionPeriodInDays, RetentionWindowStartTime }, State: BusState (CREATING|CREATE_FAILED|UPDATING|UPDATE_FAILED|DELETING|ACTIVE|DELETE_FAILED), StateReason, CreationTime }, success status 200. The documented behaviour is "Provisioning is asynchronous: the bus is returned in the CREATING state and transitions to ACTIVE when ready (see the EventBusActive waiter)". The modelled refusals are ConcurrentModificationException (409), IdempotentParameterMismatchException (409), InvalidStateException (409), LimitExceededException (400), ResourceAlreadyExistsException (409), AccessDeniedException (403), InternalException (500), InvalidInputException (400) and ThrottlingException (429) — none of which covers a first create of a non-existing bus whose every stated member sits inside its declared constraints. The recording confirms that answer: HTTP 200 with Name = the requested bus name, EventBusArn in the modelled event-busv2/<name>/<25-char id> form, State = "CREATING", StorageConfiguration carrying the requested RetentionPeriodInDays plus a RetentionWindowStartTime, and a CreationTime. The generated bus id, account id, region and timestamp in the recording fill that template; they are not themselves the requirement.

Emulator: answers HTTP 400 and serializes none of the response members. Replay reports "status: expected 200, got 400" together with "$.CreationTime: missing", "$.EventBusArn: missing", "$.Name: missing", "$.State: missing (expected 'CREATING', got None)" and "$.StorageConfiguration: missing (expected {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': ...}, got None)" — i.e. the refusal replaced the whole success body. The only 400-class answers this code path can produce are InvalidInputException (this service's modelled 400 for "A request parameter is missing or not valid.") and LimitExceededException, so the refusal is one of those two.

Hypothesis (neither the model nor the recording states which gate fired, because replay captured the status only): the handler's first gate refuses, before the store is touched, any create whose request states NO ClientToken at all — crate::service::stated_client_token::states_no_idempotency_token returns true for an absent member and the handler then answers InvalidInputException with the fixed text "ClientToken is required" (that member is NOT @required in the model, so this requirement is the emulator's own, inferred from other recordings). The other candidate is the modelled input-validation front door in crate::service::validation, which serves refusals as InvalidInputException/400 in AWS's constraint envelope "N validation error(s) detected: <clause>". Either way the requirement is the same: a create stating a Name inside @length/@pattern and a RetentionPeriodInDays inside @range(1,365) must be ACCEPTED and answered 200 with the CREATING bus, exactly as the recording does; a 400 must be reserved for a request that actually breaks a modelled rule or a quota, and then it must carry InvalidInputException/LimitExceededException with that error class's own wording (the constraint envelope's fixed text with the member name, requirement and value taken from the request; or the quota sentence with the limit from the service).

Why: a client cannot create an event bus at all on this code path. Every workflow that provisions a bus and then attaches an EventSource or a subscriber to it fails at the first call with a client-side 400, so the caller concludes its own request was malformed and never retries, and an EventBridgeV2Client waiting on EventBusActive never gets a bus to wait for. In this fixture the whole publish-and-deliver path downstream of the bus is lost.

Fix: the CreateEventBus handler in the eventbridgev2 service crate and the gate in front of it that decides a 400 — the service's own absent-ClientToken refusal and the modelled input-validation front door — must let a create whose stated members all satisfy the model through to the minting path that stores the bus and projects it as the 200 response.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4.

Related open issues, named because they look similar and do NOT carry this step's replay key, so none of them closes it: 20261224T152445Z-eventbridgev2-createsubscriber-answers-resourcenotfoundexception-instead-of-the-invalidinputexception.md (a different operation, CreateSubscriber, and about the error CLASS of a missing ClientToken rather than about a valid create being refused), 20261113T094431Z-eventbridgev2-iam-sns-sqs-an-eventbridge-v2-subscriber.md (subscriber delivery to an SNS target), 20261118T030000Z-eventbridgev2-putrawevents-per-entry-refusal-wording-and-open-format-entries.md and 20261120T125732Z-eventbridgev2-getresourcepolicy-s-resourcenotfoundexception-message-is-emulator-authored.md.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, "/__admin/health answered 200 and the :34721 data listener accepts"): 19 fixtures replayed, 212 steps — 201 passed, 3 mismatched, 0 errored, 8 blocked, score 94.8%, bootstrap_signal=false, 3 divergence clusters.

[mismatch] service=eventbridgev2, operation=CreateEventBus, fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4, cluster of 1 (affected: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4), stub_path empty, owned_by empty:
  divergence_key: service=eventbridgev2|CreateEventBus|status=200->400|keys=$.CreationTime,$.EventBusArn,$.Name,$.State,$.StorageConfiguration,status
  expected_status 200, actual_status 400
  status: expected 200, got 400
  $.CreationTime: missing (expected '<shaped-not-asserted>', got None)
  $.EventBusArn: missing (expected 'arn:aws:events:us-west-2:000000000000:event-busv2/<bus-name>/<25-char id>', got None)
  $.Name: missing (expected the requested bus name, got None)
  $.State: missing (expected 'CREATING', got None)
  $.StorageConfiguration: missing (expected {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': '<shaped-not-asserted>'}, got None)

Expected (AWS, recorded): HTTP 200 with EventBusArn, Name, State='CREATING', StorageConfiguration {RetentionPeriodInDays, RetentionWindowStartTime} and CreationTime.
Actual (emulator): HTTP 400 with none of those members serialized.

Consequence in the same fixture: 8 steps of this run are reported blocked and the two surviving SQS steps diverge — task#9 (GetQueueAttributes, ApproximateNumberOfMessages '0' instead of '1' across the whole poll window) and task#10 (ReceiveMessage, empty body; reported owned_by 20261221T155531Z-sqs-receivemessage-returns-an-empty-body-on-a.md).

Code evidence for the 400-producing gates: services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs lines 206-216 (absent-ClientToken refusal -> InvalidInputException) and lines 281-308 (LimitExceededException for MAX_EVENT_BUSES / MAX_EVENT_BUSES_PER_EMULATOR); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/stated_client_token.rs lines 40-55 ("ClientToken is required", a requirement the model does not state); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/validation.rs lines 85-89 and 269-282 (the modelled InvalidInputException/400 front door).

Model evidence (smithy_query, query=operation and query=shape on services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json): CreateEventBus success status 200; output members EventBusArn/Name/Description/EncryptionConfiguration/StorageConfiguration(StorageConfigurationOutput)/State(BusState)/StateReason/CreationTime; StorageConfiguration.RetentionPeriodInDays @range(1,365); BusState values CREATING, CREATE_FAILED, UPDATING, UPDATE_FAILED, DELETING, ACTIVE, DELETE_FAILED; InvalidInputException @error(client) @httpError(400) with the single member Message.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs. Its setup (the SQS queue and its attributes/policy) replays as passing.
3. Step task#4: call eventbridgev2 CreateEventBus for a bus that does not exist yet, with Name matching ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$ and StorageConfiguration {RetentionPeriodInDays: 1}, exactly as the fixture does.
4. Observe HTTP 400 with no response members, where the recording answers HTTP 200 with EventBusArn, Name, State='CREATING', StorageConfiguration and CreationTime.
5. Inspect the response body to see which refusal fired: an InvalidInputException whose Message is "ClientToken is required" points at services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs:206-216 plus src/service/stated_client_token.rs; a Message in the "N validation error(s) detected: ..." envelope points at src/service/validation.rs; a LimitExceededException points at create_event_bus.rs:281-308.
6. Confirm the accepted path: repeat the same create and check it answers 200 with State='CREATING', an EventBusArn of the form arn:aws:events:<region>:<account>:event-busv2/<name>/<25 lowercase-alphanumeric chars>, StorageConfiguration echoing RetentionPeriodInDays with a RetentionWindowStartTime, and a CreationTime; then DescribeEventBus the same bus and check it reports the same configuration and reaches ACTIVE.
7. Check the refusals that remain correct: a second create of the same name must still be ResourceAlreadyExistsException (409), a repeat with the same ClientToken and different parameters IdempotentParameterMismatchException (409), and a RetentionPeriodInDays outside @range(1,365) must be refused as InvalidInputException (400) in the constraint envelope.
8. Re-replay eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 and confirm it passes, then re-run the whole fixture so the 8 previously blocked steps execute.
