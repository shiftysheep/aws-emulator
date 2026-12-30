// SPDX-License-Identifier: CC0-1.0

//! The channel-flow PROCESSING a message is in between the send that accepted it and the
//! processor response that settles it.
//!
//! Associating a channel flow with a channel is what puts its messages through that flow:
//! "Once associated, all messages to that channel go through channel flow processors"
//! (`smithy_query(query="doc", shape="AssociateChannelFlow")`). A message a flow is still
//! working on is `PENDING` — "Ongoing processing", the status the model documents for it
//! (`smithy_query(query="doc", shape="GetChannelMessageStatus")`) — and a processor settles
//! it by calling `ChannelFlowCallback`, which either delivers the message (`SENT`) or
//! denies it, in which case the service holds it no longer: "This API does not return
//! statuses for denied messages, because we don't store them once the processor denies
//! them."
//!
//! This emulator does not INVOKE a flow's processor Lambda functions, so the only answer a
//! message's processing can get is the callback the processor itself makes. What becomes of
//! a message no processor answered for is the flow's OWN declaration, read off the
//! processors the caller gave it: `FallbackAction` says what happens "in cases where
//! communication with a processor fails" — `ABORT` sets the message status to `FAILED` and
//! sends it to nobody, `CONTINUE` carries processing past that processor, so a flow whose
//! processors all declare `CONTINUE` ends with "the message … considered processed and sent
//! to recipients of the channel" (`smithy_query(query="doc", shape="Processor",
//! member="FallbackAction")`).
//!
//! That settling is owed by the CLOCK, so it is DERIVED at read time
//! ([`ChannelMessageRecord::status_at`]) rather than written by whichever operation happens
//! to look first: a message's status is a function of the processing it is in and the
//! instant it is read at, so no report of one changes what a later caller sees.

use super::{
    ChannelFlowRecord, ChannelMessageRecord, ChannelMessageStatusStructure,
    ComAmazonawsChimesdkmessagingChimemessagingserviceState, Processor,
};

/// The `ChannelMessageStatus` wire value a message a channel flow is still processing
/// carries, from the enum's catalog (`CHANNEL_MESSAGE_STATUS_VALUES`,
/// `smithy_query(query="shape", shape="ChannelMessageStatus")`).
pub const PENDING_MESSAGE_STATUS: &str = "PENDING";

/// The `ChannelMessageStatus` of a message that was processed and delivered — the status a
/// message sent to a channel with no channel flow carries from the start.
pub const SENT_MESSAGE_STATUS: &str = "SENT";

/// The `ChannelMessageStatus` of a message a channel flow stopped: "Processing failed".
pub const FAILED_MESSAGE_STATUS: &str = "FAILED";

/// The `FallbackAction` wire value that stops a message whose processor did not answer,
/// from that enum's catalog (`FALLBACK_ACTION_VALUES`).
const ABORT_FALLBACK_ACTION: &str = "ABORT";

/// How long a message stays in `PENDING` before the flow's fallback settles it.
///
/// Nothing invokes a processor here, so this is the span a processor has to answer a
/// message's processing with a `ChannelFlowCallback` before the message is settled the way
/// the flow declares an unanswered processor is settled ([`FlowProcessing::unanswered_status`]).
/// The span is this emulator's own choice — the service publishes no processing time — and
/// it is never zero, so a caller that reads the message straight after the send sees the
/// `PENDING` it was accepted in.
pub const CHANNEL_FLOW_PROCESSING_MILLIS: i64 = 3_000;

/// The channel-flow processing ONE message is in: when it is settled without a processor
/// answer, and what it is settled as.
///
/// Held on the message record rather than beside it, so a message that leaves the channel —
/// evicted by the retention cap, deleted, or denied by the flow itself — takes its
/// processing with it and nothing can disagree about which messages are still pending.
#[derive(Debug, Clone)]
pub struct FlowProcessing {
    /// The `ChannelFlowArn` of the channel flow that is processing the message: the flow
    /// whose declaration settles it, so a write to THAT flow's processors re-declares it
    /// ([`ComAmazonawsChimesdkmessagingChimemessagingserviceState::redeclare_flow_processing`])
    /// and a write to any other flow leaves it alone.
    pub channel_flow_arn: String,
    /// The instant from which this message is no longer `PENDING` even though no processor
    /// answered for it.
    pub settles_millis: i64,
    /// The `ChannelMessageStatus` it carries from that instant: what the flow's own
    /// `FallbackAction`s declare for a processor that did not answer.
    pub unanswered_status: &'static str,
}

