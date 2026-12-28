// SPDX-License-Identifier: CC0-1.0

//! The AUDIENCE a trust policy has to bind an Amazon Cognito Identity federation to, and how
//! IAM refuses one that binds it to none.
//!
//! An identity pool assumes a role by federating the Amazon Cognito Identity principal
//! ([`COGNITO_IDENTITY_FEDERATED_PRINCIPAL`]) for the web-identity assume, and the pool a
//! federated session came from is published as the audience of that provider
//! ([`audience_condition_key`]). A statement that allows the web-identity assume to that
//! principal and states no condition over its audience therefore admits an assume from ANY
//! identity pool, of any account: "the trust policies of these roles … must contain the
//! cognito-identity.amazonaws.com:aud condition key to restrict role assumption to users from
//! your intended identity pools. A policy that trusts Amazon Cognito identity pools without
//! this condition creates a risk that a user from an unintended identity pool can assume the
//! role" (`AssumeRoleWithWebIdentity$RoleArn`, the STS model). IAM refuses such a document with
//! the modelled `MalformedPolicyDocumentException` (awsQuery code `MalformedPolicyDocument`,
//! HTTP 400) and the sentence [`trust_policy_missing_audience_condition`], and nothing is
//! written.
//!
//! This is the ONE definition of the rule, shared by every operation that WRITES a role's
//! trust policy — `CreateRole`, `UpdateAssumeRolePolicy` and `AcquireRole`, which renders one
//! from a role template — so a document one of them refuses is refused by the others. It is
//! read AFTER the clauses that decide whether the text is a policy at all and what its
//! principals DENOTE, because it asks what an admitted statement is NARROWED by.
//!
//! What is read, and nothing else:
//!
//! * the statement's `Effect`, since only an `Allow` grants the assume this clause is about —
//!   a `Deny` naming the provider takes trust away and needs no audience;
//! * the `Principal.Federated` values, read as the policy language reads a value-bearing
//!   element — one string or a list of them
//!   (`::service_common::iam_policy::element_values`) — under the `Federated` type, one of the
//!   four the language keys a principal map by
//!   (`::service_common::iam_policy_principals::PRINCIPAL_TYPES`), and compared
//!   case-insensitively the way a DNS-style provider name is;
//! * the `Action` values, read as the policy language reads an action — a pattern whose `*`
//!   stands for any run of characters, compared case-insensitively
//!   (`::service_common::iam_authorization::wildcard_match`), so a statement naming the family
//!   through `sts:*` is as much a grant of the web-identity assume as one naming it in full;
//! * the KEYS inside the statement's `Condition` clauses, and no part of the clause's own name,
//!   through the tree's one reading of that question
//!   (`::service_common::iam_authorization::names_condition_key`): a clause is named after the
//!   OPERATOR — with the set qualifier and the `IfExists` spelling it may carry — while the key
//!   is the name inside it, so a `ForAnyValue:StringLike` over the audience key binds the trust
//!   as much as a `StringEquals` does, and so does an operator that states a comparison this
//!   clause never asks about. Which operators NARROW a value is not read here at all: a clause
//!   naming the audience key is read as binding the federation, so a `Null` clause over it —
//!   which asserts the key is absent — is accepted too. The reading is under-inclusive on
//!   purpose (see below).
//!
//! A statement that states the grant through the COMPLEMENT of an action (`NotAction`) is not
//! read here: what such an element covers is every action outside its values, which no audience
//! condition is required for by anything AWS publishes, and refusing one would refuse a
//! document AWS accepts. The reading is deliberately that way round — under-inclusive rather
//! than over-inclusive — for the same reason the service-principal catalog beside it is
//! ([`super::trust_policy_principals`]).

#[allow(unused_imports)]
use super::*;

/// The provider an Amazon Cognito identity pool federates a role assume under, as a trust
/// policy's `Principal.Federated` names it, and the provider the audience condition key below
/// is named after.
pub const COGNITO_IDENTITY_FEDERATED_PRINCIPAL: &str = "cognito-identity.amazonaws.com";

/// The STS action an identity pool takes the role on with: the web-identity form of the
/// assume, which is the one this clause is about.
pub const WEB_IDENTITY_ASSUME_ACTION: &str = "sts:AssumeRoleWithWebIdentity";

