// SPDX-License-Identifier: CC0-1.0

//! The TAGS a resource of this service carries, and the one place the tagging operations
//! reach them.
//!
//! The tagging operations address a resource by its ARN, and the model says which resource
//! that ARN names: each of them carries `@references` binding `resourceArn` to the `Proxy`
//! resource's own `proxyIdentifier`
//! (`smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource")`),
//! so a taggable resource of this service IS a proxy, and its tags live on the proxy record
//! ([`super::Proxy::tags`]) rather than in a map beside it. So tags written by a create go
//! on with tags written later, a read reports exactly what was written, and a deleted proxy
//! takes its tags with it ([`ComAmazonawsElbproxyElbproxyState::delete_proxy`]).

use std::collections::BTreeMap;

use super::ComAmazonawsElbproxyElbproxyState;

/// The most tags one resource of this service holds.
///
/// `TagMap` is bounded at 200 entries (`smithy_query(query="shape",shape="TagMap")`) and is
/// the shape a resource's WHOLE tag set is reported in (`ListTagsForResourceResponse$tags`),
/// so a resource cannot hold more tags than a read of it can carry. The bound also bounds
/// the store: each entry is a key of up to 128 and a value of up to 256 characters, held for
/// as long as the resource lives. Past it a write is refused with the modelled
/// `ServiceQuotaExceededException` rather than stored.
pub const MAX_TAGS_PER_RESOURCE: usize = 200;

/// The message a tag write that would take a resource past [`MAX_TAGS_PER_RESOURCE`] is
/// refused with, naming the ceiling it would have to fit — the form this service words its
/// other quota refusals in ([`super::certificates_per_proxy_message`]).
pub fn tags_per_resource_message(limit: usize) -> String {
    format!("You have reached the maximum number of tags ({limit}) that can be added to a resource.")
}

/// The tag-key namespace AWS keeps for its own metadata: a caller can neither write nor
/// remove a tag whose key begins with it, because the keys in it are AWS's rather than the
/// account's.
pub const RESERVED_TAG_PREFIX: &str = "aws:";

/// Whether `key` lies in [`RESERVED_TAG_PREFIX`]'s namespace.
///
/// Compared case-INSENSITIVELY: what AWS keeps is the namespace, not one spelling of it, so
/// a key differing only in the case of the prefix names the same reserved space.
pub fn is_reserved_tag_key(key: &str) -> bool {
    // `RESERVED_TAG_PREFIX` is spelled in lowercase, so lowercasing the key is what makes
    // the comparison case-insensitive.
    key.to_lowercase().starts_with(RESERVED_TAG_PREFIX)
}

/// The message a tagging call carrying a key in [`RESERVED_TAG_PREFIX`]'s namespace is
/// refused with, naming the operation the request invoked, lower-cased — the one variable
/// part of the sentence.
pub fn reserved_tag_key_message(operation: &str) -> String {
    format!(
        "An error occurred when calling the {} operation: Tag keys beginning with \
         {RESERVED_TAG_PREFIX} are reserved for AWS use.",
        operation.to_lowercase()
    )
}

/// The refusal a call that would write or remove a tag key AWS reserves is answered with,
/// or `None` when every key `keys` yields is the account's to hold.
///
/// The whole request is refused rather than the reserved key dropped from it, so a call
/// carrying one leaves the resource's tag set exactly as it was — the same all-or-nothing
/// the per-resource ceiling already has ([`tag_count_after_write`]). One helper for every
/// tagging operation, because this is a rule about what a tag KEY is rather than about one
/// operation: a reserved key can no more be removed by a caller than written by one.
pub fn reserved_tag_key_refusal<'a>(
    operation: &str,
    mut keys: impl Iterator<Item = &'a str>,
) -> Option<String> {
    keys.any(is_reserved_tag_key)
        .then(|| reserved_tag_key_message(operation))
}

/// How many tags the resource would hold once the tags keyed by `written` had been written
/// onto the set it HOLDS.
///
/// A key the set already carries is a value being replaced rather than a tag being added, so
/// it does not grow the set — which is what makes re-tagging an existing key possible at the
/// ceiling.
pub fn tag_count_after_write<'a>(
    held: &BTreeMap<String, String>,
    written: impl Iterator<Item = &'a String>,
) -> usize {
    held.len() + written.filter(|key| !held.contains_key(*key)).count()
}

