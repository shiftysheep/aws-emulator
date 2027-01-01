// SPDX-License-Identifier: CC0-1.0

//! What an `@idempotencyToken` was SPENT ON, and how a later call carrying it is told
//! apart from the one that spent it.
//!
//! Every `clientToken` of this service is documented "If you retry a request with the same
//! client token and the same parameters, the service returns the result of the original
//! successful request": the replay is conditioned on the PARAMETERS, so a remembered call
//! has to carry enough of its request for a later one to be compared against it. It
//! carries a DIGEST of that request's members rather than the members themselves, so one
//! remembered call costs the same however large a document it was made with, and the
//! comparison is a function of the values and of nothing else.
//!
//! [`RequestFingerprint`] is how a handler states which members its token was spent on: one
//! call per member, in one order, and the digest at the end. A member is digested by the
//! rendering that depends on its VALUE alone — which for a `JsonDocument` and for a map
//! member is NOT that value's own `Debug`, because the map behind either iterates in the
//! order its own instance chose. Those two go through the fleet's shared document walk and
//! through a key-sorted rendering respectively; everything else in this service's inputs is
//! a scalar, a string, an option, a list or a structure of them, whose `Debug` is a
//! function of the value.

use ::std::collections::{BTreeMap, HashMap};
use ::std::fmt::Debug;

use ::aws_smithy_types::Document;

/// The sentence a reused `clientToken` carrying DIFFERENT parameters is refused with:
/// fixed text for this error class, naming no member, no token and no resource, so there
/// is nothing in it to interpolate.
pub const CLIENT_TOKEN_REUSE_MESSAGE: &str = "The clientToken was already used for a \
     different request. Use a new clientToken for a new request, or resend the original \
     request unchanged.";

/// `ValidationExceptionReason::OTHER` — the reason a refusal carries when the request
/// failed validation as a WHOLE rather than in one of its fields, so there is no field to
/// list (contrast [`super::VALIDATION_REASON_FIELD`]).
pub const VALIDATION_REASON_OTHER: &str = "OTHER";

/// The digest of the members one request spent its `clientToken` on, built member by
/// member.
///
/// Fields are digested in the order they are added and each is kept apart from the next by
/// the derivation itself, so one member's value can never be read as another's; a member's
/// NAME is digested with it, so moving a value from one member to another changes the
/// digest.
#[derive(Debug, Default)]
pub struct RequestFingerprint {
    /// The canonical fields of this request, in the order the handler named them.
    fields: Vec<String>,
}

impl RequestFingerprint {
    /// A fingerprint with no member in it yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// One member whose own `Debug` rendering is a function of its value: a scalar, a
    /// string, an enum value, an option, a list, or a structure of those. NOT for a
    /// `JsonDocument` or a map member — see [`Self::document`] and [`Self::map`].
    #[must_use]
    pub fn member(mut self, name: &str, value: &dyn Debug) -> Self {
        self.fields.push(name.to_string());
        self.fields.push(format!("{value:?}"));
        self
    }

    /// A `JsonDocument` member, digested by the fleet's shared document walk: an object's
    /// members in sorted key order, an array's elements in its own order, every node led by
    /// its kind. An absent document is not an empty one.
    #[must_use]
    pub fn document(mut self, name: &str, value: Option<&Document>) -> Self {
        self.fields.push(name.to_string());
        match value {
            Some(document) => {
                ::service_common::document_fingerprint::append_document_fields(
                    &mut self.fields,
                    document,
                );
            }
            None => self.fields.push("absent".to_string()),
        }
        self
    }

    /// A MAP member, digested in sorted key order: the order the wire carried the entries
    /// in, and the order the map iterates them in, are no part of the value. An absent map
    /// is digested as the empty one, because a request that omits it and one that sends it
    /// empty leave the same resource behind.
    #[must_use]
    pub fn map(mut self, name: &str, entries: &BTreeMap<String, String>) -> Self {
        self.fields.push(name.to_string());
        self.fields.push(entries.len().to_string());
        for (key, value) in entries {
            self.fields.push(key.clone());
            self.fields.push(value.clone());
        }
        self
    }

    /// A `TagMap` member: [`Self::map`] over the tags, key-sorted.
    #[must_use]
    pub fn tags(self, name: &str, tags: Option<&HashMap<String, String>>) -> Self {
        let sorted: BTreeMap<String, String> = tags
            .into_iter()
            .flatten()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        self.map(name, &sorted)
    }

