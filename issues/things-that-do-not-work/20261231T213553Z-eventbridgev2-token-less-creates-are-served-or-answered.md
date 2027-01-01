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
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.Message
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|$.__type
Issue-Key: eventbridgev2|CreateSubscriber|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2
Issue-Commit: cf5ad4a112259b61adb55c1d6025dd2a6b607e89

# eventbridgev2 token-less creates are served or answered 404 instead of the recorded 400 InvalidInputException 'ClientToken is required'

> _Note: this issue was identified against the code base at commit `cf5ad4a112259b61adb55c1d6025dd2a6b607e89`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventBus

## Description
THREE causes on service token eventbridgev2 (sdkId EventBridgeV2, com.amazonaws.eventbridgev2#AWSEventsV2, rpcv2Cbor; model services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json). They share ONE root cause: this service's single reading of the ClientToken member (services/service-com-amazonaws-eventbridgev2-awseventsv2/src/state/idempotency_token.rs) now treats an ABSENT ClientToken as a legal non-idempotent create on EVERY create, so the recorded request-alone parameter refusal 400 InvalidInputException 'ClientToken is required' is no longer raised by any of the three creates — CreateEventBus serves the create, and CreateEventSource/CreateSubscriber fall through to the bus lookup and answer that resource fault instead.

Cause 1 of 3 — CreateEventBus serves a token-less create that is recorded as refused (fixture eventbridgev2-create-event-bus-validation-errors, step task#1).
AWS: recorded behavior only for the refusal itself — Smithy (com.amazonaws.eventbridgev2#CreateEventBus) marks only Name @required and leaves ClientToken optional (@idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$), and InvalidInputException is the service-common client error with @httpError 400. The recording for this step is HTTP 400 with __type 'com.amazon.nexus.v20250515.exceptions#InvalidInputException' and Message 'ClientToken is required'. In that message the whole sentence is FIXED text whose only variable part is the modeled input-member name 'ClientToken'; nothing of the request or of the store is interpolated.
Emulator: answers HTTP 200 with a minted bus — no __type and no Message member at all (replay: 'status: expected 400, got 200; $.__type: missing; $.Message: missing').
Why: a client probing its own parameters is told a request AWS rejects is valid, and a bus AWS would never have minted exists in the store; a validation-driven caller (console form, CDK/CloudFormation pre-flight, contract test) records the wrong contract and never exercises its error path.
Fix: the request-alone validation of CreateEventBus's handler (services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs) and the shared reading in src/state/idempotency_token.rs it calls.

Cause 2 of 3 — CreateEventSource against a bus that does not exist answers the bus fault instead of the recorded parameter fault (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2).
AWS: recorded behavior only. Smithy (CreateEventSource) requires Name, EventBusArn and Configuration; ClientToken is optional/@idempotencyToken; the modeled errors include both InvalidInputException (400) and ResourceNotFoundException (404). The recording for a request that states NO ClientToken and names an event bus that does not exist is HTTP 400, __type InvalidInputException, Message 'ClientToken is required' — i.e. the refusal decided from the REQUEST ALONE is answered BEFORE the bus the request names is resolved, so the 404 is never reached.
Emulator: answers HTTP 404 with __type 'ResourceNotFoundException' and Message 'Event bus not found: <bus name>' (the recorded run shows the probe bus name interpolated: fixed text 'Event bus not found: ' plus the EventBusArn's bus-name segment taken from the request — that name is a per-run value, not part of the requirement).
Why: the caller is told the bus is missing when the service's own answer is that the request is malformed; a control loop reacts by creating or waiting on the bus and retries forever, because the missing token keeps the create failing no matter what the bus does.
Fix: the pre-store validation ordering in services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_source.rs — the handler already answers request-alone faults (Configuration) before the store is touched, and the token fault belongs in the same band, ahead of the bus resolution performed in reserve().

Cause 3 of 3 — CreateSubscriber against a bus that does not exist does the same (fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3).
AWS: recorded behavior only. Smithy (CreateSubscriber) requires Name, EventBusArn and InvokeConfiguration; ClientToken is optional/@idempotencyToken; modeled errors include InvalidInputException (400) and ResourceNotFoundException (404). Recorded for a token-less create naming a nonexistent bus: HTTP 400, __type InvalidInputException, Message 'ClientToken is required' (same fixed sentence, same single variable part — the member name).
Emulator: HTTP 404, __type 'ResourceNotFoundException', Message 'Event bus not found: <bus name>'.
Why: same as cause 2 — a parameter fault is reported as a resource fault, so an SDK caller classifies a permanently malformed request as a transient missing dependency.
Fix: the pre-store validation ordering in services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_subscriber.rs, alongside the request-alone refusals it already raises (requested_run_state), ahead of the bus resolution.

NOTE for the fixer — this rule oscillates, so do NOT flip it blanket-wise. The OPEN issue 20261228T222542Z-eventbridgev2-createeventbus-refuses-a-clienttoken-less-create-with--r2.md reports the opposite direction for a DIFFERENT recording (eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 records HTTP 200 + a minted bus for a create that states no ClientToken) and that step passes today; a blanket reinstatement of 'ClientToken is required' on every create breaks it again, exactly as the blanket removal that produced the three causes here broke these. Both recordings must pass TOGETHER. Hypothesis (stated by neither the model nor either recording): the differentiator is how the member is STATED — a member present but carrying a value its @length min 1 / @pattern cannot admit (empty or blank) is the parameter fault, while a wholly absent member is a legal non-idempotent create — and src/state/idempotency_token.rs collapses the two by filtering blank to None. The fixer must read both fixtures' actual request bodies before choosing the discriminator, and must not resolve this by relabelling either recording. Related open issues that do NOT cover these steps: 20261228T110416Z (CreateSubscriber POINT_IN_TIME/HORIZON refusal, a different step and cause) and 20261120T125732Z (GetResourcePolicy message wording).

Traces: eventbridgev2-create-event-bus-validation-errors#task#1 (cause 1); eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2 (cause 2); eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3 (cause 3). Replay reported stub_path empty and owned_by empty for all three clusters.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true; /__admin/health answered 200 and the :37159 data listener accepts): 19 fixtures replayed, 212 steps — 209 passed, 3 mismatched, 0 blocked, 0 errored, score 98.6%, 3 divergence clusters, bootstrap_signal false.

[mismatch] eventbridgev2 CreateEventBus, fixture eventbridgev2-create-event-bus-validation-errors, step task#1, cluster of 1 (affected: eventbridgev2-create-event-bus-validation-errors#task#1), stub_path empty, owned_by empty.
  divergence_key: service=eventbridgev2|CreateEventBus|status=400->200|keys=$.Message,$.__type,status
  Verbatim detail:
    status: expected 400, got 200
    $.__type: missing (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got None)
    $.Message: missing (expected 'ClientToken is required', got None)

[mismatch] eventbridgev2 CreateEventSource, fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#2, cluster of 1 (affected: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2), stub_path empty, owned_by empty.
  divergence_key: service=eventbridgev2|CreateEventSource|status=400->404|keys=$.Message,$.__type,status
  Verbatim detail:
    status: expected 400, got 404
    $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
    $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: sim2real-probe-ebv2-missing')

[mismatch] eventbridgev2 CreateSubscriber, fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus, step task#3, cluster of 1 (affected: eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3), stub_path empty, owned_by empty.
  divergence_key: service=eventbridgev2|CreateSubscriber|status=400->404|keys=$.Message,$.__type,status
  Verbatim detail:
    status: expected 400, got 404
    $.__type: value_mismatch (expected 'com.amazon.nexus.v20250515.exceptions#InvalidInputException', got 'ResourceNotFoundException')
    $.Message: value_mismatch (expected 'ClientToken is required', got 'Event bus not found: sim2real-probe-ebv2-missing')

Expected (recorded AWS), all three steps: HTTP 400, error code InvalidInputException (wire __type com.amazon.nexus.v20250515.exceptions#InvalidInputException), Message 'ClientToken is required' — the entire sentence is fixed text and its one variable part is the modeled input-member name 'ClientToken'; no value of the request or of the store appears in it.
Actual (emulator): CreateEventBus HTTP 200 carrying the minted-bus projection and no error document at all; CreateEventSource and CreateSubscriber HTTP 404 with error code ResourceNotFoundException and message 'Event bus not found: <bus name>' — fixed text 'Event bus not found: ' plus the bus-name segment of the request's EventBusArn (the recorded name sim2real-probe-ebv2-missing is a per-run probe value, not a requirement).

Model evidence (smithy_query query="operation", operation="CreateEventBus,CreateEventSource,CreateSubscriber", model_path=services/service-com-amazonaws-eventbridgev2-awseventsv2/smithy-model/com-amazonaws-eventbridgev2-awseventsv2.json): ClientToken on all three inputs is @idempotencyToken, @length 1..64, @pattern ^[\u0021-\u007E]+$ and NOT @required; required members are CreateEventBus{Name}, CreateEventSource{Name,EventBusArn,Configuration}, CreateSubscriber{Name,EventBusArn,InvokeConfiguration}; InvalidInputException @httpError 400 and ResourceNotFoundException @httpError 404 are both modeled on the two bus-scoped creates. The 400 refusal is therefore recorded behavior, not a modeled requirement — but it IS what all three recordings show.

Code carrying the behavior in the current checkout (orientation only): services/service-com-amazonaws-eventbridgev2-awseventsv2/src/state/idempotency_token.rs:3-24 and :38-40 (module header now asserts as recorded behavior that a request stating no ClientToken is SERVED on every create, and idempotency_token_of maps absent/blank to None without refusing); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_bus.rs:206-218 (the removed refusal, now only a replay-token read); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_event_source.rs:205-238 and :261-265 (request-alone faults are answered before the store, but the token is not among them; the bus is resolved in reserve()); services/service-com-amazonaws-eventbridgev2-awseventsv2/src/ops/create_subscriber.rs:264-281 (same shape for the subscriber create).

## Steps to Reproduce
1. git_clone this repository, then call replay_wire_corpus (trace set simparity-wire-aws-v1), which builds and boots the emulator from the checkout.
2. Cause 1: replay fixture eventbridgev2-create-event-bus-validation-errors step task#1 — a rpcv2Cbor AWSEventsV2.CreateEventBus whose request states a model-valid Name and NO ClientToken. Observe HTTP 200 and a minted bus where HTTP 400 / InvalidInputException / 'ClientToken is required' was recorded.
3. Cause 2: replay fixture eventbridgev2-event-source-and-subscriber-reference-missing-bus step task#2 — AWSEventsV2.CreateEventSource naming an EventBusArn whose bus does not exist and stating NO ClientToken. Observe HTTP 404 / ResourceNotFoundException / 'Event bus not found: <bus name>' where HTTP 400 / InvalidInputException / 'ClientToken is required' was recorded.
4. Cause 3: replay the same fixture's step task#3 — AWSEventsV2.CreateSubscriber naming the same nonexistent bus with NO ClientToken. Observe the same 404 ResourceNotFoundException where the 400 parameter fault was recorded.
5. Confirm the ordering claim for causes 2 and 3: with a ClientToken present, the same two requests against the nonexistent bus must still answer 404 ResourceNotFoundException — only the token-less ones are the 400.
6. Before submitting a fix, re-replay ALL of eventbridgev2-create-event-bus-validation-errors#task#1, eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#2, eventbridgev2-event-source-and-subscriber-reference-missing-bus#task#3 AND eventbridgev2-subscriber-delivers-published-event-to-sqs#task#4 (which records HTTP 200 for a ClientToken-less CreateEventBus and passes today) and confirm they pass TOGETHER: a blanket reinstatement of the required-token rule breaks the last one, the current blanket removal breaks the first three.
