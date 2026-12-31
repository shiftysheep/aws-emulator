// SPDX-License-Identifier: CC0-1.0

//! What the template a request names decides about the extensions of the certificate signed
//! under it, and what the issuing CA decides beside it.
//!
//! The rules under test, each read off certificates the service signs rather than off any one
//! recorded request:
//!
//! * a template defines the `basicConstraints` its NAME announces even when it defines nothing
//!   else: a blank CA kind takes the rest of its content from an `ApiPassthrough` but is still
//!   the definition of a CA certificate, so it states `cA` TRUE with the `pathLenConstraint`
//!   its `PathLenN` portion publishes, marked critical as RFC 5280 section 4.2.1.9 has a
//!   conforming authority mark the extension of "all CA certificates";
//! * where a template DEFINES an extension, the template's value is the one carried: an
//!   `ApiPassthrough` `CustomExtension` of the same object identifier does not replace it,
//!   because the certificate's kind is the template's to decide, while an extension the
//!   template defines nothing for is the caller's to supply;
//! * whether a template's `extendedKeyUsage` is critical is part of that template's own
//!   definition: the kinds that certify a key for a single signing purpose state a critical
//!   one, so the certificate is CONSTRAINED to that purpose rather than advised of it;
//! * the `subjectKeyIdentifier` of a certificate is derived from the public key of the
//!   certification request being signed — the 160-bit digest of the `subjectPublicKey` BIT
//!   STRING value that method (1) of RFC 5280 section 4.2.1.2 names — so every relying party
//!   derives the same value for one key and authority/subject key identifier chaining holds;
//! * the revocation endpoints a CA's `RevocationConfiguration` publishes belong to the
//!   certificates the CA ISSUES: the certificate it signs for ITSELF under a root-CA template
//!   carries neither the CRL distribution point nor the OCSP responder, which can say nothing
//!   about it.
//!
//! Every call goes over the wire through the harness in [`super::private_ca_lifecycle`], and
//! every wait is a poll for the condition the case needs rather than a span of time.

use serde_json::{json, Value};
use x509_cert::der::asn1::OctetString;
use x509_cert::der::{Decode, Encode};
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{
    AuthorityInfoAccessSyntax, BasicConstraints, CrlDistributionPoints, ExtendedKeyUsage,
};
use x509_cert::ext::Extension;
use x509_cert::Certificate;

use crate::private_ca_lifecycle::{
    active_ca, blob, certificate_of, csr_pem, poll_until, request_of, root_ca_request, string,
    Emulator,
};

/// The `basicConstraints` extension, RFC 5280 section 4.2.1.9.
const BASIC_CONSTRAINTS_OID: &str = "2.5.29.19";

/// The `keyUsage` extension, RFC 5280 section 4.2.1.3.
const KEY_USAGE_OID: &str = "2.5.29.15";

/// The `extendedKeyUsage` extension, RFC 5280 section 4.2.1.12.
const EXTENDED_KEY_USAGE_OID: &str = "2.5.29.37";

/// The `subjectKeyIdentifier` extension, RFC 5280 section 4.2.1.2.
const SUBJECT_KEY_IDENTIFIER_OID: &str = "2.5.29.14";

/// The `cRLDistributionPoints` extension, RFC 5280 section 4.2.1.13.
const CRL_DISTRIBUTION_POINTS_OID: &str = "2.5.29.31";

/// The `authorityInformationAccess` extension, RFC 5280 section 4.2.2.1.
const AUTHORITY_INFORMATION_ACCESS_OID: &str = "1.3.6.1.5.5.7.1.1";

/// The access method an access description names for an OCSP responder (`id-ad-ocsp`, RFC
/// 5280 section 4.2.2.1).
const OCSP_ACCESS_METHOD_OID: &str = "1.3.6.1.5.5.7.48.1";

/// The key purposes the published template definitions name, by the object identifiers RFC
/// 5280 section 4.2.1.12 assigns them (`id-kp-*`), which is the catalog
/// `ExtendedKeyUsage$ExtendedKeyUsageType` publishes them under.
const TLS_SERVER_AUTHENTICATION: &str = "1.3.6.1.5.5.7.3.1";
const TLS_CLIENT_AUTHENTICATION: &str = "1.3.6.1.5.5.7.3.2";
const CODE_SIGNING: &str = "1.3.6.1.5.5.7.3.3";
const OCSP_SIGNING: &str = "1.3.6.1.5.5.7.3.9";

