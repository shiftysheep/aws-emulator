// SPDX-License-Identifier: CC0-1.0

//! The S3 access policy that controls access to a store's objects through the S3 access
//! point the store is fronted by (`PutS3AccessPolicy` / `GetS3AccessPolicy` /
//! `DeleteS3AccessPolicy`).
//!
//! A sequence store is fronted by an S3 access point from the moment it exists
//! ([`SequenceStore::s3_access_point_arn`]), and that access point carries a policy from
//! that same moment: the owner-access document this service attaches to a new store
//! ([`default_sequence_store_s3_access_policy`]), which a later put REPLACES and a delete
//! REMOVES. The policy therefore lives ON the store record it belongs to, so a store's
//! policy goes away with the store and no second registry can disagree about which
//! access point a policy belongs to.
//!
//! The three operations address the policy by the ACCESS POINT's ARN rather than by the
//! store id, so the lookup here is the announced ARN
//! ([`ComAmazonawsOmicsOmicsState::store_by_s3_access_point`]): the value a response
//! reported is the value that resolves, and an ARN no store of this Region announces
//! resolves to nothing.

use super::*;

/// The `StoreType` of a sequence store, from the modelled `StoreType` enum
/// (`REFERENCE_STORE | SEQUENCE_STORE`): what the three access-policy operations report
/// for an access point that fronts one.
pub const STORE_TYPE_SEQUENCE_STORE: &str = "SEQUENCE_STORE";

/// The IAM policy language version a resource policy this service composes declares — the
/// one version the policy language has had since 2012.
const POLICY_LANGUAGE_VERSION: &str = "2012-10-17";

/// What an access-policy operation answers when the S3 access point ARN it was given is
/// not one a store this emulator holds announces.
///
/// The ARN addresses a STORE's access point, so an ARN that reaches no store names no
/// resource of this service at all: the same generic sentence every other path of this
/// crate words that class with ([`RESOURCE_NOT_FOUND_MESSAGE`]).
pub const S3_ACCESS_POINT_NOT_FOUND_MESSAGE: &str = RESOURCE_NOT_FOUND_MESSAGE;

/// What `GetS3AccessPolicy` answers for a store whose access policy has been deleted.
///
/// The store and its access point are still there — only the policy is gone — so the
/// sentence names the resource the read failed to resolve, in the same fixed-text wording
/// class as [`SEQUENCE_STORE_NOT_FOUND_MESSAGE`] and [`REFERENCE_STORE_NOT_FOUND_MESSAGE`].
pub const S3_ACCESS_POLICY_NOT_FOUND_MESSAGE: &str = "The specified access policy does not exist.";

/// The access policy an S3 access point carries, and when it was last replaced.
#[derive(Debug, Clone)]
pub struct S3AccessPolicy {
    /// The policy document itself, exactly as it was put — or, for a store nobody has put
    /// one on yet, the document this service attached when the store was created.
    pub document: String,
    /// When a put last REPLACED this policy, in epoch millis; `None` for the document the
    /// store was created with, because attaching it is not an update of it — the same rule
    /// this crate applies to every other `updateTime` it reports.
    pub update_time_ms: Option<i64>,
}

/// The access policy a sequence store's access point carries from the moment the store is
/// created: the document that lets the account owning the store reach the store's objects
/// through `access_point_arn`.
///
/// Composed from the identity of the access point itself — the account that owns it and
/// the ARN the store announces — so it is the policy of THAT access point and of no other,
/// and it is rendered through the JSON serializer rather than assembled as text, which is
/// what the member's `@mediaType("application/json")` requires of it.
pub fn default_sequence_store_s3_access_policy(access_point_arn: &str) -> String {
    // The account that owns the store, as the principal an IAM policy names it by: the
    // account's own root principal.
    let owner = ::engine::emulator_arn("iam", "", "root");
    ::serde_json::json!({
        "Version": POLICY_LANGUAGE_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": owner },
            "Action": ["s3:ListBucket", "s3:GetObject"],
            // An access point policy names the access point for a listing and the objects
            // beneath it for a read, which is how S3 addresses the two.
            "Resource": [
                access_point_arn,
                format!("{access_point_arn}/object/*"),
            ],
        }],
    })
    .to_string()
}