/// The suffix a web-identity provider's AUDIENCE condition key is named with: the provider's
/// own name followed by it, which for Amazon Cognito Identity is the key that names the
/// identity pool a session came from.
pub const AUDIENCE_CONDITION_KEY_SUFFIX: &str = ":aud";

/// The audience condition key of `provider`: `<provider>:aud`, the key a statement narrows a
/// federation of that provider to one audience with.
#[must_use]
pub fn audience_condition_key(provider: &str) -> String {
    format!("{provider}{AUDIENCE_CONDITION_KEY_SUFFIX}")
}

/// The sentence IAM refuses a trust policy that federates `provider` for the web-identity
/// assume without narrowing it to an audience with.
///
/// RECORDED wording — neither this service's model nor its documentation states the sentence —
/// and it carries the rule a caller has to satisfy: the trust the document states has to be
/// EVALUATED over that provider's audience condition key, under one of the string comparisons
/// that can bind it — `StringEquals`, `StringLike` or `StringEqualsIgnoreCase` — to something
/// narrower than every audience. Fixed text apart from its one variable part — the provider as the SUBMITTED
/// document spelled it, which the condition key is named after — so a caller is told which
/// federation was refused and which operators would bind it.
#[must_use]
pub fn trust_policy_missing_audience_condition(provider: &str) -> String {
    format!(
        "Trust policy with trusted principal {provider} must evaluate, using \
         {AUDIENCE_BINDING_OPERATORS}, {} which is not scoped to all.",
        audience_condition_key(provider)
    )
}

/// The string comparisons the refusal above names as the ones that can bind a web-identity
/// federation to an audience, in the order it lists them.
const AUDIENCE_BINDING_OPERATORS: &str = "StringEquals, StringLike or StringEqualsIgnoreCase";

/// The provider a statement of `document` federates for the web-identity assume WITHOUT
/// narrowing it to an audience, as the document wrote it — and `None` when every such
/// statement is narrowed, and for a text that is no policy at all.
///
/// Only Amazon Cognito Identity's own federation is judged
/// ([`COGNITO_IDENTITY_FEDERATED_PRINCIPAL`]): it is the federation whose audience names an
/// identity pool, and the one AWS publishes this requirement for. A `document` that is no
/// policy names no statement here: that is the grammar's own clause
/// ([`super::trust_policy_document_defect`]), which the operations read first.
#[must_use]
pub fn trust_policy_federation_without_audience(document: &str) -> Option<String> {
    let statements = match super::policy_statements(document) {
        Ok(::serde_json::Value::Array(entries)) => entries,
        Ok(single) => vec![single],
        Err(_) => return None,
    };
    statements
        .iter()
        .find_map(federation_without_audience_in_statement)
}

/// The provider ONE statement federates for the web-identity assume without an audience
/// condition, if it does.
fn federation_without_audience_in_statement(statement: &::serde_json::Value) -> Option<String> {
    let members = statement.as_object()?;
    if !grants(members) || !grants_the_web_identity_assume(members) {
        return None;
    }
    let provider = federated_providers(members)
        .into_iter()
        .find(|named| named.eq_ignore_ascii_case(COGNITO_IDENTITY_FEDERATED_PRINCIPAL))?;
    let key = audience_condition_key(&provider);
    // Whether the statement names that key at all is the tree's one reading of the question
    // (`::service_common::iam_authorization::names_condition_key`), so this clause and every
    // evaluation of a document agree on what naming a condition key is.
    (!::service_common::iam_authorization::names_condition_key(statement, &key)).then_some(provider)
}

/// Whether the statement's `Effect` is the one that GRANTS — the only effect this clause is
/// about. A statement that names no effect at all states no grant either, which the grammar's
/// own clause reports ([`super::trust_policy_document_defect`]).
fn grants(statement: &::serde_json::Map<String, ::serde_json::Value>) -> bool {
    statement
        .get("Effect")
        .and_then(::serde_json::Value::as_str)
        .is_some_and(|effect| effect.eq_ignore_ascii_case("Allow"))
}

/// Whether the statement's `Action` element covers the web-identity assume, read as the policy
/// language reads an action.
fn grants_the_web_identity_assume(
    statement: &::serde_json::Map<String, ::serde_json::Value>,
) -> bool {
    statement
        .get("Action")
        .map(::service_common::iam_policy::element_values)
        .unwrap_or_default()
        .iter()
        .any(|named| {
            ::service_common::iam_authorization::wildcard_match(
                named,
                WEB_IDENTITY_ASSUME_ACTION,
                false,
            )
        })
}

