// SPDX-License-Identifier: CC0-1.0

//! Whether KMS answers the calling principal about the customer managed key an
//! `encryptionConfiguration` names — the decision an operation that SETS such a
//! configuration takes before it writes anything.
//!
//! A configuration naming `aws:kms` is not a label this service only stores and
//! reports back: the key it names is the key S3 Tables encrypts the bucket's
//! tables under, and the model says so — "if you choose SSE-KMS encryption you
//! must grant the S3 Tables maintenance principal access to your KMS key"
//! (`smithy_query(query="doc",shape="PutTableBucketEncryption")`). So the key is
//! RESOLVED first, the way the caller itself would resolve it, and a key no
//! answer comes back for is refused rather than stored: a stored configuration
//! pointing at a key nothing stands behind would read as valid while every write
//! under it failed.
//!
//! The question asked is the one `kms:DescribeKey` answers — does this
//! identifier name a key of this account in this Region — and nothing more. A
//! key's STATE is not read here: a key a customer has disabled is still a key
//! the caller can describe, and what KMS says about using it belongs to the
//! operation that uses it.
//!
//! The key is resolved in the KMS service's OWN store on the shared engine
//! ([`kms_store::ComAmazonawsKmsTrentserviceState::resolve`], the resolution its
//! own handlers take), so this reads exactly what that service's `CreateKey`,
//! `ReplicateKey` and `ScheduleKeyDeletion` wrote and the two services cannot
//! disagree about a key. An engine carrying no KMS store beside this service
//! answers nothing about any key, so nothing is withheld on evidence that is not
//! there.
//!
//! The REFUSAL is KMS's own sentence
//! ([`kms_store::unauthorized_resource_message`]) — the one that service words
//! an authorization failure it can report nothing about the resource with — so
//! the caller reads the same words whether it asked KMS itself or asked this
//! service to. Its only variable part is the principal the request speaks for,
//! which the caller is handed in. An operation that words the absence of a key in
//! a sentence of its OWN asks the question alone ([`names_no_key`]) and states
//! that sentence instead.
//!
//! LOCKING: this takes the KMS store's guard, and asks for it with NO guard of
//! this service's own store held. The work under it is one map lookup, and no
//! KMS operation reads this service's store.

use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// The KMS action a service performs to learn whether it may use a key at all:
/// `DescribeKey` "provides detailed information about a KMS key"
/// (`smithy_query(query="doc",shape="DescribeKey")` on the KMS model) and is the
/// read that resolves a key identifier and nothing else.
const KEY_RESOLUTION_ACTION: &str = "DescribeKey";

/// `Some(message)` when KMS resolves no key for `encryption`'s `kmsKeyArn` at
/// `region` — the sentence the refusal carries — and `None` when it does, or
/// when the configuration names no key at all.
///
/// `region` is the Region the request was signed for: a KMS key is a regional
/// resource, so the key an ARN names is the one that Region's endpoint serves.
/// `principal` answers the identity the request speaks for, which is what the
/// refusal names; it is asked only once the configuration is found to name a
/// key, so resolving that identity costs nothing on a configuration this gate
/// has no question about.
///
/// Asked before the operation writes anything, so a refused request leaves the
/// configuration the bucket already carried.
#[must_use]
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    principal: impl FnOnce() -> String,
    encryption: &super::BucketEncryption,
) -> Option<String> {
    if !names_no_key(engine, region, encryption) {
        return None;
    }
    Some(kms_store::unauthorized_resource_message(
        &principal(),
        KEY_RESOLUTION_ACTION,
    ))
}

/// Whether KMS resolves NO key for `encryption`'s `kmsKeyArn` at `region` — the
/// question itself, for an operation that words the refusal in its own sentence
/// rather than in KMS's.
///
/// `false` for a configuration that names no key at all, and for an engine
/// carrying no KMS store beside this service: neither is evidence that a key is
/// absent, so nothing is withheld on evidence that is not there.
#[must_use]
pub fn names_no_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    encryption: &super::BucketEncryption,
) -> bool {
    // Only the algorithm that takes a key carries one, which is the invariant
    // the stored form already holds to: a configuration without one names no
    // key for KMS to answer about.
    let Some(identifier) = encryption.kms_key_arn.as_deref() else {
        return false;
    };
    let Some(kms) = kms_store::service_state(engine) else {
        return false;
    };
    let resolved = matches!(kms.lock().resolve(region, identifier), kms_store::KeyRef::Found(_));
    !resolved
}

/// The vendor field a KMS key's ARN carries, which is what tells the Region in
/// such an ARN from text in the same position of something else's.
const KMS_VENDOR: &str = "kms";

