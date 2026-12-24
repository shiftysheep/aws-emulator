// SPDX-License-Identifier: CC0-1.0

//! `ImportCertificate`, `DescribeCertificates` and `DeleteCertificate` — the SSL
//! certificate slice of this service.
//!
//! The rules under test:
//!
//! 1. An import persists ONE certificate built from the request and answers with it: the
//!    minted `cert` ARN that "uniquely identifies the certificate", the identifier the
//!    request named, the material it carried, the account that owns it — and the three
//!    members that are facts of the MATERIAL rather than of the request, each read off the
//!    certificate itself: the window it is valid in (`ValidFromDate`, `ValidToDate`), "the
//!    signing algorithm for the certificate" and "the key length of the cryptographic
//!    algorithm being used".
//! 2. Every later reading reports that same record: a describe answers exactly what the
//!    import answered, narrowed by the filter names the `Filters` member doc publishes
//!    ("Valid values are certificate-arn and certificate-id") and paged by `MaxRecords` and
//!    `Marker`, and a delete answers with the record it removed and leaves the account
//!    without it.
//! 3. A certificate an endpoint still names stays: `Endpoint$CertificateArn` is "the Amazon
//!    Resource Name (ARN) used for SSL connection to the endpoint", so the delete is
//!    refused while such an endpoint exists and serves once it is gone.
//! 4. A request DMS cannot accept persists nothing: an identifier outside the grammar the
//!    member doc publishes, an identifier another certificate already holds, a request
//!    carrying neither or both forms of the material, and a `CertificatePem` that is not an
//!    X.509 certificate are each refused, and the certificates the account holds are
//!    unchanged afterwards.
//!
//! The rows span what the rules generalise over: the key family and size a certificate
//! carries (RSA and two elliptic curves), the digest it was signed under, where its validity
//! window sits against the clock (open, not yet open, already closed), which form the
//! material arrives in (a PEM body or an Oracle Wallet), and how many certificates the
//! account holds (fewer and more than one page).
//!
//! Every certificate a case imports is MINTED here by a real generator, so the members read
//! off the material are compared against the window and the key the generator put in it —
//! never against a value the request carried.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};

/// The error code the framework answers a request that breaks a rule the model does not
/// express with.
const VALIDATION: &str = "ValidationException";

/// The error code DMS answers a parameter whose value it does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code DMS answers a set of parameters that cannot hold together with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombinationException";

/// What DMS answers an import that supplied neither form of the certificate material: fixed
/// text with no variable part.
const MATERIAL_REQUIRED: &str =
    "Please provide a value for either for CertificatePem or for CertificateWallet.";

/// How often a case looks again at a condition it is waiting for.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long a case waits for a condition the clock owes, which is generous enough that a
/// loaded host does not decide the outcome.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// The key a minted certificate carries, with what the certificate it signs must then be
/// reported under.
///
/// `SHA256withRSA`/`SHA256withECDSA`/`SHA384withECDSA` are the signature algorithms
/// `rcgen` writes for these three key kinds (RFC 8017 appendix C and RFC 5758 section 3.2),
/// in the `<digest>with<family>` spelling a certificate's signature algorithm is reported
/// in; the key length is the modulus' bit count for RSA and the named curve's field size
/// for an elliptic-curve key (RFC 5480 section 2.1.1.1).
#[derive(Clone, Copy, Debug)]
enum KeyKind {
    Rsa2048,
    EcP256,
    EcP384,
}

