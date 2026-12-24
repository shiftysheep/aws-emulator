// SPDX-License-Identifier: CC0-1.0

//! How WIDE the authority id inside a private CA's ARN may be, driven over the wire.
//!
//! The rule under test: the only width an `Arn` member of this service carries is the
//! modelled one (`@length 5..200` with the acm-pca pattern, from
//! `smithy_query(query="shape",shape="com.amazonaws.acmpca#Arn")`), which the request
//! boundary applies before any handler runs. The id under the `certificate-authority` type is
//! OPAQUE text: the service writes ids in one form, it does not read values against it, so an
//! id of ANY width inside those bounds names an authority and is resolved against the CA
//! store — one no CA of this service answers to is the ABSENCE of the authority (HTTP 400
//! `ResourceNotFoundException` with the CA-not-found sentence), never an ARN refusal. The
//! same holds for the value naming a CERTIFICATE: the authority is resolved first, so a
//! request about a CA that is not there is answered about the CA whatever the certificate ARN
//! beside it carries, and only a resolved authority judges that certificate.
//!
//! The rows differ along what the rule generalises over: the width of the id (one character,
//! the width of the form the service mints, one past that form, and grown until the whole
//! value sits at the modelled ceiling), its shape (hexadecimal padding, letters, a uuid), the
//! operation carrying it and the member name it arrives under (`CertificateAuthorityArn`,
//! `ResourceArn`, `CertificateArn`). The last test places each member at the published
//! ceiling and one past it, so the modelled bound is asserted from both sides.
//!
//! Which FIELDS a value has to write the way a private CA's ARN writes them is
//! `crate::ca_arn_field_forms`'s subject, and the two RESOLUTION stages are
//! `crate::ca_arn_resolution_stages`'s; this suite is about the one dimension neither reads,
//! the id's width.
//!
//! The emulator harness is `private_ca_lifecycle`'s, shared rather than rebuilt here.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    CA_NOT_FOUND_MESSAGE, CERTIFICATE_NOT_FOUND_MESSAGE,
};

