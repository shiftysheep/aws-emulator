// SPDX-License-Identifier: CC0-1.0

//! What an XML signature's digest and signature are computed over, and that the exchange is
//! served to a client holding no Amazon Web Services credential at all.
//!
//! RULE: a presented SAML authentication response is federated when its signature checks out
//! over the CANONICAL FORM of what it covers — the serialization the canonicalization its
//! reference names defines, which renders the namespace declarations a nested element INHERITS
//! from its ancestors and orders attributes by namespace and name — so a response any
//! conforming signer produced is exchanged whether or not the document it travels in happens to
//! be in that form already, and a document altered after signing is still refused. "Each
//! `Reference` … the data object is digested" after its transform chain, which ends in a
//! canonicalization (W3C "XML Signature Syntax and Processing" §4.3.3.2, "Canonical XML Version
//! 1.0" §2.2 and "Exclusive XML Canonicalization Version 1.0" §2), so those bytes — not the
//! document's own serialization of the element — are what a signer signed.
//!
//! Every row drives the real path end to end on ONE shared engine, with the provider and the
//! role registered through IAM's own operations and the exchange made UNSIGNED, the way a
//! browser or SDK holding no credential makes it: `AssumeRoleWithSAML` is modelled anonymous,
//! and the assertion the provider signed IS the credential.
//!
//! The rows differ along what the rule generalises over: whether the signed element re-declares
//! the namespace it is written in or inherits it, whether its attributes are in canonical order,
//! which canonicalization the signature names (the exclusive one, which renders only the
//! prefixes the element uses, and the inclusive one, which renders every declaration in scope),
//! whether the `SignedInfo` the document carries declares the signature namespace itself, and
//! whether the document was altered after it was signed. Each row states the canonical bytes
//! explicitly, as a signer's own library computes them, rather than asking this emulator what
//! they are.

use super::saml_federation::{
    audience_condition, create_saml_provider, create_saml_role, emulator_with_iam, exchange,
    IdentityProvider, AWS_SAML_ENDPOINT, SIGNATURE_INVALID_MESSAGE,
};
use super::sts_sessions::{element, member, now_secs};

/// The namespaces and algorithm identifiers the documents below are written in.
const PROTOCOL_NAMESPACE: &str = "urn:oasis:names:tc:SAML:2.0:protocol";
const ASSERTION_NAMESPACE: &str = "urn:oasis:names:tc:SAML:2.0:assertion";
const SIGNATURE_NAMESPACE: &str = "http://www.w3.org/2000/09/xmldsig#";
const STATUS_SUCCESS: &str = "urn:oasis:names:tc:SAML:2.0:status:Success";
const ENVELOPED_SIGNATURE: &str = "http://www.w3.org/2000/09/xmldsig#enveloped-signature";
const EXCLUSIVE_C14N: &str = "http://www.w3.org/2001/10/xml-exc-c14n#";
const INCLUSIVE_C14N: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const ECDSA_SHA256: &str = "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256";
const SHA256_DIGEST: &str = "http://www.w3.org/2001/04/xmlenc#sha256";

/// The attributes AWS reads out of an assertion.
const ROLE_ATTRIBUTE: &str = "https://aws.amazon.com/SAML/Attributes/Role";
const ROLE_SESSION_NAME_ATTRIBUTE: &str = "https://aws.amazon.com/SAML/Attributes/RoleSessionName";

/// The id the signature's reference names, and the session the assertion asks for.
const ASSERTION_ID: &str = "_canonical-assertion";
const SESSION_NAME: &str = "canonical-subject";

/// Which canonicalization a row's signature names, and what each renders at the apex of the
/// element it canonicalizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Canonicalization {
    /// Exclusive: only the prefixes the element visibly utilises.
    Exclusive,
    /// Inclusive: every declaration in scope at the element.
    Inclusive,
}

