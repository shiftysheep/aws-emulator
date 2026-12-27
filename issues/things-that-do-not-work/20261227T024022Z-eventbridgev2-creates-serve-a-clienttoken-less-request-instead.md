Issue-Source: trace-sweep-divergence
Issue-Trace: eventbridgev2-create-event-bus-validation-errors
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: eventbridgev2-create-event-bus-validation-errors eventbridgev2-event-source-and-subscriber-reference-missing-bus
Issue-Shape-Id: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.Message
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|$.__type
Issue-Key: eventbridgev2|CreateEventBus|4xx->2xx|status
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateEventSource|4xx->4xx|status
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|status
Issue-Related: 20261224T152445Z-eventbridgev2-createsubscriber-answers-resourcenotfoundexception-instead-of-the-invalidinputexception.md
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: ae507f75bfab9b76101f2e69241954cf97eace34

# eventbridgev2 creates serve a ClientToken-less request instead of InvalidInputException

> _Note: this issue was identified against the code base at commit `ae507f75bfab9b76101f2e69241954cf97eace34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
THREE causes on service token eventbridgev2, all on the same shared fault: none of the three create operations refuses a request that states no ClientToken at all, and the two that take an EventBusArn resolve that bus against state BEFORE any input validation runs. The service crate has written that permissiveness down as a deliberate rule: services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/stated_client_token.rs documents 'a request stating the member not at all is SERVED, and the only thing its absence costs the caller is replay', and states_no_idempotency_token() is only consulted for replay. The recordings contradict that rule for all three creates.

Cause 1 of 3: CreateEventBus with NO ClientToken member is accepted and the bus is minted. (fixture eventbridgev2-create-event-bus-validation-errors, step task#1, operation CreateEventBus)
AWS: recorded behavior only for the presence requirement — Smithy (services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json, com.amazonaws.eventbridgev2#CreateEventBus) declares ClientToken as @idempotencyToken with @length(1,64) and @pattern ^[\u0021-\u007E]+$ and does NOT mark it @required; the modelled refusals include InvalidInputException (@error client, @httpError 400). The recording shows the service refusing the absent member up front: HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'. The whole Message is FIXED text; its only variable part is the input member name 'ClientToken', taken from the request member that is absent. The expected status class is 400 (client input error), not a success.
Emulator: HTTP 200 with the created-bus body; no __type and no Message are serialized at all ('$.__type: missing (expected ...InvalidInputException, got None)', '$.Message: missing (expected "ClientToken is required", got None)'). The absent member is never checked.
Why: a client that forgot (or whose SDK failed to inject) the idempotency token is told its call succeeded. The bus is created with no idempotency key, so the client's own retry of the identical call mints a SECOND resource instead of replaying the first, and code that catches InvalidInputException to supply a token never runs. A validation fixture that exists to prove the create's input gates fire proves the opposite.
Fix: CreateEventBus's input validation in the eventbridgev2 service crate — the required-presence gate on ClientToken, together with the rule stated_client_token.rs records for the whole service; a request with the member absent must be refused InvalidInputException (400) with the fixed Message 'ClientToken is required' before the bus is minted.

Cause 2 of 3: CreateEventSource naming a non-existent event bus and stating NO ClientToken answers the bus-lookup error instead of the input error. (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2, operation CreateEventSource)
AWS: recorded behavior only for the presence requirement — Smithy: CreateEventSourceRequest$ClientToken is @idempotencyToken, @length(1,64), @pattern ^[\u0021-\u007E]+$, not @required; CreateEventSource models BOTH InvalidInputException (client, 400) and ResourceNotFoundException (client, 404). The recording answers HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required' for a request that BOTH omits the token AND names a bus that does not exist — so the recording fixes the ORDERING too: required-parameter validation runs before the EventBusArn existence lookup. Message: fixed text, variable part the member name 'ClientToken'.
Emulator: HTTP 404 with __type 'ResourceNotFoundException' and Message 'Event bus not found: <bus name resolved from the request EventBusArn>' — fixed text 'Event bus not found: ' plus the requested bus name taken from the request. The missing ClientToken is never reported.
Why: the error names the wrong subject and the wrong status class. The caller is told the referenced bus is missing, so it creates the bus and reissues the identical call, which fails again for a reason it was never told. SDK error classification treats a permanent malformed-input condition as a missing-resource condition, and the EventSource remains idempotent on nothing.
Fix: CreateEventSource's handler/validation in the eventbridgev2 service crate — move the required-presence check on ClientToken ahead of the EventBusArn resolution against state (services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_source.rs).

Cause 3 of 3: CreateSubscriber shows the identical ordering and class fault. (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3, operation CreateSubscriber)
AWS: recorded behavior only for the presence requirement — Smithy: CreateSubscriberRequest$ClientToken is @idempotencyToken, @length(1,64), @pattern ^[\u0021-\u007E]+$, not @required; CreateSubscriber models InvalidInputException (400) and ResourceNotFoundException (404). The recording answers HTTP 400, __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', Message 'ClientToken is required' (fixed text; variable part the member name) for a request that omits the token and names a bus that does not exist.
Emulator: HTTP 404, __type 'ResourceNotFoundException', Message 'Event bus not found: <bus name from the request>'.
Why: same as cause 2 — the subscriber's caller is given a resource error for an input defect, and the 404/400 class difference breaks SDK retry and catch logic.
Fix: CreateSubscriber's handler/validation in the eventbridgev2 service crate — the required-presence check on ClientToken, run before the bus lookup.

Traces: eventbridgev2-create-event-bus-validation-errors#task#1 (CreateEventBus), eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2 (CreateEventSource), eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3 (CreateSubscriber). All three MUST be re-replayed before this issue is closed.

Related open issues, named because they look similar and do NOT carry these clusters' replay keys, so none of them closes any cause here: 20261224T152445Z-eventbridgev2-createsubscriber-answers-resourcenotfoundexception-instead-of-the-invalidinputexception.md (it names the same fixture#step as cause 3, but this replay reports owned_by empty for that cluster — its recorded key covers only '4xx->4xx|$.Message' and not the status/__type keys reported now, so the cause is re-filed here with the full key); 20261226T203014Z-eventbridgev2-createeventbus-refuses-a-valid-create-with-http--r4.md (the inverse complaint about CreateEventBus on a different fixture); 20261113T094431Z-eventbridgev2-iam-sns-sqs-an-eventbridge-v2-subscriber.md; 20261118T030000Z-eventbridgev2-putrawevents-per-entry-refusal-wording-and-open-format-entries.md; 20261120T125732Z-eventbridgev2-getresourcepolicy-s-resourcenotfoundexception-message-is-emulator-authored.md.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, '/__admin/health answered 200 and the :45995 data listener accepts'): 19 fixtures replayed, 212 steps — 209 passed, 3 mismatched, 0 errored, 0 blocked, score 98.6%, bootstrap_signal=false, 3 divergence clusters. All three clusters are on service eventbridgev2, stub_path empty, owned_by empty.

[mismatch] CreateEventBus — fixture eventbridgev2-create-event-bus-validation-errors, step task#1 (cluster of 1; affected: eventbridgev2-create-event-bus-validation-errors#task#1)
  divergence_key: service=eventbridgev2|CreateEventBus|status=400->200|keys=$.Message,$.__type,status
  expected_status 400, actual_status 200
  status: expected 400, got 200
  $.__type: missing (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got None)
  $.Message: missing (expected 'ClientToken is required', got None)

[mismatch] CreateEventSource — fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2 (cluster of 1; affected: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2)
  divergence_key: service=eventbridgev2|CreateEventSource|status=400->404|keys=$.Message,$.__type,status
  expected_status 400, actual_status 404
  $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
  $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: <bus name from the request>')

[mismatch] CreateSubscriber — fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3 (cluster of 1; affected: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3)
  divergence_key: service=eventbridgev2|CreateSubscriber|status=400->404|keys=$.Message,$.__type,status
  expected_status 400, actual_status 404
  $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
  $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: <bus name from the request>')

Model evidence (smithy_query query=operation on services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json): CreateEventBus / CreateEventSource / CreateSubscriber each declare ClientToken -> ClientToken with idempotencyToken=true, @length(min 1, max 64), @pattern ^[\u0021-\u007E]+$ and no @required; each models InvalidInputException (client, httpError 400); CreateEventSource and CreateSubscriber additionally model ResourceNotFoundException (client, httpError 404), CreateEventBus does not model it at all.

Code evidence for the rule being diverged from: services/service-com-amazonaws-eventbridgev2-awseventsv2/src/service/stated_client_token.rs lines 3-29 — the module states 'a request stating the member not at all is SERVED' and states_no_idempotency_token() is wired only to replay, so no create has a presence gate; services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_source.rs (and the CreateSubscriber sibling) resolve the EventBusArn against state inside handle(), after the centralized deserialize -> validate walk that carries no ClientToken-presence rule.

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Cause 1 — fixture eventbridgev2-create-event-bus-validation-errors, step task#1: call eventbridgev2 CreateEventBus with a valid Name (matching ^[A-Za-z0-9][\.\-_A-Za-z0-9]*$) and NO ClientToken member. Observe HTTP 200 with the minted bus; expect HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'.
3. Cause 2 — fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2: call CreateEventSource with a valid Name and Configuration, an EventBusArn naming an event bus that does not exist, and NO ClientToken. Observe HTTP 404 'ResourceNotFoundException' / 'Event bus not found: <bus name>'; expect HTTP 400 InvalidInputException / 'ClientToken is required'.
4. Cause 3 — same fixture, step task#3: call CreateSubscriber with a valid Name and InvokeConfiguration, an EventBusArn naming a non-existent bus, and NO ClientToken. Observe the same 404; expect the same 400 InvalidInputException / 'ClientToken is required'.
5. Check the gates that must stay correct after the fix: a create that DOES state a ClientToken inside @length(1,64) and @pattern ^[\u0021-\u007E]+$ must still be served (200), a stated token outside those constraints must still be refused in the constraint envelope, a repeat under the same token with different parameters must still be IdempotentParameterMismatchException (409), and once ClientToken is present a genuinely missing event bus must still be ResourceNotFoundException (404) for CreateEventSource/CreateSubscriber.
6. Re-replay ALL THREE steps — eventbridgev2-create-event-bus-validation-errors#task#1, eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2 and #task#3 — and confirm each matches on status, $.__type and $.Message, including the exact Message text, before closing this issue.