/// The basic constraints a certificate states, as the triple
/// `(critical, cA, pathLenConstraint)` RFC 5280 section 4.2.1.9 has the extension carry.
type Constraints = (bool, bool, Option<u8>);

/// The template ARN of `kind`: a template is a definition of the service rather than a
/// resource of an account, so it names no region and no account.
fn template_arn(kind: &str) -> String {
    format!("arn:aws:acm-pca:::template/{kind}/V1")
}

/// The extension `oid` names on `certificate`, when it carries one.
fn extension(certificate: &Certificate, oid: &str) -> Option<Extension> {
    certificate
        .tbs_certificate
        .extensions
        .as_ref()?
        .iter()
        .find(|extension| extension.extn_id.to_string() == oid)
        .cloned()
}

/// An `IssueCertificate` body for `ca_arn` over `csr` under `template`, with the rest of the
/// request the smallest one the operation takes.
fn issuance(ca_arn: &str, csr: &str, template: Option<&str>) -> Value {
    let mut body = json!({
        "CertificateAuthorityArn": ca_arn,
        "Csr": blob(csr),
        "SigningAlgorithm": "SHA256WITHRSA",
        "Validity": {"Type": "DAYS", "Value": 30},
    });
    if let Some(template) = template {
        body["TemplateArn"] = json!(template);
    }
    body
}

/// Ask for a certificate and answer the ARN the CA minted for it.
async fn issue(emulator: &Emulator, case: &str, body: &Value) -> String {
    string(
        &emulator.ok(case, "IssueCertificate", body).await,
        "CertificateArn",
        case,
    )
}

/// The PEM body `certificate_arn` names, polled for until the issuance has completed.
async fn served_pem(emulator: &Emulator, case: &str, ca_arn: &str, certificate_arn: &str) -> String {
    let answered = poll_until(
        emulator,
        case,
        "GetCertificate",
        &json!({"CertificateAuthorityArn": ca_arn, "CertificateArn": certificate_arn}),
        |status, _| status == 200,
    )
    .await;
    string(&answered, "Certificate", case)
}

/// The certificate `certificate_arn` names, polled for until the issuance has completed.
async fn served(
    emulator: &Emulator,
    case: &str,
    ca_arn: &str,
    certificate_arn: &str,
) -> Certificate {
    let pem = served_pem(emulator, case, ca_arn, certificate_arn).await;
    certificate_of(&pem, case)
}

