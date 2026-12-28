// SPDX-License-Identifier: CC0-1.0

//! The idempotency token every call of this service that is idempotent on one takes it in, what a
//! request stating none of it costs, and what the value a request states decides.
//!
//! The member is [`CLIENT_TOKEN_MEMBER`] (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an
//! event bus, of an EventSource and of a subscriber — and of the rotation of a webhook
//! credential. The model marks it `@required` on none of them, so what a request stating the
//! member not at all earns is not the model's to say; recorded behaviour is, and it splits by the
//! resource the call creates:
//!
//! * a create of a resource ON an event bus — an EventSource or a subscriber — REQUIRES the member
//!   on the wire: a request stating none of it is refused the parameter
//!   ([`absent_idempotency_token_fault`], the service's `InvalidInputException`, `@httpError` 400),
//!   and because that reading is made of the request alone it is made before the bus the request
//!   names is resolved, so such a request on a bus that does not exist is refused for the member
//!   rather than for the bus;
//! * a create of the event bus ITSELF is served without one, and what the absence costs it is
//!   replay alone — a bus minted under no token carries none for a later retry to be matched
//!   against, so the repeat of a tokenless bus create is the name collision the model declares
//!   rather than the earlier bus handed back.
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
/// the model spells it — the one name a refusal about the member names.
/// Source: `smithy_query(query="operation", operation="CreateSubscriber")`.
pub const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// Why a create of a resource ON an event bus whose request states `client_token` cannot be
/// served, and `None` when it can: the member absent from the request is the parameter fault,
/// a member stating anything at all is not.
///
/// ONE construction of that refusal's text, so no two creates word it differently: the whole
/// sentence is fixed and its only variable part is the member's own name
/// ([`CLIENT_TOKEN_MEMBER`]), taken from the member the request left out rather than from
/// anything the request or the store holds.
///
/// Decided from the REQUEST alone, which is what lets each create ask it before it resolves the
/// bus the request names.
#[must_use]
pub fn absent_idempotency_token_fault(client_token: Option<&str>) -> Option<String> {
    client_token
        .is_none()
        .then(|| format!("{CLIENT_TOKEN_MEMBER} is required"))
}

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

    /// The parameter fault of a create on a bus is the member's ABSENCE and nothing else: the
    /// rows span the member absent and the member stated — with a token, with the shortest and
    /// the longest value it admits, and with values its own constraints exclude, which are the
    /// member's to refuse rather than this reading's.
    #[test]
    fn only_the_absent_member_is_the_parameter_fault() {
        assert_eq!(
            absent_idempotency_token_fault(None).as_deref(),
            Some("ClientToken is required"),
            "case \"the member absent\": expected the whole refusal sentence"
        );

        let longest = "t".repeat(64);
        for (case, stated) in [
            ("a token", "f81d4fae-7dec-11d0-a765-00a0c91e6bf6"),
            ("the shortest the member admits", "t"),
            ("the longest the member admits", longest.as_str()),
            ("a value the member's own constraints exclude", ""),
            ("whitespace the member's own pattern excludes", " "),
        ] {
            let fault = absent_idempotency_token_fault(Some(stated));
            assert!(
                fault.is_none(),
                "case {case:?}: a request stating the member is no parameter fault of the \
                 member's absence, got {fault:?}"
            );
        }
    }
}