impl KeyKind {
    /// "The signing algorithm for the certificate" a certificate signed with this key is
    /// reported under.
    fn signing_algorithm(self) -> &'static str {
        match self {
            Self::Rsa2048 => "SHA256withRSA",
            Self::EcP256 => "SHA256withECDSA",
            Self::EcP384 => "SHA384withECDSA",
        }
    }

    /// "The key length of the cryptographic algorithm being used" for this key.
    fn key_length(self) -> i64 {
        match self {
            Self::Rsa2048 => 2048,
            Self::EcP256 => 256,
            Self::EcP384 => 384,
        }
    }

    /// A real key pair of this kind, in the form `rcgen` signs a certificate with.
    fn pair(self) -> rcgen::KeyPair {
        match self {
            Self::Rsa2048 => {
                // `rcgen`'s backend generates no RSA key, so the key pair comes from
                // `aws-lc-rs` and is handed to `rcgen` as the PKCS#8 PEM it reads one from.
                use aws_lc_rs::encoding::AsDer as _;

                let private =
                    aws_lc_rs::rsa::PrivateDecryptingKey::generate(aws_lc_rs::rsa::KeySize::Rsa2048)
                        .expect("an RSA-2048 key pair");
                let pkcs8 = private.as_der().expect("the PKCS#8 encoding of the RSA key");
                let pem = x509_cert::der::pem::encode_string(
                    "PRIVATE KEY",
                    x509_cert::der::pem::LineEnding::LF,
                    pkcs8.as_ref(),
                )
                .expect("the PKCS#8 key is PEM-encodable");
                rcgen::KeyPair::from_pkcs8_pem_and_sign_algo(&pem, &rcgen::PKCS_RSA_SHA256)
                    .expect("rcgen reads the RSA key")
            }
            Self::EcP256 => rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
                .expect("a P-256 key pair"),
            Self::EcP384 => rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384)
                .expect("a P-384 key pair"),
        }
    }
}

/// One case of rule 1: a certificate to mint, and where its validity window sits against
/// the instant the case runs at.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    key: KeyKind,
    /// Seconds from the case's own instant to the window's opening.
    from_offset: i64,
    /// Seconds from the case's own instant to the window's close.
    to_offset: i64,
}

/// The rows of rule 1: every key family and size the generator can mint, every digest they
/// are signed under, and a window that is open, one that has not opened yet and one that
/// has already closed — the three positions a certificate's window can have against the
/// clock.
const ROWS: &[Row] = &[
    Row {
        case: "an RSA-2048 certificate valid from an hour ago for a day",
        key: KeyKind::Rsa2048,
        from_offset: -3_600,
        to_offset: 86_400,
    },
    Row {
        case: "a P-256 certificate valid from a month ago for a year",
        key: KeyKind::EcP256,
        from_offset: -2_592_000,
        to_offset: 31_536_000,
    },
    Row {
        case: "a P-384 certificate whose window opens tomorrow",
        key: KeyKind::EcP384,
        from_offset: 86_400,
        to_offset: 172_800,
    },
    Row {
        case: "a P-256 certificate whose window has already closed",
        key: KeyKind::EcP256,
        from_offset: -172_800,
        to_offset: -86_400,
    },
];

/// One minted certificate: the PEM an import carries, beside the window the certificate's
/// own DER ended up carrying, in the epoch seconds a `TStamp` member reports an instant as.
struct Minted {
    pem: String,
    valid_from: f64,
    valid_to: f64,
}

/// A self-signed certificate carrying `row`'s key and window.
///
/// The window is stated in whole seconds because that is the resolution an X.509 validity
/// period is written at, so the two bounds below are exactly the ones the certificate
/// carries — the values a reading of the material has to report.
fn mint(row: Row, now: SystemTime) -> Minted {
    let key = row.key.pair();
    let not_before = at_offset(now, row.from_offset);
    let not_after = at_offset(now, row.to_offset);
    let mut params = rcgen::CertificateParams::new(vec!["dms.example.com".to_string()])
        .expect("certificate parameters");
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(rcgen::DnType::CommonName, "dms.example.com");
    params.distinguished_name = subject;
    params.not_before = offset_date_time(not_before);
    params.not_after = offset_date_time(not_after);
    let certificate = params.self_signed(&key).expect("a self-signed certificate");
    Minted {
        pem: certificate.pem(),
        valid_from: epoch_seconds(not_before),
        valid_to: epoch_seconds(not_after),
    }
}

