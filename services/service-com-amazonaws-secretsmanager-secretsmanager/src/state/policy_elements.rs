// SPDX-License-Identifier: CC0-1.0

//! What a resource policy document ATTACHED to a secret has to be made of, and the sentence
//! a document that is not it is refused with.
//!
//! A statement is made of the elements the policy language requires — the effect it states,
//! the actions it covers, the principals it applies to and the resources it governs — and a
//! policy is made of statements, so a document that leaves any of them out describes no grant
//! at all and is refused rather than attached. The refusal is
//! `MalformedPolicyDocumentException` ("The
//! resource policy has syntax errors.", this service's Smithy model) either way, under the
//! sentence for WHAT the document failed to be:
//!
//! * a document that is no policy document AT ALL — text that is not JSON, a policy that is
//!   not an object, a policy-language version that does not exist, something that is not a
//!   statement where a statement belongs, a statement naming no principal at all, a statement
//!   naming a principal by a PATTERN rather than by an identity
//!   ([`names_a_patterned_policy_principal`]) — failed the
//!   language's SYNTAX ([`super::MALFORMED_POLICY_MESSAGE`]);
//! * a document that IS a policy, whose statements leave out another element they are made of,
//!   is refused for the ELEMENT ([`MISSING_POLICY_ELEMENT_MESSAGE`]);
//! * a document whose statements name a principal the language reads but this service cannot
//!   grant to is refused for the PRINCIPAL
//!   ([`names_an_unsupported_attached_principal`], worded by
//!   [`super::VALIDATE_UNSUPPORTED_PRINCIPAL_MESSAGE`]).
//!
//! The grammar itself is the shared reading of the IAM JSON policy language
//! ([`::service_common::iam_policy::resource_policy_defect_of`]), so this service cannot come
//! to differ from another about which versions the language defines or which elements a
//! statement is made of; what is stated here is only which sentence each clause of it is
//! refused under. The REPORTING channel reads the same grammar through
//! [`super::parse_resource_policy`], which excuses the one clause that operation reports
//! rather than refuses.
//!
//! Two readings this service adds to that grammar rather than taking from it, because both are
//! THIS service's own answer about its own resource:
//!
//! * the RESOURCES a statement governs ([`every_statement_names_a_resource`]) — the shared
//!   grammar leaves that element out of what a resource-based policy must carry, and this
//!   service requires it: an attach that leaves it out is refused. It is required on the
//!   ATTACHING channel, where this service's answer is known; the validating channel reports
//!   the checks that operation documents and is left as it is, since what it answers for a
//!   document missing that element is not known here;
//! * the CASE an effect is stated in ([`defined_effect`]) — a document stating one of the two
//!   effects in another case is attached and is reported in the language's own case. The
//!   shared grammar compares the effect as written, and its neighbouring reading of an
//!   identity policy refuses a miscased effect outright
//!   ([`::service_common::iam_policy::PolicyValueDefect::MiscasedEffect`]), so the case is
//!   folded HERE, before the grammar is asked, rather than in the reading every service shares.

use ::serde_json::Value;

/// What a document whose statements leave out an element a statement is made of is refused
/// with: entirely fixed text, naming neither the element nor anything else the request
/// submitted.
pub const MISSING_POLICY_ELEMENT_MESSAGE: &str = "A required element is missing from the policy.";

/// Read a document an ATTACH would store as a policy document, or answer the sentence it is
/// refused with.
///
/// Everything a statement may carry beside the elements the grammar reads is passed through
/// untouched, so a document this emulator does not interpret is still stored and reported
/// whole.
pub fn parse_attached_resource_policy(document: &str) -> Result<Value, &'static str> {
    let parsed: Value =
        ::serde_json::from_str(document).map_err(|_| super::MALFORMED_POLICY_MESSAGE)?;
    if let Some(defect) =
        ::service_common::iam_policy::resource_policy_defect_of(&with_effects_cased(&parsed))
    {
        return Err(refusal_for(defect));
    }
    if !every_statement_names_a_resource(&parsed) {
        return Err(MISSING_POLICY_ELEMENT_MESSAGE);
    }
    Ok(parsed)
}

