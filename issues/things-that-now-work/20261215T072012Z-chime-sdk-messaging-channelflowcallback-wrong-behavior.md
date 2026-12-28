Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5

# A channel-flow callback writes Content, Metadata and MessageAttributes back onto a REDACTED message, undoing in the store the redaction every sibling write path refuses to undo

_Filed: 2026-12-15T07:20:12Z_
_Operation: ChannelFlowCallback | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RedactChannelMessage` leaves a message's `flow_processing` in place, so a message a channel flow is still processing can be redacted and then answered for by a processor within the same processing window (`CHANNEL_FLOW_PROCESSING_MILLIS = 3_000`, state/channel_flow_processing.rs:57).

`ChannelFlowCallback`'s apply path never consults `message.redacted`. It resolves the message, checks only `awaits_flow_processing(now)`, and then unconditionally assigns `message.content`, `message.metadata`, `message.content_type` and `message.message_attributes` from the callback — so a callback that carries `Content`/`Metadata`/`MessageAttributes` puts back into the store exactly what the redaction had dropped.

Every OTHER path in this crate that touches a redacted message's content consults the flag first: `UpdateChannelMessage` answers the modelled 409 and says in so many words that "restoring content the redaction removed would undo it", and `SendChannelMessage`'s idempotency replay treats `existing.redacted` as a conflict precisely because "the message the first send produced is no longer there to answer with". The state record's own `redact` doc states the invariant the callback breaks: the content, metadata and attributes are "dropped from the store".

Two consequences follow. (1) The store holds caller content a redaction was supposed to have destroyed, for as long as the message lives. (2) `enforce_message_retention_bounds()` is called immediately after the write (channel_flow_callback.rs:362) and charges those restored bytes against `MAX_MESSAGE_BYTES_PER_CHANNEL`, so a redaction followed by a callback can evict OLDER messages out of the channel that would otherwise still be readable — stored state a later `GetChannelMessage`/`ListChannelMessages` loses.

The crate already has the check this path skips: the `message.redacted` test and the `ConflictException` the same model declares for this operation.

## Evidence

Side 1 — the sibling write path that DOES refuse it, and the reason it states:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel_message.rs:245-256
```
        // A redacted message has no content left to edit, and restoring content the
        // redaction removed would undo it.
        if message.redacted {
            return Err(UpdateChannelMessageErrorModeled::ConflictException(ConflictException {
                code: Some("Conflict".to_string()),
                message: Some(format!(
                    "message {} was redacted and cannot be updated",
                    input.message_id
                )),
            })
            .into());
        }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/send_channel_message.rs:381-393
```
            // An idempotency token stands for ONE request. ... So is a replay of a
            // message whose content REDACTION has since taken away, because the message the
            // first send produced is no longer there to answer with.
            if existing.redacted || remembered.fingerprint != request {
                return Err(SendChannelMessageErrorModeled::ConflictException(ConflictException {
```

The invariant the state record states for a redaction — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2033-2042:
```
    /// Redact this message: its content, metadata and attributes are dropped from the
    /// store and the message itself stays in the channel, so every later reader reports
    /// the message with `Redacted` true and none of what it carried.
    pub fn redact(&mut self, now: i64) {
        self.content.clear();
        self.metadata = None;
        self.message_attributes = None;
        self.redacted = true;
        self.last_updated_millis = now;
    }
```

Side 2 — the callback path, which reads `flow_processing` and nothing about redaction, then writes all four members back:

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:292-300
```
        // A callback answers a channel flow's PROCESSING of the message. A message no flow is
        // processing ... has nothing for this answer to settle ...
        if !message.awaits_flow_processing(now) {
            return Err(conflict(
                crate::state::MESSAGE_NOT_IN_FLOW_PROCESSING_MESSAGE,
            ));
        }
```

services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:344-363
```
        } else {
            let message = channel
                .message_mut(&callback.message_id)
                .ok_or_else(|| forbidden(crate::state::ABSENT_MESSAGE_REFUSAL))?;
            // Every member the answer carries REPLACES what the message was sent with ...
            message.content = content;
            message.metadata = metadata;
            message.content_type = content_type;
            message.message_attributes = attributes;
            ...
            message.deliver_from_flow(now);
            // The answer's content is stored, so the channel's retention budget applies to
            // it the way it applies to the content a send stores.
            channel.enforce_message_retention_bounds();
        }
```

And the redaction is reachable while a flow is still processing — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/redact_channel_message.rs:216-222 gates only on the caller's role and never on `flow_processing`:
```
        if !caller_moderates && message.sender_arn != input.chime_bearer {
            // Only the message's sender or a moderator of the channel redacts it.
            return Err(forbidden(crate::state::INSUFFICIENT_ACCESS_MESSAGE));
        }
        // Redacting a message already redacted leaves it exactly as it is: the content is
        // already gone.
        message.redact(now);
```

Test coverage: the sibling rule IS pinned — tests/all/channel_membership.rs:1361-1368 ("A redacted message has no content left to edit." → `UpdateChannelMessage` must answer 409). Nothing pins the callback path: tests/all/channel_flow_processing.rs contains no redaction case (grep for `redact` in that file matches only the `PROCESSOR_LAMBDA` constant at line 49), and tests/all/channel_resource_refusals.rs:1985 covers a redacted message only for `GetChannelMessageStatus`.

## Steps to Reproduce

1. Create a channel flow with one processor and associate it with a channel (`AssociateChannelFlow`), so every message to that channel enters channel-flow processing.
2. As a member, `SendChannelMessage` a PERSISTENT STANDARD message with Content "secret" and some `MessageAttributes`. The send answers `Status.Value = PENDING` (send_channel_message.rs:340-344 attaches the `FlowProcessing`).
3. Within CHANNEL_FLOW_PROCESSING_MILLIS (3 s), as the sender or a moderator call `RedactChannelMessage` on that MessageId — 200; `GetChannelMessage` now reports `Redacted: true` with no `Content` and no `MessageAttributes`.
4. Still inside the same window, call `ChannelFlowCallback` for the same `ChannelArn`/`MessageId` with `DeleteResource: false` and `ChannelMessage.Content` set to "secret" plus `MessageAttributes` — it answers 200 and channel_flow_callback.rs:352-355 writes all of it back onto the redacted record.
5. Observe the store now holds the content, metadata and attributes that redact() cleared, contradicting state.rs:2033-2035, while `UpdateChannelMessage` with the identical content on the same message answers 409.
6. Fill the channel close to MAX_MESSAGE_BYTES_PER_CHANNEL first and repeat: the bytes the callback restored are charged by `enforce_message_retention_bounds()` at channel_flow_callback.rs:362, evicting older messages that a `GetChannelMessage` could otherwise still read.
