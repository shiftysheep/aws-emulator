// SPDX-License-Identifier: CC0-1.0

//! What a paginated read of this service answers a `NextToken` it cannot read with.
//!
//! A continuation token is OPAQUE: the position it names travels INSIDE it, wrapped in a
//! payload this service wrote ([`super::listing::encode_cursor`]), so a value the service
//! did not write is not a resumption point at all but a payload the token decoder cannot
//! read. That failure is the DECODER's and not the operation's — every list operation of
//! this service models exactly one client error and this is not it — so it is answered with
//! the code that layer's exception travels under, `ValidationException` (HTTP 400), and
//! with the decoder's own diagnosis of the payload.
//!
//! The diagnosis names two things and nothing else: the OPERATION the token was presented
//! to, so a caller paging several collections can tell which call's token was refused, and
//! the WRAPPING SCHEMA the presented payload states — the one field the decoder got far
//! enough to read before it gave up. A token is base64 text, so that field is the leading
//! 16 bits of the payload its first group of characters spells, read as a big-endian signed
//! value; it is therefore a function of the token presented and of nothing else, and no part
//! of the token's own text is echoed back.
//!
//! The payload is read with the base64url codec this tree already decodes opaque token
//! payloads with (`service_common::jwt::decode_base64url`), so no second codec is
//! introduced: every character the modelled `NextToken` pattern admits (`[a-zA-Z0-9=_-]`)
//! is one that codec reads, a token shorter than one group is read as if padded with zero
//! sextets, and a leading group that spells no payload at all carries no schema to read,
//! which is the zero this answers.

/// The number of characters one base64 group spells three octets in (RFC 4648 §4).
const BASE64_GROUP: usize = 4;

/// The base64 character for six zero bits, which a token shorter than one group is read as
/// if padded with.
const ZERO_SEXTET: char = 'A';

/// The refusal a `NextToken` this service's page-token decoder cannot read earns, carrying
/// the text the asking operation reports it with.
///
/// It is a REFUSAL of the request rather than one of this model's own failures, so the
/// operations hand it to their error channel through [`UnreadablePageToken::into_refusal`]
/// rather than wrapping it in a modelled error.
#[derive(Debug, Clone)]
pub struct UnreadablePageToken {
    /// The whole message, as [`unreadable_token_message`] states it.
    message: String,
}

impl UnreadablePageToken {
    /// The refusal `token`, presented to `operation`, earns.
    pub fn presented_to(operation: &str, token: &str) -> Self {
        Self {
            message: unreadable_token_message(operation, token),
        }
    }

    /// The text this refusal states.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// This refusal as the asking operation's error channel carries it: the request is
    /// refused as invalid, which renders HTTP 400 under the code the decoder's own
    /// exception travels with, whatever client error the operation itself models.
    pub fn into_refusal<E>(self) -> crate::scaffolded::Scaffolded<E> {
        crate::scaffolded::Scaffolded::validation(self.message)
    }
}

/// The message a paginated read refuses a `NextToken` it cannot read with: the fixed
/// sentence around the operation the token was presented to and the wrapping schema that
/// token's own payload states ([`payload_wrapping_schema`]).
///
/// One wording for every paginated list of this service, so a client matching on the text
/// of this error class never meets two sentences for it.
pub fn unreadable_token_message(operation: &str, token: &str) -> String {
    format!(
        "Pagination token exception in operation '{operation}': invalid payload wrapping \
         schema {}",
        payload_wrapping_schema(token)
    )
}

/// The wrapping schema a pagination token's payload states: the first 16 bits of that
/// payload, read as a big-endian SIGNED integer.
///
/// Only the token's first group of [`BASE64_GROUP`] characters carries those bits. A group
/// short of that width is completed with [`ZERO_SEXTET`], so the missing bits are unset
/// rather than borrowed from anywhere, and a group that spells no payload the codec can read
/// — one whose characters are outside the alphabet, or whose padding does not close a whole
/// octet — states no schema at all, which is zero.
fn payload_wrapping_schema(token: &str) -> i16 {
    let mut leading: String = token.chars().take(BASE64_GROUP).collect();
    while leading.chars().count() < BASE64_GROUP {
        leading.push(ZERO_SEXTET);
    }
    let octets = ::service_common::jwt::decode_base64url(&leading).unwrap_or_default();
    i16::from_be_bytes([
        octets.first().copied().unwrap_or_default(),
        octets.get(1).copied().unwrap_or_default(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the diagnosis states the leading 16 bits of the payload the token's first
    /// base64 group spells, as a signed value — whatever those bits are.
    ///
    /// The rows differ along what the rule generalises over: how the leading group decodes
    /// (a positive value, zero, a negative one), how long the token is (shorter than one
    /// group, exactly one, longer), and which characters of the modelled set it uses —
    /// letters, digits, the base64url substitutes `-` and `_`, and the `=` the member also
    /// admits.
    #[test]
    fn the_diagnosis_states_the_payloads_leading_wrapping_schema() {
        // (the token, the schema its payload states): each value is the first sixteen bits
        // of the octets the token's leading group spells.
        for (token, schema) in [
            ("c2Vx", 29541),
            ("c2VxdWVuY2U", 29541),
            ("AAAA", 0),
            ("A", 0),
            ("zzzz", -12484),
            ("____", -1),
            ("0", -12288),
            ("ab8=", 27071),
            ("ab==", 0),
            ("=bad", 0),
        ] {
            let stated = payload_wrapping_schema(token);
            assert_eq!(
                stated, schema,
                "case {token:?}: expected the payload's wrapping schema {schema}, got {stated}"
            );
        }
    }

    /// RULE: the sentence names the operation the token was presented to and ends with the
    /// diagnosis, and echoes nothing of the token's own text.
    #[test]
    fn the_sentence_names_the_operation_and_the_diagnosis() {
        for operation in [
            "ListTaskExecutions",
            "ListTasks",
            "ListLocations",
            "ListTagsForResource",
        ] {
            let stated = unreadable_token_message(operation, "c2Vx");
            assert_eq!(
                stated,
                format!(
                    "Pagination token exception in operation '{operation}': invalid payload \
                     wrapping schema 29541"
                ),
                "case {operation:?}: got {stated:?}"
            );
            assert!(
                !stated.contains("c2Vx"),
                "case {operation:?}: the token's own text must not be echoed, got {stated:?}"
            );
        }
    }
}
