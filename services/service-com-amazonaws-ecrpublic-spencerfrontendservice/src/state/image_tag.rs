// SPDX-License-Identifier: CC0-1.0

//! The image TAG this registry admits, and how it states one it does not.
//!
//! `ImageTag` is modelled with a `@length(1..300)` and NO expression
//! (`smithy_query(query="shape", shape="ImageTag")`), while the service itself admits a tag
//! only from the character set an ECR image tag is composed of — upper- and lower-case
//! letters, digits, and the separators `-`, `_` and `.` — and states a tag built from any
//! other character by naming the expression the set is written as.
//!
//! So the grammar lives HERE rather than per operation: every call that is handed a tag holds
//! it to the one rule, and the rule is stated once however the tag arrived — as an entry of an
//! identifier list, as the identifier a single-image call names, or as the tag a push applies.
//! The rule is about the tag, not about the operation that carried it.
//!
//! What the grammar does NOT state is a tag the MODEL's own constraints already refuse for a
//! reason the expression says nothing about: a tag PAST `@length(1..300)` is one the expression
//! accepts, so the modelled clause — the modelled requirement, at the whole path the validating
//! walk built to the member — is the one such a tag is answered with. The FLOOR is shared: `+`
//! matches no empty value either, so an empty tag is refused by this grammar too, and WHICH of
//! the two states it follows the CARRIER the model declares for the value — the tags this
//! validation is handed as values (an entry of an identifier list, the tag a push applies) are
//! stated from here, at the tag parameter, while the tag nested in the single `imageId`
//! structure a request names one image by is taken apart by nothing ahead of the modelled walk
//! and keeps that walk's clause at its own member path (`crate::service`'s boundary seam draws
//! that line).
//!
//! WHAT each operation answers with is its own, because the model gives them different
//! channels for it:
//!
//! * an operation whose output carries no per-entry failure list (`DescribeImages`,
//!   `DescribeEntitledImages`, `PutImage`) can only refuse the request, so
//!   it answers the `InvalidParameterException` every operation of this model declares, with
//!   the clause this module words ([`tag_grammar_message`]);
//! * `BatchDeleteImage` reports one failure per entry it could not act on, and the model
//!   declares `InvalidImageTag` among the `ImageFailureCode` values for exactly this, so a
//!   tag outside the grammar is that entry's failure
//!   (`crate::state::IdentifierProblem::InvalidImageTag`) and the rest of the batch is still
//!   carried out — the same channel, and the same pass, as the sibling problem a request
//!   states about an identifier (`MissingDigestAndTag`).
//!
//! Either way the GRAMMAR is one predicate ([`admits`]) and the expression it is written as is
//! one constant, so no operation can admit a tag another refuses.

use crate::ops::types::ImageIdentifier;

/// The expression ECR Public states an image tag has to satisfy.
///
/// The character set an image tag is composed of, written as the expression a refusal
/// quotes. [`admits`] is the membership test of exactly this set, so the sentence and the
/// check are two spellings of one rule: a character class IS a set, and that predicate is
/// the set.
pub const IMAGE_TAG_EXPRESSION: &str = "[a-zA-Z0-9-_.]+";

/// The member an image tag is carried under, and so the member a refusal of a tag THIS
/// validation read names: `ImageIdentifier$imageTag` inside a list of identifiers and
/// `PutImageRequest$imageTag` on a push.
///
/// The parameter a caller fixes is the TAG, so this validation states this member however
/// deeply the request nested the value.
pub const IMAGE_TAG_PARAMETER: &str = "imageTag";

/// Whether `tag` is one [`IMAGE_TAG_EXPRESSION`] admits: one character or more, each of them
/// a letter, a digit or one of the three separators.
///
/// An EMPTY tag is admitted by neither the expression (whose `+` requires a character) nor the
/// model's `@length` floor; which of the two a refusal states is the carrier's business (see
/// this module's docs), so this predicate answers for the value alone.
#[must_use]
pub fn admits(tag: &str) -> bool {
    !tag.is_empty()
        && tag.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
}

/// The requirement ECR Public states for a tag outside that grammar: the expression a tag
/// has to satisfy, worded the way this service's own validation words one — `must …` with no
/// leading `Member`, since it is the service's check and not a modelled constraint.
#[must_use]
pub fn tag_grammar_requirement() -> String {
    format!("must satisfy regular expression '{IMAGE_TAG_EXPRESSION}'")
}

