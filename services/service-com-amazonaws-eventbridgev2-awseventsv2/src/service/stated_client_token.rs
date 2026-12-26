// SPDX-License-Identifier: CC0-1.0

//! Whether a request STATES the idempotency token, and what a call that is idempotent on one
//! answers a request stating none with.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an event
//! bus, of an EventSource and of a subscriber — and of the rotation of a webhook credential
//! (`smithy_query(query="operation", operation="CreateEventBus")`). The model does not mark it
//! `@required`, so the MODEL refuses nothing for its absence and the input-validation front door,
//! which states the model's rules and no others, delegates such a request to the handler that
//! takes it ([`super::validation`]). The requirement is this SERVICE's own, as the recorded wire
//! of such a call shows: a call that is idempotent on a token is refused when the request states
//! none at all, with the modelled `InvalidInputException` on its `@httpError(400)` and the member
//! named.
//!
//! It is decided from the REQUEST alone, so every handler that takes the member asks it before it
//! reads the store and before it resolves any resource the request names: a request that states no
//! token is refused for the token, not for the bus or the EventSource it happens to name, and a
//! refused call writes nothing.
//!
//! A value the member DOES state is held to the member's own constraints first: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! that front door, in the constraint envelope every other bad value is stated in, so the
//! requirement here is what answers a request stating the member not at all and nothing else. What
//! a stated token then decides is REPLAY, which is `crate::state::idempotency_token_of`.

use crate::service::types_local::InvalidInputException;

/// The member a call that is idempotent on a token takes it in, spelled as this service's model
/// declares it.
pub const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// Whether a request states NO idempotency token: the member absent, which is the request this
/// service refuses.
///
/// The ONE reading of that question for this service, so no two handlers can disagree about which
/// request is refused for it.
#[must_use]
pub fn states_no_idempotency_token(client_token: Option<&str>) -> bool {
    client_token.is_none()
}

/// The `InvalidInputException` a call that is idempotent on a token answers a request stating none
/// with, on that shape's own `@httpError(400)`.
///
/// FIXED text of that error class: its one variable part is the input member the request left out,
/// which comes from the model rather than from the request, so every such refusal of every one of
/// those calls carries the same sentence.
#[must_use]
pub fn idempotency_token_required() -> InvalidInputException {
    InvalidInputException {
        message: Some(format!("{CLIENT_TOKEN_MEMBER} is required")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the request this service refuses for the member is the one stating it NOT AT ALL; a
    /// request stating any value states the member, and what that value may be is the member's own
    /// constraints' business.
    #[test]
    fn only_the_absent_member_states_no_token() {
        let longest = "t".repeat(64);
        for (case, stated, states_none) in [
            ("the member absent", None, true),
            (
                "a token",
                Some("f81d4fae-7dec-11d0-a765-00a0c91e6bf6"),
                false,
            ),
            ("the shortest the member admits", Some("t"), false),
            (
                "the longest the member admits",
                Some(longest.as_str()),
                false,
            ),
            ("the empty string", Some(""), false),
            ("one space", Some(" "), false),
        ] {
            let actual = states_no_idempotency_token(stated);
            assert_eq!(
                actual, states_none,
                "case {case:?}: expected a request stating no token: {states_none}, got {actual}"
            );
        }
    }

    /// RULE: the refusal names the member the model declares and interpolates nothing else.
    #[test]
    fn the_refusal_names_the_member_the_model_declares() {
        let case = "the refusal of a request stating no token";
        let message = idempotency_token_required().message;
        assert_eq!(
            message.as_deref(),
            Some("ClientToken is required"),
            "case {case:?}: expected the fixed text naming the member, got {message:?}"
        );
    }
}