/// The `basicConstraints` `certificate` carries, as the `(critical, cA, pathLenConstraint)`
/// triple it states; `None` when it carries none.
fn basic_constraints(certificate: &Certificate, case: &str) -> Option<Constraints> {
    let carried = extension(certificate, BASIC_CONSTRAINTS_OID)?;
    let value = BasicConstraints::from_der(carried.extn_value.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: expected DER basic constraints: {error}"));
    Some((carried.critical, value.ca, value.path_len_constraint))
}

/// A `CustomExtension` carrying `basicConstraints` of `cA` TRUE and `path_length`, as the
/// base64 DER the shape publishes ("base64-encoded", `CustomExtension$Value`).
fn basic_constraints_passthrough(path_length: u8) -> Value {
    let value = BasicConstraints {
        ca: true,
        path_len_constraint: Some(path_length),
    };
    json!({
        "ObjectIdentifier": BASIC_CONSTRAINTS_OID,
        "Critical": true,
        "Value": aws_smithy_types::base64::encode(
            value.to_der().expect("basic constraints encode"),
        ),
    })
}

/// A template that defines its certificate's basic constraints contributes them even when it
/// defines nothing else, and a template that defines none contributes none.
///
/// The rows span what the rule generalises over: whether the kind is blank, whether it is a CA
/// kind or an end-entity one, the depth its name publishes, which passthrough variant its name
/// selects, and whether its name announces critical basic constraints of its own.
#[tokio::test]
async fn a_blank_ca_template_still_defines_the_basic_constraints_of_a_ca_certificate() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "blank-template-root").await;
    let csr = csr_pem("a-blank-template-leaf");

    // (case, the template kind, the (critical, cA, pathLen) its definition states, or None)
    let rows: Vec<(&str, &str, Option<Constraints>)> = vec![
        (
            "a blank subordinate CA of depth zero taking the API's content",
            "BlankSubordinateCACertificate_PathLen0_APIPassthrough",
            Some((true, true, Some(0))),
        ),
        (
            "a blank subordinate CA of depth zero taking the request's content",
            "BlankSubordinateCACertificate_PathLen0_APICSRPassthrough",
            Some((true, true, Some(0))),
        ),
        (
            "a blank subordinate CA of depth one",
            "BlankSubordinateCACertificate_PathLen1_APIPassthrough",
            Some((true, true, Some(1))),
        ),
        (
            "a blank subordinate CA of depth three",
            "BlankSubordinateCACertificate_PathLen3_APICSRPassthrough",
            Some((true, true, Some(3))),
        ),
        (
            "a blank subordinate CA whose name also announces the criticality",
            "BlankSubordinateCACertificate_PathLen0_CriticalBasicConstraints_APIPassthrough",
            Some((true, true, Some(0))),
        ),
        // A blank END-ENTITY kind announces no extension of its own, so it defines none: an
        // `ApiPassthrough` is the whole filling of such a certificate.
        (
            "a blank end-entity kind",
            "BlankEndEntityCertificate_APIPassthrough",
            None,
        ),
        (
            "a blank end-entity kind that announces critical basic constraints",
            "BlankEndEntityCertificate_CriticalBasicConstraints_APIPassthrough",
            Some((true, false, None)),
        ),
        // The non-blank CA kinds define the same constraints, which is what makes the blank
        // ones' definition the template's rather than the passthrough's.
        (
            "a subordinate CA of depth two that is not blank",
            "SubordinateCACertificate_PathLen2",
            Some((true, true, Some(2))),
        ),
    ];

    // Ask for every row's certificate first, then read each back: the issuances settle
    // alongside one another rather than one after the next.
    let mut issued: Vec<(&str, Option<Constraints>, String)> = Vec::new();
    for (case, kind, expected) in &rows {
        let body = issuance(&arn, &csr, Some(&template_arn(kind)));
        issued.push((case, *expected, issue(&emulator, case, &body).await));
    }

    for (case, expected, certificate_arn) in issued {
        let certificate = served(&emulator, case, &arn, &certificate_arn).await;
        let carried = basic_constraints(&certificate, case);
        assert_eq!(
            carried, expected,
            "case {case:?}: expected the basic constraints {expected:?}, got {carried:?}"
        );
    }
}

/// The `ApiPassthrough` a blank CA template's certificate is filled in with supplies the key
/// usage, while the template still supplies the basic constraints of a CA certificate: a blank
/// kind defines that one extension and leaves the rest to the caller.
#[tokio::test]
async fn a_blank_ca_template_takes_its_other_extensions_from_the_api() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "blank-passthrough-root").await;
    let csr = csr_pem("a-blank-passthrough-leaf");
    let case = "a blank subordinate CA filled in through the API";

    let mut body = issuance(
        &arn,
        &csr,
        Some(&template_arn(
            "BlankSubordinateCACertificate_PathLen0_APIPassthrough",
        )),
    );
    body["ApiPassthrough"] = json!({
        "Subject": {"CommonName": "a-passthrough-subordinate"},
        "Extensions": {
            "KeyUsage": {"KeyCertSign": true, "CRLSign": true, "DigitalSignature": true},
        },
    });
    let certificate_arn = issue(&emulator, case, &body).await;
    let certificate = served(&emulator, case, &arn, &certificate_arn).await;

    let carried = basic_constraints(&certificate, case);
    assert_eq!(
        carried,
        Some((true, true, Some(0))),
        "case {case:?}: expected the template's own basic constraints, got {carried:?}"
    );
    assert!(
        extension(&certificate, KEY_USAGE_OID).is_some(),
        "case {case:?}: expected the key usage the ApiPassthrough supplied, got none"
    );
}

