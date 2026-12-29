Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-subscriber-delivers-published-event-to-sqs
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.CreationTime
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.EventBusArn
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.Name
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.PointInTimeConfiguration
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.StartingPosition
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.State
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.SubscriberArn
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|$.Type
Issue-Key: eventbridgev2|CreateSubscriber|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: 34bc8a86732b583e5140106e7d7e5c8dcd6ff2a3

# eventbridgev2 CreateSubscriber refuses a valid POINT_IN_TIME/HORIZON subscriber with HTTP 400 instead of minting it

> _Note: this issue was identified against the code base at commit `34bc8a86732b583e5140106e7d7e5c8dcd6ff2a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriber

## Description
Cause 1 of 1: CreateSubscriber answers a client refusal (HTTP 400) for a well-formed create against an ACTIVE event bus, so no subscriber is ever minted and nothing downstream of it can be exercised.

AWS: CreateSubscriber "Creates a subscriber on an event bus, which delivers matching events to the configured target. The bus must be ACTIVE. Retries carrying the same ClientToken are idempotent." On success it answers HTTP 200 with CreateSubscriberResponse, whose members the Smithy model declares as SubscriberArn (pattern ^arn:aws(-[a-z0-9]+)*:events:<region>:<account>:subscriber\/<Name>\/[a-z0-9]{25}$), Name, EventBusArn, Type (OrderingType: FIFO | UNORDERED), StartingPosition (LATEST | POINT_IN_TIME), PointInTimeConfiguration, State (SubscriberState: RUNNING | STOPPED), CreationTime and SubscriberDetails. Input members here are all within their modelled constraints: Name matches SubscriberName (len 1..256, ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$), EventBusArn matches the modelled event-busv2 ARN pattern of a bus this same corpus just created and observed ACTIVE, InvokeConfiguration names an SQS target, StartingPosition is POINT_IN_TIME and PointInTimeConfiguration is {PointType: HORIZON} — the one PointType that, per the model, "carries no instant of the request" because the bus itself decides where its retained log begins, so no StartingPoint applies to it. Every 4xx CreateSubscriber models (InvalidInputException 400, LimitExceededException 400, ResourceNotFoundException 404, InvalidStateException/ResourceAlreadyExistsException/IdempotentParameterMismatchException/ConcurrentModificationException 409, AccessDeniedException 403) describes a fault this request does not carry. Smithy: CreateSubscriber input/output shapes CreateSubscriberRequest/CreateSubscriberResponse; members PointInTimeConfiguration ("Only applicable when StartingPosition is POINT_IN_TIME"), StartingPosition, Type, State; errors as listed above. The recorded response status is 200 with the full subscriber projection.

Emulator: answers HTTP 400. The response body carries NONE of the modelled output members — $.SubscriberArn, $.Name, $.EventBusArn, $.Type, $.StartingPosition, $.PointInTimeConfiguration, $.State and $.CreationTime are all absent — i.e. it serves an error document rather than CreateSubscriberResponse. The replay record does not capture which __type/Message it carries, so the exact code and message must be read back from a re-run; whichever modelled client error it picks, HTTP 400 for a conforming create is itself the divergence. Hypothesis: one of the request-only InvalidInputException gates in the create path fires for a request AWS accepts — the chain is requested_run_state -> filter_configuration_fault -> invalid_input (invoke_configuration_fault / universal_target_batch_fault / max_batch_size_fault) -> bus-state gate -> point_in_time_fault, and only the first of them that fires is reported, so the handler must be narrowed down rather than assumed.

Why: a client that creates a subscriber on an ACTIVE bus to fan events out to a target gets a 400 and no subscriber. Nothing it writes to the bus is ever delivered: in this fixture the subsequent SQS reads see ApproximateNumberOfMessages 0 and an empty ReceiveMessage, so an SDK caller or an integration test concludes the bus silently drops events when in fact the subscriber was never created. Because the refusal is a 400, SDK retry logic does not retry it, and an idempotent retry with the same ClientToken fails identically.

Fix: the CreateSubscriber handler and its request validation in services/service-com-amazonaws-eventbridgev2-awseventsv2 — the pre-store validation chain in the operation's create path and the state-level fault readings it calls (the invoke-configuration/target/batch readings and point_in_time_fault). A POINT_IN_TIME create whose PointInTimeConfiguration.PointType is HORIZON must pass validation without asking anything of the retention window, resolve its starting position at the bus's log horizon, mint the subscriber and serialize the full CreateSubscriberResponse with SUCCESS_STATUS 200.

Traces: eventbridgev2-subscriber-delivers-published-event-to-sqs#task#7 (expected 200 + subscriber projection, got 400 + empty projection). Downstream-only, already carried by other open issues and NOT bundled here: the same fixture's task#9 (sqs GetQueueAttributes ApproximateNumberOfMessages 0, owned by 20261207T010255Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-a-queue--r2.md and 20261226T203014Z-sqs-getqueueattributes-reports-approximatenumberofmessages-0-on-the-queue--r2.md) and task#10 (sqs ReceiveMessage empty body, owned by 20261221T155531Z-sqs-receivemessage-returns-an-empty-body-on-a.md). The eventbridgev2 CreateEventBus ClientToken divergence in this corpus is likewise already owned by 20261227T024022Z-eventbridgev2-creates-serve-a-clienttoken-less-request-instead.md.

## Evidence
Fixture eventbridgev2-subscriber-delivers-published-event-to-sqs, step task#7, operation CreateSubscriber, verdict mismatch.

Expected (recorded AWS): HTTP 200 with
  $.SubscriberArn = arn:aws:events:<region>:<account>:subscriber/<Name>/<25-char id>   (fixed form; the name and the 25-char id are values from the request and the emulator's state)
  $.Name          = the SubscriberName the request named
  $.EventBusArn   = arn:aws:events:<region>:<account>:event-busv2/<BusName>/<25-char id>  (the bus the request named)
  $.Type          = UNORDERED
  $.StartingPosition = POINT_IN_TIME
  $.PointInTimeConfiguration = {"PointType": "HORIZON"}
  $.State         = RUNNING
  $.CreationTime  = a Timestamp (shape-asserted only; the instant itself is per-run and is NOT a requirement)

Actual (emulator): HTTP 400, with every one of $.SubscriberArn, $.Name, $.EventBusArn, $.Type, $.StartingPosition, $.PointInTimeConfiguration, $.State and $.CreationTime missing.

Verbatim replay detail:
  status: expected 200, got 400
  $.CreationTime: missing (expected '<shaped-not-asserted>', got None)
  $.EventBusArn: missing
  $.Name: missing
  $.PointInTimeConfiguration: missing (expected {'PointType': 'HORIZON'}, got None)
  $.StartingPosition: missing (expected 'POINT_IN_TIME', got None)
  $.State: missing (expected 'RUNNING', got None)
  $.SubscriberArn: missing
  $.Type: missing (expected 'UNORDERED', got None)

The recorded ARNs, bus/subscriber names and the 25-char id segments in this one recording are per-run values that fill the modelled patterns; only the patterns, the enum values (UNORDERED / POINT_IN_TIME / RUNNING), the echoed PointInTimeConfiguration and the 200 status are the requirement.

Consequence inside the same fixture: task#9 GetQueueAttributes polls to ApproximateNumberOfMessages '1' and never leaves '0' (capped at 180s, 37 attempts), and task#10 ReceiveMessage returns {} instead of one Messages entry — both are what a missing subscriber looks like from the target side.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture eventbridgev2-subscriber-delivers-published-event-to-sqs from trace set simparity-wire-aws-v1 and stop at step task#7.
   Equivalently, by hand:
   a. eventbridgev2 CreateEventBus for a new bus and wait until DescribeEventBus reports State ACTIVE.
   b. sqs CreateQueue for the delivery target.
   c. eventbridgev2 CreateSubscriber on that bus with: Name a valid SubscriberName, EventBusArn the bus's ARN, InvokeConfiguration naming the SQS queue target and a role in the calling account, Type UNORDERED, State RUNNING, StartingPosition POINT_IN_TIME, PointInTimeConfiguration {"PointType": "HORIZON"}, and a ClientToken.
3. Observe HTTP 400 with an error document instead of HTTP 200 with CreateSubscriberResponse (SubscriberArn, Name, EventBusArn, Type, StartingPosition, PointInTimeConfiguration, State, CreationTime). Capture the response's __type and Message to identify which validation gate fired.
4. Continue the fixture: PutEvents to the bus, then sqs GetQueueAttributes / ReceiveMessage on the target queue observe no message, because no subscriber exists.
