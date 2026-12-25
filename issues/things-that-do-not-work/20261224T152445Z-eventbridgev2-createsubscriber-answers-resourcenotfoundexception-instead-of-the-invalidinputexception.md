Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-event-source-and-subscriber-reference-missing-bus
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-event-source-and-subscriber-reference-missing-bus
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.Message
Issue-Related: 20261221T144402Z-eventbridgev2-create-operations-never-enforce-the-required-clienttoken--r2.md
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: 57d45373f3fc68695dbc77f8272a2e9b8fa3a7e7

# eventbridgev2 CreateSubscriber answers ResourceNotFoundException instead of the InvalidInputException for a missing ClientToken

> _Note: this issue was identified against the code base at commit `57d45373f3fc68695dbc77f8272a2e9b8fa3a7e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriber

## Description
Cause 1 of 1: CreateSubscriber does not validate the presence of the ClientToken idempotency parameter, and it resolves the referenced event bus before doing any input validation. For a request that BOTH omits ClientToken and names an event bus that does not exist, the emulator answers the resource-lookup error rather than the input error AWS raises.

AWS: recorded behavior only for the presence requirement. Smithy (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json): CreateSubscriberRequest$ClientToken is @idempotencyToken with @length(min 1, max 64) and @pattern ^[\u0021-\u007E]+$, and is NOT marked @required; CreateSubscriber models both InvalidInputException (client, httpError 400) and ResourceNotFoundException (client, httpError 404). The recording nonetheless shows the service refusing the absent token up front: HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'. That whole message is FIXED text; its only substituted part is the input member name 'ClientToken', taken from the request member that is absent. Because the same request also references a non-existent bus and AWS still returns InvalidInputException rather than the modelled ResourceNotFoundException, the recording also fixes the ORDERING: required-parameter validation runs before the EventBusArn existence lookup.

Emulator: HTTP 404 with __type 'ResourceNotFoundException' and Message 'Event bus not found: <event bus name taken from the request EventBusArn>' — the fixed text 'Event bus not found: ' followed by the requested bus name from emulator state resolution. The absent ClientToken is never checked at all.

Why: a client is told the wrong thing about its own request. The error names the event bus as the subject when the actual defect is the caller's missing idempotency token, so after creating the bus the identical call fails again and the error is not actionable. The status CLASS is also wrong (404 instead of 400): SDK error-classification and retry logic treat a permanent malformed-input error as a missing-resource condition, and code that catches InvalidInputException to supply a token never runs. Since ClientToken is the idempotency key, a retried CreateSubscriber is neither refused nor de-duplicated.

Fix: input validation for CreateSubscriber in the eventbridgev2 service crate — a required-presence check on ClientToken that raises InvalidInputException (400) and that runs BEFORE the handler resolves EventBusArn against state.

Traces: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3.

Related open issue: 20261221T144402Z-eventbridgev2-create-operations-never-enforce-the-required-clienttoken--r2.md describes the same ClientToken validation gap across CreateEventBus/CreateEventSource/CreateSubscriber, but its replay keys for CreateSubscriber cover only 'status' and '$.__type' — it does NOT carry the '$.Message' key for this cluster, so the message divergence reported here is not gated by it and the replay of this step is not covered by that issue's pointer.

## Evidence
Replay of trace set simparity-wire-aws-v1 (19 fixtures, 212 steps, 209 passed, 3 mismatched, score 98.6%).

Fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3 — CreateSubscriber:
  expected: status 400, $.__type = 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', $.Message = 'ClientToken is required'
  actual:   status 404, $.__type = 'ResourceNotFoundException', $.Message = 'Event bus not found: <bus name from request>'
  detail:   "status: expected 400, got 404; $.__type: value_mismatch; $.Message: value_mismatch"
  divergence_key: service=eventbridgev2|CreateSubscriber|status=400->404|keys=$.Message,$.__type,status
  owned_by: (empty — no open issue carries this cluster's replay key)

Model citation: CreateSubscriber input members Name (@required), EventBusArn (@required), InvokeConfiguration (@required), ClientToken (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$, not @required); modelled errors include InvalidInputException (httpError 400) and ResourceNotFoundException (httpError 404).

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay the wire corpus for trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3: call eventbridgev2 CreateSubscriber with a valid Name and InvokeConfiguration, an EventBusArn naming an event bus that does not exist, and NO ClientToken member.
4. Observe HTTP 404 with __type 'ResourceNotFoundException' and Message 'Event bus not found: <bus name>'.
5. Expect HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'.
6. After the fix, re-replay eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3 and confirm the status, __type and Message all match, including the Message text.