impl ComAmazonawsElbproxyElbproxyState {
    /// The tags the resource `resource_arn` names holds, or `None` when this account holds
    /// no such resource — which every tagging operation refuses rather than answering with
    /// an empty tag set.
    pub fn resource_tags(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        Some(&self.proxy(resource_arn)?.tags)
    }

    /// The tags the resource `resource_arn` names holds, to be CHANGED by a tagging
    /// operation — the one way they are written, so every read keeps answering from the
    /// single record.
    pub fn resource_tags_mut(
        &mut self,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        Some(&mut self.proxy_mut(resource_arn)?.tags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a tag key lies in the namespace AWS reserves exactly when it begins with
    /// `aws:` in any case, and a call carrying one is refused whatever else it carries.
    #[test]
    fn keys_in_the_reserved_namespace_are_the_ones_beginning_with_the_prefix() {
        // (the key, whether it lies in the reserved namespace)
        let rows: &[(&str, bool)] = &[
            ("aws:owner", true),
            ("AWS:owner", true),
            ("Aws:Cloudformation:Stack-Name", true),
            ("aws:", true),
            ("aws:nested:aws:key", true),
            ("env", false),
            ("aws", false),
            ("awsome", false),
            ("my-aws:key", false),
            ("", false),
            (" aws:owner", false),
        ];

        for (key, expected) in rows {
            let actual = is_reserved_tag_key(key);
            assert_eq!(
                actual, *expected,
                "case {key:?}: expected reserved={expected}, got {actual}"
            );
        }

        // A call is refused when ANY of the keys it carries is reserved, whatever its
        // position among them, and served when none is.
        let refusal_rows: &[(&str, &[&str], bool)] = &[
            ("no keys at all", &[], false),
            ("only the account's own keys", &["env", "team"], false),
            ("one reserved key", &["aws:owner"], true),
            ("a reserved key after a held one", &["env", "AWS:owner"], true),
            ("a reserved key before a held one", &["aws:owner", "env"], true),
        ];

        for (case, keys, refused) in refusal_rows {
            let actual = reserved_tag_key_refusal("TagResource", keys.iter().copied());
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {actual:?}"
            );
        }
    }

    /// RULE: the reserved-key refusal words one sentence whose only variable part is the
    /// operation the request invoked, lower-cased.
    #[test]
    fn the_reserved_key_refusal_names_the_invoked_operation_lower_cased() {
        // (the operation as invoked, the message it is refused with)
        let rows: &[(&str, &str)] = &[
            (
                "TagResource",
                "An error occurred when calling the tagresource operation: Tag keys \
                 beginning with aws: are reserved for AWS use.",
            ),
            (
                "UntagResource",
                "An error occurred when calling the untagresource operation: Tag keys \
                 beginning with aws: are reserved for AWS use.",
            ),
            (
                "CreateProxy",
                "An error occurred when calling the createproxy operation: Tag keys \
                 beginning with aws: are reserved for AWS use.",
            ),
        ];

        for (operation, expected) in rows {
            let actual = reserved_tag_key_message(operation);
            assert_eq!(
                actual, *expected,
                "case {operation:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: writing a tag whose key a resource already carries replaces that tag's value
    /// instead of adding a second entry, so only keys that are new grow the set.
    #[test]
    fn only_keys_the_set_does_not_hold_grow_it() {
        let held: BTreeMap<String, String> = [("env", "prod"), ("team", "net")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();

        // (case, the keys written, the count the set would then hold)
        let rows: &[(&str, &[&str], usize)] = &[
            ("nothing written", &[], 2),
            ("a key the set holds", &["env"], 2),
            ("every key the set holds", &["env", "team"], 2),
            ("one new key", &["owner"], 3),
            ("a new key beside a held one", &["env", "owner"], 3),
            ("three new keys", &["owner", "tier", "zone"], 5),
        ];

        for (case, written, expected) in rows {
            let keys: Vec<String> = written.iter().map(|key| key.to_string()).collect();
            let actual = tag_count_after_write(&held, keys.iter());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} tags after the write, got {actual}"
            );
        }
    }
}