/// The element a statement states its effect in, and the one a policy holds its statements
/// in: the names the shared grammar reads them by
/// ([`::service_common::iam_policy::STATEMENT_ELEMENTS`]).
pub const EFFECT_ELEMENT: &str = "Effect";

/// The effect that GRANTS and the effect that DENIES, as the policy language writes them
/// ([`::service_common::iam_policy::POLICY_EFFECTS`] holds the two in that order), so the
/// readings that act on one of them name it rather than spelling it again.
pub const ALLOW_EFFECT: &str = ::service_common::iam_policy::POLICY_EFFECTS[0];
pub const DENY_EFFECT: &str = ::service_common::iam_policy::POLICY_EFFECTS[1];

/// The case the policy language writes the effect `stated` in, or `None` for a value that
/// states neither of the two effects it defines.
///
/// `Allow` and `Deny` are those two ([`::service_common::iam_policy::POLICY_EFFECTS`]), and
/// this service reads WHICH of them a statement states without case — the same reading its
/// other judgements of an effect make, the broad-access and lock-out checks over a
/// statement's effect — so a statement writing one of them in another case states that
/// effect rather than none. A statement stating anything else states neither, whatever its
/// case.
///
/// A FIXED POINT: a value already written in the language's own case is written again
/// unchanged, which is what lets the attached document be rendered through it.
#[must_use]
pub fn defined_effect(stated: &str) -> Option<&'static str> {
    ::service_common::iam_policy::POLICY_EFFECTS
        .into_iter()
        .find(|defined| defined.eq_ignore_ascii_case(stated))
}

/// `policy` with every statement's effect written in the case the policy language writes it
/// in ([`defined_effect`]), which is the document the grammar is asked about: a document
/// stating its effect in another case is not a document missing its effect.
///
/// A rendering used for that question alone: what an attach stores and what a read reports is
/// decided by [`super::attached_resource_policy`].
#[must_use]
pub fn with_effects_cased(policy: &Value) -> Value {
    let cased: Vec<Value> = ::service_common::iam_policy::statements(policy)
        .into_iter()
        .map(|statement| {
            let defined = statement
                .get(EFFECT_ELEMENT)
                .and_then(Value::as_str)
                .and_then(defined_effect);
            let mut statement = statement.clone();
            if let (Some(members), Some(defined)) = (statement.as_object_mut(), defined) {
                members.insert(EFFECT_ELEMENT.to_string(), Value::String(defined.to_string()));
            }
            statement
        })
        .collect();
    let mut asked = policy.clone();
    if let Some(members) = asked.as_object_mut() {
        members.insert(
            ::service_common::iam_policy::REQUIRED_POLICY_ELEMENT.to_string(),
            Value::Array(cased),
        );
    }
    asked
}

/// The statement elements that name the RESOURCES a statement governs: the element itself and
/// its complement, as the policy language spells them
/// ([`::service_common::iam_policy::STATEMENT_ELEMENTS`]).
const RESOURCE_ELEMENTS: [&str; 2] = ["Resource", "NotResource"];

/// Whether every statement of `policy` names the resources it governs.
///
/// A statement of a policy ATTACHED to a secret states which of that secret's resources its
/// effect reaches, so the element is one the statement is made of: a statement naming none
/// leaves it out, whichever other elements it carries. Either spelling names resources, and
/// a present element that names no value names none at all — the same reading the grammar
/// makes of the other value-bearing elements.
fn every_statement_names_a_resource(policy: &Value) -> bool {
    ::service_common::iam_policy::statements(policy)
        .into_iter()
        .all(|statement| {
            RESOURCE_ELEMENTS
                .into_iter()
                .filter_map(|element| statement.get(element))
                .any(|element| {
                    ::service_common::iam_policy::element_values(element)
                        .iter()
                        .any(|value| !value.is_empty())
                })
        })
}