impl Canonicalization {
    /// The algorithm identifier a `CanonicalizationMethod` and a `Transform` name it by.
    fn algorithm(self) -> &'static str {
        match self {
            Self::Exclusive => EXCLUSIVE_C14N,
            Self::Inclusive => INCLUSIVE_C14N,
        }
    }

    /// The declarations the canonical form of the ASSERTION renders: the one prefix its own
    /// name uses, and — for the inclusive form — the response's prefix beside it, both in the
    /// order canonicalization puts them (by prefix).
    fn assertion_declarations(self) -> String {
        match self {
            Self::Exclusive => format!(" xmlns:saml=\"{ASSERTION_NAMESPACE}\""),
            Self::Inclusive => format!(
                " xmlns:saml=\"{ASSERTION_NAMESPACE}\" xmlns:samlp=\"{PROTOCOL_NAMESPACE}\""
            ),
        }
    }

    /// The declarations the canonical form of the `SignedInfo` renders: its own prefix, and —
    /// for the inclusive form — every declaration in scope around it.
    fn signed_info_declarations(self) -> String {
        match self {
            Self::Exclusive => format!(" xmlns:ds=\"{SIGNATURE_NAMESPACE}\""),
            Self::Inclusive => format!(
                " xmlns:ds=\"{SIGNATURE_NAMESPACE}\" xmlns:saml=\"{ASSERTION_NAMESPACE}\" \
                 xmlns:samlp=\"{PROTOCOL_NAMESPACE}\""
            ),
        }
    }
}

/// The order a row writes the assertion's own attributes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttributeOrder {
    /// By name, which is the order canonicalization puts them in.
    Canonical,
    /// The reverse of it, which a signer's serializer may well emit.
    Reversed,
}

/// The assertion's attributes in that order: the three a SAML 2.0 assertion carries.
fn assertion_attributes(order: AttributeOrder, issued: &str) -> String {
    match order {
        AttributeOrder::Canonical => {
            format!(" ID=\"{ASSERTION_ID}\" IssueInstant=\"{issued}\" Version=\"2.0\"")
        }
        AttributeOrder::Reversed => {
            format!(" Version=\"2.0\" IssueInstant=\"{issued}\" ID=\"{ASSERTION_ID}\"")
        }
    }
}

/// What a row expects of the exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// A session of the role the request named.
    Federated,
    /// `InvalidIdentityToken` / HTTP 400 stating that the signature did not check out.
    SignatureInvalid,
}

/// One row: how the document the provider signed is written, and what the exchange answers.
struct Row {
    case: &'static str,
    /// Whether the `Assertion` element in the DOCUMENT re-declares the namespace it is written
    /// in; `false` leaves it inheriting the declaration from the response around it, which is
    /// the shape a signer that declares its namespaces once emits.
    assertion_declares_its_namespace: bool,
    /// The order the document carries the assertion's attributes in.
    order: AttributeOrder,
    /// The canonicalization the signature names.
    canonicalization: Canonicalization,
    /// Whether the `SignedInfo` in the document declares the signature namespace itself.
    signed_info_declares_its_namespace: bool,
    /// Change one value of the signed content AFTER signing it.
    altered_after_signing: bool,
    expect: Expect,
}

