Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 77c180eeae73883f0d91a15c8e4f8321cfc7de21

# An edited message of a flow-associated channel never re-enters channel-flow processing

_Filed: 2026-12-25T15:15:40Z_
_Operation: UpdateChannelMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `77c180eeae73883f0d91a15c8e4f8321cfc7de21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateChannelMessage` replaces a stored message's `Content`, `Metadata` and `ContentType` and leaves `flow_processing` exactly as it was — so on a channel that carries an associated channel flow, the edited content is delivered to the channel's recipients without ever being offered to the flow's processors. The Smithy model states that channel flows process "New and updated messages", and the crate already owns the one helper that computes the processing a message enters (`state::flow_processing_for_channel`); the sibling `SendChannelMessage` calls it, this handler does not call it and never mentions channel flows at all.

Consequence: the whole point of a profanity/content processor is defeated by an edit — a member sends an innocuous message, lets the flow settle it `SENT`, then rewrites the content to anything, and the rewritten content is visible to every reader immediately with `Status.Value` still `SENT` and no processor ever consulted.

## Evidence

Smithy model, `smithy_query(query="doc", shape="CreateChannelFlow")`:
  "Channel flows process the following items: 1. New and updated messages ..."

The sibling send enters flow processing through the crate's own helper — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/send_channel_message.rs:373-377:
```
        let flow_processing = if input.persistence == "PERSISTENT" {
            store.flow_processing_for_channel(&input.channel_arn, now)
        } else {
            None
        };
```

The edit writes the new payload and stops — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel_message.rs:294-307:
```
        message.content = input.content;
        message.metadata = input.metadata;
        message.content_type = input.content_type;
        message.last_edited_millis = Some(now);
        message.last_updated_millis = now;
        let status = message.status_structure();
        ...
        channel.enforce_message_retention_bounds(&input.message_id);
```
`grep -n 'flow|Flow' src/ops/update_channel_message.rs` → "No matches.": the handler neither calls the helper nor carries a comment admitting the gap.

`grep -rn 'flow_processing_for_channel' src/` →
  src/state.rs:905 (the helper)
  src/ops/send_channel_message.rs:374 (its only caller)

Test coverage: services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/channel_message_edit_retention.rs states its rule as "`UpdateChannelMessage` replaces only `Content`, `Metadata` and ... (`smithy_query(query=\"operation\", operation=\"UpdateChannelMessage\")` declares no ..." (lines 5-7) — it pins which MEMBERS an edit replaces, not whether an edit re-enters flow processing, and no test in tests/all/channel_flow_processing.rs exercises an edit.

## Steps to Reproduce

1. CreateChannel, CreateChannelFlow with one processor, AssociateChannelFlow.
2. SendChannelMessage (Type=STANDARD, Persistence=PERSISTENT) and settle it with a ChannelFlowCallback so its status becomes SENT.
3. UpdateChannelMessage on that MessageId with new Content.
4. GetChannelMessageStatus / GetChannelMessage: Status.Value is still SENT and the new content is immediately visible to every reader.
5. Compare with SendChannelMessage on the same channel, which answers PENDING and waits for a ChannelFlowCallback.
