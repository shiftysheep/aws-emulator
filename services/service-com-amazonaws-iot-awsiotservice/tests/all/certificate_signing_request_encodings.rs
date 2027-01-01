// SPDX-License-Identifier: CC0-1.0

//! The two ENCODINGS a certification request travels in, end to end over the wire.
//!
//! The rule under test: `CreateCertificateFromCsr` "creates an X.509 certificate using the
//! specified certificate signing request", and `CertificateSigningRequest` is modelled
//! `@length 1..4096` with pattern `^[\s\S]*$`
//! (`smithy_query(query="operation",operation="CreateCertificateFromCsr")`) — nothing
//! requires the PEM armor. The value a caller sends is therefore the PKCS#10
//! `CertificationRequest` in either encoding: the armored block, or the bare base64 of the
//! same DER bytes. Both are served, both certify the key the REQUEST carries, and each call
//! issues a certificate of its own ("Reusing the same certificate signing request (CSR)
//! results in a distinct certificate").
//!
//! The table spans what the rule generalises over rather than one recorded request: the
//! ENCODING (armored, bare base64 on one line, bare base64 still wrapped across lines, bare
//! base64 with the padding left off) and the key the request carries (an ECDSA P-256 key and
//! an ECDSA P-384 key, two of the curves the operation documents).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use x509_cert::der::{DecodePem, Encode};

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The status a certificate issued without `setAsActive` carries
/// (`CreateCertificateFromCsr$setAsActive` "specifies whether the certificate is active").
const INACTIVE: &str = "INACTIVE";

/// A SigV4 `Authorization` header naming the `iot` signing name and the region.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// `CreateCertificateFromCsr`: `POST /certificates`.
    async fn create_from_csr(&self, material: &str) -> Reply {
        self.call(
            "POST",
            "/certificates",
            Some(&json!({ "certificateSigningRequest": material })),
        )
        .await
    }

    /// `DescribeCertificate`: `GET /certificates/{certificateId}`.
    async fn describe(&self, certificate_id: &str) -> Reply {
        self.call("GET", &format!("/certificates/{certificate_id}"), None)
            .await
    }
}

/// The key a case's certification request carries.
#[derive(Debug, Clone, Copy)]
enum Key {
    /// An ECDSA P-256 key, `rcgen`'s default and one of the curves the operation documents
    /// ("an ECC key from NIST P-256, NIST P-384, or NIST P-521 curves").
    EcdsaP256,
    /// An ECDSA P-384 key, another of those curves.
    EcdsaP384,
}

impl Key {
    fn generate(self) -> ::rcgen::KeyPair {
        match self {
            Self::EcdsaP256 => ::rcgen::KeyPair::generate().expect("a key pair is generated"),
            Self::EcdsaP384 => ::rcgen::KeyPair::generate_for(&::rcgen::PKCS_ECDSA_P384_SHA384)
                .expect("a P-384 key pair is generated"),
        }
    }
}

/// A PKCS#10 certification request over a fresh key of `key`, as the PEM block a client
/// writes one out as.
fn certification_request(common_name: &str, key: Key) -> String {
    let key = key.generate();
    let mut params =
        ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, common_name);
    params.distinguished_name = subject;
    params
        .serialize_request(&key)
        .expect("a certification request")
        .pem()
        .expect("the certification request encodes as PEM")
}

/// The armor stripped off `pem`, with the body's own line breaks kept.
fn wrapped_body(pem: &str) -> String {
    pem.lines()
        .filter(|line| !line.starts_with("-----"))
        .collect::<Vec<&str>>()
        .join("\n")
}

/// The same body on ONE line, which is how a client that base64-encodes the DER itself
/// usually writes it.
fn single_line_body(pem: &str) -> String {
    wrapped_body(pem).replace('\n', "")
}

/// The same body with the trailing padding left off.
fn unpadded_body(pem: &str) -> String {
    single_line_body(pem).trim_end_matches('=').to_string()
}

/// The `SubjectPublicKeyInfo` the certification request `pem` carries, DER-encoded.
fn request_public_key(pem: &str) -> Vec<u8> {
    let request = ::x509_cert::request::CertReq::from_pem(pem.as_bytes())
        .expect("the fixture is a certification request");
    request
        .info
        .public_key
        .to_der()
        .expect("the key re-encodes as DER")
}

/// The `SubjectPublicKeyInfo` the issued certificate `pem` certifies, DER-encoded.
fn certificate_public_key(pem: &str) -> Vec<u8> {
    let certificate =
        ::x509_cert::Certificate::from_pem(pem.as_bytes()).expect("the issued certificate is PEM");
    certificate
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .expect("the key re-encodes as DER")
}

/// One row: how the request is encoded on the wire.
struct Encoding {
    label: &'static str,
    encode: fn(&str) -> String,
}

fn encodings() -> Vec<Encoding> {
    vec![
        Encoding {
            label: "the armored PEM block",
            encode: str::to_string,
        },
        Encoding {
            label: "bare base64 DER on one line",
            encode: single_line_body,
        },
        Encoding {
            label: "bare base64 DER still wrapped across lines",
            encode: wrapped_body,
        },
        Encoding {
            label: "bare base64 DER with the padding left off",
            encode: unpadded_body,
        },
    ]
}

/// RULE: every encoding of one certification request is served, and the certificate issued
/// over it certifies the key the request carries.
#[tokio::test]
async fn a_certification_request_is_read_in_either_encoding() {
    for key in [Key::EcdsaP256, Key::EcdsaP384] {
        let pem = certification_request("sensor-encoding", key);
        let expected_key = request_public_key(&pem);
        let mut issued_ids: Vec<String> = Vec::new();
        let emulator = Emulator::new();

        for Encoding { label, encode } in encodings() {
            let case = format!("{key:?} / {label}");
            let material = encode(&pem);
            let created = emulator.create_from_csr(&material).await;
            assert_eq!(
                created.status, 200,
                "case {case:?}: the request must be served, got {created:?}"
            );
            let certificate_id = created
                .text("certificateId")
                .unwrap_or_else(|| panic!("case {case:?}: expected a certificateId"));
            let certificate_pem = created
                .text("certificatePem")
                .unwrap_or_else(|| panic!("case {case:?}: expected a certificatePem"));
            assert_eq!(
                certificate_public_key(&certificate_pem),
                expected_key,
                "case {case:?}: the certificate must certify the key the request carried"
            );
            assert_eq!(
                created.text("certificateArn"),
                Some(format!(
                    "arn:aws:iot:{REGION}:000000000000:cert/{certificate_id}"
                )),
                "case {case:?}: the ARN must name the issued certificate, got {created:?}"
            );

            // `setAsActive` was not stated, so the certificate is issued INACTIVE and reads
            // back that way.
            let described = emulator.describe(&certificate_id).await;
            assert_eq!(
                (
                    described.status,
                    described.body["certificateDescription"]["status"].as_str(),
                ),
                (200, Some(INACTIVE)),
                "case {case:?}: the issued certificate must read back INACTIVE, got \
                 {described:?}"
            );
            issued_ids.push(certificate_id);
        }

        // Each call issued a certificate of its OWN, whichever encoding carried the request:
        // "Reusing the same certificate signing request (CSR) results in a distinct
        // certificate".
        let mut distinct = issued_ids.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            issued_ids.len(),
            "key {key:?}: every call must issue a distinct certificate, got {issued_ids:?}"
        );
    }
}