/// The `SAMLAssertion` a row presents: a response whose assertion is signed over the CANONICAL
/// form of that assertion, which this function states explicitly rather than deriving from the
/// service.
fn presented_response(
    provider: &IdentityProvider,
    role_arn: &str,
    provider_arn: &str,
    row: &Row,
) -> String {
    let anchor = now_secs();
    let issued = instant(anchor - 30);
    let not_before = instant(anchor - 30);
    let not_on_or_after = instant(anchor + 600);

    // The assertion's content, which is the same in the document and in its canonical form: its
    // own attributes are in canonical order already, so only the apex differs between the two.
    let body = format!(
        "<saml:Issuer>{issuer}</saml:Issuer>",
        issuer = provider.entity_id
    );
    let tail = format!(
        "<saml:Subject>\
         <saml:NameID Format=\"urn:oasis:names:tc:SAML:2.0:nameid-format:transient\">\
         {SESSION_NAME}</saml:NameID>\
         <saml:SubjectConfirmation Method=\"urn:oasis:names:tc:SAML:2.0:cm:bearer\">\
         <saml:SubjectConfirmationData NotBefore=\"{not_before}\" \
         NotOnOrAfter=\"{not_on_or_after}\" Recipient=\"{AWS_SAML_ENDPOINT}\"></saml:\
         SubjectConfirmationData>\
         </saml:SubjectConfirmation></saml:Subject>\
         <saml:Conditions NotBefore=\"{not_before}\" NotOnOrAfter=\"{not_on_or_after}\">\
         <saml:AudienceRestriction><saml:Audience>{AWS_SAML_ENDPOINT}</saml:Audience>\
         </saml:AudienceRestriction></saml:Conditions>\
         <saml:AuthnStatement AuthnInstant=\"{issued}\"><saml:AuthnContext>\
         <saml:AuthnContextClassRef>\
         urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport\
         </saml:AuthnContextClassRef></saml:AuthnContext></saml:AuthnStatement>\
         <saml:AttributeStatement>\
         <saml:Attribute Name=\"{ROLE_SESSION_NAME_ATTRIBUTE}\">\
         <saml:AttributeValue>{SESSION_NAME}</saml:AttributeValue></saml:Attribute>\
         <saml:Attribute Name=\"{ROLE_ATTRIBUTE}\">\
         <saml:AttributeValue>{role_arn},{provider_arn}</saml:AttributeValue></saml:Attribute>\
         </saml:AttributeStatement></saml:Assertion>"
    );

    // The canonical form of the signed element: the apex renders the declarations the
    // canonicalization names, and its attributes are ordered by name, whatever the document
    // does. The enveloped-signature transform leaves the signature itself out of it.
    let canonical = format!(
        "<saml:Assertion{declarations}{attributes}>{body}{tail}",
        declarations = row.canonicalization.assertion_declarations(),
        attributes = assertion_attributes(AttributeOrder::Canonical, &issued),
    );
    let digest = ring::digest::digest(&ring::digest::SHA256, canonical.as_bytes());

    let algorithm = row.canonicalization.algorithm();
    let signed_info_body = format!(
        "<ds:CanonicalizationMethod Algorithm=\"{algorithm}\"></ds:CanonicalizationMethod>\
         <ds:SignatureMethod Algorithm=\"{ECDSA_SHA256}\"></ds:SignatureMethod>\
         <ds:Reference URI=\"#{ASSERTION_ID}\"><ds:Transforms>\
         <ds:Transform Algorithm=\"{ENVELOPED_SIGNATURE}\"></ds:Transform>\
         <ds:Transform Algorithm=\"{algorithm}\"></ds:Transform></ds:Transforms>\
         <ds:DigestMethod Algorithm=\"{SHA256_DIGEST}\"></ds:DigestMethod>\
         <ds:DigestValue>{digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>",
        digest = aws_smithy_types::base64::encode(digest.as_ref()),
    );
    // The signature itself is over the canonical form of the `SignedInfo`, which is what the
    // signature's own `CanonicalizationMethod` names.
    let value = provider.sign(
        format!(
            "<ds:SignedInfo{declarations}>{signed_info_body}",
            declarations = row.canonicalization.signed_info_declarations(),
        )
        .as_bytes(),
    );
    let signature = format!(
        "<ds:Signature xmlns:ds=\"{SIGNATURE_NAMESPACE}\">\
         <ds:SignedInfo{declarations}>{signed_info_body}\
         <ds:SignatureValue>{value}</ds:SignatureValue>\
         <ds:KeyInfo><ds:X509Data><ds:X509Certificate>{certificate}</ds:X509Certificate>\
         </ds:X509Data></ds:KeyInfo></ds:Signature>",
        declarations = if row.signed_info_declares_its_namespace {
            format!(" xmlns:ds=\"{SIGNATURE_NAMESPACE}\"")
        } else {
            String::new()
        },
        certificate = provider.certificate,
    );

    let assertion = format!(
        "<saml:Assertion{declarations}{attributes}>{body}{signature}{tail}",
        declarations = if row.assertion_declares_its_namespace {
            format!(" xmlns:saml=\"{ASSERTION_NAMESPACE}\"")
        } else {
            String::new()
        },
        attributes = assertion_attributes(row.order, &issued),
    );
    let assertion = if row.altered_after_signing {
        // One value of the SIGNED content changed: the signature still checks out over the
        // `SignedInfo`, and the digest in it no longer covers the document presented.
        assertion.replace(SESSION_NAME, "another-subject")
    } else {
        assertion
    };
    let response = format!(
        "<samlp:Response xmlns:samlp=\"{PROTOCOL_NAMESPACE}\" \
         xmlns:saml=\"{ASSERTION_NAMESPACE}\" Destination=\"{AWS_SAML_ENDPOINT}\" \
         ID=\"_canonical-response\" IssueInstant=\"{issued}\" Version=\"2.0\">\
         <saml:Issuer>{issuer}</saml:Issuer>\
         <samlp:Status><samlp:StatusCode Value=\"{STATUS_SUCCESS}\"></samlp:StatusCode>\
         </samlp:Status>{assertion}</samlp:Response>",
        issuer = provider.entity_id,
    );
    aws_smithy_types::base64::encode(response.as_bytes())
}

