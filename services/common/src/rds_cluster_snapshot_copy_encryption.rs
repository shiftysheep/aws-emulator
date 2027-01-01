// SPDX-License-Identifier: CC0-1.0

//! Whether a CLUSTER-snapshot copy may encrypt what its source did not, and how the one
//! `rds` front door refuses a copy that asks it to.
//!
//! Amazon RDS, Amazon DocumentDB and Amazon Neptune are three views of that one front door,
//! and its cluster-snapshot copy carries the same rule in all of them: `KmsKeyId` — "If you
//! copy an unencrypted cluster snapshot and specify a value for the `KmsKeyId` parameter, an
//! error is returned"
//! (`smithy_query(query="doc",shape="CopyDBClusterSnapshotMessage",member="KmsKeyId")` on
//! each of those models). So the predicate and the sentence are ONE fact, held here rather
//! than once per view, and no view can drift from the others.
//!
//! The rule is the CLUSTER snapshot's. The same door's DB-snapshot copy states the opposite
//! for its own `KmsKeyId` ("If you specify this parameter when you copy an unencrypted
//! snapshot, the copy is encrypted",
//! `smithy_query(query="doc",shape="CopyDBSnapshotMessage",member="KmsKeyId")`), so nothing
//! here is asked about an instance snapshot.

/// Whether the copy a request asked for would ADD encryption to a source that has none —
/// the case the member's documentation says is an error.
///
/// `source_is_encrypted` is the SOURCE snapshot's own `StorageEncrypted`, read from the
/// stored record rather than from the request, and `requested_kms_key_id` is the request's
/// `KmsKeyId` member: named at all, whatever key it names, because what is refused is
/// asking for encryption at all, not asking for a particular key. A copy of an ENCRYPTED
/// source may name a key, which is how a copy is re-keyed.
pub fn copy_adds_encryption(source_is_encrypted: bool, requested_kms_key_id: Option<&str>) -> bool {
    !source_is_encrypted && requested_kms_key_id.is_some()
}

/// The message this front door refuses such a copy with.
///
/// The whole sentence is FIXED text: it states what the API does not do, so it carries
/// nothing of the request and nothing of state — no identifier, no key, and no terminal
/// period.
pub const COPY_ADDS_ENCRYPTION_MESSAGE: &str =
    "Copying unencrypted cluster with encryption is not supported";

#[cfg(test)]
mod tests {
    use super::*;

    /// The predicate is about the pair, so each of the four combinations is stated: only an
    /// unencrypted source with a key named is the refusal.
    #[test]
    fn only_a_key_named_for_an_unencrypted_source_adds_encryption() {
        // (case, the source's StorageEncrypted, the request's KmsKeyId, expected)
        let cases: [(&str, bool, Option<&str>, bool); 4] = [
            ("an unencrypted source with a key named", false, Some("alias/aws/rds"), true),
            ("an unencrypted source with no key named", false, None, false),
            ("an encrypted source re-keyed by the copy", true, Some("alias/aws/rds"), false),
            ("an encrypted source with no key named", true, None, false),
        ];
        for (case, source_is_encrypted, requested, expected) in cases {
            let actual = copy_adds_encryption(source_is_encrypted, requested);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }
}
