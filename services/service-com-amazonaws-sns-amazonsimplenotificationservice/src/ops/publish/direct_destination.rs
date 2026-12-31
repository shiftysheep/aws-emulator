// SPDX-License-Identifier: CC0-1.0

//! The destinations a publish addresses DIRECTLY — a mobile push device endpoint and a phone
//! number — as against a topic, whose subscriptions the message is fanned out to.
//!
//! `Publish` sends "a message to an Amazon SNS topic, a text message (SMS message) directly to
//! a phone number, or a message to a mobile platform endpoint (when you specify the TargetArn)"
//! (`Publish` doc), so the member the request addressed the publish by says which kind of
//! destination it named — and each kind is resolved against the records of that kind:
//!
//! * `TargetArn` names "the EndpointArn for the TargetArn parameter", which is "returned when
//!   making a call with the CreatePlatformEndpoint action" (`Publish` doc), so a value that IS
//!   such a reference ([`state::names_a_platform_endpoint`]) is resolved against the endpoints
//!   this account holds — and one that names none of them is refused as the parameter that
//!   found no endpoint. Every OTHER value of that member is addressed as a topic by this
//!   operation's own destination walk, under the rules the `TopicArn` member is held to.
//! * `PhoneNumber` names "the phone number to which you want to deliver an SMS message. Use
//!   E.164 format" (`PublishInput$PhoneNumber` doc), so a value outside that form is a
//!   destination no message could be carried to
//!   ([`state::destination_number::publish_destination_refusal`]).
//!
//! Neither destination has subscriptions, so neither fans anything out: the publish is
//! answered with the message id the store minted for it, which is what SNS answers for a
//! message it has accepted ("When a messageId is returned, the message is saved", `Publish`
//! doc). A device is reached by a push notification service and a phone by a carrier, and
//! this emulator addresses neither, so nothing beyond the message id is reported about where
//! the message went — what IS reported is every refusal the records decide: an endpoint this
//! account does not hold, and a delivery flag that is cleared on the endpoint or on the
//! application it belongs to.
//!
//! The SMS SANDBOX is deliberately not one of those refusals. The account's sandbox record
//! governs which destinations a message is CARRIED to, and this account is in the sandbox from
//! the moment it exists with no operation of this service that takes it out
//! ([`state::SmsSandboxAccountRecord`]) — so gating the publish on a verified destination
//! would leave EVERY SMS publish refused, whatever the caller does, which answers the whole
//! member with a refusal rather than serving it. Nor does an opt-out refuse one: a number that
//! has opted out is a destination the message is not delivered to, and SNS still accepts the
//! publish and answers its id, which is why `CheckIfPhoneNumberIsOptedOut` exists for a client
//! to ask about. Both records stay where they are read; what this module judges is the
//! destination the request named.

use super::{invalid_parameter, message_rules_refusal, PublishError, PublishErrorModeled};
#[allow(unused_imports)]
use crate::ops::types::*;
use crate::state;

/// The input member a publish to a device endpoint is addressed by.
const TARGET_ARN_MEMBER: &str = "TargetArn";

/// The sentence a `TargetArn` naming an ENDPOINT this account holds none of is refused with:
/// the member, and the reason that the reference it carried found no endpoint.
///
/// Fixed text, with nothing of the (caller-supplied) ARN echoed back — the member already
/// says which value the caller has to change. It is what a publish to an endpoint that was
/// never registered, or that has been deleted, names.
const NO_ENDPOINT_FOUND_REFUSAL: &str =
    "Invalid parameter: TargetArn Reason: No endpoint found for the target arn specified";

/// The sentence a `TargetArn` naming a resource of THIS service that no publish can be
/// addressed to is refused with: the member, and the reason naming the value that is no
/// destination.
///
/// `Publish` addresses one of two things by this member — a topic, or a device endpoint
/// ("a message to an Amazon SNS topic […] or a message to a mobile platform endpoint (when you
/// specify the TargetArn)", `Publish` doc) — so a value naming another of this service's own
/// resources (a subscription, a platform application) names nothing a message can be published
/// to. The sentence ECHOES that value, as the publish's other destination refusal does for the
/// number it would not take ([`state::destination_number::publish_destination_refusal`]): what
/// a caller has to change is the destination it addressed, and this member carries no
/// sensitive value.
fn unpublishable_target_refusal(target_arn: &str) -> String {
    format!("Invalid parameter: {TARGET_ARN_MEMBER} Reason: {target_arn} is not valid to publish to")
}

/// The refusal a `TargetArn` that is no endpoint reference earns for naming a resource of this
/// service that is no destination of a publish at all, or `None` when the value is one this
/// operation resolves another way.
///
/// Asked of every `TargetArn` this operation did not read as a device endpoint
/// ([`state::names_a_platform_endpoint`]) and BEFORE it is addressed as a topic, because only
/// a value whose resource could be a topic's name addresses one: a resource of this service
/// that is no topic name and no endpoint — a subscription's trailing id, a platform
/// application — names neither of the two things the member addresses.
///
/// A value naming ANOTHER service's resource, or one of another Region, is none of this
/// service's own resources at all and is answered by the rules every ARN-typed member of this
/// service shares.
pub(super) fn target_names_no_destination(target_arn: &str, region: &str) -> Option<String> {
    if !state::belongs_to_region(target_arn, region) {
        return None;
    }
    state::arn_resource(target_arn, state::authorization::ARN_NAMESPACE)
        .filter(|resource| !state::topic_name_is_valid(resource))
        .map(|_| unpublishable_target_refusal(target_arn))
}

