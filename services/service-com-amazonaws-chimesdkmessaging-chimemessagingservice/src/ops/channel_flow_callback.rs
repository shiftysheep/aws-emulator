// SPDX-License-Identifier: CC0-1.0

//! @op ChannelFlowCallback
//!
//! APPLIES a channel flow processor's response to the message a channel is still PROCESSING:
//! the message `ChannelMessage.MessageId` names inside the channel `ChannelArn` addresses.
//! A message accepted by a channel that carries an associated channel flow is `PENDING`
//! until a processor answers for it ([`crate::state::ChannelMessageRecord::status_at`]), and
//! this operation is that answer — one of the three the model documents:
//!
//! * UPDATE the message: the `Content`, `Metadata`, `ContentType` and `MessageAttributes`
//!   the callback carries REPLACE the ones the message was sent with, and a member the
//!   callback leaves out leaves that part of the message as it was, so a callback carrying
//!   the `MessageId` alone makes no changes to it;
//! * DENY the message: with `DeleteResource` true the service holds the message no longer —
//!   "we don't store them once the processor denies them"
//!   (`smithy_query(query="doc", shape="GetChannelMessageStatus")`) — so no later
//!   `GetChannelMessage`, `GetChannelMessageStatus` or `ListChannelMessages` reports it.
//!
//! Either way the message leaves `PENDING`: an updated one is `SENT`, which is what every
//! reader reports for it afterwards, and a denied one is gone.
//!
//! `CallbackId` is the operation's `@idempotencyToken`, so a replay of a callback answers
//! the way the first one did without applying the processor's answer a second time, and the
//! same `CallbackId` carrying a DIFFERENT answer is the modelled `ConflictException` rather
//! than a second write. What a callback settled is remembered on the CHANNEL it was addressed
//! to ([`crate::state::ChannelRecord::flow_callback_idempotency`]), so callbacks addressed to
//! other channels never cost this one its records, and a channel this service no longer holds
//! answers nothing: every call addressed to that ARN, a first callback as much as a retry, is
//! refused as an unresolvable channel.
//!
//! A message no channel flow is processing — one already settled, one already denied, or one
//! sent to a channel that carries no channel flow — has no processing for a callback to
//! complete, so the request names a message this answer cannot be applied to at all: the
//! modelled `BadRequestException`, stating the callback id, the message id and the channel
//! arn the request carried ([`crate::state::non_pending_message_message`]).
//!
//! The `Content` the callback stores is held to the same per-type ceiling and the same
//! per-message retention budget as the content a send stores, because it is stored in the
//! same place.
//!
//! WHICH message the callback answers for is resolved the way every other operation over a
//! channel's messages resolves it ([`crate::state::ChannelRecord::message_sub_channel`]): an
//! elastic channel keeps its messages in its SUB-CHANNELS, so the callback answers for the
//! message of the sub-channel `ChannelMessage.SubChannelId` names and for a message of no
//! other. The processor calls back as itself and holds no membership of the channel, so
//! there is no placement of its own to fall back on: a callback that names no sub-channel of
//! an elastic channel addresses none of its messages, which is the modelled
//! `BadRequestException` ([`crate::state::ELASTIC_SUB_CHANNEL_REQUIRED_MESSAGE`]) rather than
//! an answer applied across the channel.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `ChannelFlowCallback::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back.
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ChannelFlowCallback`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json")
//! ```
//!
//! Calls back Amazon Chime SDK messaging with a processing response message. This should be
//! invoked from the processor Lambda. This is a developer API. You can return one of the
//! following processing responses: Update message content or metadata Deny a message Make
//! no changes to the message
//!
//! ## Input
//!
//! * `CallbackId` (CallbackIdType, len 32..64, @idempotencyToken) **required** — The
//!   identifier passed to the processor by the service when invoked. Use the identifier to
//!   call back the service.
//! * `ChannelArn` (ChimeArn, len 5..1600, pattern
//!   ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$)
//!   **required** — The ARN of the channel.
//! * `ChannelMessage` (ChannelMessageCallback) **required** — Stores information about the
//!   processed message.
//! * `DeleteResource` (NonNullableBoolean, default false) **required** — When a processor
//!   determines that a message needs to be DENIED, pass this parameter with a value of true.
//!
//! ## Output
//!
//! * `CallbackId` (CallbackIdType, len 32..64) — The call back ID passed in the request.
//! * `ChannelArn` (ChimeArn, len 5..1600, pattern
//!   ^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$)
//!   — The ARN of the channel.
//!
//! ## Errors
//!
//! * `BadRequestException` (HTTP 400) — The input parameters don't match the service's
//!   restrictions.
//! * `ConflictException` (HTTP 409) — The request could not be processed because of conflict
//!   in the current state of the resource.
//! * `ForbiddenException` (HTTP 403) — The client is permanently forbidden from making the
//!   request.
//! * `ServiceFailureException` (HTTP 500) — The service encountered an unexpected error.
//! * `ServiceUnavailableException` (HTTP 503) — The service is currently unavailable.
//! * `ThrottledClientException` (HTTP 429) — The client exceeded its request rate limit.
//! * `UnauthorizedClientException` (HTTP 401) — The client is not currently authorized to
//!   make the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ChannelFlowCallbackError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ChannelFlowCallbackError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.chimesdkmessaging#ChannelFlowCallback")]
#[derive(Debug)]
pub enum ChannelFlowCallbackErrorModeled {
    BadRequestException(BadRequestException),
    ConflictException(ConflictException),
    ForbiddenException(ForbiddenException),
    ServiceFailureException(ServiceFailureException),
    ServiceUnavailableException(ServiceUnavailableException),
    ThrottledClientException(ThrottledClientException),
    UnauthorizedClientException(UnauthorizedClientException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::channel_flow_callback::ChannelFlowCallbackError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ChannelFlowCallbackError = crate::scaffolded::Scaffolded<ChannelFlowCallbackErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ChannelFlowCallbackErrorModeled> for ChannelFlowCallbackError {
    fn from(modeled: ChannelFlowCallbackErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ChannelFlowCallback` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ChannelFlowCallback<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ChannelFlowCallback<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ChannelFlowCallback<Eng>
{
    type Input = ChannelFlowCallbackInput;
    type Output = ChannelFlowCallbackOutput;
    type Error = ChannelFlowCallbackError;

    const NAME: &'static str = "ChannelFlowCallback";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CHANNEL_FLOW_CALLBACK_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CHANNEL_FLOW_CALLBACK_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        _ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            ChannelFlowCallbackErrorModeled::ServiceFailureException(ServiceFailureException {
                code: Some("ServiceFailure".to_string()),
                message: Some("the channel store is unavailable".to_string()),
            })
        })?;

        // The `ChannelArn` must name the KIND of resource its member addresses before any
        // channel is resolved: the `ChimeArn` pattern says only that a value is an ARN, so
        // one that names no channel is refused on the INPUT rather than decided as access to
        // a resource it never named. This operation carries no `x-amz-chime-bearer`: the
        // processor calls back as itself, so the channel ARN is the only ARN to admit.
        if let Some(refusal) =
            crate::state::input_arn_refusal(&[crate::state::ArnMember::Channel(&input.channel_arn)])
        {
            return Err(input_arn_refused(refusal));
        }

        let callback = &input.channel_message;
        let now = crate::state::now_millis();
        // What this callback ASKS FOR, as the one value a replay of it is recognized by:
        // the channel it is addressed to, whether it denies the message, and every member of
        // the processor's answer — the message it answers for, the content, metadata and
        // content type it stores, the attributes it stores, the push notification it carries
        // and the sub-channel it names. Nothing else of the request decides the answer: the
        // `CallbackId` itself is the ledger key
        // (`smithy_query(query="operation", operation="ChannelFlowCallback")`). The
        // attributes are a MAP, whose iteration order is no part of its value, so they are
        // rendered in sorted-key order.
        let request = {
            let sorted_attributes: Option<Vec<(&String, String)>> =
                callback.message_attributes.as_ref().map(|attributes| {
                    let mut rendered: Vec<(&String, String)> = attributes
                        .iter()
                        .map(|(name, value)| (name, format!("{value:?}")))
                        .collect();
                    rendered.sort_unstable();
                    rendered
                });
            crate::state::request_fingerprint(&format!(
                "{:?}",
                (
                    &input.channel_arn,
                    &input.delete_resource,
                    &callback.message_id,
                    &callback.content,
                    &callback.metadata,
                    &callback.content_type,
                    &sorted_attributes,
                    &callback.push_notification,
                    &callback.sub_channel_id,
                )
            ))
        };
        // `MessageAttributes` carries no modelled length, so what a callback may STORE in one
        // is capped the way a send's is: the stored message has to fit inside the channel's
        // byte budget, or the store's memory bound would rest on the size of a request.
        if let Some(attributes) = &callback.message_attributes {
            if attributes.len() > crate::state::MAX_MESSAGE_ATTRIBUTES {
                return Err(bad_request(format!(
                    "MessageAttributes carries {} entries; this emulator accepts at most {}",
                    attributes.len(),
                    crate::state::MAX_MESSAGE_ATTRIBUTES
                )));
            }
            for (name, value) in attributes {
                let values = value.string_values.as_ref().map_or(0, Vec::len);
                if values > crate::state::MAX_MESSAGE_ATTRIBUTE_VALUES {
                    return Err(bad_request(format!(
                        "MessageAttributes entry {name:?} carries {values} StringValues; this emulator accepts at most {}",
                        crate::state::MAX_MESSAGE_ATTRIBUTE_VALUES
                    )));
                }
            }
        }

        let mut store = state.lock();
        // A channel ARN this service cannot resolve names a channel scope the caller cannot
        // reach, which is the modelled `ForbiddenException` — the terminal client error this
        // service answers for a channel it will not act on. It is decided BEFORE the callback's
        // own idempotency record is read, because that record is one the CHANNEL holds: a
        // channel this service no longer holds has no callback of its own to answer from, and
        // a call addressed to it is refused the same way whether it is a first callback or a
        // retry of one.
        let channel = store
            .resolve_channel_mut(&input.channel_arn)
            .map_err(forbidden)?;
        // `CallbackId` is this operation's `@idempotencyToken`, and the callback APPLIES a
        // processor's answer: a replay of one answers the way the first did rather than
        // applying it twice — and a replay of a callback that DENIED its message has no
        // message left to resolve at all — while the same token carrying a DIFFERENT answer
        // is a conflict rather than a second write.
        if let Some(remembered) = channel.remembered_flow_callback(&input.callback_id) {
            if remembered.fingerprint != request {
                return Err(conflict(crate::state::CALLBACK_ID_CONFLICT_MESSAGE));
            }
            return Ok(answer(&input));
        }

        // The SUB-CHANNEL this answer is over: an elastic channel keeps its messages in its
        // sub-channels, so the message is looked for in the one the callback NAMES, while a
        // channel with no sub-channels holds its messages itself
        // ([`crate::state::ChannelRecord::message_sub_channel`]). This operation carries no
        // `x-amz-chime-bearer` — the processor calls back as itself and holds no membership
        // of the channel — so it has no placement of its own to fall back on and a callback
        // that names no sub-channel of an elastic channel addresses none of its messages.
        let sub_channel_id = channel
            .message_sub_channel(callback.sub_channel_id.as_deref(), None)
            .map_err(|refusal| message_scope_refused(refusal, Self::NAME))?;
        let message = channel
            .message_in(sub_channel_id.as_deref(), &callback.message_id)
            .ok_or_else(|| {
                // The channel is resolved, but WHETHER it holds a message under that id is not
                // disclosed: a `MessageId` it holds no message for is refused with the service's
                // one access refusal, the same answer every sibling message operation gives for
                // the same id.
                forbidden(crate::state::ABSENT_MESSAGE_REFUSAL)
            })?;
        // A callback answers a channel flow's PROCESSING of the message. A message no flow is
        // processing — already settled, already denied, or sent to a channel that carries no
        // channel flow — has nothing for this answer to settle: the processing this request
        // asks to complete does not exist, so the request is one the caller has to correct
        // rather than one a later attempt would be served, which is the modelled
        // `BadRequestException` stating the three identifiers the request carried
        // ([`crate::state::non_pending_message_message`]).
        if !message.awaits_flow_processing(now) {
            return Err(bad_request(crate::state::non_pending_message_message(
                &input.callback_id,
                &callback.message_id,
                &input.channel_arn,
            )));
        }
        // A REDACTION destroyed the message's `Content`, `Metadata` and `MessageAttributes`
        // ([`crate::state::ChannelMessageRecord::redact`]), so a processor's answer that
        // carries any of the three for a message already redacted asks for exactly what the
        // redaction took away to be in the store again, which is a conflict in the current
        // state of the resource rather than a processed message — the same verdict the
        // sender's own edit of a redacted message gets. An answer that carries NONE of them —
        // the "make no changes to the message" response — restores nothing, so it still
        // settles the processing, and so does a DENIAL, which removes the message instead of
        // writing to it.
        if !input.delete_resource
            && message.restores_redacted_payload(
                callback.content.as_deref(),
                callback.metadata.as_deref(),
                callback.message_attributes.as_ref(),
            )
        {
            return Err(conflict(crate::state::REDACTED_MESSAGE_PAYLOAD_MESSAGE));
        }
        // The message the answer stores is held to the limits the same message stored by a
        // send is held to — its `Content` to the ceiling of the TYPE it was sent as, which is
        // the type it keeps, its `Metadata` admitted only on a type that carries metadata at
        // all, and the whole record to the per-message retention budget — refused before
        // anything is written.
        let content = callback.content.as_ref().unwrap_or(&message.content);
        let metadata = callback.metadata.as_ref().or(message.metadata.as_ref());
        let content_type = callback
            .content_type
            .as_ref()
            .or(message.content_type.as_ref());
        let attributes = callback
            .message_attributes
            .as_ref()
            .or(message.message_attributes.as_ref());
        if !input.delete_resource {
            if let Some(refusal) = crate::state::message_payload_refusal(
                &message.r#type,
                content,
                metadata.map(String::as_str),
            ) {
                return Err(bad_request(refusal.to_string()));
            }
            let stored_bytes = crate::state::message_bytes(
                content,
                metadata.map(String::as_str),
                content_type.map(String::as_str),
                attributes,
                message.target.as_deref(),
            );
            if stored_bytes > crate::state::MAX_MESSAGE_BYTES {
                return Err(bad_request(format!(
                    "the processed message would retain {stored_bytes} bytes for its Content, Metadata, ContentType, MessageAttributes and Target; this emulator's per-message retention budget is {}",
                    crate::state::MAX_MESSAGE_BYTES
                )));
            }
        }
        let (content, metadata, content_type, attributes) = (
            content.clone(),
            metadata.cloned(),
            content_type.cloned(),
            attributes.cloned(),
        );

        if input.delete_resource {
            // The processor DENIED the message, and the service stores a denied message no
            // longer, so the record and the idempotency entry that named it both go — out of
            // the sub-channel this callback addresses and out of no other.
            channel.remove_message_in(sub_channel_id.as_deref(), &callback.message_id);
        } else {
            let message = channel
                .message_mut_in(sub_channel_id.as_deref(), &callback.message_id)
                .ok_or_else(|| forbidden(crate::state::ABSENT_MESSAGE_REFUSAL))?;
            // Every member the answer carries REPLACES what the message was sent with, and
            // one the answer leaves out leaves the message as it was: a callback carrying the
            // `MessageId` alone is the "make no changes to the message" response. The
            // processing is over either way, so the message is delivered.
            message.content = content;
            message.metadata = metadata;
            message.content_type = content_type;
            message.message_attributes = attributes;
            // The processor's rewrite is not an EDIT of the message by its sender, so
            // `LastEditedTimestamp` is untouched; `deliver_from_flow` advances the update
            // time the processing settled at.
            message.deliver_from_flow(now);
            // The answer's content is stored, so the channel's retention budget applies to
            // it the way it applies to the content a send stores — and the message this
            // answer was just applied to is reported as settled, so the eviction makes room
            // by dropping the oldest OTHER message rather than the record the callback just
            // wrote ([`crate::state::ChannelRecord::enforce_message_retention_bounds`]).
            channel.enforce_message_retention_bounds(&callback.message_id);
        }
        // What this callback settled is remembered on the CHANNEL it was addressed to, so a
        // retry of it is answered from that record for as long as the channel is one this
        // service holds ([`crate::state::ChannelRecord::remember_flow_callback`]).
        channel.remember_flow_callback(
            input.callback_id.clone(),
            callback.message_id.clone(),
            request,
        );

        Ok(answer(&input))
    }
}

/// What a callback that was applied answers with: the channel it was addressed to and the
/// `CallbackId` it was carried on, which is the whole of this operation's output
/// (`smithy_query(query="operation", operation="ChannelFlowCallback")`).
fn answer(input: &ChannelFlowCallbackInput) -> ChannelFlowCallbackOutput {
    ChannelFlowCallbackOutput {
        channel_arn: Some(input.channel_arn.clone()),
        callback_id: Some(input.callback_id.clone()),
    }
}

/// Refuse a callback that addresses no sub-channel of the resolved channel: the modelled 400
/// with the sentence that refusal owes, or the 501 an elastic channel's unserved sub-channels
/// owe ([`crate::state::ChannelRecord::message_sub_channel`]).
fn message_scope_refused(
    refusal: crate::state::MessageScopeRefusal,
    operation: &str,
) -> ChannelFlowCallbackError {
    match refusal.bad_request_message() {
        Some(message) => bad_request(message.to_string()),
        None => crate::state::sub_channels_unserved(operation),
    }
}

/// Refuse the request with this service's own client-input error, HTTP 400.
fn bad_request(message: String) -> ChannelFlowCallbackError {
    ChannelFlowCallbackErrorModeled::BadRequestException(BadRequestException {
        code: Some("BadRequest".to_string()),
        message: Some(message),
    })
    .into()
}

/// Refuse the callback with the modelled 403 and the sentence the refusal owes: a channel
/// this service cannot resolve, or a channel that holds no such message.
fn forbidden(message: &str) -> ChannelFlowCallbackError {
    ChannelFlowCallbackErrorModeled::ForbiddenException(ForbiddenException {
        code: Some("Forbidden".to_string()),
        message: Some(message.to_string()),
    })
    .into()
}

/// Refuse the callback with the modelled 409 and the sentence the conflict owes: a
/// `CallbackId` already used for a different answer.
fn conflict(message: &str) -> ChannelFlowCallbackError {
    ChannelFlowCallbackErrorModeled::ConflictException(ConflictException {
        code: Some("Conflict".to_string()),
        message: Some(message.to_string()),
    })
    .into()
}

/// Refuse an input ARN that cannot name the resource KIND its member addresses, with the
/// error class, `Code` and sentence that refusal owes
/// ([`crate::state::input_arn_refusal`]).
fn input_arn_refused(refusal: crate::state::InputArnRefusal) -> ChannelFlowCallbackError {
    match refusal {
        crate::state::InputArnRefusal::BadRequest(message) => {
            ChannelFlowCallbackErrorModeled::BadRequestException(BadRequestException {
                code: Some("BadRequest".to_string()),
                message: Some(message.to_string()),
            })
        }
        crate::state::InputArnRefusal::UnauthorizedClient(message) => {
            ChannelFlowCallbackErrorModeled::UnauthorizedClientException(
                UnauthorizedClientException {
                    code: Some("Unauthorized".to_string()),
                    message: Some(message.to_string()),
                },
            )
        }
    }
    .into()
}
