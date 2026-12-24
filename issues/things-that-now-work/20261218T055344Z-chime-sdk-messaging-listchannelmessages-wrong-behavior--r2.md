Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: a47ce3a5563365d5f662677860ff4f647a2b5aca

# A message a channel flow settled as FAILED stays readable by every member of the channel, although the model sentence the crate quotes says it is sent to no recipients

_Filed: 2026-12-18T05:53:44Z_
_Operation: ListChannelMessages | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a47ce3a5563365d5f662677860ff4f647a2b5aca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A channel whose associated channel flow declares `FallbackAction: ABORT` settles a message nobody answered for as `FAILED`. The crate implements only the STATUS half of that rule: `status_at` derives `FAILED` once the processing span elapses, but the message record stays in `channel.messages` and the one audience filter every reader passes (`ChannelMessageRecord::visible_to`) narrows by `Target` and by nothing else. So `ListChannelMessages` (and `GetChannelMessage`, which shares the same filter through `visible_message`) reports the FAILED message — with the `Content` it was sent with — to every identity that may read the channel, i.e. to exactly the recipients the model says such a message is not sent to. The same filter also shows the message to every member while it is still `PENDING`, before any processor has answered for it, so a message a processor goes on to DENY (`ChannelFlowCallback` with `DeleteResource` true) has already been readable by the whole channel before it is removed.

This is NOT the targeted-message rule (`Target`), which the crate does implement in `visible_to`: a message with no `Target` is shown to every channel reader whatever its channel-flow outcome, because nothing in the read path ever consults `flow_processing` or the derived status.

## Evidence

Model sentence that itself states the behaviour — `smithy_query(query="doc", shape="Processor", member="FallbackAction")`:

> "If a processor has a fallback action of `ABORT` and communication with it fails, the processor sets the message status to `FAILED` and does not send the message to any recipients. Note that if the last processor in the channel flow sequence has a fallback action of `CONTINUE` and communication with the processor fails, then the message is considered processed and sent to recipients of the channel."

The crate quotes that same sentence and states the rule for itself — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state/channel_flow_processing.rs:19-24:
```
//! a message no processor answered for is the flow's OWN declaration, read off the
//! processors the caller gave it: `FallbackAction` says what happens "in cases where
//! communication with a processor fails" — `ABORT` sets the message status to `FAILED` and
//! sends it to nobody, `CONTINUE` carries processing past that processor, so a flow whose
//! processors all declare `CONTINUE` ends with "the message … considered processed and sent
//! to recipients of the channel"
```

Only the status half is implemented — src/state/channel_flow_processing.rs:167-173:
```
    pub fn status_at(&self, now: i64) -> &str {
        match &self.flow_processing {
            Some(processing) if now < processing.settles_millis => PENDING_MESSAGE_STATUS,
            Some(processing) => processing.unanswered_status,
            None => self.status.as_str(),
        }
    }
```

The one audience filter, which never consults `flow_processing` — src/state.rs:2230-2242:
```
    pub fn visible_to(&self, caller: &str) -> bool {
        let Some(targets) = self
            .target
            .as_deref()
            .filter(|targets| !targets.is_empty())
        else {
            return true;
        };
        self.sender_arn == caller
            || targets
                .iter()
                .any(|target| target.member_arn.as_deref() == Some(caller))
    }
```
and src/state.rs:1847-1854 (`visible_messages`, "The one view every reporting operation over a channel's messages is built from").

The read paths that therefore serve it — src/ops/list_channel_messages.rs:251-255:
```
        let mut view: Vec<&crate::state::ChannelMessageRecord> = channel
            .visible_messages(&input.chime_bearer)
            .filter(|m| not_before.is_none_or(|bound| m.created_millis >= bound))
            .filter(|m| not_after.is_none_or(|bound| m.created_millis <= bound))
            .collect();
```
and src/ops/get_channel_message.rs:201-202 (`channel.visible_message(&input.message_id, &input.chime_bearer)`).

Test coverage: tests/all/channel_flow_processing.rs:737-781 asserts the ABORT-settled message is readable with its `Content` and reports `FAILED`, but that suite makes every request as ONE identity — the channel's creator and the message's SENDER (tests/all/channel_flow_processing.rs:48-53: "The app instance of the `x-amz-chime-bearer` identity this binary's one router makes every request as, which is therefore the creator"). No test reads a FAILED or PENDING message as a different member, so nothing pins the behaviour reported here.

## Steps to Reproduce

1. CreateChannel as ALICE under an app instance the family holds (ALICE is its creator, member and moderator).
2. CreateChannelMembership for BOB on that channel, so BOB is a plain member/recipient.
3. CreateChannelFlow with one `Processor` whose `FallbackAction` is `ABORT`, then AssociateChannelFlow onto the channel.
4. SendChannelMessage as ALICE: the response reports `Status.Value` `PENDING` and the message is already appended to the channel.
5. Immediately, as BOB, call ListChannelMessages / GetChannelMessage — the still-PENDING message is listed with its `Content`.
6. Wait past `CHANNEL_FLOW_PROCESSING_MILLIS` (3 s, src/state/channel_flow_processing.rs:60) so the processing settles with no callback.
7. As BOB, call ListChannelMessages and GetChannelMessage again — both answer 200 with the message, its `Content`, and `Status.Value` `FAILED`, i.e. the message is delivered to a recipient although the quoted model sentence says an ABORT fallback "does not send the message to any recipients".