/// The sentence one clause of the grammar is refused under.
fn refusal_for(defect: ::service_common::iam_policy::PolicyDefect) -> &'static str {
    use ::service_common::iam_policy::PolicyDefect;
    match defect {
        // There is no policy document here to leave an element out of — and a statement
        // naming no principal at all is such a document: a resource policy IS a grant to
        // principals, so a statement naming none describes no grant the language can read,
        // which is the sentence the validating channel states for the same condition
        // ([`super::parse_resource_policy`]) and what the recorded refusal of such an attach
        // carries.
        PolicyDefect::NotJson
        | PolicyDefect::NotAnObject
        | PolicyDefect::UnsupportedVersion
        | PolicyDefect::StatementNotAnObject
        | PolicyDefect::MissingPrincipal => super::MALFORMED_POLICY_MESSAGE,
        // A policy document whose statements are incomplete: the statements themselves, the
        // effect one states or the actions it covers.
        PolicyDefect::NoStatement | PolicyDefect::MissingEffect | PolicyDefect::MissingAction => {
            MISSING_POLICY_ELEMENT_MESSAGE
        }
    }
}

/// Whether a statement of `policy` names a principal the policy language READS but this
/// service cannot grant to or deny.
///
/// A principal is named under a TYPE, and each type has its own forms — an account, an IAM
/// or STS identity, a service's principal name, an identity provider, a canonical user —
/// which are the tree's one reading of them
/// ([`::service_common::iam_policy_principals::names_a_principal`]), so this service cannot
/// come to differ from another about what names a principal. A value outside its type's
/// forms, and a type the language does not define, denotes no identity any policy engine
/// could evaluate: an ARN that is well-formed but names something that is no identity at all
/// — a group, a policy, another service's resource — is such a value, and the document
/// carrying it is refused rather than attached.
///
/// A principal written as a bare string is read as a value of the `AWS` type, the way every
/// other reading this service makes of a principal element reads it
/// ([`super::names_an_unusable_policy_principal`]), so the wildcard and an identity's ARN are
/// both admitted in that form.
///
/// Weaker than that reading of SYNTAX, and asked after it: a value the language cannot read
/// as a principal at all leaves the document unparseable, which is the syntax failure.
#[must_use]
pub fn names_an_unsupported_attached_principal(policy: &Value) -> bool {
    ::service_common::iam_policy::statements(policy)
        .into_iter()
        .flat_map(|statement| {
            ::service_common::iam_policy_principals::PRINCIPAL_STATEMENT_ELEMENTS
                .into_iter()
                .filter_map(|element| statement.get(element))
                .collect::<Vec<&Value>>()
        })
        .any(names_an_unsupported_principal)
}

/// [`names_an_unsupported_attached_principal`] for one principal element, however it is
/// written: the typed map the language defines, the bare string, or a list of either.
fn names_an_unsupported_principal(principal: &Value) -> bool {
    match principal {
        Value::String(value) => !::service_common::iam_policy_principals::names_a_principal(
            super::AWS_PRINCIPAL_TYPE,
            value,
        ),
        Value::Array(items) => items.iter().any(names_an_unsupported_principal),
        Value::Object(types) => types.iter().any(|(principal_type, named)| {
            let values = ::service_common::iam_policy::element_values(named);
            values.is_empty()
                || values.iter().any(|value| {
                    !::service_common::iam_policy_principals::names_a_principal(
                        principal_type,
                        value,
                    )
                })
        }),
        // Neither form: a number, a flag or nothing at all names no principal.
        _ => true,
    }
}

