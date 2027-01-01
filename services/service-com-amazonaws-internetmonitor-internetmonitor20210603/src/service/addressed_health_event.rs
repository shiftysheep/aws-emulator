// SPDX-License-Identifier: CC0-1.0

//! The identifier `GetHealthEvent`'s URI addresses a health event by: its place in the path,
//! how the model constrains it, and the sentence this service refuses an id no health event
//! can carry with.
//!
//! The rule that applies it — and what it means for a request — lives in
//! [`super::addressed_resource`], which this module states one half of. A health event is
//! addressed THROUGH its monitor (`/v20210603/Monitors/{MonitorName}/HealthEvents/{EventId}`),
//! so the monitor's own name is measured first, by its own rule and under its own sentence.
//!
//! An id the pattern DOES admit is a well-formed address, so what follows is a lookup rather
//! than a refusal: an event the monitor has none of is reported by the handler itself
//! (`crate::state::invalid_resource_id_message`).

use ::aws_smithy_schema_server::constraints::{validate, ViolationKind};

use super::addressed_resource::{AddressedIdentifier, PathSegment};

/// The path segments that precede a health event's id: this service's version segment, its
/// monitor collection, the monitor this event is addressed through, and that monitor's
/// health-event collection (`/v20210603/Monitors/{MonitorName}/HealthEvents/{EventId}`, from
/// `GetHealthEvent`'s `http.uri`).
const HEALTH_EVENT_PATH: [PathSegment; 4] = [
    PathSegment::Literal("v20210603"),
    PathSegment::Literal("Monitors"),
    PathSegment::Through,
    PathSegment::Literal("HealthEvents"),
];

/// The validation path of the `EventId` member, as the framework's constraint walk spells
/// one: the lowerCamel of the Smithy member name.
const EVENT_ID_PATH: &str = "eventId";

/// Whether `event_id` carries a character no health event's id can.
///
/// Read off the model rather than restated here: `EventId` targets `HealthEventName`
/// (`@pattern ^[a-zA-Z0-9/_.-]+$`, `@length 1..255`), whose generated member schema the
/// framework's own constraint walk is what checks. Only the PATTERN makes an id
/// unaddressable, for the reason [`super::addressed_monitor`] records; every other member of
/// the shape the walk is run over is left at its default, since only the violations reported
/// at this member's own path are read.
fn unaddressable_health_event_id(event_id: &str) -> bool {
    let addressed = crate::ops::types::GetHealthEventInput {
        event_id: event_id.to_string(),
        ..Default::default()
    };
    validate(&addressed, crate::ops::types::GET_HEALTH_EVENT_INPUT_SCHEMA)
        .iter()
        .any(|violation| {
            violation.path == EVENT_ID_PATH && matches!(violation.kind, ViolationKind::Pattern(_))
        })
}

/// The health event's half of [`super::addressed_resource::RULES`].
pub const RULE: AddressedIdentifier = AddressedIdentifier {
    prefix: &HEALTH_EVENT_PATH,
    // The one URI that addresses a health event ends at its id.
    addressed_deeper: false,
    member_path: EVENT_ID_PATH,
    unaddressable: unaddressable_health_event_id,
    code: super::addressed_resource::VALIDATION_EXCEPTION,
    message: crate::state::INVALID_HEALTH_EVENT_ID_MESSAGE,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a health event's id is unaddressable exactly when it carries a character the
    /// model's `HealthEventName` pattern does not admit. The rows span that pattern's own
    /// character classes — including the SLASH it admits and the narrower internet-event
    /// pattern does not — and a sample of what it excludes; a length bound is deliberately
    /// NOT this refusal, so an id past the modelled maximum is addressable here.
    #[test]
    fn only_a_character_outside_the_pattern_makes_an_id_unaddressable() {
        for (case, event_id, unaddressable) in [
            ("lower-case letters", "event", false),
            ("digits", "20210603", false),
            ("every admitted class", "AWS/event_9.a-b", false),
            ("one character", "x", false),
            ("a slash, which this pattern admits", "AWS/event/1", false),
            ("at the modelled maximum length", &"e".repeat(255), false),
            (
                "one past the modelled maximum length",
                &"e".repeat(256),
                false,
            ),
            ("a tilde", "event~9", true),
            ("a space", "event 9", true),
            ("a colon", "event:9", true),
            ("a plus", "event+9", true),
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
