// SPDX-License-Identifier: CC0-1.0

//! The form a resource-based policy of this service is STORED and reported in.
//!
//! A resource policy "is formatted as a JSON string" (`PutResourcePolicyInput$Policy`) whose
//! `Principal`/`NotPrincipal` names "the identity of the principal": the policy language types
//! each of that map's entries as "String or Array of strings", so a list of one principal and
//! the bare principal say the very same thing. This service keeps ONE of those two forms — the
//! principal itself — so the document a read reports names a lone principal as a string
//! whichever of the two the attach submitted, and a read of what was just attached no longer
//! differs from it for a client that compares the two.
//!
//! The statement's EFFECT is kept in one form the same way: the language defines two effects
//! ("the `Effect` element is required and specifies whether the statement results in an allow or
//! an explicit deny") and this service reads the name of an effect without regard to case
//! ([`super::resource_policy_refusal`] accepts either spelling), so a read reports the effect the
//! document named in the spelling the language defines it under, whichever case the attach
//! submitted.
//!
//! Everything else is the caller's own text and survives byte for byte: the whitespace between
//! the document's tokens, the member order, the statement count, a principal list of several or
//! of none, and the list form of every other element (`Action`, `Resource` and their complement
//! spellings included). The walk is the ONE rendering of a policy document this tree holds
//! ([`::service_common::iam_policy_rendering`]), applied to the two elements this service keeps
//! in a form of its own, so no second reading of the policy language lives here.

/// The statement element whose value is kept in the spelling the policy language defines it
/// under, as the language spells the element's own name.
const EFFECT_ELEMENT: &str = "Effect";

/// The document this service stores for the `Policy` an attach carried: `policy` with each
/// one-element principal list written as the principal it names, each statement's effect written
/// in the spelling the policy language defines, and every other byte as it arrived.
///
/// A FIXED POINT — storing what was read back changes nothing — so a caller that puts back the
/// document it read sees the same bytes again.
pub fn stored_resource_policy(policy: &str) -> String {
    let collapsed = ::service_common::iam_policy_rendering::collapsed_elements(
        policy,
        &::service_common::iam_policy_rendering::PRINCIPAL_ELEMENTS,
    );
    ::service_common::iam_policy_rendering::rewritten_values(
        &collapsed,
        &::service_common::iam_policy_rendering::ElementValues {
            element: EFFECT_ELEMENT,
            written_as: &defined_effect,
        },
    )
}

/// The spelling the policy language defines the effect `value` under, and `None` for a value that
/// is already written in it — and for one that names no effect at all, which no attach stores
/// ([`super::resource_policy_refusal`] refuses it).
fn defined_effect(value: &str) -> Option<String> {
    ::service_common::iam_policy::POLICY_EFFECTS
        .iter()
        .find(|defined| defined.eq_ignore_ascii_case(value))
        .filter(|defined| **defined != value)
        .map(|defined| (*defined).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A statement's effect is stored in the spelling the language defines it under, whichever
    /// case the attach submitted, and storing what was stored changes nothing.
    #[test]
    fn an_effect_is_stored_in_the_spelling_the_language_defines() {
        // (case, the effect as submitted, the effect as stored)
        let rows: [(&str, &str, &str); 6] = [
            ("the spelling the language defines", "Allow", "Allow"),
            ("the same effect in lower case", "allow", "Allow"),
            ("the same effect in upper case", "ALLOW", "Allow"),
            ("the other effect, defined", "Deny", "Deny"),
            ("the other effect in lower case", "deny", "Deny"),
            ("the other effect in mixed case", "dEnY", "Deny"),
        ];
        for (case, submitted, stored) in rows {
            let document = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{submitted}","Principal":{{"AWS":["111122223333"]}},"Action":"kinesis:GetRecords","Resource":"arn"}}]}}"#
            );
            let expected = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{stored}","Principal":{{"AWS":"111122223333"}},"Action":"kinesis:GetRecords","Resource":"arn"}}]}}"#
            );
            let written = stored_resource_policy(&document);
            assert_eq!(
                written, expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
            let again = stored_resource_policy(&written);
            assert_eq!(
                again, written,
                "case {case:?}: expected the stored form to be a fixed point, got {again:?}"
            );
        }
    }

    /// Every other byte of the document survives the rewrite: the whitespace a caller indented
    /// with, the member order, and a value that merely READS like an effect.
    #[test]
    fn every_other_byte_of_the_document_survives() {
        let indented = "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \
                        \"Effect\": \"deny\",\n      \"Sid\": \"allow\",\n      \"Principal\": \
                        \"*\",\n      \"Action\": \"kinesis:GetRecords\"\n    }\n  ]\n}\n";
        let written = stored_resource_policy(indented);
        assert_eq!(
            written,
            indented.replace("\"Effect\": \"deny\"", "\"Effect\": \"Deny\""),
            "expected only the effect rewritten, got {written:?}"
        );
    }
}