/// `now` moved by `offset` whole seconds.
fn at_offset(now: SystemTime, offset: i64) -> SystemTime {
    let seconds = Duration::from_secs(offset.unsigned_abs());
    let moved = if offset < 0 {
        now - seconds
    } else {
        now + seconds
    };
    // Whole seconds: the resolution an X.509 validity bound is written at.
    UNIX_EPOCH + Duration::from_secs(epoch_seconds(moved) as u64)
}

/// `at` as the epoch seconds a `TStamp` member reports it as.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs() as f64
}

/// `at` as the date-time type `rcgen` takes a validity bound in.
fn offset_date_time(at: SystemTime) -> time::OffsetDateTime {
    time::OffsetDateTime::from_unix_timestamp(epoch_seconds(at) as i64)
        .expect("an instant inside the date-time range")
}

/// Import a certificate, asserting a 200, and answer the certificate the import reports.
async fn import(emulator: &Emulator, case: &str, body: &Value) -> Value {
    emulator
        .ok(case, "ImportCertificate", body)
        .await
        .pointer("/Certificate")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The certificates a describe reported, in the order it reported them.
fn certificates(response: &Value) -> Vec<Value> {
    response
        .pointer("/Certificates")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The certificates the account holds, read through an unfiltered describe.
async fn held(emulator: &Emulator, case: &str) -> Vec<Value> {
    certificates(&emulator.ok(case, "DescribeCertificates", &json!({})).await)
}

#[tokio::test]
async fn an_import_reports_the_window_signature_and_key_the_material_itself_carries() {
    let emulator = Emulator::new();
    let now = SystemTime::now();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let identifier = format!("cert-material-{index}");
        let minted = mint(*row, now);
        let certificate = import(
            &emulator,
            case,
            &json!({
                "CertificateIdentifier": identifier,
                "CertificatePem": minted.pem,
            }),
        )
        .await;

        let arn = text(&certificate, "/CertificateArn");
        assert!(
            arn.starts_with(&format!("arn:aws:dms:{REGION}:{ACCOUNT}:cert:")),
            "case {case:?}: expected a minted cert ARN, got {arn:?}"
        );
        assert_eq!(
            text(&certificate, "/CertificateIdentifier"),
            identifier,
            "case {case:?}: expected the identifier the request named, got {certificate}"
        );
        assert_eq!(
            text(&certificate, "/CertificateOwner"),
            ACCOUNT,
            "case {case:?}: expected the account that imported it as the owner, got \
             {certificate}"
        );
        assert_eq!(
            text(&certificate, "/CertificatePem"),
            minted.pem,
            "case {case:?}: expected the material the request carried, got {certificate}"
        );
        assert_eq!(
            certificate.get("ValidFromDate").and_then(Value::as_f64),
            Some(minted.valid_from),
            "case {case:?}: expected the certificate's own notBefore {}, got {certificate}",
            minted.valid_from
        );
        assert_eq!(
            certificate.get("ValidToDate").and_then(Value::as_f64),
            Some(minted.valid_to),
            "case {case:?}: expected the certificate's own notAfter {}, got {certificate}",
            minted.valid_to
        );
        assert_eq!(
            text(&certificate, "/SigningAlgorithm"),
            row.key.signing_algorithm(),
            "case {case:?}: expected the algorithm the certificate was signed with, got \
             {certificate}"
        );
        assert_eq!(
            certificate.get("KeyLength").and_then(Value::as_i64),
            Some(row.key.key_length()),
            "case {case:?}: expected the length of the key the certificate carries, got \
             {certificate}"
        );
        assert!(
            certificate
                .get("CertificateCreationDate")
                .and_then(Value::as_f64)
                .is_some_and(|at| at > 0.0),
            "case {case:?}: expected the instant the certificate was imported, got \
             {certificate}"
        );

        // Rule 2: the reader reports exactly the record the import answered with.
        let described = emulator
            .ok(
                case,
                "DescribeCertificates",
                &json!({ "Filters": [{ "Name": "certificate-id", "Values": [identifier] }] }),
            )
            .await;
        assert_eq!(
            certificates(&described),
            vec![certificate.clone()],
            "case {case:?}: expected the describe to report the imported certificate, got \
             {described}"
        );
    }
}

#[tokio::test]
async fn a_wallet_import_reports_the_wallet_and_no_member_the_material_cannot_answer_for() {
    let emulator = Emulator::new();

    // An Oracle Wallet is a key store rather than one X.509 certificate, so the three
    // members that are facts of an X.509 body are absent on a certificate imported from
    // one: DMS reports what it read, and it read no certificate body.
    let wallet = aws_smithy_types::base64::encode(b"a wallet this emulator stores verbatim");
    let certificate = import(
        &emulator,
        "a wallet import",
        &json!({
            "CertificateIdentifier": "cert-wallet",
            "CertificateWallet": wallet,
        }),
    )
    .await;

    assert_eq!(
        text(&certificate, "/CertificateWallet"),
        wallet,
        "case \"a wallet import\": expected the wallet the request carried, got {certificate}"
    );
    for member in ["ValidFromDate", "ValidToDate", "SigningAlgorithm", "KeyLength"] {
        assert!(
            certificate.get(member).is_none(),
            "case \"a wallet import\": expected no {member} on a certificate imported from a \
             wallet, got {certificate}"
        );
    }
    assert!(
        certificate.get("CertificatePem").is_none(),
        "case \"a wallet import\": expected no CertificatePem, got {certificate}"
    );
}

#[tokio::test]
async fn a_describe_selects_by_identifier_and_by_arn_and_pages_what_it_selected() {
    let emulator = Emulator::new();
    let now = SystemTime::now();
    let row = ROWS[1];

    // Three certificates, so a filter selecting one, a filter selecting two and a page
    // smaller than the account's holdings are all distinguishable.
    let mut identifiers = Vec::new();
    let mut arns = Vec::new();
    for index in 0..3 {
        let identifier = format!("cert-filter-{index}");
        let minted = mint(row, now);
        let certificate = import(
            &emulator,
            "three imported certificates",
            &json!({
                "CertificateIdentifier": identifier,
                "CertificatePem": minted.pem,
            }),
        )
        .await;
        arns.push(text(&certificate, "/CertificateArn"));
        identifiers.push(identifier);
    }

    // An unfiltered describe reports what the account holds, in import order.
    let all = held(&emulator, "three imported certificates").await;
    assert_eq!(
        all.iter()
            .map(|certificate| text(certificate, "/CertificateIdentifier"))
            .collect::<Vec<String>>(),
        identifiers,
        "case \"three imported certificates\": expected the certificates in import order, got \
         {all:?}"
    );

    // Both documented filter names select on this resource's two handles, and a filter
    // carrying several values selects every certificate one of them names.
    let selections: Vec<(&str, &str, Vec<String>, Vec<String>)> = vec![
        (
            "one identifier",
            "certificate-id",
            vec![identifiers[1].clone()],
            vec![identifiers[1].clone()],
        ),
        (
            "two identifiers",
            "certificate-id",
            vec![identifiers[0].clone(), identifiers[2].clone()],
            vec![identifiers[0].clone(), identifiers[2].clone()],
        ),
        (
            "one ARN",
            "certificate-arn",
            vec![arns[2].clone()],
            vec![identifiers[2].clone()],
        ),
        (
            "two ARNs",
            "certificate-arn",
            vec![arns[0].clone(), arns[1].clone()],
            vec![identifiers[0].clone(), identifiers[1].clone()],
        ),
    ];
    for (case, name, values, expected) in selections {
        let described = emulator
            .ok(
                case,
                "DescribeCertificates",
                &json!({ "Filters": [{ "Name": name, "Values": values }] }),
            )
            .await;
        assert_eq!(
            certificates(&described)
                .iter()
                .map(|certificate| text(certificate, "/CertificateIdentifier"))
                .collect::<Vec<String>>(),
            expected,
            "case {case:?}: expected the {name} filter to select {expected:?}, got {described}"
        );
    }

    // `MaxRecords` and `Marker`: a page smaller than the selection carries a marker, and
    // following it walks the rest exactly once.
    let mut walked: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut request = json!({ "MaxRecords": 1 });
        if let Some(marker) = &marker {
            request["Marker"] = json!(marker);
        }
        let page = emulator.ok("one certificate per page", "DescribeCertificates", &request).await;
        let reported = certificates(&page);
        assert_eq!(
            reported.len(),
            1,
            "case \"one certificate per page\": expected one certificate per page, got {page}"
        );
        walked.push(text(&reported[0], "/CertificateIdentifier"));
        marker = page.get("Marker").and_then(Value::as_str).map(str::to_string);
        if marker.is_none() {
            break;
        }
    }
    assert_eq!(
        walked, identifiers,
        "case \"one certificate per page\": expected the paged walk to report every \
         certificate once, got {walked:?}"
    );

    // A filter name the member doc does not publish is refused, and so is a filter that
    // selects no certificate of the account.
    let (status, response) = emulator
        .call(
            "DescribeCertificates",
            &json!({ "Filters": [{ "Name": "certificate-name", "Values": ["cert-filter-0"] }] }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            INVALID_PARAMETER_VALUE.to_string(),
            "Unrecognized filter name: certificate-name".to_string()
        ),
        "case \"an unrecognized filter name\": expected the describe to be refused, got {status} \
         {response}"
    );

    let (status, response) = emulator
        .call(
            "DescribeCertificates",
            &json!({ "Filters": [{ "Name": "certificate-id", "Values": ["cert-nothing-holds"] }] }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            "ResourceNotFoundFault".to_string(),
            "No Certificates found matching provided filters".to_string()
        ),
        "case \"a filter matching nothing\": expected the describe to be refused, got {status} \
         {response}"
    );
}

