Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: d9b0249c129d9c95a3c7ee2f90cf57056ba6febd

# A NON_PERSISTENT send never records its ClientRequestToken, so the replay answer and the token conflict its own comment promises never apply to it

_Filed: 2026-12-26T00:03:34Z_
_Operation: SendChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d9b0249c129d9c95a3c7ee2f90cf57056ba6febd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendChannelMessage`'s per-channel idempotency ledger (`ChannelRecord::message_idempotency`) is written in exactly ONE place — `ChannelRecord::append_message` — and the handler calls that only inside the `if message.persistence == "PERSISTENT"` branch. A first send carrying `Persistence: NON_PERSISTENT` therefore leaves NO ledger entry for its `ClientRequestToken`, and both halves of the token rule the handler's own comment states silently stop applying to it:

* an identical REPLAY of that send is not recognised at all. It falls through to `store.mint_message_id(...)` again and is answered 201 with a BRAND-NEW `MessageId`, so two calls carrying the one `@idempotencyToken` are answered with two different message ids.
* the same token carrying a DIFFERENT request (other `Content`, another `Type`, `Persistence: PERSISTENT`, another `Target`) is not the modelled `ConflictException` either. It is accepted as a first send and, when it asks for `PERSISTENT`, appends a real message and records the token for it — so the refusal the crate words with `TOKEN_CONFLICT_MESSAGE` is turned into a 201 success.

The crate's other token-bearing operations (`CreateChannel`, `CreateChannelFlow`, `ChannelFlowCallback`) record their ledger entry unconditionally, on every accepted request, so this is the one token path in the crate whose ledger write is gated on a request member. Nothing in the handler, in `state.rs` or in the test suite states a reason for the asymmetry.

## Evidence

The rule the handler states for its token, `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/send_channel_message.rs:384-395`:
```
384        // A replayed @idempotencyToken answers with the message the first send appended,
385        // rather than appending a second copy of it — and it is answered BEFORE any gate
...
391        // other token-bearing operations keep ([`super::create_channel`],
392        // [`super::create_channel_flow`], [`super::channel_flow_callback`]). A FIRST send
393        // still passes every gate below, and the same token carrying a DIFFERENT request is
394        // still the conflict, so neither the target rule nor the token rule is weakened.
395        if let Some(remembered) = channel.message_idempotency.get(&input.client_request_token) {
```

The code under that comment, which records the token only for a PERSISTENT message — `send_channel_message.rs:477-486`:
```
477        // `Persistence` is what decides whether the message is kept: a PERSISTENT message
...
482        if message.persistence == "PERSISTENT" {
483            // `append_message` is what keeps the channel's messages and its per-channel
484            // idempotency records inside their caps, evicting oldest-first.
485            channel.append_message(message, input.client_request_token, request);
486        }
```

`append_message` is the ONLY writer of that ledger — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2340-2356`:
```
2340    pub fn append_message(
...
2348        self.message_idempotency.insert(
2349            client_request_token,
2350            RememberedRequest {
2351                result: message_id.clone(),
2352                fingerprint: request_fingerprint,
2353            },
2354        );
```
A repo-wide grep for `message_idempotency` shows no other `insert` (`state.rs:2054` and `state.rs:2392` are `retain` calls that only remove entries; `create_channel.rs:468` and `channel_expiry.rs:239` initialise an empty map).

A fresh `MessageId` is minted per request before the ledger is consulted — `send_channel_message.rs:366`:
```
366        let minted_id = store.mint_message_id(&input.channel_arn);
```

The sibling paths that do record unconditionally: `src/ops/create_channel.rs:505` `store.remember_channel(idempotency_key, arn.clone(), request);`, `src/ops/create_channel_flow.rs:324` `store.remember_channel_flow(idempotency_key, arn.clone(), request);`, `src/ops/channel_flow_callback.rs:390` `store.remember_channel_flow_callback(ledger_key, callback.message_id.clone(), request);`.

Test coverage: `tests/all/idempotency_token_requests.rs:673` `a_send_channel_message_token_carrying_a_different_message_conflicts` exercises `Persistence` only in the direction `first: PERSISTENT` → `second: NON_PERSISTENT` (`tests/all/idempotency_token_requests.rs:693-698`), i.e. the case where the FIRST send did write the ledger; no case starts from a NON_PERSISTENT send. `tests/all/channel_messaging.rs:602-758` covers NON_PERSISTENT sends but only asserts that the message is not readable, not listed and does not advance `LastMessageTimestamp` — it never replays the token.

## Steps to Reproduce

1. Create a channel and a membership for the bearer.
2. SendChannelMessage with ClientRequestToken="tok-1", Content="once", Type=STANDARD, Persistence=NON_PERSISTENT. Observe 201 and note the returned MessageId.
3. Repeat the IDENTICAL request (same ClientRequestToken="tok-1", same Content, same Persistence). Observe 201 with a DIFFERENT MessageId, where every other token-bearing operation of this crate answers a replay with the first result.
4. Now SendChannelMessage with the same ClientRequestToken="tok-1" but Content="twice" and Persistence=PERSISTENT. Observe 201 and a stored message, instead of the modelled 409 ConflictException carrying crate::state::TOKEN_CONFLICT_MESSAGE that send_channel_message.rs:393-394 states is still owed.
5. Contrast: do the same two steps starting from Persistence=PERSISTENT — the replay answers with the first MessageId and the changed request answers 409, which is the behaviour tests/all/idempotency_token_requests.rs:693-698 pins.