/// Whether `encryption`'s `kmsKeyArn` names a Region other than `region`, the one
/// the request was made against.
///
/// A KMS key is a REGIONAL resource, so a key ARN whose Region field is not this
/// endpoint's Region names a key this endpoint does not encrypt under at all — a
/// different thing from an ARN of this Region that nothing minted a key for, and
/// the two are worded differently by the operations that word them.
///
/// The field is compared AS SUBMITTED ([`::service_common::arn::Arn::region`],
/// through the workspace's one reader of a caller-supplied ARN) rather than under
/// the Region grammar [`::service_common::arn::region_of`] reads a label for: this
/// asks only whether the key sits in this endpoint's Region, and nothing of the
/// field reaches an endpoint URL, so text that is no Region label — a field left
/// empty, or one longer than any Region name — is still a Region that is not this
/// one. A value that is no KMS key ARN at all names no Region to compare, and
/// what it does name is for the form and resolution rules to say.
#[must_use]
pub fn names_another_region(region: &str, encryption: &super::BucketEncryption) -> bool {
    encryption
        .kms_key_arn
        .as_deref()
        .and_then(|arn| ::service_common::arn::parse_of(arn, KMS_VENDOR))
        .is_some_and(|key| key.region != region)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a configuration that names no key names nothing for KMS to answer
    /// about, so the gate asks nothing of it — not even who the caller is —
    /// whatever algorithm it carries.
    #[test]
    fn a_configuration_carrying_no_key_is_never_refused() {
        let engine = ::engine::InMemoryEngine::new();
        for algorithm in super::super::SseAlgorithm::ALL {
            let encryption = super::super::BucketEncryption {
                sse_algorithm: *algorithm,
                kms_key_arn: None,
            };
            let refused = refusal(
                &engine,
                "us-east-1",
                || panic!("the principal is resolved only for a configuration naming a key"),
                &encryption,
            );
            assert!(
                refused.is_none(),
                "case {wire:?}: expected no refusal for a configuration with no key, got \
                 {refused:?}",
                wire = algorithm.as_wire()
            );
        }
    }

    /// RULE: the sentence a refusal carries is KMS's own, about the action that
    /// resolves a key, and its only variable part is the principal.
    #[test]
    fn the_refusal_is_kmss_own_sentence_about_resolving_a_key() {
        let engine = ::engine::InMemoryEngine::new();
        // Two principals of the forms a request can speak for: the account's own
        // published user, and an assumed-role session.
        for principal in [
            "arn:aws:iam::000000000000:user/emulator",
            "arn:aws:sts::000000000000:assumed-role/probe-role/probe",
        ] {
            let encryption = super::super::BucketEncryption {
                sse_algorithm: super::super::SseAlgorithm::AwsKms,
                kms_key_arn: Some(
                    "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000"
                        .to_string(),
                ),
            };
            let refused = refusal(&engine, "us-east-1", || principal.to_string(), &encryption);
            assert_eq!(
                refused.as_deref(),
                Some(
                    kms_store::unauthorized_resource_message(principal, KEY_RESOLUTION_ACTION)
                        .as_str()
                ),
                "case {principal:?}: expected KMS's own sentence, got {refused:?}"
            );
        }
    }

    /// RULE: the Region question is about the key ARN's own Region FIELD against
    /// the Region the request was made against — whatever text that field holds —
    /// and a value naming no KMS key ARN at all names no Region to compare.
    ///
    /// The rows span what the rule generalises over: the same Region, another
    /// Region of the partition, another partition's Region, a field left empty
    /// (which the modelled pattern admits, `[-a-z0-9]*`), a field longer than any
    /// Region name, and values that are no key ARN of KMS at all.
    #[test]
    fn a_key_of_another_region_is_told_from_one_of_this_region() {
        // (case, the `kmsKeyArn` the configuration carries, whether it names
        // another Region than `us-east-1`)
        let rows: [(&str, &str, bool); 7] = [
            (
                "a key of the request's own Region",
                "arn:aws:kms:us-east-1:000000000000:key/1234abcd",
                false,
            ),
            (
                "another Region of this partition",
                "arn:aws:kms:eu-west-1:000000000000:key/1234abcd",
                true,
            ),
            (
                "another partition's Region",
                "arn:aws-cn:kms:cn-north-1:000000000000:key/1234abcd",
                true,
            ),
            (
                "a Region field left empty",
                "arn:aws:kms::000000000000:key/1234abcd",
                true,
            ),
            (
                "a Region field longer than any Region name",
                "arn:aws:kms:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:000000000000:key/1234abcd",
                true,
            ),
            ("no ARN at all", "not-a-kms-key-arn", false),
            (
                "an ARN of another vendor",
                "arn:aws:s3tables:eu-west-1:000000000000:bucket/elsewhere",
                false,
            ),
        ];
        for (case, key, expected) in rows {
            let encryption = super::super::BucketEncryption {
                sse_algorithm: super::super::SseAlgorithm::AwsKms,
                kms_key_arn: Some(key.to_string()),
            };
            let named = names_another_region("us-east-1", &encryption);
            assert_eq!(
                named, expected,
                "case {case:?}: expected another Region to be {expected}, got {named}"
            );
        }

        // A configuration naming no key names no Region either, whatever
        // algorithm it carries.
        for algorithm in super::super::SseAlgorithm::ALL {
            let encryption = super::super::BucketEncryption {
                sse_algorithm: *algorithm,
                kms_key_arn: None,
            };
            assert!(
                !names_another_region("us-east-1", &encryption),
                "case {wire:?}: a configuration with no key names no Region",
                wire = algorithm.as_wire()
            );
        }
    }
}