/// An `xs:dateTime` for the Unix second `at`, as a SAML timestamp is written.
fn instant(at: i64) -> String {
    aws_smithy_types::DateTime::from_secs(at)
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("an ISO-8601 instant")
}

/// RULE: the signature is decided over the canonical form of what it covers, so a response a
/// conforming signer produced is federated whatever shape the document it travels in has — and
/// one altered after signing is still refused.
#[tokio::test]
async fn a_signature_is_decided_over_the_canonical_form_of_what_it_covers() {
    let (router, _engine) = emulator_with_iam();
    let provider = IdentityProvider::mint("https://canonical.example.test/saml");
    let provider_arn = create_saml_provider(&router, "canonical-idp", &provider).await;
    let role_arn = create_saml_role(
        &router,
        "saml-canonical",
        &provider_arn,
        audience_condition(),
    )
    .await;

    let rows = [
        Row {
            case: "an assertion that re-declares its own namespace, already canonical",
            assertion_declares_its_namespace: true,
            order: AttributeOrder::Canonical,
            canonicalization: Canonicalization::Exclusive,
            signed_info_declares_its_namespace: true,
            altered_after_signing: false,
            expect: Expect::Federated,
        },
        Row {
            case: "an assertion inheriting its namespace from the response around it",
            assertion_declares_its_namespace: false,
            order: AttributeOrder::Canonical,
            canonicalization: Canonicalization::Exclusive,
            signed_info_declares_its_namespace: false,
            altered_after_signing: false,
            expect: Expect::Federated,
        },
        Row {
            case: "an assertion whose attributes the document does not order canonically",
            assertion_declares_its_namespace: false,
            order: AttributeOrder::Reversed,
            canonicalization: Canonicalization::Exclusive,
            signed_info_declares_its_namespace: false,
            altered_after_signing: false,
            expect: Expect::Federated,
        },
        Row {
            case: "a signature canonicalized inclusively, rendering every declaration in scope",
            assertion_declares_its_namespace: false,
            order: AttributeOrder::Canonical,
            canonicalization: Canonicalization::Inclusive,
            signed_info_declares_its_namespace: false,
            altered_after_signing: false,
            expect: Expect::Federated,
        },
        Row {
            case: "a document altered after it was signed",
            assertion_declares_its_namespace: false,
            order: AttributeOrder::Canonical,
            canonicalization: Canonicalization::Exclusive,
            signed_info_declares_its_namespace: false,
            altered_after_signing: true,
            expect: Expect::SignatureInvalid,
        },
    ];

    for row in &rows {
        let case = row.case;
        let assertion = presented_response(&provider, &role_arn, &provider_arn, row);
        let (status, body) = exchange(&router, &role_arn, &provider_arn, &assertion).await;
        match row.expect {
            Expect::Federated => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the exchange must be served, got {status} {body}"
                );
                let assumed = member(case, &body, "Arn");
                assert!(
                    assumed.ends_with(&format!(":assumed-role/saml-canonical/{SESSION_NAME}")),
                    "case {case:?}: the session must be one of the role the request named, got \
                     {assumed:?}"
                );
                let subject = member(case, &body, "Subject");
                assert_eq!(
                    subject, SESSION_NAME,
                    "case {case:?}: the exchange must report the subject the provider signed, \
                     got {subject:?}"
                );
                assert!(
                    element(&body, "SecretAccessKey").is_some(),
                    "case {case:?}: the exchange must vend a credential, got {body}"
                );
            }
            Expect::SignatureInvalid => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: the exchange must be refused, got {status} {body}"
                );
                assert_eq!(
                    element(&body, "Code").as_deref(),
                    Some("InvalidIdentityToken"),
                    "case {case:?}: expected the invalid-token class, got {body}"
                );
                let message = element(&body, "Message").unwrap_or_default();
                assert!(
                    message.starts_with(SIGNATURE_INVALID_MESSAGE),
                    "case {case:?}: expected the signature sentence {SIGNATURE_INVALID_MESSAGE:?}, \
                     got {message:?}"
                );
                assert!(
                    element(&body, "Credentials").is_none(),
                    "case {case:?}: a refused exchange must vend no credential, got {body}"
                );
            }
        }
    }
}