#[tokio::test]
async fn a_certificate_an_endpoint_uses_is_deletable_only_once_that_endpoint_is_gone() {
    let emulator = Emulator::new();
    let now = SystemTime::now();
    let case = "a certificate an endpoint uses";

    let minted = mint(ROWS[0], now);
    let certificate = import(
        &emulator,
        case,
        &json!({
            "CertificateIdentifier": "cert-in-use",
            "CertificatePem": minted.pem,
        }),
    )
    .await;
    let certificate_arn = text(&certificate, "/CertificateArn");

    let endpoint = emulator
        .ok(
            case,
            "CreateEndpoint",
            &json!({
                "EndpointIdentifier": "cert-in-use-endpoint",
                "EndpointType": "source",
                "EngineName": "mysql",
                "CertificateArn": certificate_arn,
            }),
        )
        .await;
    let endpoint_arn = text(&endpoint, "/Endpoint/EndpointArn");
    assert_eq!(
        text(&endpoint, "/Endpoint/CertificateArn"),
        certificate_arn,
        "case {case:?}: expected the endpoint to name the certificate, got {endpoint}"
    );

    let (status, response) = emulator
        .call(
            "DeleteCertificate",
            &json!({ "CertificateArn": certificate_arn }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response)),
        (400, "InvalidResourceStateFault".to_string()),
        "case {case:?}: expected the delete to be refused while the endpoint uses it, got \
         {status} {response}"
    );
    let refusal = text(&response, "/message");
    assert_eq!(
        refusal,
        format!("Certificate {certificate_arn} is being used for one or more endpoints."),
        "case {case:?}: expected the refusal to name the certificate that is in use, got \
         {refusal:?}"
    );

    // Nothing was taken off the account: the refusal persisted no change.
    assert_eq!(
        held(&emulator, case).await,
        vec![certificate.clone()],
        "case {case:?}: expected the certificate to stay while the endpoint uses it"
    );

    // Once no endpoint names the certificate, the delete serves and answers with the record
    // it removed.
    emulator
        .ok(
            case,
            "DeleteEndpoint",
            &json!({ "EndpointArn": endpoint_arn }),
        )
        .await;
    poll_until_endpoint_is_gone(&emulator, case, &endpoint_arn).await;

    let deleted = emulator
        .ok(
            case,
            "DeleteCertificate",
            &json!({ "CertificateArn": certificate_arn }),
        )
        .await;
    assert_eq!(
        deleted.pointer("/Certificate").cloned(),
        Some(certificate),
        "case {case:?}: expected the delete to answer with the certificate it removed, got \
         {deleted}"
    );
    assert!(
        held(&emulator, case).await.is_empty(),
        "case {case:?}: expected the account to hold no certificate after the delete"
    );

    // A second delete names a certificate the account no longer holds.
    let (status, response) = emulator
        .call(
            "DeleteCertificate",
            &json!({ "CertificateArn": certificate_arn }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            "ResourceNotFoundFault".to_string(),
            format!("Certificate for {certificate_arn} not found.")
        ),
        "case {case:?}: expected the second delete to be refused, got {status} {response}"
    );
}

