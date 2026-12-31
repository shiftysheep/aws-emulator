// SPDX-License-Identifier: CC0-1.0

//! The identifier `GetInternetEvent`'s URI addresses an internet event by: its place in the
//! path, how the model constrains it, and the sentence this service refuses an id no
//! internet event can carry with.
//!
//! The rule that applies it — and what it means for a request — lives in
//! [`super::addressed_resource`], which this module states one half of. An id the pattern
//! DOES admit is a well-formed address, so what follows is a lookup rather than a refusal:
//! an event the feed does not hold is reported as not found by the handler itself.

use ::aws_smithy_schema_server::constraints::{validate, Violation};

use super::addressed_resource::AddressedIdentifier;

/// The first two path segments of the modelled URI that addresses one internet event by id
/// (`/v20210603/InternetEvents/{EventId}`, from `GetInternetEvent`'s `http.uri`).
const INTERNET_EVENT_PATH: [&str; 2] = ["v20210603", "InternetEvents"];

/// The validation path of the `EventId` member, as the framework's constraint walk spells
/// one: the lowerCamel of the Smithy member name.
const EVENT_ID_PATH: &str = "eventId";

/// Every constraint the model declares on an internet event's id that `event_id` fails.
///
/// Read off the model rather than restated here: `EventId` targets `InternetEventId`
/// (`@pattern ^[a-zA-Z0-9-]+$`, `@length 1..255`), whose generated member schema the
/// framework's own constraint walk is what checks.
fn internet_event_id_violations(event_id: &str) -> Vec<Violation> {
    let addressed = crate::ops::types::GetInternetEventInput {
        event_id: event_id.to_string(),
    };
    validate(
        &addressed,
        crate::ops::types::GET_INTERNET_EVENT_INPUT_SCHEMA,
    )
}

/// The internet event's half of [`super::addressed_resource::RULES`].
pub const RULE: AddressedIdentifier = AddressedIdentifier {
    prefix: &INTERNET_EVENT_PATH,
    member_path: EVENT_ID_PATH,
    violations: internet_event_id_violations,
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
        for (case, event_id, refused) in [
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
            let violations = super::super::addressed_resource::unaddressable(&RULE, event_id);
            assert_eq!(
                !violations.is_empty(),
                refused,
                "case {case:?}: expected unaddressable={refused}, got {violations:?}"
            );
        }
    }
}