    /// The digest of everything added, through this tree's one stable derivation.
    ///
    /// Truncated as that derivation truncates, so it is an OPAQUE digest, not an
    /// unguessable one: it decides replay against the token the caller already holds and
    /// authenticates nothing.
    #[must_use]
    pub fn finish(&self) -> String {
        let borrowed: Vec<&str> = self.fields.iter().map(String::as_str).collect();
        ::service_common::stable_hex_id(&borrowed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document object from its members.
    fn object(members: &[(&str, Document)]) -> Document {
        Document::Object(
            members
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect::<HashMap<String, Document>>(),
        )
    }

    /// The fingerprint of a request is a function of its VALUES: one request digests alike
    /// however the maps inside it happen to iterate, which is what lets a genuine retry be
    /// recognised as one.
    #[test]
    fn one_request_digests_alike_on_every_build() {
        let expected = fingerprint_of("Allow", &[("owner", "net"), ("tier", "gold")]);
        for attempt in 1..=8 {
            let actual = fingerprint_of("Allow", &[("tier", "gold"), ("owner", "net")]);
            assert_eq!(
                actual, expected,
                "case attempt {attempt}: expected one digest for one request, got {actual} \
                 instead of {expected}"
            );
        }
    }

    /// Any difference in the members a token was spent on digests differently.
    #[test]
    fn requests_that_differ_anywhere_digest_differently() {
        let mut seen: BTreeMap<String, String> = BTreeMap::new();
        seen.insert(
            fingerprint_of("Allow", &[("owner", "net"), ("tier", "gold")]),
            "the baseline".to_string(),
        );
        // The rows differ along what the rule generalises over: the document's value, a
        // tag's value, a tag's key, an added tag and a removed tag.
        let rows: Vec<(&str, String)> = vec![
            (
                "a changed document",
                fingerprint_of("Block", &[("owner", "net"), ("tier", "gold")]),
            ),
            (
                "a changed tag value",
                fingerprint_of("Allow", &[("owner", "net"), ("tier", "silver")]),
            ),
            (
                "a changed tag key",
                fingerprint_of("Allow", &[("owner", "net"), ("level", "gold")]),
            ),
            (
                "an added tag",
                fingerprint_of("Allow", &[("owner", "net"), ("tier", "gold"), ("x", "y")]),
            ),
            ("a removed tag", fingerprint_of("Allow", &[("owner", "net")])),
            ("no tags at all", fingerprint_of("Allow", &[])),
        ];
        for (case, digest) in rows {
            if let Some(other) = seen.insert(digest.clone(), case.to_string()) {
                panic!(
                    "case {case:?}: expected a digest no other request produces, got {digest} \
                     which is also the digest of {other:?}"
                );
            }
        }
    }

    /// An absent map member digests as the empty one (the same resource is left behind),
    /// while an absent document is NOT the null one.
    #[test]
    fn absent_members_digest_as_the_rule_states() {
        let configuration = object(&[("DefaultAction", object(&[("Allow", object(&[]))]))]);
        let absent_tags = RequestFingerprint::new()
            .document("configuration", Some(&configuration))
            .tags("tags", None)
            .finish();
        let empty_tags = RequestFingerprint::new()
            .document("configuration", Some(&configuration))
            .tags("tags", Some(&HashMap::new()))
            .finish();
        assert_eq!(
            absent_tags, empty_tags,
            "case an omitted tag map: expected the digest of the empty one, got \
             {absent_tags} instead of {empty_tags}"
        );

        let absent_document = RequestFingerprint::new()
            .document("configuration", None)
            .finish();
        let null_document = RequestFingerprint::new()
            .document("configuration", Some(&Document::Null))
            .finish();
        assert_ne!(
            absent_document, null_document,
            "case an omitted document: expected a digest the null document does not share, \
             got {absent_document}"
        );
    }

    /// The fingerprint of a `CreateRule`-shaped request: one document member and one tag
    /// map, the two members whose own iteration order is no part of their value.
    fn fingerprint_of(action: &str, tags: &[(&str, &str)]) -> String {
        let configuration = object(&[("DefaultAction", object(&[(action, object(&[]))]))]);
        let tags: HashMap<String, String> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        RequestFingerprint::new()
            .member("ruleName", &"a-rule".to_string())
            .document("configuration", Some(&configuration))
            .tags("tags", Some(&tags))
            .finish()
    }
}