use crate::private_ca_lifecycle::{
    active_ca, blob, csr_pem, root_ca_request, string, Emulator, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// How long a poll for a due instant keeps looking. Generous on purpose: it bounds nothing any
/// case here asserts, it only stops a wedged emulator from hanging the suite.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before it looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The modelled bounds of the `Arn` shape every member here targets (`@length 5..200`, from
/// `smithy_query(query="shape",shape="com.amazonaws.acmpca#Arn")`): a value inside them
/// reaches the handler, and one outside them is the request boundary's to answer.
const ARN_FLOOR: usize = 5;
/// The ceiling of that same bound.
const ARN_CEILING: usize = 200;

/// The width of the id form this service writes an authority's name in — "This must be of the
/// form: arn:aws:acm-pca:region:account:certificate-authority/12345678-1234-1234-1234-123456789012"
/// (`smithy_query(query="doc",shape="com.amazonaws.acmpca#DescribeCertificateAuthorityRequest",member="CertificateAuthorityArn")`).
/// The rows are placed AT it and past it, because it is a form the service writes rather than
/// a bound it reads values against.
const ID_FORM_CHARACTERS: usize = 36;

/// The error code every refusal about an absent resource of this service carries.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code the request boundary refuses a value outside a modelled constraint with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Everything an acm-pca CA ARN of this emulator's partition, Region and account carries
/// before the authority's id.
fn ca_arn_head() -> String {
    format!("arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/")
}

/// A CA ARN of this emulator's account and Region whose id is `id`.
fn ca_arn_with_id(id: &str) -> String {
    format!("{}{id}", ca_arn_head())
}

/// `width` characters legal in an ARN's resource field (`[\w+=,.@-]`), for a row placed at a
/// width rather than at a shape.
fn filler(width: usize) -> String {
    "a".repeat(width)
}

/// `width` characters of lower-case hexadecimal, the alphabet a client holding an id of
/// another naming scheme is most likely to carry.
fn hex_filler(width: usize) -> String {
    "0123456789abcdef".chars().cycle().take(width).collect()
}

/// A well-formed certificate ARN of an authority this store does not hold, for the rows whose
/// subject is the OTHER member of the same request.
fn some_certificate_arn() -> String {
    format!(
        "{}/certificate/0123456789abcdef",
        ca_arn_with_id("7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60")
    )
}

/// The operations this suite drives: reads of the authority and of what it holds, over both
/// member names the model gives a private CA's ARN, plus the one whose input carries a second
/// ARN beside it.
const OPERATIONS: [&str; 5] = [
    "DescribeCertificateAuthority",
    "ListTags",
    "GetCertificateAuthorityCertificate",
    "GetPolicy",
    "GetCertificate",
];

/// The request body `operation` takes for the private CA `arn` names, with every other member
/// well formed so the answer under test is about that value alone.
fn request(operation: &str, arn: &str) -> Value {
    match operation {
        "GetPolicy" => json!({"ResourceArn": arn}),
        "GetCertificate" => json!({
            "CertificateAuthorityArn": arn,
            "CertificateArn": some_certificate_arn(),
        }),
        _ => json!({"CertificateAuthorityArn": arn}),
    }
}

/// The authority ids a row carries, as `(case, id)`: every width inside the modelled bounds,
/// in the shapes a client can hold one in.
fn ids_of_an_absent_authority() -> Vec<(&'static str, String)> {
    let widest = ARN_CEILING - ca_arn_head().chars().count();
    vec![
        ("an id of one character", filler(1)),
        ("an id of eight characters", filler(8)),
        (
            "an id at the width of the form the service writes",
            hex_filler(ID_FORM_CHARACTERS),
        ),
        (
            "a uuid at that width, of a CA nothing minted",
            "7b9f4c1e-0d2a-4f6b-9c3e-5a8d1f2b4c60".to_string(),
        ),
        (
            "an id one character wider than the form",
            hex_filler(ID_FORM_CHARACTERS + 1),
        ),
        (
            "an id half again as wide as the form",
            hex_filler(ID_FORM_CHARACTERS * 3 / 2),
        ),
        (
            "an id grown until the value sits at the modelled ceiling",
            hex_filler(widest),
        ),
    ]
}

/// Read `certificate_arn` back until the issuance the clock owes has come due, which is what a
/// caller of this API does: `GetCertificate` answers `RequestInProgressException` until the
/// certificate the CA minted is retrievable.
async fn served_certificate(
    emulator: &Emulator,
    case: &str,
    ca_arn: &str,
    certificate_arn: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = emulator
            .call(
                "GetCertificate",
                &json!({
                    "CertificateAuthorityArn": ca_arn,
                    "CertificateArn": certificate_arn,
                }),
            )
            .await;
        if status == 200 {
            return string(&body, "Certificate", case);
        }
        let reported = body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            reported.contains("RequestInProgressException"),
            "case {case:?}: expected the certificate to be served or still being issued, got \
             {status} {body:?}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the certificate the CA issued was never served"
        );
        // Looking again for the condition, rather than waiting a fixed time for it.
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// An id of any width inside the modelled bounds names an authority, so a value carrying one
/// is resolved against the CA store and answered as the absent authority.
#[tokio::test]
async fn an_authority_id_of_any_width_resolves_against_the_ca_store() {
    let emulator = Emulator::new();
    // A CA exists, so every refusal below is about the value the request carried rather than
    // about an empty store.
    let neighbour = string(
        &emulator
            .ok(
                "neighbour",
                "CreateCertificateAuthority",
                &root_ca_request("id-width-neighbour"),
            )
            .await,
        "CertificateAuthorityArn",
        "neighbour",
    );

    for (case, id) in ids_of_an_absent_authority() {
        let arn = ca_arn_with_id(&id);
        let width = arn.chars().count();
        assert!(
            (ARN_FLOOR..=ARN_CEILING).contains(&width),
            "case {case:?}: the row must sit inside the modelled Arn bounds to reach a \
             handler, got {width} characters"
        );
        assert_ne!(
            arn, neighbour,
            "case {case:?}: the row must name no CA of this store"
        );
        for operation in OPERATIONS {
            let case = format!("{operation}: {case}");
            let answered = emulator
                .refused(&case, operation, &request(operation, &arn), NOT_FOUND)
                .await;
            let message = error_message(&answered, &case);
            assert_eq!(
                message, CA_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the service's CA not-found sentence, got {message:?}"
            );
        }
    }

    // The other side of the rule: the authority that IS here answers to the id it was minted
    // with, which the loosened width leaves untouched.
    let case = "the neighbour";
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": neighbour}),
        )
        .await;
    let reported = string(&described["CertificateAuthority"], "Arn", case);
    assert_eq!(
        reported, neighbour,
        "case {case:?}: expected the CA to be reported under the ARN it was minted with, got \
         {reported:?}"
    );
}

