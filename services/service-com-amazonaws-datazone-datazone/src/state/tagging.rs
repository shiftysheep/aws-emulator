// SPDX-License-Identifier: CC0-1.0

//! What the RESOURCE TAGGING plane of this service states about a request it refuses.
//!
//! `TagResource`, `UntagResource` and `ListTagsForResource` address a resource by its ARN
//! rather than by a path inside a domain (`smithy_query(query="operation",
//! operation="TagResource,UntagResource,ListTagsForResource")`: each binds `resourceArn` as
//! its only `@httpLabel`, on `/tags/{resourceArn}`), and they are answered by one tagging
//! layer that knows the resource only by that ARN. So the sentences that layer states carry
//! nothing taken from the request: whichever resource was addressed and whichever key was
//! supplied, a caller is told WHICH RULE it broke and no more. Both sentences below are
//! therefore FIXED text, stated once here and shared by every operation of the plane, so the
//! three cannot drift apart.
//!
//! The per-resource tag BOUND and the ARN syntax the plane admits are the store's own facts
//! and stay in [`super`] ([`super::MAX_TAGS_PER_RESOURCE`], [`super::is_service_arn`]), and
//! WHICH error class each of these refusals is answered under is
//! [`crate::service::error_type_locator`]'s: the tagging layer's own, not a shape this model
//! declares.

/// What the plane states when `resourceArn` names no resource it can resolve.
///
/// It travels under the tagging LAYER's own not-found class rather than the
/// `ResourceNotFoundException` the three operations model, because that layer — not this
/// service — answers it (see [`crate::service::error_type_locator`]); the sentence is that
/// layer's own, so it is named here rather than written out, and every service the layer
/// fronts states the one text.
///
/// The ARN is NOT echoed: the caller addressed the resource by that ARN, so repeating it
/// says nothing the request did not already carry, and a client matching the sentence sees
/// one text for every unresolved resource.
pub const UNKNOWN_TAGGED_RESOURCE_MESSAGE: &str =
    ::service_common::tagging_refusal::TAG_NOT_FOUND_MESSAGE;

/// The tag-key prefix AWS reserves for SYSTEM tags on every service: a caller cannot set,
/// change or remove a key beginning with it, in any letter case.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// What the plane states when a `TagResource` request supplies a key carrying that prefix.
///
/// Answered under the tagging layer's own bad-request class, as every refusal that layer
/// decides from the request is (see [`crate::service::error_type_locator`]).
///
/// The offending key is NOT echoed: the sentence names the rule — the reserved prefix and
/// that it is matched without regard to letter case — which is the whole of what the caller
/// has to change.
pub const RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// Whether `key` carries the reserved prefix, in any letter case.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.to_ascii_lowercase()
        .starts_with(RESERVED_TAG_KEY_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The prefix rule is on the START of the key and ignores letter case; a key that
    /// merely carries the prefix text elsewhere is admissible.
    #[test]
    fn a_reserved_key_is_the_prefix_in_any_case_at_the_start() {
        for (case, key, reserved) in [
            ("the prefix alone", "aws:", true),
            ("lower case", "aws:createdBy", true),
            ("upper case", "AWS:cloudformation", true),
            ("mixed case", "Aws:Region", true),
            ("the prefix inside the key", "team:aws:zone", false),
            ("the prefix without its colon", "awsome", false),
            ("an ordinary key", "team", false),
            ("the empty key", "", false),
        ] {
            assert_eq!(
                is_reserved_tag_key(key),
                reserved,
                "case {case:?}: expected is_reserved_tag_key({key:?}) to be {reserved}"
            );
        }
    }
}
