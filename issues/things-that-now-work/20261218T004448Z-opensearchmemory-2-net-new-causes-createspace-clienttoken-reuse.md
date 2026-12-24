Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.create-space-same-client-token-returns-first-space opensearchmemory.space-session-events-round-trip-in-time-order
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.create-space-same-client-token-returns-first-space|run#18|AssertionError|assert got == ("ConflictException", "clientToken reused with different request content"), (
Issue-Key: opensearchmemory|CreateEvent|ValidationException
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 975dd9ae589cf498a4b7a64d13d722301a5d833e

# opensearchmemory: 2 net-new causes — CreateSpace clientToken-reuse conflict message is emulator-authored, and CreateEvent refuses a modeled date-time eventTimestamp as ValidationException "invalid timestamp: failed to parse int"

> _Note: this issue was identified against the code base at commit `975dd9ae589cf498a4b7a64d13d722301a5d833e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSpace, CreateEvent

## Description
Two distinct net-new root causes in the opensearchmemory emulator, both grounded in failing behavioral checks of this suite. A fixer must close BOTH before submitting.

Related already-open issues (neither carries these checks' replay keys, so neither covers them): 20261216T225953Z-opensearchmemory-4-net-new-causes-clienttoken-conflict-and.md (its Cause 1 describes the same wrong message template for CreateEvent) and 20261217T171113Z-opensearchmemory-eventtimestamp-is-serialized-as-an-epoch-seconds-number.md (the OUTPUT direction of the eventTimestamp format defect).

Cause 1 of 2 — CreateSpace refuses a clientToken reused with different parameters with an emulator-authored ConflictException message.
AWS: Smithy: CreateSpace.clientToken is @idempotencyToken, @length 1..512, pattern ^[!-~]+$; CreateSpace models ConflictException (errorKind client, httpError 409) and is @idempotent. The model's doc for this error class states that reusing a client token with different parameters fails with ConflictException. Recorded behavior: the refusal's message is exactly "clientToken reused with different request content" — the ENTIRE string is FIXED text for this error class; no token, space id, name or other request/state value is interpolated into it. The same fixed message is what the CreateEvent and CreateMemory token-reuse checks of this suite expect, so it is the service-wide wording for this class, not one recording's text.
Emulator: the error code (ConflictException) and the retried-with-same-parameters replay are correct, but the message is "The client token <clientToken> was already used with different parameters. Use a different client token, and then retry." — emulator-authored text that additionally echoes the request's token back. It comes from the shared helper crate::state::token_reused, which CreateSpace lifts for this refusal (the same helper CreateEvent lifts).
Why: a client that classifies a token-reuse conflict by its message text, logs it, or surfaces it to a user sees wording AWS never emits, and the echoed token leaks a value AWS's message does not carry. Because the helper is shared, every create operation of the service emits the same wrong text.
Fix: the shared token-reuse refusal payload in the service's state module (crate::state::token_reused) and the CreateSpace handler that lifts it, so the message is the fixed AWS text for this class.
Traces: opensearchmemory.create-space-same-client-token-returns-first-space (the token-reuse assertion is the first failing step; every earlier assertion — spaceId shape, ARN, settle to ACTIVE, the same-parameter replay returning the first space, ListSpaces holding exactly one space of that name — passed).

Cause 2 of 2 — CreateEvent rejects a caller-supplied eventTimestamp, so no event can be written with an explicit time.
AWS: Smithy: CreateEvent.eventTimestamp targets EventTimestamp, a timestamp carrying @timestampFormat("date-time"), so on this awsJson1_0 service the member is sent on the wire as an RFC 3339 / ISO 8601 date-time STRING (not the protocol's default epoch-seconds number). The member's doc: "When the event occurred. The default is the time that the service receives the request." — a request that supplies it is valid and must be accepted; CreateEvent models ValidationException (httpError 400) only for an invalid request.
Emulator: a CreateEvent carrying eventTimestamp (as any AWS SDK serializes it for a date-time member) is refused with HTTP 400 ValidationException and the message "invalid timestamp: failed to parse int" — the input deserializer for this member expects an epoch integer and fails on the modeled date-time string, so the request never reaches the handler (crate::ops::create_event::handle, which otherwise just reads input.event_timestamp through crate::state::epoch_millis).
Why: no client can store an event at a time other than "now": back-filling a conversation, replaying a transcript, or any ordering test using explicit timestamps is impossible, and the error is a 400 blaming the caller for a request AWS accepts. Everything behind that call in a session flow (GetEvent echoing eventTimestamp, ListEvents ASC/DESC time ordering, DeleteSpace) becomes unreachable.
Fix: the input deserialization/schema path for the EventTimestamp member on CreateEvent (the generated CREATE_EVENT_INPUT_SCHEMA timestamp format for eventTimestamp), so a @timestampFormat("date-time") member is parsed as a date-time string rather than an epoch int. The same format defect in the opposite direction is already filed for the response side.
Traces: opensearchmemory.space-session-events-round-trip-in-time-order (CreateSpace, GetSpace-to-ACTIVE, the ARN/eventExpiryDays/memoryStrategies reads and ListSpaces all passed; the first CreateEvent with eventTimestamp raised the ValidationException).

## Evidence
Cause 1 — opensearchmemory.create-space-same-client-token-returns-first-space:
  expected: ("ConflictException", "clientToken reused with different request content")
  actual:   ('ConflictException', 'The client token <clientToken> was already used with different parameters. Use a different client token, and then retry.')
  AssertionError raised at check line 118: "the token reused with new parameters gave ('ConflictException', 'The client token 3a6cfc61-6c77-4790-b5a9-b50decdd2d07 was already used with different parameters. Use a different client token, and then retry.')". The literal token in that run is a per-run value; the divergence is the message template — fixed text "clientToken reused with different request content" versus emulator-authored text with the token interpolated.
  Source: crate::state::token_reused, lifted by services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/create_space.rs lines 238-250.

Cause 2 — opensearchmemory.space-session-events-round-trip-in-time-order:
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateEvent operation: invalid timestamp: failed to parse int
  Raised on osm.create_event(spaceId=..., actorId=..., sessionId=..., infer=False, eventTimestamp=<datetime>, payload=<conversational payload>) — the check's first CreateEvent. Smithy model: CreateEvent.eventTimestamp -> EventTimestamp with "timestampFormat": "date-time". Expected: HTTP 200 with the stored event's identifiers (eventId, spaceId/actorId/sessionId echoed, eventTimestamp equal to the one sent). Actual: HTTP 400 ValidationException with message "invalid timestamp: failed to parse int" — a message AWS does not emit for a valid request at all.

## Steps to Reproduce
Cause 1: Call CreateSpace(name=<unique>, eventExpiryDays=30, tags=[...], clientToken=T) and wait until GetSpace reports ACTIVE. Repeat the identical call with T — it correctly returns the first space. Now call CreateSpace(name=<same>, eventExpiryDays=31, tags=[...], clientToken=T): the emulator answers ConflictException with "The client token T was already used with different parameters. Use a different client token, and then retry." instead of the fixed message "clientToken reused with different request content".

Cause 2: Call CreateSpace and wait until GetSpace reports ACTIVE, then call CreateEvent(spaceId=<that id>, actorId="actor-x", sessionId="session-x", infer=False, eventTimestamp=<any datetime, e.g. now minus 10 minutes>, payload={"conversational": {"unified": {"source": {"object": {"messages": [{"role": "USER", "content": {"text": "hello"}}]}}}}}). Every such call is refused HTTP 400 ValidationException "invalid timestamp: failed to parse int"; omitting eventTimestamp succeeds, which isolates the defect to deserializing the date-time-formatted member.
