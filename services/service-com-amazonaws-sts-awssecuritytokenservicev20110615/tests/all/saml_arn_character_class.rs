// SPDX-License-Identifier: CC0-1.0

//! The ARN members of the SAML exchange are read as ARNs BEFORE the provider they name is
//! resolved.
//!
//! RULE: `AssumeRoleWithSAML` reads `RoleArn` and `PrincipalArn` first against what their
//! modelled type admits — a value outside its character class is refused by the boundary walk,
//! which states the constraint clause naming that member and the requirement it failed — and
//! then against the resource form each member documents, where a value the type admits that
//! names no resource of that form is refused with the fixed sentence AWS words for that class:
//! one sentence for the provider the request names, and the sentence about the request's own
//! ARN for a value that names no role. Both refusals are HTTP 400 `ValidationError`, and both
//! are answered ahead of resolving the SAML provider and ahead of reading the presented
//! authentication response, so a value that is no ARN is never reported as the absent-provider
//! class or as identity material the exchange could not act on.
//!
//! The rows differ along what the rule generalises over: WHICH character the value carries and
//! which side of the modelled class it is on (the C0 controls the class does not name, against
//! the whitespace it does, the character just past the printable run and the C1 controls, all
//! three of which the class admits as the type writes it), WHERE in the ARN it sits (the name,
//! the resource type, the account, the partition), and which MEMBER carries it. The controls
//! that pin the ORDERING are the same ARNs with the offending character removed: one naming a
//! provider this account really registered, which is served, and one naming a provider it does
//! not hold, which is the absent-provider class. The length bounds of these members are rows
//! of `super::assume_role_family_input_validation`.
//!
//! Every row drives the real path end to end on one shared engine: the provider and the role
//! are registered through IAM's own operations, the response is signed here with that
//! provider's key, and the call is made UNSIGNED, as a SAML client holding no Amazon Web
//! Services credential makes it.

use super::saml_federation::{
    audience_condition, create_saml_provider, create_saml_role, emulator_with_iam, exchange,
    saml_assertion, IdentityProvider, Response, PROVIDER_NOT_FOUND_MESSAGE,
};
use super::saml_relayed_refusal::{relayed_request_id, MANIFEST_NOT_FOUND_EXCEPTION};
use super::sts_sessions::{element, emulator_account, member};

/// The code and status STS answers a value it refused on the input with, whichever stage
/// refused it.
const VALIDATION_ERROR: &str = "ValidationError";
const CLIENT_ERROR_STATUS: u16 = 400;

/// The modelled error reserved for identity material the exchange could not act on: the class
/// an absent provider earns, and the one no malformed ARN may earn.
const INVALID_IDENTITY_TOKEN: &str = "InvalidIdentityToken";

/// The fixed sentence AWS words each of these classes with: one sentence for the provider ARN
/// the request names, and one about the request's ARN for a value that names no role.
const INVALID_PRINCIPAL_ARN: &str = "Principal ARN is invalid";
const INVALID_REQUEST_ARN: &str = "Request ARN is invalid";

/// The member paths the boundary walk names these two members by, in the model's own member
/// casing.
const ROLE_ARN_PATH: &str = "roleArn";
const PRINCIPAL_ARN_PATH: &str = "principalArn";

/// The requirement a value outside the ARN type's character class failed, as the constraint
/// clause states it: the type's `@pattern` without its anchors.
///
/// Source: `arnType`'s `@pattern`
/// (`smithy_query(query="shape",shape="arnType",model_path="services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json")`),
/// the type both ARN members of this operation target.
const ARN_PATTERN_REQUIREMENT: &str = concat!(
    "Member must satisfy regular expression pattern: ",
    r"[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+"
);

/// Characters OUTSIDE the class that pattern admits, each with the reason it is outside: the
/// C0 controls other than the tab, line feed and carriage return the pattern names, which are
/// the characters below every range it opens — an escape in a character class is FOUR hex
/// digits to the engines that read these patterns, so the last range is written over `\u1000`,
/// `0-\u10FF` and `F`, and the two-ended one there opens at `0` (U+0030).
const OUTSIDE_THE_CLASS: &[(char, &str)] = &[
    ('\u{1}', "a C0 control the class does not name"),
    ('\u{B}', "the vertical tab, which the class does not name"),
    ('\u{1F}', "the C0 control just below the printable run"),
];

/// Characters the class ADMITS that no name of the resources these members address may carry:
/// the tab and the space the pattern names, the character just past the printable run, and the
/// C1 controls — each of them inside the `0`-to-`\u10FF` range that pattern's last escapes are
/// read as ([`OUTSIDE_THE_CLASS`]) or named outright, so the member's own reading of the ARN
/// is what refuses them.
///
/// Source: the same `@pattern` for the admitted side, and for the names IAM's own
/// `SAMLProviderNameType` (`^[\w._-]+$`) and `roleNameType` (`^[\w+=,.@-]+$`)
/// (`smithy_query(query="shape",shape="SAMLProviderNameType,roleNameType"` against that
/// service's model).
const ADMITTED_BUT_NO_NAME: &[(char, &str)] = &[
    ('\u{9}', "the tab the class names"),
    ('\u{20}', "the space the class names"),
    ('\u{7F}', "the character just past the printable run"),
    ('\u{80}', "the first C1 control"),
    ('\u{9F}', "the last C1 control"),
];