/// The error an operation answers when this service's store cannot be reached at all.
fn store_unavailable() -> PublishError {
    PublishErrorModeled::InternalErrorException(InternalErrorException {
        message: Some("the SNS store is unavailable".to_string()),
    })
    .into()
}

/// Publish `input`'s message to the device endpoint `target_arn` names.
///
/// Reached for a `TargetArn` that IS an endpoint reference of this service
/// ([`state::names_a_platform_endpoint`]) — every other value is addressed as a topic by the
/// caller — so what is left to judge is the Region it names, the message's own rules
/// ([`message_rules_refusal`]) and then the records: an endpoint reference this account holds
/// no endpoint for is refused as the parameter that found no endpoint
/// ([`NO_ENDPOINT_FOUND_REFUSAL`]), which is what a publish to an endpoint that has been
/// deleted names, and an endpoint whose delivery is disabled — on the endpoint itself or on
/// the application it belongs to — takes no message either, under the modelled error SNS
/// declares for each of those two conditions.
pub(super) fn publish_to_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    input: &PublishInput,
    target_arn: &str,
    region: &str,
) -> Result<PublishOutput, PublishError> {
    if let Some(message) = state::foreign_region_refusal(TARGET_ARN_MEMBER, target_arn, region) {
        return Err(invalid_parameter(message));
    }
    if let Some(refusal) = message_rules_refusal(input) {
        return Err(refusal);
    }

    let Some(store) = state::service_state(engine) else {
        return Err(store_unavailable());
    };
    let mut store = store.lock();
    // What the records decide about this publish, read before the id is minted so the store
    // is borrowed for the read and the write in turn rather than at once.
    let (endpoint_enabled, application_enabled) = {
        let Some(endpoint) = store.platform_endpoints.get(target_arn) else {
            return Err(invalid_parameter(NO_ENDPOINT_FOUND_REFUSAL.to_string()));
        };
        // An endpoint nobody has disabled is ENABLED: "Amazon SNS will set this to false when
        // a notification service indicates to Amazon SNS that the endpoint is invalid"
        // (`GetEndpointAttributes` doc), which is the same reading every report of the
        // endpoint makes of the flag.
        let endpoint_enabled = endpoint
            .attributes
            .get(state::ENDPOINT_ENABLED_ATTRIBUTE)
            .is_none_or(|value| state::flag_attribute_enabled(value));
        let application_enabled = store
            .platform_applications
            .get(&endpoint.platform_application_arn)
            .is_none_or(|application| {
                application
                    .attributes
                    .get(state::PLATFORM_APPLICATION_ENABLED_ATTRIBUTE)
                    .is_none_or(|value| state::flag_attribute_enabled(value))
            });
        (endpoint_enabled, application_enabled)
    };
    if !application_enabled {
        return Err(PublishErrorModeled::PlatformApplicationDisabledException(
            PlatformApplicationDisabledException {
                message: Some(state::PLATFORM_APPLICATION_DISABLED_REFUSAL.to_string()),
            },
        )
        .into());
    }
    if !endpoint_enabled {
        return Err(PublishErrorModeled::EndpointDisabledException(
            EndpointDisabledException {
                message: Some(state::ENDPOINT_DISABLED_REFUSAL.to_string()),
            },
        )
        .into());
    }

    Ok(accepted(store.next_unique_id()))
}

/// Publish `input`'s message to the phone number `number` names.
///
/// The number is judged first, as the destination the publish was addressed by
/// ([`state::destination_number::publish_destination_refusal`]), then the message's own rules
/// ([`message_rules_refusal`]). A number no record of this account is needed to resolve — an
/// SMS destination is a number, not a resource — so an accepted publish is answered with the
/// message id the store minted for it and nothing else.
pub(super) fn publish_to_phone_number<Eng: Send + Sync + 'static>(
    engine: &Eng,
    input: &PublishInput,
    number: &str,
) -> Result<PublishOutput, PublishError> {
    if let Some(message) = state::destination_number::publish_destination_refusal(number) {
        return Err(invalid_parameter(message));
    }
    if let Some(refusal) = message_rules_refusal(input) {
        return Err(refusal);
    }
    let Some(store) = state::service_state(engine) else {
        return Err(store_unavailable());
    };
    let message_id = store.lock().next_unique_id();
    Ok(accepted(message_id))
}

/// The answer a publish to a direct destination is accepted with: the id of the message
/// ("When a messageId is returned, the message is saved", `Publish` doc), and no sequence
/// number — "this response element applies only to FIFO (first-in-first-out) topics"
/// (`PublishResponse$SequenceNumber` doc), and neither destination here is a topic at all.
fn accepted(message_id: String) -> PublishOutput {
    PublishOutput {
        message_id: Some(message_id),
        sequence_number: None,
    }
}