/// The authority is resolved before the certificate the same request names, so a CA that is
/// not there is answered about the CA whatever width the certificate ARN carries — and a CA
/// that IS there answers about the certificate.
#[tokio::test]
async fn a_certificate_arn_is_judged_under_the_authority_that_resolves() {
    let emulator = Emulator::new();
    let (ca_arn, _certificate) = active_ca(&emulator, "id-width-issuer").await;
    let absent_ca = ca_arn_with_id(&hex_filler(ID_FORM_CHARACTERS + 4));

    // A certificate the CA did issue is still served: the store is reached and the value
    // resolves, which is what the rows below vary away from.
    let case = "a certificate the CA issued";
    let issued = emulator
        .ok(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": ca_arn,
                "Csr": blob(&csr_pem("id-width-subject")),
                "SigningAlgorithm": "SHA256WITHRSA",
                "Validity": {"Type": "DAYS", "Value": 30},
                "IdempotencyToken": "id-width",
            }),
        )
        .await;
    let certificate_arn = string(&issued, "CertificateArn", case);
    let served = served_certificate(&emulator, case, &ca_arn, &certificate_arn).await;
    assert!(
        served.contains("BEGIN CERTIFICATE"),
        "case {case:?}: expected the issued certificate to be served, got {served:?}"
    );

    // One row per way a certificate ARN of a width this service never mints is carried: under
    // an authority that is absent, where the CA is what answers, and under the authority that
    // is here, where the certificate is.
    let widest_serial = ARN_CEILING - format!("{ca_arn}/certificate/").chars().count();
    let rows: Vec<(&str, String, String, &str)> = vec![
        (
            "a wide serial under an absent authority",
            absent_ca.clone(),
            format!("{absent_ca}/certificate/{}", hex_filler(40)),
            CA_NOT_FOUND_MESSAGE,
        ),
        (
            "a certificate value at the modelled ceiling under an absent authority",
            absent_ca.clone(),
            {
                let head = format!("{absent_ca}/certificate/");
                format!(
                    "{head}{}",
                    hex_filler(ARN_CEILING - head.chars().count())
                )
            },
            CA_NOT_FOUND_MESSAGE,
        ),
        (
            "a certificate value naming no certificate at all, under an absent authority",
            absent_ca.clone(),
            ca_arn_with_id(&hex_filler(64)),
            CA_NOT_FOUND_MESSAGE,
        ),
        (
            "a wide serial under the authority that is here",
            ca_arn.clone(),
            format!("{ca_arn}/certificate/{}", hex_filler(40)),
            CERTIFICATE_NOT_FOUND_MESSAGE,
        ),
        (
            "a certificate value at the modelled ceiling under the authority that is here",
            ca_arn.clone(),
            format!("{ca_arn}/certificate/{}", hex_filler(widest_serial)),
            CERTIFICATE_NOT_FOUND_MESSAGE,
        ),
        (
            "a certificate of a wider authority id, read under the authority that is here",
            ca_arn.clone(),
            format!(
                "{}/certificate/0123456789abcdef",
                ca_arn_with_id(&hex_filler(ID_FORM_CHARACTERS + 1))
            ),
            CERTIFICATE_NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, authority, certificate, expected) in &rows {
        for value in [authority, certificate] {
            let width = value.chars().count();
            assert!(
                (ARN_FLOOR..=ARN_CEILING).contains(&width),
                "case {case:?}: every value of the row must sit inside the modelled Arn \
                 bounds to reach a handler, got {width} characters"
            );
        }
        let answered = emulator
            .refused(
                case,
                "GetCertificate",
                &json!({
                    "CertificateAuthorityArn": authority,
                    "CertificateArn": certificate,
                }),
                NOT_FOUND,
            )
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            &message, expected,
            "case {case:?}: expected the sentence about the resource that is absent, got \
             {message:?}"
        );
    }
}