/// What a row expects of the exchange.
enum Expected {
    /// Refused by the boundary walk: the constraint clause naming this member path and the
    /// requirement the value failed.
    Constraint(&'static str),
    /// Refused by the service's own reading of the member: exactly this sentence.
    Sentence(&'static str),
    /// Refused as the absent-provider class: the fixed sentence followed by the envelope of
    /// the manifest lookup that found nothing.
    ProviderNotFound,
    /// Served: a session of the role the request named.
    Federated,
}

/// Every refusal row: the status, the code, the exact message and no credential.
fn assert_refused(case: &str, status: u16, body: &str, code: &str, message: &str) {
    assert_eq!(
        status, CLIENT_ERROR_STATUS,
        "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
    );
    assert_eq!(
        element(body, "Code").as_deref(),
        Some(code),
        "case {case:?}: expected <Code>{code}</Code>, got {body}"
    );
    let stated = member(case, body, "Message").replace("&amp;", "&");
    assert_eq!(
        stated, message,
        "case {case:?}: expected {message:?}, got {stated:?}"
    );
    assert!(
        element(body, "Credentials").is_none(),
        "case {case:?}: a refused exchange must vend no credential, got {body}"
    );
}

/// The constraint clause AWS states for `value` at `member_path`, with the value as the
/// envelope's text node carries it ([`as_xml_text`]).
fn constraint_clause(member_path: &str, value: &str) -> String {
    format!(
        "1 validation error detected: Value '{}' at '{member_path}' failed to satisfy \
         constraint: {ARN_PATTERN_REQUIREMENT}",
        as_xml_text(value)
    )
}

/// `value` as the XML text node of an error message carries it: a C0 control other than the
/// tab, line feed and carriage return XML names is no character an XML 1.0 document can carry
/// at all, so the envelope writes the replacement character in its place; every other
/// character arrives as itself.
fn as_xml_text(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character < '\u{20}' && !matches!(character, '\t' | '\n' | '\r') {
                char::REPLACEMENT_CHARACTER
            } else {
                character
            }
        })
        .collect()
}

