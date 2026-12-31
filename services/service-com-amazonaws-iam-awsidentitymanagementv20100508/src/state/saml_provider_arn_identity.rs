// SPDX-License-Identifier: CC0-1.0

//! When a SAML provider's ARN names no provider because IAM's ARN parser cannot read the
//! identifier it carries.
//!
//! The reading that comes FIRST wherever an operation is addressed by a `SAMLProviderArn`: a
//! value whose provider NAME is outside the length IAM publishes for one names no provider
//! that could ever exist, so it is not a provider that happens to be missing — exactly the
//! reading a managed policy's ARN ([`policy_arn_identifier_past_published_length`]) and an
//! identity's ([`entity_arn_identifier_past_published_length`]) are taken by before any
//! lookup, and answered in the same sentence ([`ARN_UNPARSEABLE`]).
//!
//! What the DELETE words the absence of a provider with is here too
//! ([`saml_provider_not_found_message`]): it is the other half of what that one member's value
//! can be answered with once the parser has read it.

#[allow(unused_imports)]
use super::*;

/// The longest NAME a SAML provider's ARN can carry: `SAMLProviderNameType`, len 1..128
/// (`smithy_query(query="shape", shape="SAMLProviderNameType")`), which is the name the
/// resource body of the ARN states ([`parse_saml_provider_arn`]).
const MAX_SAML_PROVIDER_NAME_CHARACTERS: usize = 128;

/// Whether `value` carries a SAML provider's ARN whose name is past
/// [`MAX_SAML_PROVIDER_NAME_CHARACTERS`].
///
/// The whole value stays inside `arnType`'s own 20..2048 bound, which is why the model-level
/// walk admits it: that bound is about the ARN as a STRING, while this is about the provider
/// the ARN addresses, which is held under a name with a published length of its own. A
/// provider's name is the whole resource body of its ARN, since `SAMLProviderNameType`'s
/// pattern admits no `/` and so no path.
///
/// A value that is not a SAML provider's ARN at all answers `false`: whether such a value is
/// an ARN, and whether the resource it names is one the member can address, are the readings
/// the operations do next, each with its own refusal.
pub fn saml_provider_arn_identifier_past_published_length(value: &str) -> bool {
    parse_saml_provider_arn(value)
        .is_some_and(|name| name.chars().count() > MAX_SAML_PROVIDER_NAME_CHARACTERS)
}

/// How an operation addressed by a `SAMLProviderArn` refuses a value whose identifier IAM's
/// ARN parser cannot read ([`saml_provider_arn_identifier_past_published_length`]), or `None`
/// when the value is one it can.
///
/// The parser's own statement: the sentence states the ARN it managed to read between two
/// fixed halves, and there is no reading, so the slot renders empty ([`ARN_UNPARSEABLE`]) and
/// the refusal carries the code IAM answers a value whose form is wrong with. It is the FIRST
/// of the readings every operation taking the member makes — before the one asking whether the
/// value is an ARN at all, and before any lookup — so a value no parser could read is never
/// reported as a provider the account does not hold.
///
/// ONE statement for the whole family, reached by every operation addressed by a provider's
/// ARN, so the parsing step cannot word its refusal one way for a read and another way for a
/// delete, and none of them can leave it out.
pub fn unreadable_saml_provider_arn<E>(value: &str) -> Option<crate::scaffolded::Scaffolded<E>> {
    saml_provider_arn_identifier_past_published_length(value)
        .then(|| crate::scaffolded::Scaffolded::validation_error(ARN_UNPARSEABLE))
}

/// The message DELETING a SAML provider the account does not hold is refused with: the fixed
/// text `Provider with ARN ` and ` could not be found` around the ARN the request addressed —
/// "the error message describes the resource" (`NoSuchEntityException`).
///
/// The delete's own wording, recorded for it. The reads and the tag writes of a provider word
/// the same absence as the metadata MANIFEST not being found for the ARN, which is the wording
/// recorded for them: IAM words a missing entity per operation, and which sentence a caller
/// sees is part of the wire contract of the operation it called. Stated here so the delete
/// cannot word its own refusal two ways; the ARN is whatever the caller sent, and nothing of
/// it is part of the text.
pub fn saml_provider_not_found_message(saml_provider_arn: &str) -> String {
    format!("Provider with ARN {saml_provider_arn} could not be found")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a SAML provider ARN's identifier is the provider name, inside the length IAM
    /// publishes for one; a value past that length is one the ARN parser cannot read, whatever
    /// else about the ARN is well formed.
    #[test]
    fn a_provider_name_past_the_published_length_cannot_be_read() {
        let account = ::engine::emulator_account_id();
        let provider_of = |characters: usize| {
            format!(
                "arn:aws:iam::{account}:{SAML_PROVIDER_RESOURCE_TYPE}/{}",
                "n".repeat(characters)
            )
        };
        // Rows: the value, and whether its identifier is past the published length — the
        // shortest and the longest name the model admits, one past it, far past it, and the
        // two values this reading answers `false` for on their own.
        let rows: Vec<(&str, String, bool)> = vec![
            ("the shortest name the model admits", provider_of(1), false),
            (
                "a name at the published maximum",
                provider_of(MAX_SAML_PROVIDER_NAME_CHARACTERS),
                false,
            ),
            (
                "a name one past the published maximum",
                provider_of(MAX_SAML_PROVIDER_NAME_CHARACTERS + 1),
                true,
            ),
            (
                "a name far past the published maximum",
                provider_of(MAX_SAML_PROVIDER_NAME_CHARACTERS * 4),
                true,
            ),
            (
                "a value that is no ARN at all",
                "n".repeat(MAX_SAML_PROVIDER_NAME_CHARACTERS + 1),
                false,
            ),
            (
                "an ARN naming another resource type, past the provider name's length",
                format!(
                    "arn:aws:iam::{account}:role/{}",
                    "n".repeat(MAX_SAML_PROVIDER_NAME_CHARACTERS + 1)
                ),
                false,
            ),
        ];
        for (case, value, past_the_length) in rows {
            assert_eq!(
                saml_provider_arn_identifier_past_published_length(&value),
                past_the_length,
                "case {case:?}: expected past_the_published_length: {past_the_length}, got the \
                 opposite for a value of {} characters",
                value.chars().count()
            );
        }
    }
}
