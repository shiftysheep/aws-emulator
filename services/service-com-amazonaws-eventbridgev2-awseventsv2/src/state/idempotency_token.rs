// SPDX-License-Identifier: CC0-1.0

//! The idempotency token every call of this service that is idempotent on one takes it in, and
//! what a request stating that member not at all is answered with.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an
//! event bus, of an EventSource and of a subscriber — and of the rotation of a webhook
//! credential. The model does NOT mark it `@required` and documents the trait on it as a
//! CLIENT-side default ("The SDK generates one automatically when the field is omitted"), and
//! the SERVICE does not require it either: a request stating the member not at all is SERVED,
//! as the recorded wire of such a create shows — the call is simply idempotent on no token, so
//! a later retry of it mints a resource of its own rather than replaying this one.
//!
//! One reading of the member lives here, so no two handlers can disagree about it:
//! [`idempotency_token_of`] — the token a served call is idempotent ON, which decides replay:
//! a retry carrying the token of an earlier call replays that call's resource, and one
//! carrying it with other parameters is the mismatch the model names.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints
//! at the input-validation front door, in the constraint envelope every other bad value is
//! stated in (`crate::service::validation`).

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
}