/// The values the statement's `Principal` element names under the `Federated` type, in the
/// order the document writes them.
fn federated_providers(
    statement: &::serde_json::Map<String, ::serde_json::Value>,
) -> Vec<String> {
    statement
        .get("Principal")
        .and_then(::serde_json::Value::as_object)
        .and_then(|principal| principal.get(FEDERATED_PRINCIPAL_TYPE))
        .map(::service_common::iam_policy::element_values)
        .unwrap_or_default()
}

/// The principal TYPE a federated provider is named under: the policy language's own
/// `Federated`, named through the shared constant for it
/// (`::service_common::iam_policy_principals::FEDERATED_PRINCIPAL_TYPE`) so this module and
/// every other reader of a principal element spell it the one way.
const FEDERATED_PRINCIPAL_TYPE: &str =
    ::service_common::iam_policy_principals::FEDERATED_PRINCIPAL_TYPE;

#[cfg(test)]
mod tests {
    use super::*;

    /// A trust policy with one statement, written as a client sends one.
    fn trust(effect: &str, principal: &str, action: &str, condition: Option<&str>) -> String {
        let condition = condition
            .map(|condition| format!(",\"Condition\":{condition}"))
            .unwrap_or_default();
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"{effect}\",\
             \"Principal\":{principal},\"Action\":{action}{condition}}}]}}"
        )
    }

    /// The Cognito Identity federated principal, as a document names it.
    fn cognito() -> String {
        format!("{{\"Federated\":\"{COGNITO_IDENTITY_FEDERATED_PRINCIPAL}\"}}")
    }

    /// RULE: a statement that allows the web-identity assume to the Amazon Cognito Identity
    /// federated principal has to narrow it with that provider's audience condition key;
    /// nothing else in a trust policy is judged here.
    #[test]
    fn only_an_unaudienced_cognito_web_identity_grant_is_refused() {
        let pool = "us-east-1:00000000-0000-0000-0000-000000000000";
        let audience = audience_condition_key(COGNITO_IDENTITY_FEDERATED_PRINCIPAL);
        // The rows differ along what the rule generalises over: the effect, how the principal
        // and the action elements are written (one value, a list, a wildcard, another casing),
        // which provider is federated, which condition operator narrows the audience, and
        // whether the condition names the audience key at all.
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "the documented form: the audience pinned to one pool",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(&format!(
                        "{{\"StringEquals\":{{\"{audience}\":\"{pool}\"}}}}"
                    )),
                ),
                false,
            ),
            (
                "no condition at all",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    None,
                ),
                true,
            ),
            (
                "a condition over the authentication methods alone",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(
                        "{\"ForAnyValue:StringLike\":\
                         {\"cognito-identity.amazonaws.com:amr\":\"unauthenticated\"}}",
                    ),
                ),
                true,
            ),
            (
                "the audience stated under a set-qualified operator",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(&format!(
                        "{{\"ForAnyValue:StringLike\":{{\"{audience}\":\"{pool}\"}}}}"
                    )),
                ),
                false,
            ),
            (
                "the audience stated under the IfExists spelling",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(&format!(
                        "{{\"StringEqualsIfExists\":{{\"{audience}\":\"{pool}\"}}}}"
                    )),
                ),
                false,
            ),
            (
                "the audience excluded rather than pinned",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(&format!(
                        "{{\"StringNotEquals\":{{\"{audience}\":\"{pool}\"}}}}"
                    )),
                ),
                false,
            ),
            (
                "the audience key in another casing",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(
                        "{\"StringEquals\":\
                         {\"Cognito-Identity.Amazonaws.Com:AUD\":\"us-east-1:1\"}}",
                    ),
                ),
                false,
            ),
            (
                "the assume named through the service wildcard",
                trust("Allow", &cognito(), "\"sts:*\"", None),
                true,
            ),
            (
                "every action",
                trust("Allow", &cognito(), "\"*\"", None),
                true,
            ),
            (
                "the assume among a list of actions",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("[\"sts:TagSession\",\"{WEB_IDENTITY_ASSUME_ACTION}\"]"),
                    None,
                ),
                true,
            ),
            (
                "the principal named in another casing",
                trust(
                    "Allow",
                    "{\"Federated\":\"Cognito-Identity.AmazonAWS.com\"}",
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    None,
                ),
                true,
            ),
            (
                "the provider among a list of federated principals",
                trust(
                    "Allow",
                    &format!(
                        "{{\"Federated\":[\"accounts.google.com\",\
                         \"{COGNITO_IDENTITY_FEDERATED_PRINCIPAL}\"]}}"
                    ),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    None,
                ),
                true,
            ),
            (
                "another web-identity provider, which AWS asks no audience of",
                trust(
                    "Allow",
                    "{\"Federated\":\"accounts.google.com\"}",
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    None,
                ),
                false,
            ),
            (
                "a SAML provider federated for its own assume",
                trust(
                    "Allow",
                    "{\"Federated\":\"arn:aws:iam::000000000000:saml-provider/corp\"}",
                    "\"sts:AssumeRoleWithSAML\"",
                    None,
                ),
                false,
            ),
            (
                "the provider trusted for another STS action only",
                trust(
                    "Allow",
                    &cognito(),
                    "\"sts:TagSession\"",
                    None,
                ),
                false,
            ),
            (
                "the provider under the service principal type",
                trust(
                    "Allow",
                    &format!("{{\"Service\":\"{COGNITO_IDENTITY_FEDERATED_PRINCIPAL}\"}}"),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    None,
                ),
                false,
            ),
            (
                "a DENY of the unaudienced federation, which grants nothing",
                trust(
                    "Deny",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    None,
                ),
                false,
            ),
            (
                "an audienced grant beside an unaudienced one",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[\
                     {{\"Effect\":\"Allow\",\"Principal\":{},\
                     \"Action\":\"{WEB_IDENTITY_ASSUME_ACTION}\",\
                     \"Condition\":{{\"StringEquals\":{{\"{audience}\":\"{pool}\"}}}}}},\
                     {{\"Effect\":\"Allow\",\"Principal\":{},\
                     \"Action\":\"{WEB_IDENTITY_ASSUME_ACTION}\"}}]}}",
                    cognito(),
                    cognito()
                ),
                true,
            ),
            (
                "a Null clause over the audience key, which this reading admits",
                trust(
                    "Allow",
                    &cognito(),
                    &format!("\"{WEB_IDENTITY_ASSUME_ACTION}\""),
                    Some(&format!("{{\"Null\":{{\"{audience}\":\"true\"}}}}")),
                ),
                false,
            ),
            (
                "a document that is no policy at all",
                "not a policy".to_string(),
                false,
            ),
        ];

        for (case, document, expected) in rows {
            let refused = trust_policy_federation_without_audience(&document);
            assert_eq!(
                refused.is_some(),
                expected,
                "case {case:?}: expected refused={expected}, got {refused:?} for {document}"
            );
            if let Some(provider) = refused {
                assert!(
                    document.contains(&provider),
                    "case {case:?}: the refusal must name the provider the document wrote, got \
                     {provider:?}"
                );
            }
        }
    }

    /// RULE: the principal type this clause reads a provider under is the policy language's own
    /// `Federated`, taken from the shared constant rather than spelled again.
    #[test]
    fn the_federated_type_is_the_languages_own() {
        assert_eq!(
            FEDERATED_PRINCIPAL_TYPE, "Federated",
            "case \"the federated principal type\": expected the language's own spelling, got \
             {FEDERATED_PRINCIPAL_TYPE:?}"
        );
        assert!(
            ::service_common::iam_policy_principals::PRINCIPAL_TYPES
                .contains(&FEDERATED_PRINCIPAL_TYPE),
            "case \"the federated principal type\": expected one of the four principal types, \
             got {FEDERATED_PRINCIPAL_TYPE:?}"
        );
    }

    /// RULE: the refusal names the provider the document federated and that provider's own
    /// audience condition key, under the comparisons that can bind it, and nothing else of the
    /// request.
    #[test]
    fn the_refusal_names_the_provider_and_its_audience_key() {
        for provider in [
            COGNITO_IDENTITY_FEDERATED_PRINCIPAL,
            "Cognito-Identity.AmazonAWS.com",
            "accounts.google.com",
        ] {
            let message = trust_policy_missing_audience_condition(provider);
            let expected = format!(
                "Trust policy with trusted principal {provider} must evaluate, using \
                 StringEquals, StringLike or StringEqualsIgnoreCase, {provider}:aud which is \
                 not scoped to all."
            );
            assert_eq!(
                message, expected,
                "case {provider:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
