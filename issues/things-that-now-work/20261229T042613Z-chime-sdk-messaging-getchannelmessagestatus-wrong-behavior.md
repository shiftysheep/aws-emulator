Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 7df03f160164070f74b6d785299c3ace745f97db

# sub_channels_unserved justifies its 501 with "no operation reads or writes one sub-channel's own ... messages", which this crate's message handlers, state header and tests all contradict

_Filed: 2026-12-29T04:26:13Z_
_Operation: GetChannelMessageStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7df03f160164070f74b6d785299c3ace745f97db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::sub_channels_unserved` is this crate's single, generic statement of WHAT an elastic channel's sub-channels do not serve — every message and membership handler that is handed a `SubChannelId` on an elastic channel answers through it. Its doc states the reason for that 501 as: "nothing here routes a request to a single sub-channel ... but no operation reads or writes one sub-channel's own memberships or messages."

The second half of that sentence is false of this very crate, and the handler that calls the helper proves it one line earlier. `GetChannelMessageStatus` resolves a sub-channel scope with `ChannelRecord::message_sub_channel(...)` and then reads the message with `channel.message_in(sub_channel_id.as_deref(), &input.message_id)` — a lookup `state.rs` documents as scoping to ONE sub-channel ("A message of another sub-channel is `None` exactly as a message the channel does not hold is, so an operation addressed to one sub-channel can neither report nor write a message of another"). The same holds for `SendChannelMessage` (which WRITES `sub_channel_id` onto the stored record and reports it back), `ListChannelMessages` (which reads `channel.visible_messages(sub_channel_id, ...)`, filtered on exactly that field, and echoes `SubChannelId`), `GetChannelMessage`, `UpdateChannelMessage`, `RedactChannelMessage`, `DeleteChannelMessage` and `ChannelFlowCallback`.

The crate's own state header states the opposite of the helper's reason as a design invariant, and two integration tests pin the per-sub-channel message read/write as working behaviour. So the one place a maintainer reads to learn what this emulator does not serve for sub-channels tells them that the per-sub-channel message scoping is absent, when it is implemented, relied upon by the channel-summary rule, and covered by tests. The 501 answer itself is the honest answer for a request that NAMES a sub-channel; the defect is the stated reason, which contradicts the code it sits above and would lead a fixer to remove or disbelieve machinery the crate depends on.

## Evidence

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:3307-3311` — the helper's reason:
```
/// The answer a request that addresses ONE sub-channel of an ELASTIC channel owes: HTTP
/// 501, because nothing here routes a request to a single sub-channel — an elastic channel's
/// memberships are placed in its sub-channels
/// ([`ChannelRecord::assign_sub_channel`]) and counted by `ListSubChannels`, but no
/// operation reads or writes one sub-channel's own memberships or messages.
```

* The SAME crate's state header, `src/state.rs:44-49`: "Its MESSAGES belong to its sub-channels too: every message records the sub-channel it was sent to ([`ChannelMessageRecord::sub_channel_id`]), which is `None` for the messages of a channel that has no sub-channels, so the channel itself holds the messages of no sub-channel and has no last-message instant of its own ([`ChannelRecord::last_message_millis`])."

* The calling handler, `src/ops/get_channel_message_status.rs:217-221` — it resolves a single sub-channel and reads that sub-channel's own message, then `:257` reaches the helper whose reason denies this exists:
```
        let sub_channel_id = channel
            .message_sub_channel(input.sub_channel_id.as_deref(), Some(&input.chime_bearer))
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
        let message = channel
            .message_in(sub_channel_id.as_deref(), &input.message_id)
```
```
        None => crate::state::sub_channels_unserved(operation),
```

* `src/state.rs:2002-2015` — the scoping the helper's reason denies, stated as a rule: "The message with `message_id`, if the SUB-CHANNEL `sub_channel_id` addresses holds it ... A message of another sub-channel is `None` exactly as a message the channel does not hold is, so an operation addressed to one sub-channel can neither report nor write a message of another." with `.filter(|message| message.sub_channel_id.as_deref() == sub_channel_id)`.

* `src/state.rs:2038-2047` — `visible_messages` likewise: `.filter(move |message| message.sub_channel_id.as_deref() == sub_channel_id)`, documented as "The one view every reporting operation over a channel's messages is built from".

* `src/ops/send_channel_message.rs:452-459` and `:496-497` — the WRITE side: "an elastic channel keeps its messages in its sub-channels, so the message goes to the one the request names or — naming none — to the one the SENDER's own membership was placed in" followed by `sub_channel_id: sub_channel_id.clone(),` on the stored `ChannelMessageRecord`.

* `src/state.rs:1804-1806` — `message_sub_channel`: "One function, so every operation over a channel's messages — the send that appends one, the readers that report them and the writes that edit, redact, delete or settle one — decides from the same place which messages its request is about."

* Test coverage that pins the behaviour the helper's reason denies: `tests/all/elastic_channel_messages.rs:117-124` — "/// RULE: a send to an ELASTIC channel appends the message to the SUB-CHANNEL its sender's own ..." `async fn a_send_to_an_elastic_channel_is_kept_in_the_senders_sub_channel()`, and `tests/all/elastic_channel_messages.rs:596-602` `async fn a_channel_summary_reports_the_callers_own_sub_channels_last_message()`. No test or comment states a reason for the helper's wording.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs` at line 3307 and read the doc of `sub_channels_unserved`: it states that "no operation reads or writes one sub-channel's own memberships or messages".
2. Open `src/ops/get_channel_message_status.rs` at line 217: the handler that reaches that helper (line 257) resolves a sub-channel with `message_sub_channel` and reads the message with `message_in(sub_channel_id.as_deref(), ...)` — i.e. it reads one sub-channel's own message.
3. Open `src/state.rs` at line 2008 (`message_in`) and 2038 (`visible_messages`): both filter on `message.sub_channel_id`, and the first is documented as making an operation "addressed to one sub-channel" unable to "report nor write a message of another".
4. Open `src/ops/send_channel_message.rs` at line 497: the stored `ChannelMessageRecord` carries `sub_channel_id`, i.e. the send WRITES one sub-channel's messages.
5. Run the existing tests `a_send_to_an_elastic_channel_is_kept_in_the_senders_sub_channel` and `a_channel_summary_reports_the_callers_own_sub_channels_last_message` (`tests/all/elastic_channel_messages.rs`): both pass, proving per-sub-channel message reads and writes are implemented.
6. Expected: the helper's stated reason agrees with the crate — the 501 covers only a request that NAMES one sub-channel, while the per-sub-channel message read/write that `message_sub_channel`, `message_in`, `visible_messages` and the send already implement is not denied.
