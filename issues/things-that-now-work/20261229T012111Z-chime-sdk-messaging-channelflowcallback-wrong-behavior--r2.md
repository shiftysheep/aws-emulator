Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 927bb94851b0fb3e5e4e23f59f47b239a9532a66

# The idempotency-ledger bound's census names two ledgers and claims "the same consequence", while a third ledger reads it and a dropped callback record is answered with a conflict instead of the first answer

_Filed: 2026-12-29T01:21:11Z_
_Operation: ChannelFlowCallback | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `927bb94851b0fb3e5e4e23f59f47b239a9532a66`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS` is this crate's ONE statement of the bound every store-wide `IdempotencyLedger` is kept inside, and its doc enumerates the ledgers that read it: `CreateChannel`'s, plus `CreateChannelFlow`'s "bounded the same way, for the same reason and with the same consequence". Two ledgers.

Three ledgers of this type exist in the same struct, and the THIRD one — `channel_flow_callback_idempotency` — is bounded by that same constant through the same `IdempotencyLedger::remember`. The census never names it, and the consequence it states is not the consequence a dropped callback record has.

The doc's stated worst consequence is benign and self-healing: "a replay of a very old `CreateChannel` mints a new channel instead of answering with the first one's ARN" — the replay still succeeds. For `ChannelFlowCallback` it is not. Once the record for a `(ChannelArn, CallbackId)` is evicted, the replay no longer short-circuits at `remembered_channel_flow_callback`; it falls through to the gates, finds the message already settled (`!message.awaits_flow_processing(now)`) and is refused HTTP 409 `ConflictException` with `MESSAGE_NOT_IN_FLOW_PROCESSING_MESSAGE` — and for a callback that carried `DeleteResource` the message is gone entirely, so the replay is refused HTTP 403 with `ABSENT_MESSAGE_REFUSAL`. A retry that the crate's own idempotency rule promises is "answered the way the first did" instead becomes a terminal client error.

So the one place this crate states who reads the bound, and what losing a record costs, is wrong on both counts for the callback ledger. Either the census must name the callback ledger and state its own consequence, or the callback ledger must not silently inherit a bound whose documented consequence does not apply to it.

## Evidence

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:66-78` — the census, naming exactly two ledgers: "/// How many `CreateChannel` idempotency records this emulator keeps." … "/// no operation in the API deletes one, so the map needs a bound of its own or a caller\n/// could grow it without limit: past this many records the OLDEST is dropped. The worst\n/// consequence is that a replay of a very old `CreateChannel` mints a new channel\n/// instead of answering with the first one's ARN." … "/// `CreateChannelFlow`'s ledger is bounded the same way, for the same reason and with the\n/// same consequence." followed by `pub const MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS: usize = 4096;`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:553-562` — the third ledger the census omits: "/// The same ledger for `ChannelFlowCallback`, keyed by the channel the callback was\n/// addressed to and the `CallbackId` it carried — modelled `@idempotencyToken` as well." … `channel_flow_callback_idempotency: IdempotencyLedger,`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:711-746` — the one type all three use, bounded by that constant: "/// One type for every operation in this slice that models such a token, so the bound and\n/// the eviction order are stated once: the oldest record is dropped past\n/// [`MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS`]" and, in `remember`, `while self.order.len() > MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS { if let Some(oldest) = self.order.pop_front() { self.records.remove(&oldest); } }`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:276-282` — the replay answer that an evicted record skips: `let ledger_key = (input.channel_arn.clone(), input.callback_id.clone()); if let Some(remembered) = store.remembered_channel_flow_callback(&ledger_key) { if remembered.fingerprint != request { return Err(conflict(crate::state::CALLBACK_ID_CONFLICT_MESSAGE)); } return Ok(answer(&input)); }`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:309-317` — what the fall-through answers instead: "// A callback answers a channel flow's PROCESSING of the message. A message no flow is\n// processing — already settled, already denied, or sent to a channel that carries no\n// channel flow — has nothing for this answer to settle, which is a conflict in the\n// current state of the resource rather than a changed message." followed by `if !message.awaits_flow_processing(now) { return Err(conflict(crate::state::MESSAGE_NOT_IN_FLOW_PROCESSING_MESSAGE)); }`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:300-308` — and for a denied message there is no record left at all: `.ok_or_else(|| { … forbidden(crate::state::ABSENT_MESSAGE_REFUSAL) })?`

* Contrast with the sibling ledger that DOES state its own consequence rather than inheriting one: `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state/message_idempotency.rs:23-32` — "past this many records the OLDEST is dropped, exactly as [`super::MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS`] bounds the store-wide ledgers and with the same consequence — a replay of a very old send mints a new message instead of answering with the first one's id."

* Test coverage: `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/idempotency_token_requests.rs:9` — "//! first one. It holds for every operation of this service that models such a token:" — the suite asserts the replay rule for the callback token, but no test in `tests/all/` exercises an evicted callback record (grep for `MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS` over `tests/all/` matches nothing).

## Steps to Reproduce

1. Read `src/state.rs:66-78`: the constant's doc names `CreateChannel`'s ledger and `CreateChannelFlow`'s ledger, and states the worst consequence of an eviction as a replay that mints a new resource instead of answering with the first one's ARN.
2. Read `src/state.rs:562`: `channel_flow_callback_idempotency: IdempotencyLedger` — a third ledger of the same type, absent from that census.
3. Read `src/state.rs:741`: `IdempotencyLedger::remember` evicts past `MAX_CREATE_CHANNEL_IDEMPOTENCY_RECORDS`, so the callback ledger is bounded by the constant whose doc does not mention it.
4. Trace the consequence for the callback ledger: with the record evicted, `src/ops/channel_flow_callback.rs:277` no longer matches, execution reaches `src/ops/channel_flow_callback.rs:313` and the already-settled message yields HTTP 409 `ConflictException` / `MESSAGE_NOT_IN_FLOW_PROCESSING_MESSAGE` (or HTTP 403 `ABSENT_MESSAGE_REFUSAL` when the first callback carried `DeleteResource`).
5. Expected per the census: the eviction's worst consequence is a replay answered as a fresh request. Actual for this ledger: the replay is refused with a terminal client error — a different consequence from the one the only statement of that bound records.
