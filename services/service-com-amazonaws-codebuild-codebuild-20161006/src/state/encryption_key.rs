// SPDX-License-Identifier: CC0-1.0

//! WHICH values name a key this service can encrypt with.
//!
//! # The rule this module implements
//!
//! A member that names a key names it in one of the two forms AWS documents for one:
//! `Project$encryptionKey` is "either the Amazon Resource Name (ARN) of the CMK or, if
//! available, the CMK's alias (using the format `alias/<alias-name>`)". A value in NEITHER
//! form names no key at all — there is no partition, Region or account in which a bare word
//! resolves to one — so a request carrying it is refused with the one sentence CodeBuild
//! states for that class ([`INVALID_ENCRYPTION_KEY_MESSAGE`]) rather than persisted as a
//! reference nothing could ever be encrypted under. The model types every one of these
//! members as `NonEmptyString`, so the constraint walk admits any non-empty text and the
//! FORM question belongs to the service.
//!
//! The rule holds wherever a key reference is ACCEPTED: the `encryptionKey` of
//! `CreateProject` and `UpdateProject`, the `encryptionKeyOverride` of `StartBuild` and
//! `StartBuildBatch`, and the `exportConfig.s3Destination.encryptionKey` of
//! `CreateReportGroup` and `UpdateReportGroup` (reached through
//! [`super::report_export_config_violation`], the one rule those two ask of an export
//! configuration). The two forms themselves are read by
//! [`super::resolved_encryption_key`], which stores the alias form as the alias's own ARN.

/// What CodeBuild states as the reason a value does not name a key it could encrypt
/// anything under, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error: it
/// quotes neither the rejected value, the member that carried it nor the forms that would
/// be accepted, so every malformed reference is refused with the same words and a client
/// can key on them.
pub const INVALID_ENCRYPTION_KEY_MESSAGE: &str = "Invalid encryption key";

/// The first field of an ARN, which is what tells the ARN form of a key reference from the
/// alias form ([`super::KMS_ALIAS_PREFIX`]).
const ARN_PREFIX: &str = "arn:";

/// Why `stated` names no key this service could encrypt with, as the message the modelled
/// `InvalidInputException` carries — or `None` when it names one.
///
/// The two accepted forms are the ones the member documents (see this module's header): an
/// ARN, and the `alias/<alias-name>` form, whose alias name has to be there for the value
/// to name an alias. Surrounding whitespace is trimmed before the form is read, the way
/// [`super::resolved_encryption_key`] trims it before storing the key.
#[must_use]
pub fn encryption_key_violation(stated: &str) -> Option<&'static str> {
    let stated = stated.trim();
    let names_a_key = stated.starts_with(ARN_PREFIX)
        || stated
            .strip_prefix(super::KMS_ALIAS_PREFIX)
            .is_some_and(|alias| !alias.is_empty());
    (!names_a_key).then_some(INVALID_ENCRYPTION_KEY_MESSAGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key reference is accepted in the two forms AWS documents — an ARN, or
    /// `alias/<alias-name>` — and every other value is refused with CodeBuild's one
    /// sentence for the class.
    ///
    /// The rows span the forms a value takes around that boundary: a key ARN, an alias ARN,
    /// an ARN of another partition, the alias form (including the managed alias, whose name
    /// carries the path separator an alias may hold), the alias prefix with no name behind
    /// it, a bare alias name, a bare key id, a value carrying surrounding whitespace, and
    /// the empty value the constraint walk would already have refused.
    #[test]
    fn a_key_is_named_by_its_arn_or_by_its_alias() {
        // (the value, whether it names a key)
        let rows: [(&str, bool); 12] = [
            (
                "arn:aws:kms:us-west-2:000000000000:key/9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7",
                true,
            ),
            ("arn:aws:kms:us-west-2:000000000000:alias/aws/s3", true),
            ("arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/k", true),
            ("alias/aws/s3", true),
            ("alias/build-artifacts", true),
            ("  alias/build-artifacts  ", true),
            ("alias/", false),
            ("alias", false),
            ("build-artifacts", false),
            ("9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7", false),
            ("  build-artifacts  ", false),
            ("", false),
        ];
        for (stated, names_a_key) in rows {
            let violation = encryption_key_violation(stated);
            assert_eq!(
                violation.is_none(),
                names_a_key,
                "case {stated:?}: expected the value to {} a key, got {violation:?}",
                if names_a_key { "name" } else { "not name" }
            );
            if !names_a_key {
                assert_eq!(
                    violation,
                    Some(INVALID_ENCRYPTION_KEY_MESSAGE),
                    "case {stated:?}: expected CodeBuild's one sentence, got {violation:?}"
                );
            }
        }
    }
}