/// Poll `DescribeEndpoints` until the endpoint `arn` names has left the account, which is
/// what its own delete owes the clock. A case waits for that CONDITION rather than for a
/// span of time.
async fn poll_until_endpoint_is_gone(emulator: &Emulator, case: &str, arn: &str) {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let (status, response) = emulator
            .call(
                "DescribeEndpoints",
                &json!({ "Filters": [{ "Name": "endpoint-arn", "Values": [arn] }] }),
            )
            .await;
        if status != 200 {
            // The endpoint has left the account only when the describe narrowed to it says
            // so: the one refusal `DescribeEndpoints` models for filters matching nothing.
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundFault"),
                "case {case:?}: expected the describe to report that nothing matches the \
                 deleted endpoint, got {status} {response}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the deleted endpoint never left the account; the describe still \
             answered {status} with {response}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_request_dms_cannot_accept_imports_nothing() {
    let emulator = Emulator::new();
    let now = SystemTime::now();
    let minted = mint(ROWS[0], now);

    // One certificate the account does hold, so the duplicate-identifier row has an
    // identifier to collide with and every refusal can be checked to have changed nothing.
    let existing = import(
        &emulator,
        "the certificate the account holds",
        &json!({
            "CertificateIdentifier": "cert-held",
            "CertificatePem": minted.pem,
        }),
    )
    .await;
    let existing_arn = text(&existing, "/CertificateArn");

    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "an identifier that does not begin with a letter",
            json!({ "CertificateIdentifier": "1cert", "CertificatePem": minted.pem }),
            VALIDATION,
            "CertificateIdentifier must begin with a letter: 1cert".to_string(),
        ),
        (
            "an identifier that ends with a hyphen",
            json!({ "CertificateIdentifier": "cert-", "CertificatePem": minted.pem }),
            VALIDATION,
            "CertificateIdentifier must not end with a hyphen: cert-".to_string(),
        ),
        (
            "an identifier with two consecutive hyphens",
            json!({ "CertificateIdentifier": "cert--two", "CertificatePem": minted.pem }),
            VALIDATION,
            "CertificateIdentifier must not contain two consecutive hyphens: cert--two"
                .to_string(),
        ),
        (
            "an identifier outside the alphabet",
            json!({ "CertificateIdentifier": "cert_one", "CertificatePem": minted.pem }),
            VALIDATION,
            "CertificateIdentifier must contain only ASCII letters, digits and hyphens: \
             cert_one"
                .to_string(),
        ),
        (
            "no material at all",
            json!({ "CertificateIdentifier": "cert-no-material" }),
            INVALID_PARAMETER_VALUE,
            MATERIAL_REQUIRED.to_string(),
        ),
        (
            "an empty CertificatePem",
            json!({ "CertificateIdentifier": "cert-empty-pem", "CertificatePem": "" }),
            INVALID_PARAMETER_VALUE,
            MATERIAL_REQUIRED.to_string(),
        ),
        (
            "a CertificatePem of whitespace alone",
            json!({ "CertificateIdentifier": "cert-blank-pem", "CertificatePem": " \n\t " }),
            INVALID_PARAMETER_VALUE,
            MATERIAL_REQUIRED.to_string(),
        ),
        (
            "an empty CertificateWallet",
            json!({
                "CertificateIdentifier": "cert-empty-wallet",
                "CertificateWallet": aws_smithy_types::base64::encode(b""),
            }),
            INVALID_PARAMETER_VALUE,
            MATERIAL_REQUIRED.to_string(),
        ),
        (
            "both members supplied empty",
            json!({
                "CertificateIdentifier": "cert-empty-both",
                "CertificatePem": "",
                "CertificateWallet": aws_smithy_types::base64::encode(b""),
            }),
            INVALID_PARAMETER_VALUE,
            MATERIAL_REQUIRED.to_string(),
        ),
        (
            "both forms of the material",
            json!({
                "CertificateIdentifier": "cert-two-materials",
                "CertificatePem": minted.pem,
                "CertificateWallet": aws_smithy_types::base64::encode(b"a wallet"),
            }),
            INVALID_PARAMETER_COMBINATION,
            "CertificatePem and CertificateWallet cannot both be provided.".to_string(),
        ),
        (
            "material that is not an X.509 certificate",
            json!({
                "CertificateIdentifier": "cert-not-a-certificate",
                "CertificatePem": "-----BEGIN CERTIFICATE-----\nnot a certificate\n-----END CERTIFICATE-----\n",
            }),
            "InvalidCertificateFault",
            "The certificate provided is not a PEM-encoded X.509 certificate.".to_string(),
        ),
        (
            "material that is not PEM at all",
            json!({
                "CertificateIdentifier": "cert-not-pem",
                "CertificatePem": "a certificate, honestly",
            }),
            "InvalidCertificateFault",
            "The certificate provided is not a PEM-encoded X.509 certificate.".to_string(),
        ),
        (
            "an identifier another certificate already holds",
            json!({ "CertificateIdentifier": "cert-held", "CertificatePem": minted.pem }),
            "ResourceAlreadyExistsFault",
            "Certificate with identifier cert-held already exists.".to_string(),
        ),
    ];

    for (case, body, code, message) in rows {
        let (status, response) = emulator.call("ImportCertificate", &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, code.to_string(), message.clone()),
            "case {case:?}: expected the import to be refused with {code} {message:?}, got \
             {status} {response}"
        );
        assert_eq!(
            held(&emulator, case).await,
            vec![existing.clone()],
            "case {case:?}: expected the refused import to have persisted nothing"
        );
    }

    // The conflict reports the ARN of the certificate already holding the identifier in the
    // modelled member rather than in the sentence.
    let (_, response) = emulator
        .call(
            "ImportCertificate",
            &json!({ "CertificateIdentifier": "cert-held", "CertificatePem": minted.pem }),
        )
        .await;
    assert_eq!(
        text(&response, "/resourceArn"),
        existing_arn,
        "case \"an identifier another certificate already holds\": expected the conflict to \
         report the existing certificate's ARN, got {response}"
    );
}