/// Why a put of `document` is refused, or `None` when it is a policy this service can
/// hold.
///
/// The member declares `@mediaType("application/json")`, so a document that is not a JSON
/// object is not a resource policy at all and is refused rather than stored: the modelled
/// length the framework already enforced says nothing about the document's syntax.
pub fn s3_access_policy_rejection(document: &str) -> Option<String> {
    match ::serde_json::from_str::<::serde_json::Value>(document) {
        Ok(::serde_json::Value::Object(_)) => None,
        _ => Some(S3_ACCESS_POLICY_NOT_JSON_MESSAGE.to_string()),
    }
}

/// What a put whose policy document is not a JSON object is refused with: fixed text
/// naming the requirement and quoting nothing of the request, the wording class this
/// API's storage planes state a constraint in.
pub const S3_ACCESS_POLICY_NOT_JSON_MESSAGE: &str =
    "The access policy must be a valid JSON policy document.";

impl ComAmazonawsOmicsOmicsState {
    /// The store whose S3 access point `s3_access_point_arn` names, or `None` when no
    /// store this emulator holds announces it.
    ///
    /// Matched against the ARN the store itself announces, so the value a response
    /// reported is the value that resolves here and nothing re-derives an address.
    pub fn store_by_s3_access_point(&self, s3_access_point_arn: &str) -> Option<&SequenceStore> {
        self.sequence_stores
            .values()
            .find(|store| store.s3_access_point_arn == s3_access_point_arn)
    }

    /// The same record, for an operation that CHANGES the access policy, resolved by the
    /// same rule, so a read and a write cannot disagree about which store an access point
    /// ARN names.
    pub fn store_by_s3_access_point_mut(
        &mut self,
        s3_access_point_arn: &str,
    ) -> Option<&mut SequenceStore> {
        self.sequence_stores
            .values_mut()
            .find(|store| store.s3_access_point_arn == s3_access_point_arn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the policy a new store's access point carries is a JSON policy document that
    /// names that very access point, whatever the access point is. The rows span the
    /// Regions and store ids an ARN can be composed from.
    #[test]
    fn the_default_policy_is_a_json_document_naming_the_access_point() {
        let cases = [
            ("a west-region store", "us-west-2", "1234567890"),
            ("an east-region store", "us-east-1", "9876543210"),
            (
                "a store whose id fills the modelled width",
                "eu-central-1",
                "123456789012345678901234567890123456",
            ),
        ];
        for (case, region, store_id) in cases {
            let arn = sequence_store_access_point_arn(region, store_id);
            let document = default_sequence_store_s3_access_policy(&arn);
            assert!(
                s3_access_policy_rejection(&document).is_none(),
                "case {case:?}: expected a JSON policy document, got {document:?}"
            );
            let parsed: ::serde_json::Value =
                ::serde_json::from_str(&document).expect("the default policy parses as JSON");
            assert_eq!(
                parsed.get("Version").and_then(|v| v.as_str()),
                Some(POLICY_LANGUAGE_VERSION),
                "case {case:?}: expected the policy language version, got {parsed:?}"
            );
            let resources = parsed
                .get("Statement")
                .and_then(|statements| statements.get(0))
                .and_then(|statement| statement.get("Resource"))
                .and_then(|resource| resource.as_array())
                .cloned()
                .unwrap_or_default();
            assert!(
                resources.iter().any(|entry| entry.as_str() == Some(&arn)),
                "case {case:?}: expected the access point {arn:?} among the resources, got \
                 {resources:?}"
            );
            assert!(
                resources
                    .iter()
                    .any(|entry| entry.as_str() == Some(&format!("{arn}/object/*"))),
                "case {case:?}: expected the access point's objects among the resources, got \
                 {resources:?}"
            );
        }
    }

    /// RULE: a put's document has to be a JSON object; anything else is not a resource
    /// policy. The rows span the forms a request can carry inside the modelled length.
    #[test]
    fn only_a_json_object_is_a_policy_document() {
        // (the case, the document, whether it is refused)
        let rows: &[(&str, &str, bool)] = &[
            ("an empty object", "{}", false),
            (
                "a policy statement",
                r#"{"Version":"2012-10-17","Statement":[]}"#,
                false,
            ),
            ("whitespace around an object", "  { \"a\": 1 }\n", false),
            ("a JSON array", "[]", true),
            ("a JSON string", "\"not a policy\"", true),
            ("a JSON number", "42", true),
            ("prose", "allow everything", true),
            ("a truncated object", "{\"Version\":", true),
        ];
        for (case, document, refused) in rows {
            assert_eq!(
                s3_access_policy_rejection(document).is_some(),
                *refused,
                "case {case:?}: expected refused = {refused}, got {:?}",
                s3_access_policy_rejection(document)
            );
        }
    }
}
