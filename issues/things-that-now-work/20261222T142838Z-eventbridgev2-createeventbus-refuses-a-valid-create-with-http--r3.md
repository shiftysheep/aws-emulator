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
Issue-Commit: 422e91b2118e3670e1e3a56b43deef2bdba6e1c0

# eventbridgev2 CreateEventBus refuses a valid create with HTTP 400 and mints no event bus

> _Note: this issue was identified against the code base at commit `422e91b2118e3670e1e3a56b43deef2bdba6e1c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
ONE cause to close.

Cause 1 of 1: CreateEventBus answers HTTP 400 to a well-formed create request and never mints the bus (fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#4).

AWS: Smithy (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json) — CreateEventBus takes Name (@required, @length 1..256, @pattern ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$), optional Description, EncryptionConfiguration, StorageConfiguration (StorageConfiguration$RetentionPeriodInDays, @range 1..365) and ClientToken (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$ — NOT @required). On success the operation returns HTTP 200 and a CreateEventBusResponse carrying EventBusArn (@pattern ^arn:aws(-[a-z0-9]+)*:events:<region>:<12-digit account>:event-busv2\/<name>\/[a-z0-9]{25}$), Name echoing the request's Name, State from the BusState enum (CREATING immediately after a create, per the operation's own documentation: "Provisioning is asynchronous: the bus is returned in the CREATING state and transitions to ACTIVE when ready"), CreationTime, and StorageConfiguration as StorageConfigurationOutput — the effective RetentionPeriodInDays paired with a RetentionWindowStartTime. The recorded response for this step is exactly that shape: 200, State "CREATING", Name equal to the bus name the request named, an EventBusArn of the modelled form, StorageConfiguration.RetentionPeriodInDays equal to the retention the request asked for, plus a RetentionWindowStartTime and a CreationTime (the concrete name, account, region, bus id and timestamps in the recording are per-run values, not requirements). No error is recorded for this request: AWS accepts it.

Emulator: HTTP 400. The response body carries NONE of the success members — $.CreationTime, $.EventBusArn, $.Name, $.State and $.StorageConfiguration are all absent — so no bus is minted and nothing of the created bus is reported. Because the bus never exists, the remaining steps of the fixture that address it are blocked (8 blocked steps in this replay), and the two sqs assertions further down the same fixture (GetQueueAttributes ApproximateNumberOfMessages, ReceiveMessage) can never observe a delivered event; those two are already owned by 20261218T160341Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-the-queue.md and 20261221T155531Z-sqs-receivemessage-returns-an-empty-body-on-a.md and are not re-filed here.

Hypothesis (the replay reports the status and the missing members, not the emulator's error body): the refusal is the service-wide ClientToken presence check. services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs raises InvalidInputException (httpError 400) from crate::state::absent_client_token before it touches the store or the request's resources, and that is the only 400 this handler can produce ahead of state access (its other 400, LimitExceededException, needs the per-region quota of 100 buses to be reached, which an empty store cannot be). crate::state::absent_client_token (src/state/idempotency_token.rs) treats a ClientToken that is absent, empty or whitespace-only as a malformed request and answers the fixed Message "ClientToken is required" — fixed text, no request or state value in it. Applied to this request the rule is wrong: the recording shows AWS creating the bus, so whatever this request states for ClientToken is a request AWS serves, and the presence rule as implemented is over-applied (or the member is not being read off the wire for this request shape). The related open issue 20261221T144402Z-eventbridgev2-create-operations-never-enforce-the-required-clienttoken--r2.md asked for that presence check and is where the rule comes from; it does not cover this converse failure, where a create AWS accepts is refused.

Why: a client that creates an event bus the way this fixture does gets a 400 and no bus. Every downstream call — CreateSubscriber against the bus's ARN, PutEvents onto it, DescribeEventBus, and the end-to-end delivery to the subscriber's target — cannot run at all, so the service's core create path is unusable for this request shape. An SDK caller sees a permanent client-side validation error for a request the real service accepts, which no retry and no parameter change on the caller's side can resolve.

Fix: the CreateEventBus handler's pre-dispatch validation in the eventbridgev2 service crate — the ClientToken presence refusal must only refuse a request that genuinely states no usable token, and must not fire for the request shape this fixture replays; a request AWS serves must reach the mint path and return 200 with the full CreateEventBusResponse (EventBusArn, Name, State CREATING, CreationTime, StorageConfigurationOutput).

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (19 fixtures, 212 steps, 201 passed, 3 mismatched, 8 blocked, score 94.8%):

eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 — CreateEventBus
  expected: status 200, $.Name = the requested bus name, $.State = 'CREATING', $.EventBusArn = an 'arn:aws:events:<region>:<account>:event-busv2/<name>/<25-char id>' ARN, $.StorageConfiguration = {'RetentionPeriodInDays': 1, 'RetentionWindowStartTime': <timestamp>}, $.CreationTime = <timestamp>
  actual:   status 400; $.CreationTime, $.EventBusArn, $.Name, $.State and $.StorageConfiguration all missing (None)
  divergence_key: service=eventbridgev2|CreateEventBus|status=200->400|keys=$.CreationTime,$.EventBusArn,$.Name,$.State,$.StorageConfiguration,status
  verdict: mismatch; stub_path: (none); owned_by: (none)

Consequence in the same fixture: 8 steps blocked, and the two later sqs steps diverge (task#9 GetQueueAttributes ApproximateNumberOfMessages '0' vs '1'; task#10 ReceiveMessage empty body) — both already owned by open issues and not re-filed.

Code citations for the suspected refusal path:
  services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs:209-211 — absent_client_token -> InvalidInputException, raised before the store is reached
  services/service-com-amazonaws-eventbridgev2-awseventsv2/src/state/idempotency_token.rs:34,43-50,59-61 — CLIENT_TOKEN_REQUIRED_MESSAGE 'ClientToken is required'; absent/empty/whitespace token treated as absent

Model citation: CreateEventBus SUCCESS status 200; output CreateEventBusResponse{EventBusArn, Name, Description, EncryptionConfiguration, StorageConfiguration: StorageConfigurationOutput{RetentionPeriodInDays @range 1..365, RetentionWindowStartTime}, State: BusState, StateReason, CreationTime}; errors include InvalidInputException (client, httpError 400) and LimitExceededException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs up to step task#4: a CreateEventBus call naming a valid bus name and a StorageConfiguration with RetentionPeriodInDays set, as the fixture records it.
3. Observe HTTP 400 with no CreateEventBusResponse members; expect HTTP 200 with EventBusArn, Name (the requested name), State 'CREATING', CreationTime and StorageConfiguration {RetentionPeriodInDays: the requested retention, RetentionWindowStartTime: a timestamp}.
4. Note that every later step of the fixture is then blocked because the bus does not exist.
5. After the fix, re-replay eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4: it must answer 200 with the full response shape, and the fixture's subsequent steps must run instead of being blocked. Keep the ClientToken presence refusal (InvalidInputException 400, Message 'ClientToken is required') working for eventbridgev2-create-event-bus-validation-errors#task#1.