#[tokio::test]
async fn a_member_that_carries_nothing_supplies_no_material_so_the_other_form_imports() {
    let emulator = Emulator::new();
    let now = SystemTime::now();
    let minted = mint(ROWS[0], now);
    let wallet = aws_smithy_types::base64::encode(b"a wallet this emulator stores verbatim");

    // A member holding nothing supplies no material, so each row below supplies exactly ONE
    // form of it even though both members are present: the import serves rather than being
    // refused as supplying two, and the certificate reports only the form that carried
    // something.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a PEM beside an empty wallet",
            json!({
                "CertificateIdentifier": "cert-pem-empty-wallet",
                "CertificatePem": minted.pem,
                "CertificateWallet": aws_smithy_types::base64::encode(b""),
            }),
            true,
        ),
        (
            "a wallet beside an empty PEM",
            json!({
                "CertificateIdentifier": "cert-wallet-empty-pem",
                "CertificatePem": "",
                "CertificateWallet": wallet,
            }),
            false,
        ),
        (
            "a wallet beside a PEM of whitespace alone",
            json!({
                "CertificateIdentifier": "cert-wallet-blank-pem",
                "CertificatePem": "  \n ",
                "CertificateWallet": wallet,
            }),
            false,
        ),
    ];

    for (case, body, from_pem) in rows {
        let certificate = import(&emulator, case, &body).await;
        assert_eq!(
            certificate.get("CertificatePem").and_then(Value::as_str),
            from_pem.then_some(minted.pem.as_str()),
            "case {case:?}: expected the PEM to be reported only where one was supplied, got \
             {certificate}"
        );
        assert_eq!(
            certificate.get("CertificateWallet").and_then(Value::as_str),
            (!from_pem).then_some(wallet.as_str()),
            "case {case:?}: expected the wallet to be reported only where one was supplied, \
             got {certificate}"
        );
        // The three members that are facts of an X.509 body are read off the material, so
        // they are reported for the PEM row and absent for a wallet, which carries no
        // certificate body.
        assert_eq!(
            certificate.get("SigningAlgorithm").and_then(Value::as_str),
            from_pem.then_some(ROWS[0].key.signing_algorithm()),
            "case {case:?}: expected the signing algorithm of the material supplied, got \
             {certificate}"
        );
    }
}