#[tokio::test]
async fn the_saml_exchange_reads_its_arn_members_before_it_resolves_the_provider() {
    let (router, _engine) = emulator_with_iam();
    let provider = IdentityProvider::mint("https://idp.example.test/saml");
    let provider_name = "corp-idp";
    let provider_arn = create_saml_provider(&router, provider_name, &provider).await;
    let role_name = "saml-arn-class";
    let role_arn = create_saml_role(&router, role_name, &provider_arn, audience_condition()).await;
    // The genuine identity material of every row: a response this provider really signed for
    // the pair the registered ARNs name, so no row is refused for anything about the response
    // and a row refused at all is refused for its ARNs alone.
    let assertion = saml_assertion(
        &provider,
        &Response::valid(&provider, &role_arn, &provider_arn),
    );
    let account = emulator_account();
    // A provider ARN of a name this account registered nothing under: the well-formed value
    // the absent-provider class is reserved for.
    let unregistered_provider_arn = format!("arn:aws:iam::{account}:saml-provider/other-idp");

    // One row: the case, the `RoleArn`, the `PrincipalArn`, and what the rule answers.
    let mut rows: Vec<(String, String, String, Expected)> = vec![
        (
            // The control the ordering is read from: the very ARNs the rows below alter, with
            // nothing offending in them, name a provider this account holds and are served.
            "the registered ARNs, with nothing offending in them".to_string(),
            role_arn.clone(),
            provider_arn.clone(),
            Expected::Federated,
        ),
        (
            // The other control: a well-formed provider ARN the account holds no record of is
            // the absent-provider class, which is what no row below may answer.
            "a well-formed provider ARN the account registered nothing for".to_string(),
            role_arn.clone(),
            unregistered_provider_arn,
            Expected::ProviderNotFound,
        ),
    ];

    // A character outside the modelled class, at either member: the boundary walk refuses it
    // and names the member it read, whatever the account holds under the legal spelling.
    for (character, why) in OUTSIDE_THE_CLASS {
        let code_point = *character as u32;
        rows.push((
            format!("a provider name ending in {why} (U+{code_point:04X})"),
            role_arn.clone(),
            format!("{provider_arn}{character}"),
            Expected::Constraint(PRINCIPAL_ARN_PATH),
        ));
        rows.push((
            format!("a role name ending in {why} (U+{code_point:04X})"),
            format!("{role_arn}{character}"),
            provider_arn.clone(),
            Expected::Constraint(ROLE_ARN_PATH),
        ));
    }

    // A character the modelled class admits that names no resource of the form the member
    // documents: the service's own reading of that member refuses it, with that member's
    // sentence, before the provider is resolved.
    for (character, why) in ADMITTED_BUT_NO_NAME {
        let code_point = *character as u32;
        rows.push((
            format!("a provider name ending in {why} (U+{code_point:04X})"),
            role_arn.clone(),
            format!("{provider_arn}{character}"),
            Expected::Sentence(INVALID_PRINCIPAL_ARN),
        ));
        rows.push((
            format!("a provider name carrying {why} inside it (U+{code_point:04X})"),
            role_arn.clone(),
            format!("arn:aws:iam::{account}:saml-provider/corp{character}idp"),
            Expected::Sentence(INVALID_PRINCIPAL_ARN),
        ));
        rows.push((
            format!("a role name ending in {why} (U+{code_point:04X})"),
            format!("{role_arn}{character}"),
            provider_arn.clone(),
            Expected::Sentence(INVALID_REQUEST_ARN),
        ));
    }

    // WHERE such a character sits: the ACCOUNT the ARN names and the RESOURCE TYPE it
    // addresses are read as well, so a value carrying one outside the trailing name is refused
    // on the input just the same — a SAML provider is a resource an account registers, so its
    // ARN's account field is an account id, and a value whose account field is not one names no
    // provider any account could hold. Whichever way a role ARN fails to name a role, the
    // sentence is the one about the request's ARN.
    let del = '\u{7F}';
    rows.extend([
        (
            "a provider ARN whose account segment carries an admitted control character"
                .to_string(),
            role_arn.clone(),
            format!("arn:aws:iam::{account}{del}:saml-provider/{provider_name}"),
            Expected::Sentence(INVALID_PRINCIPAL_ARN),
        ),
        (
            "a provider ARN whose resource type carries an admitted control character"
                .to_string(),
            role_arn.clone(),
            format!("arn:aws:iam::{account}:saml{del}-provider/{provider_name}"),
            Expected::Sentence(INVALID_PRINCIPAL_ARN),
        ),
        (
            "a role ARN whose account segment carries an admitted control character".to_string(),
            format!("arn:aws:iam::{account}{del}:role/{role_name}"),
            provider_arn.clone(),
            Expected::Sentence(INVALID_REQUEST_ARN),
        ),
        (
            "a role ARN whose resource type carries an admitted control character".to_string(),
            format!("arn:aws:iam::{account}:ro{del}le/{role_name}"),
            provider_arn.clone(),
            Expected::Sentence(INVALID_REQUEST_ARN),
        ),
        (
            // Both members offending: the role ARN is read first, so its class is the one the
            // caller is told about.
            "both ARN members carrying an admitted control character".to_string(),
            format!("{role_arn}{del}"),
            format!("{provider_arn}{del}"),
            Expected::Sentence(INVALID_REQUEST_ARN),
        ),
    ]);

    for (case, role, principal, expected) in rows {
        let case = case.as_str();
        let (status, body) = exchange(&router, &role, &principal, &assertion).await;
        match expected {
            Expected::Constraint(member_path) => {
                let offending = if member_path == ROLE_ARN_PATH {
                    &role
                } else {
                    &principal
                };
                let expected = constraint_clause(member_path, offending);
                assert_refused(case, status, &body, VALIDATION_ERROR, &expected);
            }
            Expected::Sentence(message) => {
                assert_refused(case, status, &body, VALIDATION_ERROR, message);
            }
            Expected::ProviderNotFound => {
                assert_eq!(
                    status, CLIENT_ERROR_STATUS,
                    "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
                );
                assert_eq!(
                    element(&body, "Code").as_deref(),
                    Some(INVALID_IDENTITY_TOKEN),
                    "case {case:?}: expected <Code>{INVALID_IDENTITY_TOKEN}</Code>, got {body}"
                );
                let stated = member(case, &body, "Message").replace("&amp;", "&");
                relayed_request_id(
                    case,
                    &stated,
                    PROVIDER_NOT_FOUND_MESSAGE,
                    MANIFEST_NOT_FOUND_EXCEPTION,
                );
            }
            Expected::Federated => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the exchange to be served, got {status} {body}"
                );
                let assumed_role_arn =
                    format!("arn:aws:sts::{account}:assumed-role/{role_name}/saml-federated");
                assert_eq!(
                    element(&body, "Arn").as_deref(),
                    Some(assumed_role_arn.as_str()),
                    "case {case:?}: expected the assumed-role ARN {assumed_role_arn}, got {body}"
                );
                assert!(
                    !member(case, &body, "AccessKeyId").is_empty(),
                    "case {case:?}: expected the session's own credential, got {body}"
                );
            }
        }
    }
}
