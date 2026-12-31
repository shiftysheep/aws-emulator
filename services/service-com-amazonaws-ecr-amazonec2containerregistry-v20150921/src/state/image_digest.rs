// SPDX-License-Identifier: CC0-1.0

//! The image DIGEST this registry admits, and the expression it STATES for one it does not.
//!
//! # The rule this module implements
//!
//! An `imageIds` entry names an image by content, and the model constrains neither
//! `ImageDigest` nor the `BatchedOperationLayerDigest` a batch carries
//! (`smithy_query(query="shape", shape="ImageDigest")`) — so the grammar is the service's own,
//! and the service states it: a digest outside it is reported as `InvalidImageDigest`
//! ([`super::ImageLookupFailure::InvalidImageDigest`]) and the reason QUOTES the expression the
//! digest had to satisfy ([`IMAGE_DIGEST_EXPRESSION`]) — an algorithm token, a colon, and the
//! hex of the digest, each half bounded in length.
//!
//! The expression and the predicate are therefore one rule: [`admits`] is the membership test of
//! the very expression [`INVALID_IMAGE_DIGEST_REASON`] names, so the sentence a client reads and
//! the check it reports on cannot drift apart (the test below pins them together). The grammar
//! lives HERE rather than per operation, so every call handed a digest holds it to the one rule,
//! however the digest arrived.
//!
//! A LAYER digest is a different member with a pattern of its own in the model
//! (`LayerDigest`, `^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$`, read by [`super::is_layer_digest`]), and
//! is left to it: what this module bounds is the image digest an identifier carries.

/// The most characters the algorithm token of an image digest may carry, as the expression
/// this registry states for one bounds it ([`IMAGE_DIGEST_EXPRESSION`]).
const MAX_ALGORITHM_CHARACTERS: usize = 20;

/// The most hex characters the encoded digest may carry, from the same expression: a SHA-512
/// digest is 128 of them, which is the longest any algorithm in use produces.
const MAX_ENCODED_CHARACTERS: usize = 128;

/// The expression an image digest has to satisfy, as this registry states it to a caller that
/// submitted one outside it.
///
/// Each half is bounded: the algorithm token runs to [`MAX_ALGORITHM_CHARACTERS`] and the hex
/// to [`MAX_ENCODED_CHARACTERS`], which is what [`admits`] tests membership of.
pub const IMAGE_DIGEST_EXPRESSION: &str = "[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}";

/// What a batch operation reports beside the `InvalidImageDigest` failure code for an entry
/// whose digest is outside that grammar: one fixed sentence quoting the expression the digest
/// had to satisfy and nothing from the request — the entry that failed is carried in
/// `ImageFailure$imageId`, so a client matches the reason with a constant string.
pub const INVALID_IMAGE_DIGEST_REASON: &str = "Invalid request parameters: image digest should \
                                               satisfy the regex \
                                               '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}'";

/// Whether `digest` is one [`IMAGE_DIGEST_EXPRESSION`] admits: an algorithm token of its
/// alphabet and length, a colon, and hex of its length.
///
/// An EMPTY digest is admitted by neither half — the expression requires at least one character
/// on each side of the colon — so a caller that supplies one names no image at all.
#[must_use]
pub fn admits(digest: &str) -> bool {
    let Some((algorithm, encoded)) = digest.split_once(':') else {
        return false;
    };
    (1..=MAX_ALGORITHM_CHARACTERS).contains(&algorithm.chars().count())
        && algorithm
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '+' | '.'))
        && (1..=MAX_ENCODED_CHARACTERS).contains(&encoded.chars().count())
        && encoded.chars().all(|character| character.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a refused digest is reported with quotes the very expression the predicate
    /// is the membership test of, and that expression states the two bounds the predicate
    /// enforces — so the text, the expression and the check are one rule.
    #[test]
    fn the_stated_expression_is_the_one_the_predicate_tests() {
        assert!(
            INVALID_IMAGE_DIGEST_REASON.contains(IMAGE_DIGEST_EXPRESSION),
            "expected the reason to quote {IMAGE_DIGEST_EXPRESSION:?}, got \
             {INVALID_IMAGE_DIGEST_REASON:?}"
        );
        let from_the_bounds = format!(
            "[a-zA-Z0-9-_+.]{{1,{MAX_ALGORITHM_CHARACTERS}}}:[a-fA-F0-9]{{1,{MAX_ENCODED_CHARACTERS}}}"
        );
        assert_eq!(
            IMAGE_DIGEST_EXPRESSION, from_the_bounds,
            "expected the stated expression to name the bounds the predicate enforces, got \
             {IMAGE_DIGEST_EXPRESSION:?}"
        );
    }

    /// The grammar admits exactly the form its expression names.
    ///
    /// The rows differ along the KIND of value a digest can be rather than along one digest's
    /// spelling: each half at its bounds (one character, the full length the expression admits,
    /// one character past it), both cases of hex, every character the algorithm token admits,
    /// and values missing a half or carrying something that is not hex at all.
    #[test]
    fn the_grammar_admits_the_digest_form_its_expression_names() {
        let sha256_hex = "4e22".repeat(16);
        let longest_hex = "a".repeat(MAX_ENCODED_CHARACTERS);
        let over_long_hex = "a".repeat(MAX_ENCODED_CHARACTERS + 1);
        let longest_algorithm = "a".repeat(MAX_ALGORITHM_CHARACTERS);
        let over_long_algorithm = "a".repeat(MAX_ALGORITHM_CHARACTERS + 1);

        let rows: Vec<(&str, String, bool)> = vec![
            ("a full sha256 digest", format!("sha256:{sha256_hex}"), true),
            (
                "upper-case hex digits",
                format!("sha256:{}", sha256_hex.to_ascii_uppercase()),
                true,
            ),
            ("a one-character algorithm and digest", "a:0".to_string(), true),
            (
                "every character the algorithm token admits",
                "sha-256_v+1.0:abcdef".to_string(),
                true,
            ),
            (
                "the longest hex the expression admits",
                format!("sha512:{longest_hex}"),
                true,
            ),
            (
                "one hex character past the bound",
                format!("sha512:{over_long_hex}"),
                false,
            ),
            (
                "the longest algorithm token the expression admits",
                format!("{longest_algorithm}:abcdef"),
                true,
            ),
            (
                "one algorithm character past the bound",
                format!("{over_long_algorithm}:abcdef"),
                false,
            ),
            ("the empty digest", String::new(), false),
            ("no colon at all", "sha256".to_string(), false),
            ("no algorithm", ":abcdef".to_string(), false),
            ("no hex", "sha256:".to_string(), false),
            ("hex that is not hex", "sha256:zz-not-a-hex".to_string(), false),
            ("a slash in the algorithm", "sha/256:abcdef".to_string(), false),
        ];

        for (case, digest, admitted) in rows {
            assert_eq!(
                admits(&digest),
                admitted,
                "case {case:?}: expected admits({digest:?}) = {admitted}, got {}",
                admits(&digest)
            );
        }
    }
}
