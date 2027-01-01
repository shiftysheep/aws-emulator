// SPDX-License-Identifier: CC0-1.0

//! The tag keys a caller may not set, and how setting one is refused.
//!
//! The reserved namespace is MODELLED: `TagKey` declares
//! `@pattern("^(?!aws:).{1,128}$")`
//! (`smithy_query(query="shape",shape="TagKey,TagMap")`), whose leading negative lookahead
//! says a key may not begin with `aws:` — the prefix AWS keeps for its own managed tags.
//! That lookahead is not a construct the boundary validator's regular-expression engine
//! implements, so the check cannot run there and belongs to the service, which is also
//! where AWS states it: the refusal is not the generic clause naming the member and the
//! expression but one fixed sentence about tag keys ([`RESERVED_TAG_KEY_MESSAGE`]), carried
//! in the resource-tagging layer's own bad-request class at its own status
//! ([`reserved_tag_key_refusal`]) rather than in the serving model's `ValidationException`,
//! and NOTHING is written — not the offending tag and not the rest of the request. AWS
//! matches the prefix without regard to letter case, which is wider than the modelled
//! expression and is what its own sentence says.
//!
//! The rest of that expression — the key's 1..128 characters — is the other half of the
//! same judgement, stated by [`super::added_tags`], which is also where both halves are
//! asked of a request's tag map.
//!
//! The rule is about SETTING a key, so it belongs to the operations whose input carries a
//! tag MAP — the create that persists one and the tag write that merges one. The removal
//! path takes keys rather than a map and can only remove what was set, which this rule is
//! what keeps free of the reserved namespace.

/// The prefix AWS reserves for its own managed tags, matched without regard to letter case
/// — the alternative the modelled `TagKey` pattern's negative lookahead excludes.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The whole sentence that refusal states: fixed text, with no part of the request in it —
/// not the offending key and not how many keys the request carried.
pub const RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// The refusal a request that sets a reserved key is answered with: the resource-tagging
/// layer's own bad-request class at its own status, carrying the one fixed sentence.
///
/// That layer — the one AWS answers `/tags/{arn}` from, and the one whose tag-key rule this
/// is — words a refusal it decides from the request itself in its own class rather than in
/// the serving model's ([`::service_common::tagging_refusal`]), which is why the code is not
/// the modelled `ValidationException` even though the status is the same 400. This service
/// already answers that layer's not-found class from the same place
/// ([`crate::state::tagged_resource_not_found`]), so every refusal of that layer comes from
/// the one home for them and none can drift apart.
pub fn reserved_tag_key_refusal<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::state::tagged_request_refused(RESERVED_TAG_KEY_MESSAGE)
}

/// Whether `key` is in the reserved namespace: it begins with [`RESERVED_TAG_KEY_PREFIX`] in
/// any letter case.
///
/// Read through `get`, which answers `None` both for a key shorter than the prefix and for
/// one whose first bytes are part of a character the prefix would split, so a key carrying
/// text outside ASCII is judged rather than slicing a boundary.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// Whether any of `keys` is reserved — what a handler asks before it writes a tag map.
pub fn sets_a_reserved_tag_key<'a, I: IntoIterator<Item = &'a str>>(keys: I) -> bool {
    keys.into_iter().any(is_reserved_tag_key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key is reserved exactly when it begins with the reserved prefix, whatever
    /// the case of those characters; a key that merely contains or resembles it is not.
    #[test]
    fn the_reserved_namespace_is_the_prefix_in_any_case() {
        for (case, key, expected) in [
            ("the prefix in lower case", "aws:cloudformation:stack-name", true),
            ("the prefix in upper case", "AWS:something", true),
            ("the prefix in mixed case", "AwS:Service", true),
            ("the prefix alone", "aws:", true),
            ("a key whose name merely starts with aws", "awsome", false),
            ("a key carrying the prefix later on", "team:aws:owner", false),
            ("a key that is a prefix of the prefix", "aws", false),
            ("an ordinary key", "Environment", false),
            ("an empty key", "", false),
            // A key whose first bytes are part of one character the prefix's width would
            // split: judged, not sliced.
            ("a key opening outside ASCII", "\u{20ac}nvironment", false),
            ("a key of one character outside ASCII", "\u{1f600}", false),
        ] {
            let reserved = is_reserved_tag_key(key);
            assert_eq!(
                reserved, expected,
                "case {case:?}: expected {key:?} reserved={expected}, got {reserved}"
            );
        }
    }

    /// RULE: a request is refused when ANY key it sets is reserved, wherever that key sits
    /// among the others.
    #[test]
    fn one_reserved_key_among_many_is_enough() {
        for (case, keys, expected) in [
            ("no keys at all", vec![], false),
            ("only ordinary keys", vec!["Environment", "Owner"], false),
            ("a reserved key first", vec!["aws:billing", "Owner"], true),
            ("a reserved key last", vec!["Owner", "AWS:billing"], true),
        ] {
            let refused = sets_a_reserved_tag_key(keys.iter().copied());
            assert_eq!(
                refused, expected,
                "case {case:?}: expected {keys:?} refused={expected}, got {refused}"
            );
        }
    }
}