/// Where a template DEFINES an extension, the template's value wins over an `ApiPassthrough`
/// `CustomExtension` of the same object identifier; where it defines none, the supplied
/// extension is the one carried.
///
/// The rows span what the rule generalises over: a blank CA kind and plain ones, the depth the
/// template publishes against the depth the passthrough supplies, and a kind that defines no
/// basic constraints at all, whose certificate therefore carries the supplied ones.
#[tokio::test]
async fn a_template_definition_outranks_a_passthrough_custom_extension() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "precedence-root").await;
    let csr = csr_pem("a-precedence-leaf");

    // (case, the template kind, the depth the passthrough supplies, the (critical, cA,
    // pathLen) the signed certificate must carry)
    let rows: Vec<(&str, &str, u8, Constraints)> = vec![
        (
            "a blank subordinate CA of depth zero against a supplied depth three",
            "BlankSubordinateCACertificate_PathLen0_APIPassthrough",
            3,
            (true, true, Some(0)),
        ),
        (
            "a subordinate CA of depth one against a supplied depth three",
            "SubordinateCACertificate_PathLen1_APIPassthrough",
            3,
            (true, true, Some(1)),
        ),
        (
            "a root CA, which publishes no depth, against a supplied depth two",
            "RootCACertificate_APIPassthrough",
            2,
            (true, true, None),
        ),
        // A kind that defines no basic constraints defines nothing for the supplied extension
        // to collide with, so the caller's value is the one carried.
        (
            "a blank end-entity kind, which defines none",
            "BlankEndEntityCertificate_APIPassthrough",
            3,
            (true, true, Some(3)),
        ),
    ];

    let mut issued: Vec<(&str, u8, Constraints, String)> = Vec::new();
    for (case, kind, supplied, expected) in &rows {
        let mut body = issuance(&arn, &csr, Some(&template_arn(kind)));
        body["ApiPassthrough"] = json!({
            "Extensions": {"CustomExtensions": [basic_constraints_passthrough(*supplied)]},
        });
        issued.push((case, *supplied, *expected, issue(&emulator, case, &body).await));
    }

    for (case, supplied, expected, certificate_arn) in issued {
        let certificate = served(&emulator, case, &arn, &certificate_arn).await;
        let carried = basic_constraints(&certificate, case);
        assert_eq!(
            carried,
            Some(expected),
            "case {case:?}: expected the basic constraints {expected:?} against a supplied \
             pathLen {supplied}, got {carried:?}"
        );
    }
}

/// A template's `extendedKeyUsage` carries the criticality that template's definition states:
/// critical for the kinds that certify a key for a single signing purpose, not critical for
/// the TLS kinds, which leave a relying party that does not know a purpose free to accept the
/// certificate.
///
/// The rows span the published end-entity catalog, both criticalities, a request that names no
/// template and both passthrough variants.
#[tokio::test]
async fn an_issued_certificate_marks_its_extended_key_usage_as_its_template_defines_it() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "eku-criticality-root").await;
    let csr = csr_pem("an-eku-leaf");

    // (case, the template kind or none at all, the purposes named, whether they are critical)
    let rows: Vec<(&str, Option<&str>, &[&str], bool)> = vec![
        (
            "no template at all, which is the end-entity default",
            None,
            &[TLS_SERVER_AUTHENTICATION, TLS_CLIENT_AUTHENTICATION],
            false,
        ),
        (
            "the client-authentication kind",
            Some("EndEntityClientAuthCertificate"),
            &[TLS_CLIENT_AUTHENTICATION],
            false,
        ),
        (
            "the server-authentication kind, passing the API through",
            Some("EndEntityServerAuthCertificate_APIPassthrough"),
            &[TLS_SERVER_AUTHENTICATION],
            false,
        ),
        (
            "the code-signing kind",
            Some("CodeSigningCertificate"),
            &[CODE_SIGNING],
            true,
        ),
        (
            "the code-signing kind, passing the request through",
            Some("CodeSigningCertificate_APICSRPassthrough"),
            &[CODE_SIGNING],
            true,
        ),
        (
            "the OCSP-signing kind",
            Some("OCSPSigningCertificate"),
            &[OCSP_SIGNING],
            true,
        ),
    ];

    let mut issued: Vec<(&str, &[&str], bool, String)> = Vec::new();
    for (case, kind, purposes, critical) in &rows {
        let named = kind.map(template_arn);
        let body = issuance(&arn, &csr, named.as_deref());
        issued.push((case, purposes, *critical, issue(&emulator, case, &body).await));
    }

    for (case, purposes, critical, certificate_arn) in issued {
        let certificate = served(&emulator, case, &arn, &certificate_arn).await;
        let carried = extension(&certificate, EXTENDED_KEY_USAGE_OID).unwrap_or_else(|| {
            panic!("case {case:?}: expected an extendedKeyUsage extension, got none")
        });
        assert_eq!(
            carried.critical, critical,
            "case {case:?}: expected extendedKeyUsage critical={critical}, got {}",
            carried.critical
        );
        let value = ExtendedKeyUsage::from_der(carried.extn_value.as_bytes()).unwrap_or_else(
            |error| panic!("case {case:?}: expected a DER extended key usage: {error}"),
        );
        let named: Vec<String> = value
            .0
            .iter()
            .map(::std::string::ToString::to_string)
            .collect();
        let expected: Vec<String> = purposes.iter().map(|oid| (*oid).to_string()).collect();
        assert_eq!(
            named, expected,
            "case {case:?}: expected the key purposes {expected:?}, got {named:?}"
        );
    }
}

