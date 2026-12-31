// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of the content codings a client says it ACCEPTS for the answer.
//!
//! The request-side counterpart of [`crate::transport_decoded_body`], which reads the coding a
//! request's body travelled under: this reads `Accept-Encoding`, the header a client states
//! which codings it will take the ANSWER under in, so a service that compresses a response
//! decides from the request rather than from a reading of its own.
//!
//! An `Accept-Encoding` value is a comma-separated list of codings, each optionally carrying a
//! weight (RFC 9110). Three things about reading it are easy to get wrong and are stated once
//! here:
//!
//! * a coding offered with `q=0` is one the client REFUSES, and nothing re-enables it;
//! * `*` is "any available content coding", standing for the codings the value does not name
//!   rather than for the ones it rejects, so a coding refused by name stays refused beside it;
//! * a coding token is compared case-insensitively, and `identity` names the bytes as they
//!   are, so it is never a coding to compress with.
//!
//! A request that states the header at all is answered under a coding it named; a request that
//! states none accepts the bytes as they are.

/// The token gzip (RFC 1952) travels under, and the deprecated alias HTTP's content-coding
/// registry lists beside it: a client naming either is naming gzip.
const GZIP: [&str; 2] = ["gzip", "x-gzip"];

/// RFC 9110's wildcard: "any available content coding", which a client with no preference of
/// its own sends to take whatever the sender has.
const ANY_CODING: &str = "*";

/// The parameter a client weights a coding with; the weight `0` REFUSES it.
const WEIGHT: &str = "q";

/// Whether an `Accept-Encoding` value asks for gzip (see the module docs).
///
/// `accepted` is the header's value, and `None` is a request that states no such header —
/// which accepts no coding beyond the bytes as they are.
#[must_use]
pub fn accepts_gzip(accepted: Option<&str>) -> bool {
    let Some(accepted) = accepted else {
        return false;
    };
    // The three readings are kept apart, because a refusal is not the absence of an offer: a
    // coding refused by name stays refused however the rest of the value reads.
    let (mut offered, mut refused, mut wildcard) = (false, false, false);
    for coding in accepted.split(',') {
        let (token, parameters) = coding.split_once(';').unwrap_or((coding, ""));
        let token = token.trim();
        let names_gzip = GZIP.iter().any(|named| token.eq_ignore_ascii_case(named));
        if !names_gzip && token != ANY_CODING {
            continue;
        }
        let weighted_zero = parameters.split(';').any(|parameter| {
            let (name, value) = parameter.split_once('=').unwrap_or((parameter, ""));
            name.trim().eq_ignore_ascii_case(WEIGHT) && value.trim().parse::<f32>() == Ok(0.0)
        });
        match (names_gzip, weighted_zero) {
            (true, true) => refused = true,
            (true, false) => offered = true,
            // The wildcard refused stands for the codings this value does not name, which
            // leaves gzip to the offers and refusals that DO name it.
            (false, true) => {}
            (false, false) => wildcard = true,
        }
    }
    !refused && (offered || wildcard)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: gzip is accepted exactly where the value asks for it, read as RFC 9110 reads it.
    /// The rows span the coding alone, beside another, in either order, weighted, upper-cased,
    /// the alias, the wildcard, a refusal, a refusal beside the wildcard, `identity`, a coding
    /// this reading knows nothing of, an empty value and no header at all.
    #[test]
    fn gzip_is_accepted_exactly_where_the_value_asks_for_it() {
        // (the Accept-Encoding value, whether gzip is accepted)
        let rows: [(Option<&str>, bool); 18] = [
            (Some("gzip"), true),
            (Some("gzip, deflate"), true),
            (Some("deflate, gzip"), true),
            (Some("  gzip  "), true),
            (Some("GZIP"), true),
            (Some("x-gzip"), true),
            (Some("gzip;q=1"), true),
            (Some("gzip;q=0.5"), true),
            (Some("*"), true),
            (Some("*;q=1"), true),
            (Some("deflate, *"), true),
            (Some("gzip;q=0"), false),
            (Some("gzip;q=0.0, deflate"), false),
            (Some("gzip;q=0, *"), false),
            (Some("*;q=0"), false),
            (Some("identity"), false),
            (Some("br, deflate"), false),
            (None, false),
        ];
        for (accepted, expected) in rows {
            let actual = accepts_gzip(accepted);
            assert_eq!(
                actual, expected,
                "case {accepted:?}: expected gzip accepted = {expected}, got {actual}"
            );
        }
        assert!(
            !accepts_gzip(Some("")),
            "case an empty value: expected gzip not accepted, got accepted"
        );
    }
}
