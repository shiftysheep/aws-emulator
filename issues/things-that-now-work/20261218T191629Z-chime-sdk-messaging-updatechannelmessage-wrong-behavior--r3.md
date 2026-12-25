Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 816a83b3bed4149182c42310a059bba9c075e27c

# An accepted edit can evict the very message it just updated and still answer 200

_Filed: 2026-12-18T19:16:29Z_
_Operation: UpdateChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `816a83b3bed4149182c42310a059bba9c075e27c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateChannelMessage` writes the new `Content`/`Metadata`/`ContentType` onto the stored record and then re-applies the channel's retention bounds with `ChannelRecord::enforce_message_retention_bounds()`. That helper always drops `self.messages.remove(0)` — the OLDEST record — while the channel is over `MAX_MESSAGE_BYTES_PER_CHANNEL`. On the append path the just-written record is pushed at the END, so it can never be the victim, and the crate states that as an invariant of the budget. On the EDIT path the just-written record can be `messages[0]`: when the edited message is the channel's oldest and the edit grows the channel past the byte budget, the first eviction removes the message the edit just wrote. The handler has already captured `status` and returns `UpdateChannelMessageOutput { channel_arn, message_id, status }` with HTTP 200, so the caller is told the edit succeeded while the message — and the send's idempotency record that named it — are gone; a following `GetChannelMessage`/`GetChannelMessageStatus` for that `MessageId` answers the absent-message 403. A failure is turned into a success and the edited state is lost.

The channel-flow callback path reaches the same helper after rewriting a message's content (`src/ops/channel_flow_callback.rs:367`), so a processor answer applied to a channel's oldest message can do the same while reporting the callback as applied.

The per-channel byte budget itself is not what is being questioned here: the defect is that the write path at `update_channel_message.rs:292-301` can remove the record it has just committed while reporting it as updated.

## Evidence

The crate states the invariant the edit path breaks, on the very constant the loop enforces — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:323-325`:
```
/// there is no retention path a request can take that this budget does not cover. It is
/// a whole multiple of [`MAX_MESSAGE_BYTES`], so a channel always keeps at least the
/// message it just accepted.
pub const MAX_MESSAGE_BYTES_PER_CHANNEL: usize = 16 * MAX_MESSAGE_BYTES;
```
and again for the append path, `src/state.rs:2109-2112`:
```
/// never outgrow the messages it points at. Both bounds apply unconditionally; a
/// message too large to sit inside the byte budget is refused by
/// `SendChannelMessage` ([`MAX_MESSAGE_BYTES`]) rather than stored here, so the
/// message just appended is always still there for the get that follows.
```
The loop that enforces it always takes index 0, `src/state.rs:2139-2147`:
```
    pub fn enforce_message_retention_bounds(&mut self) {
        while !self.messages.is_empty()
            && (self.messages.len() > MAX_MESSAGES_PER_CHANNEL
                || self.stored_bytes() > MAX_MESSAGE_BYTES_PER_CHANNEL)
        {
            let evicted = self.messages.remove(0);
```
The edit commits and then calls it, `src/ops/update_channel_message.rs:292-309`:
```
        message.content = input.content;
        message.metadata = input.metadata;
        message.content_type = input.content_type;
        message.last_edited_millis = Some(now);
        message.last_updated_millis = now;
        let status = message.status_structure();
        // The edited content is stored, so the channel's retention budget applies to it the
        // way it applies to the content a send stores: an edit GROWS what the channel
        // retains, and every path that grows it re-applies both bounds.
        channel.enforce_message_retention_bounds();

        Ok(UpdateChannelMessageOutput {
            channel_arn: Some(channel_arn),
            message_id: Some(input.message_id),
            status: Some(status),
```
Test coverage deliberately avoids this ordering, so nothing pins it — `tests/all/channel_message_edit_retention.rs:415-418`:
```
    // Each edit is accepted on its own (one body at the STANDARD ceiling is far inside the
    // per-message budget), and the messages are edited oldest first — the end the eviction
    // takes from, which it reaches only once the budget is full, by which time those
    // messages have long been edited.
```
`editing_messages_cannot_grow_a_channel_past_its_retention_budget` only asserts that the LAST edited (newest) message survives (`tests/all/channel_message_edit_retention.rs:452-457`), never that an edit keeps the message it edited.

## Steps to Reproduce

1. CreateChannel under a served app instance as the creator (`MAX_MESSAGE_BYTES_PER_CHANNEL` is 16 * 64 KiB = 1 MiB, `MAX_MESSAGE_BYTES` is 64 KiB, per src/state.rs:317,326).
2. SendChannelMessage one PERSISTENT STANDARD message `A` with a 1-byte `Content` — it becomes `messages[0]`.
3. SendChannelMessage 252 further PERSISTENT STANDARD messages, each with a 4096-byte `Content`, so the channel's stored bytes stay just inside the 1 MiB budget and nothing is evicted (ListChannelMessages shows 253 messages, `A` oldest).
4. UpdateChannelMessage on `A` with a 4096-byte `Content` (well inside the 64 KiB per-message budget, so the edit is accepted).
5. Observe HTTP 200 with `MessageId` = A and a `Status`.
6. GetChannelMessage for the same ChannelArn/MessageId: the message is gone (403 with the absent-message refusal), and ListChannelMessages no longer reports `A` — the operation reported success for a record it deleted.