/// RULE: the exchange needs no Amazon Web Services signature at all — the assertion the
/// provider signed IS the credential — so an UNSIGNED request carrying one is served, which is
/// the only way the caller this operation exists for can make it.
#[tokio::test]
async fn an_unsigned_client_exchanges_a_provider_signed_assertion() {
    let (router, _engine) = emulator_with_iam();
    let provider = IdentityProvider::mint("https://anonymous.example.test/saml");
    let provider_arn = create_saml_provider(&router, "anonymous-idp", &provider).await;
    let role_arn = create_saml_role(
        &router,
        "saml-anonymous",
        &provider_arn,
        audience_condition(),
    )
    .await;
    let row = Row {
        case: "an unsigned exchange of a provider-signed assertion",
        assertion_declares_its_namespace: false,
        order: AttributeOrder::Canonical,
        canonicalization: Canonicalization::Exclusive,
        signed_info_declares_its_namespace: false,
        altered_after_signing: false,
        expect: Expect::Federated,
    };
    let case = row.case;
    let assertion = presented_response(&provider, &role_arn, &provider_arn, &row);

    // `exchange` carries no `Authorization` header at all; every other suite's helper puts the
    // caller's key in one.
    let (status, body) = exchange(&router, &role_arn, &provider_arn, &assertion).await;
    assert_eq!(
        status, 200,
        "case {case:?}: an unsigned exchange must be served, got {status} {body}"
    );
    for member_name in [
        "AccessKeyId",
        "SecretAccessKey",
        "SessionToken",
        "Subject",
        "SubjectType",
        "Issuer",
        "Audience",
        "NameQualifier",
    ] {
        assert!(
            element(&body, member_name).is_some(),
            "case {case:?}: the exchange must report <{member_name}>, got {body}"
        );
    }
    let issuer = member(case, &body, "Issuer");
    assert_eq!(
        issuer, provider.entity_id,
        "case {case:?}: the exchange must report the issuer the response named, got {issuer:?}"
    );
}