/// Whether a statement of `policy` names a principal by a PATTERN rather than by an
/// identity.
///
/// The wildcard stands for every principal, and it does so only as the WHOLE identifier:
/// "you cannot use a wildcard to match part of a principal name or ARN" (the IAM User
/// Guide's `Principal` element). An identifier that merely CARRIES a wildcard character —
/// an account field written as `*`, a role path ending in one — therefore names neither
/// every principal nor one, so the policy language reads no principal in it at all: the
/// DOCUMENT failed to be a policy document, and the refusal is the sentence for that
/// ([`super::MALFORMED_POLICY_MESSAGE`]) — the same sentence text that is not JSON
/// carries, on the attaching channel and the validating one alike.
///
/// Asked BEFORE the two readings of WHICH identity a principal names
/// ([`super::names_an_unusable_policy_principal`] and
/// [`names_an_unsupported_attached_principal`]): those judge an identifier that names an
/// identity, and one of theirs that names no identity this service can grant to or deny is
/// the unsupported principal.
#[must_use]
pub fn names_a_patterned_policy_principal(policy: &Value) -> bool {
    ::service_common::iam_policy::statements(policy)
        .into_iter()
        .flat_map(|statement| {
            ::service_common::iam_policy_principals::PRINCIPAL_STATEMENT_ELEMENTS
                .into_iter()
                .filter_map(|element| statement.get(element))
                .collect::<Vec<&Value>>()
        })
        .any(names_a_patterned_principal)
}

/// [`names_a_patterned_policy_principal`] for one principal element, however it is written:
/// the typed map, the untyped identifier, or a list of either.
fn names_a_patterned_principal(principal: &Value) -> bool {
    match principal {
        Value::String(value) => {
            value != super::POLICY_WILDCARD && value.contains(POLICY_PATTERN_CHARACTERS)
        }
        Value::Array(items) => items.iter().any(names_a_patterned_principal),
        Value::Object(types) => types.values().any(names_a_patterned_principal),
        // A value that is no principal element at all names no pattern either: it names no
        // value for the grammar, which is that reading's own clause
        // ([`::service_common::iam_policy::PolicyDefect::MissingPrincipal`]).
        _ => false,
    }
}

/// The characters the policy language matches a PATTERN of values with: any run of them
/// (`*`) and any single one (`?`), as the IAM User Guide states them for the elements that
/// take a pattern. An identifier carrying either names a set rather than an identity.
const POLICY_PATTERN_CHARACTERS: [char; 2] = ['*', '?'];

#[cfg(test)]
mod tests {
    use super::*;

