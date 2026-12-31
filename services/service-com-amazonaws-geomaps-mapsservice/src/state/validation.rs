// SPDX-License-Identifier: CC0-1.0

//! The refusal a handler of this service raises, as DATA.
//!
//! A handler that refuses a request reports the member it refused, the
//! `ValidationExceptionReason` it refused it for, and the sentence stating it —
//! never a rendered response. Each operation then lifts that onto its own
//! modeled `ValidationException`, filling the `Message`, `Reason` and
//! `FieldList` the model marks `@required`, so one refusal reads the same
//! whichever operation raised it.
//!
//! The SENTENCES themselves are not here: a refusal is worded in the one
//! grammar [`crate::service::validation`] owns, beside the boundary walk that
//! words a broken constraint trait in the same shape. This module is only the
//! shape a refusal travels in between the two.

/// A member of the request a handler-level check refused, and why.
///
/// `reason` is one of the model's `ValidationExceptionReason` values
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`), which the
/// handler puts straight on the modeled `ValidationException`.
#[derive(Debug, Clone)]
pub struct FieldFault {
    pub name: String,
    pub reason: &'static str,
    pub message: String,
}

impl FieldFault {
    pub fn new(name: &str, reason: &'static str, message: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            reason,
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fault carries the member, the reason and the sentence apart, so the
    /// operation that lifts it can put each on the member of the modeled
    /// exception that holds it.
    #[test]
    fn a_fault_keeps_the_member_the_reason_and_the_sentence_apart() {
        // Rows: the reasons this service's handlers raise, each with a member
        // and a sentence of a different shape.
        let rows = [
            ("Tileset", "FieldValidationFailed", "'Tileset' must be one of a."),
            ("Z", "CannotParse", "'Z' must be an integer."),
            ("BoundingBox", "Missing", "a framing parameter is required"),
        ];
        for (member, reason, message) in rows {
            let fault = FieldFault::new(member, reason, message);
            assert_eq!(
                (fault.name.as_str(), fault.reason, fault.message.as_str()),
                (member, reason, message),
                "case {member:?}: a fault must carry what it was built from"
            );
        }
    }
}