impl FlowProcessing {
    /// The processing a message accepted at `now` by a channel enters, for the channel
    /// `flow` that processes it.
    #[must_use]
    pub fn starting_at(now: i64, flow: &ChannelFlowRecord) -> Self {
        Self {
            channel_flow_arn: flow.arn.clone(),
            settles_millis: now.saturating_add(CHANNEL_FLOW_PROCESSING_MILLIS),
            unanswered_status: Self::unanswered_status(&flow.processors),
        }
    }

    /// Whether the channel flow `channel_flow_arn` names is STILL processing this message at
    /// `now` — the one whose declaration has yet to settle it.
    #[must_use]
    pub fn is_unsettled_by(&self, channel_flow_arn: &str, now: i64) -> bool {
        self.channel_flow_arn == channel_flow_arn && now < self.settles_millis
    }

    /// What a message `processors` never answered for is settled as: `FAILED` as soon as one
    /// of them declares `ABORT` — the action that "sets the message status to FAILED and
    /// does not send the message to any recipients" — and `SENT` when every one declares
    /// `CONTINUE`, which carries processing past each unanswered processor until the message
    /// is "considered processed and sent to recipients of the channel".
    ///
    /// The declaration is read off the processors the channel flow holds, so a flow the
    /// caller UPDATED settles the messages it is processing by what it declares now
    /// ([`ComAmazonawsChimesdkmessagingChimemessagingserviceState::redeclare_flow_processing`]).
    #[must_use]
    pub fn unanswered_status(processors: &[Processor]) -> &'static str {
        if processors
            .iter()
            .any(|processor| processor.fallback_action == ABORT_FALLBACK_ACTION)
        {
            FAILED_MESSAGE_STATUS
        } else {
            SENT_MESSAGE_STATUS
        }
    }
}

impl ComAmazonawsChimesdkmessagingChimemessagingserviceState {
    /// Re-declare, from what the channel flow `channel_flow_arn` names holds NOW, how the
    /// messages that flow is STILL processing at `now` are settled when no processor answers
    /// for them.
    ///
    /// What a message no processor answered for becomes is the flow's own declaration
    /// ([`FlowProcessing::unanswered_status`]), so a write to a flow's processors states it
    /// afresh for every message that flow has not settled yet: a message still `PENDING`
    /// when the processors change settles by what the flow declares after the write, and one
    /// the clock has already settled keeps the status it settled with, because the flow was
    /// done with it before the write. Only the flow named here is re-declared — a message is
    /// processed by the flow that accepted it ([`FlowProcessing::channel_flow_arn`]), so a
    /// write to any other flow says nothing about it.
    ///
    /// No-op for an ARN this service holds no channel flow for: a flow that is gone declares
    /// nothing, so the messages it was processing settle by what it last declared.
    pub fn redeclare_flow_processing(&mut self, channel_flow_arn: &str, now: i64) {
        let Some(flow) = self.channel_flows.get(channel_flow_arn) else {
            return;
        };
        let unanswered_status = FlowProcessing::unanswered_status(&flow.processors);
        for channel in self.channels.values_mut() {
            for message in &mut channel.messages {
                if let Some(processing) = message
                    .flow_processing
                    .as_mut()
                    .filter(|processing| processing.is_unsettled_by(channel_flow_arn, now))
                {
                    processing.unanswered_status = unanswered_status;
                }
            }
        }
    }
}

impl ChannelMessageRecord {
    /// The `ChannelMessageStatus` this message carries at `now`.
    ///
    /// A message no channel flow is processing carries the status it was stored with. One a
    /// flow IS processing is `PENDING` until its processing settles, and from that instant
    /// carries what the flow declares for a processor that did not answer — a transition the
    /// clock owes, so it is derived here instead of being written by a reader.
    #[must_use]
    pub fn status_at(&self, now: i64) -> &str {
        match &self.flow_processing {
            Some(processing) if now < processing.settles_millis => PENDING_MESSAGE_STATUS,
            Some(processing) => processing.unanswered_status,
            None => self.status.as_str(),
        }
    }

