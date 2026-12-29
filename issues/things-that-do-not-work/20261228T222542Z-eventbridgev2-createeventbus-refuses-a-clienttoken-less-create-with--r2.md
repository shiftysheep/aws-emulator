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
Issue-Commit: 1f078abb12baf3927683f5a2563e0cffbc78de10

# eventbridgev2 CreateEventBus refuses a ClientToken-less create with 400 InvalidInputException instead of minting the bus

> _Note: this issue was identified against the code base at commit `1f078abb12baf3927683f5a2563e0cffbc78de10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
ONE cause on service token eventbridgev2 (sdkId EventBridgeV2, com.amazonaws.eventbridgev2#AWSEventsV2, rpcv2Cbor; model services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json).

Cause 1 of 1: CreateEventBus refuses a model-valid create whose request states no ClientToken member, answering HTTP 400 InvalidInputException where the recording shows HTTP 200 and the bus minted (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4). Because the refusal is decided from the request alone, before the store is reached, no bus is minted and the whole downstream of the fixture is unreachable (8 blocked steps in this replay).

AWS: Smithy (com.amazonaws.eventbridgev2#CreateEventBus) marks ONLY Name as @required (EventBusName, @length 1..256, @pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$). ClientToken is OPTIONAL and @idempotencyToken (@length 1..64, @pattern ^[\u0021-\u007E]+$) — a member a code-generated client fills in for idempotent retry, not a parameter the create requires. StorageConfiguration.RetentionPeriodInDays is @range 1..365. Modeled refusals: ConcurrentModificationException/IdempotentParameterMismatchException/InvalidStateException/ResourceAlreadyExistsException (409), LimitExceededException (400), plus the service-common AccessDeniedException (403), InvalidInputException (400), InternalException (500), ThrottlingException (429) — none describes 'no idempotency token supplied'. Recorded behavior for this step: HTTP 200 whose CreateEventBusResponse carries EventBusArn (modeled pattern arn:aws:events:<region>:<account-id>:event-busv2/<bus name>/<25-char [a-z0-9] id>), Name echoing the requested bus name, State 'CREATING' (BusState; provisioning is asynchronous and the bus later transitions to ACTIVE), CreationTime (Timestamp) and StorageConfiguration {RetentionPeriodInDays, RetentionWindowStartTime}. The recorded ARN id, generated bus-name suffix and timestamps are per-run values asserted by shape only and are NOT requirements; the requirement is that a model-valid create stating no ClientToken SUCCEEDS with 200 and those members present.

Emulator: answers HTTP 400 carrying the service-common InvalidInputException and none of the output members ($.EventBusArn, $.Name, $.State, $.CreationTime, $.StorageConfiguration all reported missing). The error Message is the whole fixed sentence "<member> is required" with the modeled member name substituted — i.e. "ClientToken is required": the entire sentence is fixed text and its only variable part is the modeled member name 'ClientToken'; nothing of the request or of the store is interpolated. Source of the behavior in this checkout: services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs lines 214-223 refuses the request up front via crate::state::absent_idempotency_token_fault(input.client_token.as_deref()), and services/service-com-amazonaws-eventbridgev2-awseventsv2/src/state/idempotency_token.rs lines 52-56 define that reading as client_token.is_none() with the message format!("{CLIENT_TOKEN_MEMBER} is required"); that module's own header asserts, as 'recorded behaviour', that every create of this service REQUIRES the member on the wire — which this recording contradicts for CreateEventBus.

Why: a client that creates an event bus without an idempotency token — which the model permits and raw rpcv2Cbor / non-SDK callers routinely do — is given a 400 parameter fault for a legal create and never gets a bus. A control loop reading InvalidInputException concludes its request was malformed and does not retry; an SDK caller sees none of EventBusArn/Name/State, so it cannot wait on the EventBusActive waiter, cannot create event sources or subscribers on the bus and cannot publish to it. In this very fixture everything after task#4 is blocked and the SQS delivery leg never receives the published event.

Fix: the CreateEventBus handler's pre-store request validation in services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs and the shared client-token reading in src/state/idempotency_token.rs that the sibling creates call — an OMITTED ClientToken must not be refused; the Some(token) replay and IdempotentParameterMismatchException paths are unaffected. NOTE for the fixer: this behavior oscillates, so do not flip the rule blanket-wise in either direction. The companion recording eventbridgev2-create-event-bus-validation-errors#task#1 records HTTP 400 / InvalidInputException / 'ClientToken is required' and currently PASSES, so a blanket removal of the rule breaks it while the present blanket reinstatement breaks this step; both must pass together. Hypothesis (stated by neither the model nor either recording): the differentiator is a member PRESENT but carrying a value its @length min 1 / @pattern cannot admit (empty or blank) — that is the parameter fault — whereas a wholly ABSENT member is a legal non-idempotent create, and the current reading collapses the two cases.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 (expected 200 + the bus projection, got 400 + an error document). Related issues that do NOT cover this step: the resolved filings 20261121T184930Z-eventbridgev2-createeventbus-still-refuses-a-create-that-omits.md and 20261129T140444Z-eventbridgev2-createeventbus-refuses-a-clienttoken-less-create-with.md report this same refusal and are marked fixed (a resolved issue covers nothing), and the most recent resolved filing in the OPPOSITE direction, 20261227T024022Z-eventbridgev2-creates-serve-a-clienttoken-less-request-instead.md, is what reinstated the rule; the open 20261228T110416Z-eventbridgev2-createsubscriber-refuses-a-valid-point-in-time.md is a different operation (CreateSubscriber, task#7) and merely mentions this one. Replay reported stub_path empty and owned_by empty for this cluster.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true; /__admin/health answered 200 and the data listener accepts): 19 fixtures replayed, 212 steps — 201 passed, 3 mismatched, 8 blocked, 0 errored, score 94.8%, 3 divergence clusters, bootstrap_signal false.

[mismatch] eventbridgev2 CreateEventBus, fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4, cluster of 1 (affected: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4), stub_path empty, owned_by empty.
  divergence_key: service=eventbridgev2|CreateEventBus|status=200->400|keys=$.CreationTime,$.EventBusArn,$.Name,$.State,$.StorageConfiguration,status
  Verbatim detail:
    status: expected 200, got 400
    $.CreationTime: missing (expected '<shaped-not-asserted>', got None)
    $.EventBusArn: missing (expected an event-busv2 ARN of the created bus, got None)
    $.Name: missing (expected the requested bus name, got None)
    $.State: missing (expected 'CREATING', got None)
    $.StorageConfiguration: missing (expected {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': '<shaped-not-asserted>'}, got None)

Expected (recorded AWS): HTTP 200 with
  $.EventBusArn = arn:aws:events:<region>:<account-id>:event-busv2/<bus name>/<25-char [a-z0-9] id>  (fixed form; region, account, name and id are values from the request and the emulator's state)
  $.Name        = the EventBusName the request named
  $.State       = CREATING
  $.CreationTime = a Timestamp (shape-asserted only; the instant is per-run and is NOT a requirement)
  $.StorageConfiguration = {RetentionPeriodInDays: the effective retention period (1 where the request named it), RetentionWindowStartTime: a Timestamp, shape-asserted only}

Actual (emulator): HTTP 400 with an error document and none of those members. Status 400, error code InvalidInputException, message "ClientToken is required" — the whole sentence is fixed text, and its only variable part is the modeled input-member name 'ClientToken'; no value of the request or of the store appears in it. AWS states no such refusal for this request at all: the requirement here is the 200 and the response members, not a differently worded 400.

Consequence in the same fixture: no bus is minted, so 8 later steps are blocked, and the two remaining clusters of this replay (task#9 GetQueueAttributes ApproximateNumberOfMessages '0' instead of '1', task#10 ReceiveMessage {} instead of one Messages entry) are what that looks like from the SQS target side — those are owned by existing open issues and are not filed here.

Code carrying the behavior in the current checkout (orientation only): services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs:214-223; services/service-com-amazonaws-eventbridgev2-awseventsv2/src/state/idempotency_token.rs:52-56 (and its module header, lines 3-33, which asserts the requirement as recorded behavior for every create).

Model evidence (smithy_query query="operation"/"shape" on services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json): CreateEventBusRequest required = {Name}; ClientToken @idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$, NOT required; output members EventBusArn/Name/Description/EncryptionConfiguration/StorageConfiguration (StorageConfigurationOutput: RetentionPeriodInDays @range 1..365, RetentionWindowStartTime)/State (BusState: CREATING|CREATE_FAILED|UPDATING|UPDATE_FAILED|DELETING|ACTIVE|DELETE_FAILED)/StateReason/CreationTime; InvalidInputException @httpError 400.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs up to step task#4; its earlier steps (SQS queue and IAM setup) pass.
3. Step task#4 sends the recorded rpcv2Cbor AWSEventsV2.CreateEventBus request: Name a model-valid EventBusName, StorageConfiguration.RetentionPeriodInDays 1, and NO ClientToken member.
4. Observe HTTP 400 with InvalidInputException, Message 'ClientToken is required', and none of EventBusArn / Name / State / CreationTime / StorageConfiguration, where HTTP 200 with those members (State 'CREATING') was recorded.
5. Confirm nothing was minted: ListEventBuses / DescribeEventBus for that name finds no bus, and the fixture's remaining steps (CreateEventSource / CreateSubscriber / PutEvents and the SQS delivery checks) are blocked for want of it.
6. Before submitting a fix, re-replay BOTH eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 and eventbridgev2-create-event-bus-validation-errors#task#1 (which records 400 / InvalidInputException / 'ClientToken is required' and passes today) and confirm they pass TOGETHER: a blanket reinstatement of the required-token rule breaks the first, a blanket removal breaks the second.