/// The modelled ceiling is the one width bound these members carry: a value AT it is the
/// handler's to resolve, and only a value PAST it is refused at the request boundary, under
/// the member it arrived in.
#[tokio::test]
async fn the_modelled_ceiling_is_the_only_width_bound_on_these_members() {
    let emulator = Emulator::new();

    // A value at the ceiling, and the same value one character wider: the first names an
    // authority to look for, the second is outside the shape the model declares.
    let head = ca_arn_head();
    let at_the_ceiling = format!("{head}{}", hex_filler(ARN_CEILING - head.chars().count()));
    let past_the_ceiling = format!("{at_the_ceiling}0");
    let certificate_head = format!("{}/certificate/", ca_arn_with_id(&hex_filler(36)));
    let certificate_at_the_ceiling = format!(
        "{certificate_head}{}",
        hex_filler(ARN_CEILING - certificate_head.chars().count())
    );
    let certificate_past_the_ceiling = format!("{certificate_at_the_ceiling}0");

    // The member the boundary names is the WIRE name of the one that failed, and the
    // requirement names the modelled maximum.
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "the authority member at the ceiling",
            json!({
                "CertificateAuthorityArn": at_the_ceiling,
                "CertificateArn": some_certificate_arn(),
            }),
            None,
        ),
        (
            "the authority member one past the ceiling",
            json!({
                "CertificateAuthorityArn": past_the_ceiling,
                "CertificateArn": some_certificate_arn(),
            }),
            Some("certificateAuthorityArn"),
        ),
        (
            "the certificate member at the ceiling",
            json!({
                "CertificateAuthorityArn": at_the_ceiling,
                "CertificateArn": certificate_at_the_ceiling,
            }),
            None,
        ),
        (
            "the certificate member one past the ceiling",
            json!({
                "CertificateAuthorityArn": at_the_ceiling,
                "CertificateArn": certificate_past_the_ceiling,
            }),
            Some("certificateArn"),
        ),
    ];

    for (case, body, refused_member) in &rows {
        match refused_member {
            None => {
                let answered = emulator
                    .refused(case, "GetCertificate", body, NOT_FOUND)
                    .await;
                let message = error_message(&answered, case);
                assert_eq!(
                    message, CA_NOT_FOUND_MESSAGE,
                    "case {case:?}: a value at the ceiling is resolved against the store, got \
                     {message:?}"
                );
            }
            Some(member) => {
                let answered = emulator
                    .refused(case, "GetCertificate", body, VALIDATION_EXCEPTION)
                    .await;
                let message = error_message(&answered, case);
                let expected = format!(
                    "1 validation error detected: Value at '{member}' failed to satisfy \
                     constraint: Member must have length less than or equal to {ARN_CEILING}"
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
            }
        }
    }
}
