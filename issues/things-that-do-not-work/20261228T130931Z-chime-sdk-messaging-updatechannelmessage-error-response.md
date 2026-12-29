Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 832ef0fd983a6117785bfd5b6106a916f80cda95

# UpdateChannelMessage composes its own redacted-message conflict sentence, interpolating the MessageId, instead of the crate's one home for that refusal

_Filed: 2026-12-28T13:09:31Z_
_Operation: UpdateChannelMessage | Class: error-response_

> _Note: this issue was identified against the code base at commit `832ef0fd983a6117785bfd5b6106a916f80cda95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the redacted-message write conflict ONCE, in `crate::state::REDACTED_MESSAGE_PAYLOAD_MESSAGE`, and that constant's own doc says in so many words that the sentence is FIXED text, that it "names neither the message nor the members the request carried", and that it is "the same sentence for every caller and whichever operation asked". Exactly two paths in the crate ask the shared predicate `ChannelMessageRecord::restores_redacted_payload` — `ChannelFlowCallback` and `UpdateChannelMessage` — and that predicate's own doc declares it exists so that "every path that STORES a message's payload — the sender's edit and a channel flow's callback alike — weighs the redaction the same way".

`ChannelFlowCallback` answers the shared constant. `UpdateChannelMessage` hand-writes a different sentence inline and interpolates the request's `MessageId` into it, so the two sides of ONE declared rule answer two different `ConflictException.Message` bodies for the identical condition, and the edit's body varies per request — which is precisely what the constant's doc says it does not do. A client that matches on the sentence, or on its invariance across operations, is told two different things depending on which write path it used.

The divergence is unjustified anywhere in the crate: `update_channel_message.rs`'s module header says nothing about the wording, and no test pins the edit's sentence (the one test that touches this path asserts only the 409 status).

## Evidence

Side 1 — the crate's ONE home for the sentence, and what its doc claims about it:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2805-2818`
```
/// The `Message` a write that would put back `Content`, `Metadata` or `MessageAttributes`
/// on a message already REDACTED is refused with, beside the modelled `ConflictException`
/// (HTTP 409, `Code` `Conflict`): a message whose payload a redaction destroyed is in a
/// state no request carrying one of those members can be served in
/// ([`ChannelMessageRecord::restores_redacted_payload`]).
///
/// The `Message` is the service's own sentence about THIS conflict, worded the way its
/// sibling conflicts are ... Fixed text: it names neither the
/// message nor the members the request carried, so it is the same sentence for every caller
/// and whichever operation asked.
pub const REDACTED_MESSAGE_PAYLOAD_MESSAGE: &str =
    "The specified channel message was redacted and its content cannot be restored.";
```

and the shared predicate's doc that names both callers — `src/state.rs:2548-2551`:
```
/// ... One
/// function, so every path that STORES a message's payload — the sender's edit and a
/// channel flow's callback alike — weighs the redaction the same way and none of them can
/// undo one the others refuse to undo.
```

Side 2a — the callback path reads the constant:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/channel_flow_callback.rs:327-335`
```
        if !input.delete_resource
            && message.restores_redacted_payload(
                callback.content.as_deref(),
                callback.metadata.as_deref(),
                callback.message_attributes.as_ref(),
            )
        {
            return Err(conflict(crate::state::REDACTED_MESSAGE_PAYLOAD_MESSAGE));
        }
```

Side 2b — the edit path hand-writes another sentence, with the MessageId in it:

`services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/update_channel_message.rs:241-254`
```
        if message.restores_redacted_payload(
            Some(&input.content),
            input.metadata.as_deref(),
            None,
        ) {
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

Test coverage: the shared sentence IS pinned for the callback — `tests/all/channel_flow_processing.rs:1138-1139` declares `const REDACTED_MESSAGE_PAYLOAD: &str = "The specified channel message was redacted and its content cannot be restored.";` and asserts it at line 1304. The SAME test then exercises the sender's edit of the same message and asserts only the status, with a comment claiming parity it does not check — `tests/all/channel_flow_processing.rs:1329-1347`:
```
            // The sender's own edit of the same message answers the same way, so no write
            // path of this service undoes a redaction the others refuse to undo.
            ...
            assert_eq!(
                edited.status, 409,
                "case {case:?}: UpdateChannelMessage on a redacted message must answer 409, \
                 got {} {:?}",
```
Nothing in `tests/all/` asserts the edit's `Message`, and a grep for `redacted and cannot be updated` across the crate matches only the handler line above.

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance -> <instance>; register an AppInstanceUser <alice>.
2. chime-sdk-messaging: CreateChannel(AppInstanceArn=<instance>, ChimeBearer=<alice>, Name='c1', ClientRequestToken=<t1>) -> <channel>.
3. SendChannelMessage(ChannelArn=<channel>, ChimeBearer=<alice>, Content='secret', Type='STANDARD', Persistence='PERSISTENT', ClientRequestToken=<t2>) -> <messageId>.
4. RedactChannelMessage(ChannelArn=<channel>, MessageId=<messageId>, ChimeBearer=<alice>) -> 200; GetChannelMessage now reports Redacted=true with no Content.
5. UpdateChannelMessage(ChannelArn=<channel>, MessageId=<messageId>, ChimeBearer=<alice>, Content='secret') -> 409 ConflictException with Message 'message <messageId> was redacted and cannot be updated' — a sentence that NAMES the message.
6. Repeat the same conflict on the callback side (associate a channel flow, send, redact inside the processing window, then ChannelFlowCallback carrying Content) -> 409 ConflictException with Message 'The specified channel message was redacted and its content cannot be restored.'
7. Expected, by `REDACTED_MESSAGE_PAYLOAD_MESSAGE`'s own doc ('the same sentence for every caller and whichever operation asked', 'names neither the message nor the members the request carried'): both steps answer the one shared sentence.