/// What this service tells a caller that named a tag outside that grammar: its
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the tag member and the expression the tag had to satisfy, with the tag itself never
/// quoted back — as every other clause this service renders.
///
/// THE ONE place this clause is written: every operation that holds a tag to the grammar
/// states it from here, so no two of them can word one rule two ways.
#[must_use]
pub fn tag_grammar_message() -> String {
    format!(
        "Invalid parameter at '{IMAGE_TAG_PARAMETER}' failed to satisfy constraint: '{}'",
        tag_grammar_requirement()
    )
}

/// Why this service will not accept `tag`, or `None` when the grammar admits it.
#[must_use]
pub fn tag_refusal(tag: &str) -> Option<String> {
    (!admits(tag)).then(tag_grammar_message)
}

/// Why this service will not accept the tag `id` carries, or `None` when it names no tag at
/// all (an identifier may name an image by digest alone) or names one the grammar admits.
#[must_use]
pub fn identifier_refusal(id: &ImageIdentifier) -> Option<String> {
    tag_refusal(id.image_tag.as_deref()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grammar admits exactly the set its expression names, and nothing else.
    ///
    /// The rows differ along the KIND of character a tag is built from rather than along one
    /// tag's spelling: each class boundary of `[a-zA-Z0-9-_.]` (the letters at both ends of
    /// each run, the digits, the three separators), and for the refused half one character
    /// outside each run — punctuation, whitespace, a path separator, a non-ASCII letter — plus
    /// the empty tag the expression's `+` cannot match.
    #[test]
    fn the_grammar_admits_the_character_set_its_expression_names() {
        let admitted = [
            ("the first and last lower-case letters", "az"),
            ("the first and last upper-case letters", "AZ"),
            ("the first and last digits", "09"),
            ("a hyphen separator", "v1-0"),
            ("an underscore separator", "v1_0"),
            ("a dot separator", "1.2.3"),
            ("every separator at once", "Release-2.0_rc1"),
            ("a tag of one character", "v"),
            ("a tag of separators alone", "-_."),
        ];
        for (case, tag) in admitted {
            assert!(
                admits(tag),
                "case {case:?}: expected the grammar to admit {tag:?}, it did not"
            );
            assert!(
                tag_refusal(tag).is_none(),
                "case {case:?}: expected no refusal for {tag:?}, got {:?}",
                tag_refusal(tag)
            );
        }

        let outside = [
            ("the empty tag", ""),
            ("a space", "two words"),
            ("a colon", "repo:tag"),
            ("a slash", "team/app"),
            ("a plus", "1.0+build"),
            ("an at sign", "sha256@digest"),
            ("a non-ASCII letter", "versión"),
            ("a tab", "v1\t"),
        ];
        for (case, tag) in outside {
            assert!(
                !admits(tag),
                "case {case:?}: expected the grammar to refuse {tag:?}, it admitted it"
            );
            let refusal = tag_refusal(tag);
            assert_eq!(
                refusal.as_deref(),
                Some(tag_grammar_message().as_str()),
                "case {case:?}: expected the grammar clause for {tag:?}, got {refusal:?}"
            );
        }
    }

    /// A tag the model's own `@length` admits is the grammar's to judge, and one outside that
    /// length is not: the rows are the two bounds the model declares for `ImageTag`
    /// (`smithy_query(query="shape", shape="ImageTag")`: `@length(1..300)`), one tag inside
    /// them of each verdict, and one past each bound.
    #[test]
    fn the_grammar_judges_the_tags_the_modelled_length_admits() {
        // (case, the tag, whether the modelled length admits it, whether the grammar does)
        let at_ceiling = "t".repeat(300);
        let past_ceiling = "t".repeat(301);
        let rows: [(&str, &str, bool, bool); 5] = [
            ("the empty tag, under the modelled floor", "", false, false),
            ("a tag of one character, at the floor", "v", true, true),
            ("a tag at the modelled ceiling", at_ceiling.as_str(), true, true),
            ("a tag past the modelled ceiling", past_ceiling.as_str(), false, true),
            ("a tag inside the length with a space", "two words", true, false),
        ];
        for (case, tag, inside_modelled_length, inside_grammar) in rows {
            let length = tag.chars().count();
            assert_eq!(
                (1..=300).contains(&length),
                inside_modelled_length,
                "case {case:?}: expected the modelled length to admit = \
                 {inside_modelled_length}, got a tag of {length} characters"
            );
            assert_eq!(
                admits(tag),
                inside_grammar,
                "case {case:?}: expected the grammar to admit = {inside_grammar}, got {:?}",
                admits(tag)
            );
        }
    }
}