    /// Which sentence an attach refuses a document with, over the clauses of the grammar: the
    /// text's own form, the policy-language version, the statement list, and each element one
    /// statement is made of (stated, left out, and named empty).
    #[test]
    fn a_refused_attach_names_what_the_document_failed_to_be() {
        // (case, document, the sentence it is refused with)
        let rows: [(&str, String, Option<&str>); 18] = [
            (
                "a well-formed policy",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                None,
            ),
            (
                "a policy stating its effect in another case",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "allow",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                None,
            ),
            (
                "a policy denying in another case",
                ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "DENY",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                None,
            ),
            (
                "a policy stating its one statement as an object, under every complement",
                ::serde_json::json!({
                    "Statement": {
                        "Effect": "Deny",
                        "NotPrincipal": {"AWS": "*"},
                        "NotAction": "secretsmanager:DeleteSecret",
                        "NotResource": "arn:aws:secretsmanager:us-west-2:123456789012:secret:other",
                    },
                })
                .to_string(),
                None,
            ),
            (
                "text that is not JSON",
                "not a policy at all".to_string(),
                Some(super::super::MALFORMED_POLICY_MESSAGE),
            ),
            (
                "JSON that is not an object",
                ::serde_json::json!(["Statement"]).to_string(),
                Some(super::super::MALFORMED_POLICY_MESSAGE),
            ),
            (
                "a policy-language version that does not exist",
                ::serde_json::json!({
                    "Version": "2020-01-01",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(super::super::MALFORMED_POLICY_MESSAGE),
            ),
            (
                "a statement that is not an object",
                ::serde_json::json!({"Statement": ["Allow"]}).to_string(),
                Some(super::super::MALFORMED_POLICY_MESSAGE),
            ),
            (
                "no statement element at all",
                ::serde_json::json!({"Version": "2012-10-17"}).to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement list holding nothing",
                ::serde_json::json!({"Statement": []}).to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement stating no effect",
                ::serde_json::json!({
                    "Statement": [{
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement stating an effect the language does not define",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Maybe",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement naming no action",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement whose action element names nothing",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": [],
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement naming no principal",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(super::super::MALFORMED_POLICY_MESSAGE),
            ),
            (
                "a statement whose principal element names nobody",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                })
                .to_string(),
                Some(super::super::MALFORMED_POLICY_MESSAGE),
            ),
            (
                "a statement naming no resource",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                    }],
                })
                .to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
            (
                "a statement whose resource element names nothing",
                ::serde_json::json!({
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"AWS": "*"},
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": [],
                    }],
                })
                .to_string(),
                Some(MISSING_POLICY_ELEMENT_MESSAGE),
            ),
        ];

        for (case, document, refused_with) in rows {
            let read = parse_attached_resource_policy(&document);
            match refused_with {
                None => assert!(
                    read.is_ok(),
                    "case {case:?}: expected {document} to read as a policy, got {read:?}"
                ),
                Some(message) => assert_eq!(
                    read.err(),
                    Some(message),
                    "case {case:?}: expected {document} to be refused with {message:?}"
                ),
            }
        }
    }

    /// Which principal elements name a PATTERN rather than an identity, over the forms a
    /// principal is written in (the typed map, the untyped identifier, a list of either),
    /// over the principal type naming it, over where the wildcard sits in the identifier
    /// (the whole of it, the account field, a resource name, inside a name, the end of
    /// one), and over which wildcard character it is.
    #[test]
    fn a_principal_naming_a_pattern_is_told_from_one_naming_an_identity() {
        let identity = "arn:aws:iam::000000000000:role/reader";
        // (case, the principal element, whether it names a pattern)
        let rows: [(&str, ::serde_json::Value, bool); 14] = [
            ("an identity's ARN", ::serde_json::json!({"AWS": identity}), false),
            ("an account id", ::serde_json::json!({"AWS": "000000000000"}), false),
            ("the wildcard under the account type", ::serde_json::json!({"AWS": "*"}), false),
            ("the untyped wildcard", ::serde_json::json!("*"), false),
            ("a bare name, which names no identity either", ::serde_json::json!({"AWS": "reader"}), false),
            ("a service principal", ::serde_json::json!({"Service": "lambda.amazonaws.com"}), false),
            (
                "an ARN whose account field is the wildcard",
                ::serde_json::json!({"AWS": "arn:aws:iam::*:root"}),
                true,
            ),
            (
                "an ARN whose resource name is the wildcard",
                ::serde_json::json!({"AWS": "arn:aws:iam::000000000000:role/*"}),
                true,
            ),
            (
                "a wildcard inside a resource name",
                ::serde_json::json!({"AWS": "arn:aws:iam::000000000000:role/app-*-reader"}),
                true,
            ),
            (
                "the single-character wildcard inside a resource name",
                ::serde_json::json!({"AWS": "arn:aws:iam::000000000000:role/reade?"}),
                true,
            ),
            ("an account id written as a pattern", ::serde_json::json!({"AWS": "0000*"}), true),
            (
                "a patterned identifier among identities",
                ::serde_json::json!({"AWS": [identity, "arn:aws:iam::*:root"]}),
                true,
            ),
            (
                "a patterned service principal",
                ::serde_json::json!({"Service": "*.amazonaws.com"}),
                true,
            ),
            ("a patterned untyped identifier", ::serde_json::json!("arn:aws:iam::*:root"), true),
        ];

        for (case, principal, patterned) in rows {
            for element in ::service_common::iam_policy_principals::PRINCIPAL_STATEMENT_ELEMENTS {
                let policy = ::serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        element: principal.clone(),
                        "Action": "secretsmanager:GetSecretValue",
                        "Resource": "*",
                    }],
                });
                let read = names_a_patterned_policy_principal(&policy);
                assert_eq!(
                    read, patterned,
                    "case {case:?} under {element}: expected names_a_patterned_policy_principal \
                     {patterned}, got {read} for {policy}"
                );
            }
        }
    }
}
