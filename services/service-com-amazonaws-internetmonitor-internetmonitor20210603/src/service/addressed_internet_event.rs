// SPDX-License-Identifier: CC0-1.0

//! The identifier `GetInternetEvent`'s URI addresses an internet event by: its place in the
//! path, how the model constrains it, and the sentence this service refuses an id no
//! internet event can carry with.
//!
//! The rule that applies it — and what it means for a request — lives in
//! [`super::addressed_resource`], which this module states one half of. An id the pattern
//! DOES admit is a well-formed address, so what follows is a lookup rather than a refusal:
//! an event the feed does not hold is reported as not found by the handler itself.

use ::aws_smithy_schema_server::constraints::{validate, ViolationKind};

use super::addressed_resource::{AddressedIdentifier, PathSegment};

/// The first two path segments of the modelled URI that addresses one internet event by id
/// (`/v20210603/InternetEvents/{EventId}`, from `GetInternetEvent`'s `http.uri`).
const INTERNET_EVENT_PATH: [PathSegment; 2] = [
    PathSegment::Literal("v20210603"),
    PathSegment::Literal("InternetEvents"),
];

/// The validation path of the `EventId` member, as the framework's constraint walk spells
/// one: the lowerCamel of the Smithy member name.
const EVENT_ID_PATH: &str = "eventId";

/// Whether `event_id` carries a character no internet event's id can.
///
/// Read off the model rather than restated here: `EventId` targets `InternetEventId`
/// (`@pattern ^[a-zA-Z0-9-]+$`, `@length 1..255`), whose generated member schema the
/// framework's own constraint walk is what checks. Only the PATTERN makes an id
/// unaddressable, for the reason [`super::addressed_monitor`] records.
fn unaddressable_internet_event_id(event_id: &str) -> bool {
    let addressed = crate::ops::types::GetInternetEventInput {
        event_id: event_id.to_string(),
    };
    validate(
        &addressed,
        crate::ops::types::GET_INTERNET_EVENT_INPUT_SCHEMA,
    )
    .iter()
    .any(|violation| {
        violation.path == EVENT_ID_PATH && matches!(violation.kind, ViolationKind::Pattern(_))
    })
}

/// The internet event's half of [`super::addressed_resource::RULES`].
pub const RULE: AddressedIdentifier = AddressedIdentifier {
    prefix: &INTERNET_EVENT_PATH,
    // The one URI that addresses an internet event ends at its id: no deeper path names an
    // operation of this model at all.
    addressed_deeper: false,
    member_path: EVENT_ID_PATH,
    unaddressable: unaddressable_internet_event_id,
    code: super::addressed_resource::VALIDATION_EXCEPTION,
    message: crate::state::INVALID_INTERNET_EVENT_ID_MESSAGE,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an event id is unaddressable exactly when it carries a character the model's
    /// internet-event-id pattern does not admit. The rows span that pattern's own character
    /// classes and a sample of what it excludes — including the underscore and the dot a
    /// MONITOR name admits and this narrower pattern does not; a length bound is
    /// deliberately NOT this refusal, so an id past the modelled maximum is addressable
    /// here.
    #[test]
    fn only_a_character_outside_the_pattern_makes_an_id_unaddressable() {
        for (case, event_id, unaddressable) in [
            ("lower-case letters", "event", false),
            ("digits", "20210603", false),
            ("every admitted class", "AWS-Event-9", false),
            ("one character", "x", false),
            ("a uuid", "624c0d3a-9e08-4f16-870c-299a7925f7de", false),
            ("at the modelled maximum length", &"e".repeat(255), false),
            (
                "one past the modelled maximum length",
                &"e".repeat(256),
                false,
            ),
            ("an underscore", "event_9", true),
            ("a dot", "event.9", true),
            ("a tilde", "event~9", true),
            ("a space", "event 9", true),
            ("a slash", "event/9", true),
            ("a colon", "event:9", true),
            ("a non-ASCII letter", "évent", true),
        ] {
            let refused = super::super::addressed_resource::unaddressable(&RULE, event_id);
            assert_eq!(
                refused, unaddressable,
                "case {case:?}: expected unaddressable={unaddressable}, got {refused}"
            );
        }
    }
}