/// The identifier method (1) of RFC 5280 section 4.2.1.2 derives for a public key: the 160-bit
/// digest of the `subjectPublicKey` BIT STRING value.
///
/// Computed here out of the key material the suite itself published, so what is checked is the
/// DERIVATION rather than a value read back off anything the service wrote.
fn key_identifier_of(public_key: &[u8]) -> Vec<u8> {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, public_key)
        .as_ref()
        .to_vec()
}

/// The key identifier `certificate` publishes as its subject key identifier.
fn published_key_identifier(certificate: &Certificate, case: &str) -> Vec<u8> {
    let carried = extension(certificate, SUBJECT_KEY_IDENTIFIER_OID).unwrap_or_else(|| {
        panic!("case {case:?}: expected a subjectKeyIdentifier extension, got none")
    });
    OctetString::from_der(carried.extn_value.as_bytes())
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected a KeyIdentifier OCTET STRING: {error}")
        })
        .as_bytes()
        .to_vec()
}

/// The subject key identifier of an issued certificate is derived from the public key of the
/// certification request being signed, by the method every reader of that certificate derives
/// it by.
///
/// The rows span what the rule generalises over: the template kind the certificate is issued
/// under — CA kinds, end-entity kinds and none at all — over a certification request of its
/// own per row, so no row's identifier could be another's.
#[tokio::test]
async fn the_subject_key_identifier_is_derived_from_the_requests_own_key() {
    let emulator = Emulator::new();
    let (arn, _certificate) = active_ca(&emulator, "key-identifier-root").await;

    let kinds: Vec<Option<&str>> = vec![
        None,
        Some("EndEntityCertificate"),
        Some("CodeSigningCertificate"),
        Some("SubordinateCACertificate_PathLen0"),
        Some("BlankSubordinateCACertificate_PathLen0_APIPassthrough"),
    ];

    let mut issued: Vec<(&str, String, String)> = Vec::new();
    for (index, kind) in kinds.iter().enumerate() {
        let case = kind.unwrap_or("no template at all");
        // A certification request of its own per row, so every row certifies another key.
        let csr = csr_pem(&format!("a-key-identifier-leaf-{index}"));
        let named = kind.map(template_arn);
        let body = issuance(&arn, &csr, named.as_deref());
        issued.push((case, csr, issue(&emulator, case, &body).await));
    }

    for (case, csr, certificate_arn) in issued {
        let certificate = served(&emulator, case, &arn, &certificate_arn).await;
        let requested = request_of(&csr, case);
        let expected = key_identifier_of(requested.info.public_key.subject_public_key.raw_bytes());
        let published = published_key_identifier(&certificate, case);
        assert_eq!(
            published, expected,
            "case {case:?}: expected the identifier derived from the request's key, got \
             {published:?} against {expected:?}"
        );
    }
}