#[tokio::test]
async fn a_delete_of_a_certificate_the_account_does_not_hold_names_it_in_the_refusal() {
    let emulator = Emulator::new();
    let now = SystemTime::now();
    let minted = mint(ROWS[0], now);

    // One certificate the account does hold, so every refusal below is about the ARN the
    // request named rather than about an empty account.
    let held_certificate = import(
        &emulator,
        "the certificate the account holds",
        &json!({
            "CertificateIdentifier": "cert-held",
            "CertificatePem": minted.pem,
        }),
    )
    .await;
    let held_arn = text(&held_certificate, "/CertificateArn");

    // The ARNs span what the refusal generalises over: a well-formed cert ARN of this
    // account, one of another account, one of another Region, one whose resource id differs
    // only in case from the certificate the account does hold, and a value that is no ARN at
    // all. Each names no certificate of the account, so each is refused the same way, with
    // the ARN the request carried.
    let held_id = held_arn
        .rsplit(':')
        .next()
        .expect("a cert ARN ends in its resource id")
        .to_string();
    let arns = vec![
        format!("arn:aws:dms:{REGION}:{ACCOUNT}:cert:N4UJDZQ2XW7K6RV5A3BHMC9FGT"),
        format!("arn:aws:dms:{REGION}:000000000001:cert:{held_id}"),
        format!("arn:aws:dms:eu-central-1:{ACCOUNT}:cert:{held_id}"),
        format!("arn:aws:dms:{REGION}:{ACCOUNT}:cert:{}", held_id.to_lowercase()),
        "not-an-arn".to_string(),
    ];

    for arn in arns {
        let (status, response) = emulator
            .call("DeleteCertificate", &json!({ "CertificateArn": arn }))
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                "ResourceNotFoundFault".to_string(),
                format!("Certificate for {arn} not found.")
            ),
            "case {arn:?}: expected the delete to be refused as not found, got {status} \
             {response}"
        );
    }

    // Nothing the refusals named left the account.
    assert_eq!(
        held(&emulator, "the certificate the account holds").await,
        vec![held_certificate],
        "case \"the certificate the account holds\": expected the refused deletes to have \
         removed nothing"
    );
}