    /// Whether this message has been SENT to the channel's recipients as of `now`.
    ///
    /// `SENT` is the one status the model words as "Message processed successfully"
    /// (`smithy_query(query="doc", shape="GetChannelMessageStatus")`), i.e. the message the
    /// flow is done with and has delivered. A message still `PENDING` is one the flow is
    /// working on ("Ongoing processing"), so no recipient has it yet, and one settled
    /// `FAILED` is the message an `ABORT` fallback "does not send … to any recipients"
    /// (`smithy_query(query="doc", shape="Processor", member="FallbackAction")`) — neither is
    /// delivered.
    ///
    /// A message no channel flow is processing is stored `SENT` from the send that accepted
    /// it, so a channel with no channel flow delivers every message it keeps.
    #[must_use]
    pub fn delivered_at(&self, now: i64) -> bool {
        self.status_at(now) == SENT_MESSAGE_STATUS
    }

    /// [`Self::status_at`] as the modelled structure.
    ///
    /// `Detail` is left unset: the service words it for a status a processor explains, and
    /// no processor here says anything about the message beyond the status itself.
    #[must_use]
    pub fn status_structure_at(&self, now: i64) -> ChannelMessageStatusStructure {
        ChannelMessageStatusStructure {
            value: Some(self.status_at(now).to_string()),
            detail: None,
        }
    }

    /// Whether a channel flow is still processing this message at `now` — the state a
    /// processor's `ChannelFlowCallback` answers.
    #[must_use]
    pub fn awaits_flow_processing(&self, now: i64) -> bool {
        self.flow_processing
            .as_ref()
            .is_some_and(|processing| now < processing.settles_millis)
    }

    /// Put this message into the channel-flow `processing` the write that just stored its
    /// content enters.
    ///
    /// A channel flow processes "New and updated messages"
    /// (`smithy_query(query="doc", shape="CreateChannelFlow")`), so the content an EDIT stores
    /// is offered to the flow's processors exactly as the content a send stored was: the
    /// message is `PENDING` again from here until a processor answers for it with a
    /// `ChannelFlowCallback` or the flow's own declaration settles it ([`Self::status_at`]).
    /// Whatever the message's previous processing settled as says nothing about the content
    /// written now, so the new processing REPLACES it.
    pub fn enter_flow_processing(&mut self, processing: FlowProcessing) {
        self.flow_processing = Some(processing);
    }

    /// Record that a channel flow's processor answered for this message and the message is
    /// delivered: it is `SENT` from now on and no processing is outstanding for it.
    pub fn deliver_from_flow(&mut self, now: i64) {
        self.status = SENT_MESSAGE_STATUS.to_string();
        self.flow_processing = None;
        self.last_updated_millis = now;
    }
}

/// The `Message` a `ChannelFlowCallback` for a message no channel flow is processing is
/// refused with, beside the modelled `BadRequestException` (HTTP 400, `Code` `BadRequest`) —
/// "The input parameters don't match the service's restrictions".
///
/// A message already settled, already denied, or sent to a channel that carries no channel
/// flow is not PENDING, so there is no processing for this answer to complete: the request
/// names a message this answer cannot be applied to, which is a defect in the request the
/// caller has to correct rather than a state the same request would succeed in later. The
/// sentence names the three identifiers the processor needs to correlate the failure with
/// the callback it sent: the `CallbackId` and the `ChannelMessage.MessageId` the body
/// carried, and the `ChannelArn` the request was addressed to.
#[must_use]
pub fn non_pending_message_message(
    callback_id: &str,
    message_id: &str,
    channel_arn: &str,
) -> String {
    format!(
        "Unable to complete processing of non-pending message for callback id: {callback_id}, \
         message id: {message_id}, and channel arn: {channel_arn}"
    )
}

/// The `Message` a `ChannelFlowCallback` whose `CallbackId` was already used for a DIFFERENT
/// answer is refused with, beside the modelled `ConflictException`.
///
/// One `@idempotencyToken` stands for one request, so replaying it answers with what the
/// first one did and carrying another answer on it is a conflict rather than a second write
/// — the rule [`super::TOKEN_CONFLICT_MESSAGE`] states for the operations whose token is a
/// `ClientRequestToken`, worded here for the member that carries THIS operation's token
/// (`smithy_query(query="operation", operation="ChannelFlowCallback")`: `CallbackId`,
/// `@idempotencyToken`).
pub const CALLBACK_ID_CONFLICT_MESSAGE: &str =
    "The provided CallbackId is already associated with an existing channel flow callback.";