/// Create a ROOT CA with `revocation` as its revocation configuration and activate it the
/// documented way — create, read its certification request, sign that request under a root-CA
/// template, import what comes back — so the CA's own certificate is one THIS service wrote.
///
/// Answers the CA's ARN and its own certificate.
async fn self_signed_root_ca(
    emulator: &Emulator,
    case: &str,
    common_name: &str,
    revocation: Value,
) -> (String, Certificate) {
    let mut body = root_ca_request(common_name);
    body["RevocationConfiguration"] = revocation;
    let created = emulator.ok(case, "CreateCertificateAuthority", &body).await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    let published = poll_until(
        emulator,
        case,
        "GetCertificateAuthorityCsr",
        &json!({"CertificateAuthorityArn": arn}),
        |status, _| status == 200,
    )
    .await;
    let csr = string(&published, "Csr", case);
    let mut asked = issuance(&arn, &csr, Some(&template_arn("RootCACertificate")));
    asked["Validity"] = json!({"Type": "YEARS", "Value": 10});
    let certificate_arn = issue(emulator, case, &asked).await;
    let pem = served_pem(emulator, case, &arn, &certificate_arn).await;
    emulator
        .ok(
            case,
            "ImportCertificateAuthorityCertificate",
            &json!({"CertificateAuthorityArn": arn, "Certificate": blob(&pem)}),
        )
        .await;
    (arn, certificate_of(&pem, case))
}

/// Every OCSP responder URI the `authorityInformationAccess` extension of `certificate` names.
fn ocsp_responders(certificate: &Certificate, case: &str) -> Vec<String> {
    let Some(carried) = extension(certificate, AUTHORITY_INFORMATION_ACCESS_OID) else {
        return Vec::new();
    };
    AuthorityInfoAccessSyntax::from_der(carried.extn_value.as_bytes())
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected a DER authorityInformationAccess: {error}")
        })
        .0
        .iter()
        .filter(|description| description.access_method.to_string() == OCSP_ACCESS_METHOD_OID)
        .filter_map(|description| match &description.access_location {
            GeneralName::UniformResourceIdentifier(uri) => Some(uri.to_string()),
            _ => None,
        })
        .collect()
}

/// Whether `certificate` names a CRL distribution point at all.
fn names_a_distribution_point(certificate: &Certificate, case: &str) -> bool {
    let Some(carried) = extension(certificate, CRL_DISTRIBUTION_POINTS_OID) else {
        return false;
    };
    !CrlDistributionPoints::from_der(carried.extn_value.as_bytes())
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected DER CRL distribution points: {error}")
        })
        .0
        .is_empty()
}

/// A CA's revocation configuration is stamped into the certificates it ISSUES, and not into
/// the certificate it signs for ITSELF under a root-CA template.
///
/// The rows the issuing side spans: the templates a CA issues under — none at all, an
/// end-entity kind, a subordinate CA kind and a blank one — each of which names the configured
/// responder, against the root-CA template, whose certificate names none.
#[tokio::test]
async fn a_cas_own_root_certificate_carries_none_of_its_revocation_endpoints() {
    let emulator = Emulator::new();
    let case = "a root CA with an OCSP responder configured";
    let responder = "ocsp.pca.example.test";
    let (arn, own) = self_signed_root_ca(
        &emulator,
        case,
        "ocsp-root",
        json!({"OcspConfiguration": {"Enabled": true, "OcspCustomCname": responder}}),
    )
    .await;

    let named = ocsp_responders(&own, case);
    assert!(
        named.is_empty(),
        "case {case:?}: the CA's own self-signed certificate names no OCSP responder, got \
         {named:?}"
    );
    assert!(
        !names_a_distribution_point(&own, case),
        "case {case:?}: the CA's own self-signed certificate names no CRL distribution point"
    );

    // What the CA ISSUES does name the responder — which is what makes the absence above the
    // root template's doing rather than a configuration that reached no certificate at all.
    let expected = vec![format!("http://{responder}")];
    let kinds: Vec<Option<&str>> = vec![
        None,
        Some("CodeSigningCertificate"),
        Some("SubordinateCACertificate_PathLen0"),
        Some("BlankSubordinateCACertificate_PathLen0_APIPassthrough"),
    ];
    let mut issued: Vec<(&str, String)> = Vec::new();
    for (index, kind) in kinds.iter().enumerate() {
        let case = kind.unwrap_or("no template at all");
        let csr = csr_pem(&format!("an-ocsp-leaf-{index}"));
        let named = kind.map(template_arn);
        let body = issuance(&arn, &csr, named.as_deref());
        issued.push((case, issue(&emulator, case, &body).await));
    }

    for (case, certificate_arn) in issued {
        let certificate = served(&emulator, case, &arn, &certificate_arn).await;
        let named = ocsp_responders(&certificate, case);
        assert_eq!(
            named, expected,
            "case {case:?}: expected the certificates the CA issues to name {expected:?}, got \
             {named:?}"
        );
    }
}
