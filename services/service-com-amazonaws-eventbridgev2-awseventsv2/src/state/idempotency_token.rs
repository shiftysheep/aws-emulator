// SPDX-License-Identifier: CC0-1.0

//! The idempotency token every call of this service that is idempotent on one takes it in, what a
//! request stating none of it costs, and what the value a request states decides.
//!
//! The member is [`CLIENT_TOKEN_MEMBER`] (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an
//! event bus, of an EventSource and of a subscriber — and of the rotation of a webhook
//! credential. The model marks it `@required` on none of them, and recorded behaviour is the
//! same: a request stating none of the member is SERVED, whichever of those calls it is. A
//! create that states no token is idempotent on nothing, so a repeat of it mints a second
//! resource or collides on the name it already took, and a call that creates no resource — the
//! rotation of a webhook credential — is answered by the resource it names either way.
//!
//! What a STATED value then decides lives here too, so no two handlers can disagree about it:
//! [`idempotency_token_of`] is the token a served call is idempotent ON, which decides replay — a
//! retry carrying the token of an earlier call replays that call's resource, and one carrying it
//! with other parameters is the mismatch the model names.
//!
//! A value the member states is held to the member's own constraints: one outside its `@length` or
//! its `@pattern` — the empty string among them — is refused by those constraints at the
//! input-validation front door, in the constraint envelope every other bad value is stated in
//! (`crate::service::validation`), which is why a request reaching a handler with the member
//! stated states a value the member can carry.

/// The input member a call of this service that is idempotent on a token states it in, spelled as
/// the model spells it.
/// Source: `smithy_query(query="operation", operation="CreateSubscriber")`.
pub const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// The idempotency token `client_token` carries for the call to be idempotent ON —
/// the member stated, with a value the member can carry.
///
/// The ONE reading of that member for this service, so no two handlers can disagree about
/// which call is idempotent on a token. It decides REPLAY: a stored resource's own token
/// is what a later retry is matched against.
#[must_use]
pub fn idempotency_token_of(client_token: Option<&str>) -> Option<&str> {
    client_token.filter(|token| !token.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call states a token exactly when the member carries text: the rows span what the
    /// member can hold — a token, the shortest and longest the member admits, the member
    /// absent, the empty string, and whitespace that states no token either.
    #[test]
    fn only_a_member_carrying_text_states_a_token() {
        let longest = "t".repeat(64);
        for (case, stated) in [
            ("a token", Some("f81d4fae-7dec-11d0-a765-00a0c91e6bf6")),
            ("the shortest the member admits", Some("t")),
            ("the longest the member admits", Some(longest.as_str())),
        ] {
            assert_eq!(
                idempotency_token_of(stated),
                stated,
                "case {case:?}: expected the token the member carries"
            );
        }

        for (case, stated) in [
            ("the member absent", None),
            ("the empty string", Some("")),
            ("one space", Some(" ")),
            ("other whitespace", Some("\t\n")),
        ] {
            assert_eq!(
                idempotency_token_of(stated),
                None,
                "case {case:?}: expected no token"
            );
        }
    }

    /// The member's name is the one the model spells, which is what a call states it under.
    #[test]
    fn the_member_is_named_as_the_model_spells_it() {
        assert_eq!(
            CLIENT_TOKEN_MEMBER, "ClientToken",
            "the member is named as the model spells it"
        );
    }
}
