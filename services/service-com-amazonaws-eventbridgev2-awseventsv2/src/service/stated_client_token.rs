// SPDX-License-Identifier: CC0-1.0

//! Whether a request STATES the idempotency token, and what the absence of that member decides.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an event
//! bus, of an EventSource and of a subscriber — and of the rotation of a webhook credential
//! (`smithy_query(query="operation", operation="CreateEventBus")`). The model does not mark it
//! `@required`, and neither does the service: a request stating the member not at all is SERVED,
//! and the only thing its absence costs the caller is replay — a call carrying no token is
//! idempotent on nothing, so a retry of it is a fresh call.
//!
//! A value the member DOES state is held to the member's own constraints first: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in.
//! What a stated token then decides is REPLAY, which is `crate::state::idempotency_token_of`.

/// The member a call that is idempotent on a token takes it in, spelled as this service's model
/// declares it.
pub const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// Whether a request states NO idempotency token: the member absent.
///
/// The ONE reading of that question for this service. It decides nothing about whether the call is
/// SERVED — such a call is — only that it is idempotent on no token, so nothing replays it.
#[must_use]
pub fn states_no_idempotency_token(client_token: Option<&str>) -> bool {
    client_token.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the request stating the member not at all is the only one that states no token; a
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
}
