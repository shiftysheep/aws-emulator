// SPDX-License-Identifier: CC0-1.0

//! What a custom domain name configured for MUTUAL TLS does with the certificate a client
//! presents on the address it publishes, end to end in one process: the handshake, the
//! truststore the presented chain is validated against, and what the call the gateway serves
//! reports about the certificate it arrived under.
//!
//! The rule these cases assert, one level above the recorded case (one domain name, one
//! truststore, one client certificate):
//!
//! > **A custom domain name carrying `MutualTlsAuthentication` ASKS every client on its
//! > address for a certificate and admits only one that chains to a certificate authority of
//! > the truststore the configuration names.** "If specified, API Gateway performs two-way
//! > authentication between the client and the server. Clients must present a trusted
//! > certificate to access your API" (`DomainName$MutualTlsAuthentication`), and the
//! > truststore is "an Amazon S3 URL that specifies the truststore for mutual TLS
//! > authentication" (`MutualTlsAuthentication$TruststoreUri`). So, per connection: a client
//! > presenting NO certificate gets no HTTP answer at all — its handshake is ended at the TLS
//! > layer, because the certificate is mandatory; a client whose certificate chains to no
//! > authority of the truststore completes the handshake and is refused `403` with the body
//! > the gateway's front door words such a refusal with; and a client whose certificate DOES
//! > chain to one is served the stage the record's api mapping names, with the certificate it
//! > presented reported to that stage's integration as the `clientCert` of the call's own
//! > request context — `subjectDN`, `issuerDN`, `serialNumber` and `clientCertPem`, each read
//! > out of the presented certificate's own bytes.
//!
//! The rows span what the rule generalises over: which authority signed the client's
//! certificate (one the truststore holds, one it does not, and one whose own validity window
//! has closed), whether a certificate is presented at all, and which truststore object the
//! record names (a clean bundle and one that also holds an expired authority, the bundle
//! `TruststoreWarnings` reports on) — so no row can be answered by a value fitted to one
//! recorded certificate or bundle.
//!
//! Nothing asserted here is a value this emulator filled in: every certificate is minted by
//! `rcgen` with a subject, an issuer and a serial written out in the row, each truststore is
//! staged through Amazon S3's OWN `PutObject`, the serving certificate is brought in through
//! Certificate Manager's OWN `ImportCertificate`, the client is a real `rustls` client that
//! dials the published address in this process, and every served row is answered by a
//! FUNCTION that ran and echoed the event it was handed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::custom_domain_certificate_presentation::{client_config_presenting, mint};
use crate::custom_domain_mapping_invoke::{control, given_mapping};
use crate::http_api_backend_dispatch::{
    emulator_with_lambda, given_api, given_function, lambda_integration, ECHO_EVENT,
};
use crate::published_invoke_socket_front_door::{dialable_port, Answered};

/// The Region every call of this suite is signed for — the one the harnesses it reuses sign
/// for, and so the Region the truststore object is read from, since
/// `MutualTlsAuthentication` carries none of its own.
const REGION: &str = "us-east-1";

/// The custom domain name every case is made against.
const DOMAIN: &str = "shop.mtls.example.com";

/// The bucket every truststore of this suite is staged in, and the two objects in it: a clean
/// bundle holding the trusted authority alone, and one holding that authority beside an
/// authority whose validity window has closed.
const BUCKET: &str = "apigatewayv2-mtls-truststores";
const CLEAN_KEY: &str = "good.pem";
const MIXED_KEY: &str = "mixed.pem";

/// The route the mapped api declares, which every case asks the published address for.
const ROUTE: &str = "GET /who";
const PATH: &str = "/who";

/// The `SecurityPolicy` and the endpoint type the record is created with.
const SECURITY_POLICY: &str = "TLS_1_2";
const REGIONAL: &str = "REGIONAL";

/// The `DomainNameStatus` a settled record reports.
const AVAILABLE: &str = "AVAILABLE";

/// What the mapped stage answers a client the truststore trusted, and what the front door
/// answers one it did not.
const SERVED: u16 = 200;
const REFUSED: u16 = 403;
const REFUSED_MESSAGE: &str = "Forbidden";

/// How long one dial and handshake may take before a case fails, and how long the exchange on
/// top of it may take: generous for a loaded machine, and bounded so a connection that will
/// never answer fails instead of hanging the suite.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(60);
const ANSWER_DEADLINE: Duration = Duration::from_secs(30);

/// How long a case waits for every endpoint of the record to report [`AVAILABLE`], and how
/// often it looks again. The CONDITION is what is waited for; the deadline only bounds the
/// wait, and nothing here asserts on elapsed time.
const SETTLED_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

// ---------------------------------------------------------------------------
// The emulator: this service, the owner of functions, of certificates and of objects
// ---------------------------------------------------------------------------

/// This service, AWS Lambda, Certificate Manager and Amazon S3 on ONE engine, with a
/// certificate client over the router's own in-process callback.
///
/// All four are needed for the rule to be worth anything: the route is answered by a function
/// Lambda holds and runs, the certificate the address presents is Certificate Manager's
/// resource, and the truststore the presented client certificate is validated against is an
/// Amazon S3 object — so each is driven through the service that OWNS it rather than planted
/// in this service's store.
fn emulator_with_mutual_tls() -> (
    MultiServiceRouter,
    Arc<engine::InMemoryEngine>,
    ::aws_sdk_acm::Client,
) {
    let (mut router, engine) = emulator_with_lambda();
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    let callback = EmbeddedEmulator::from_router(router.clone());
    let config = ::aws_sdk_acm::Config::builder()
        .behavior_version(::aws_sdk_acm::config::BehaviorVersion::latest())
        .region(::aws_sdk_acm::config::Region::new(REGION.to_string()))
        .endpoint_url(format!("https://acm.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_acm::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_acm::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_acm::config::StalledStreamProtectionConfig::disabled())
        .build();
    (router, engine, ::aws_sdk_acm::Client::from_conf(config))
}

/// Bring one minted leaf in through Certificate Manager's OWN `ImportCertificate`, and answer
/// the ARN it was stored under — the ARN a custom domain name's configuration then names.
async fn imported(
    certificates: &::aws_sdk_acm::Client,
    case: &str,
    certificate_pem: &str,
    private_key_pem: &str,
) -> String {
    let answer = certificates
        .import_certificate()
        .certificate(::aws_smithy_types::Blob::new(
            certificate_pem.as_bytes().to_vec(),
        ))
        .private_key(::aws_smithy_types::Blob::new(
            private_key_pem.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: ImportCertificate must succeed: {error:?}"));
    answer
        .certificate_arn()
        .unwrap_or_else(|| panic!("case {case:?}: ImportCertificate must answer the ARN it stored"))
        .to_string()
}

// ---------------------------------------------------------------------------
// The truststore, staged through the service that owns objects
// ---------------------------------------------------------------------------

/// Dispatch one request against Amazon S3's REST surface, path-style, signed for [`REGION`].
async fn object_store(router: &MultiServiceRouter, method: &str, path: &str, body: &str) -> u16 {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTAPIGWV2/20261021/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", "application/octet-stream")
        .body(bytes::Bytes::from(body.to_owned()))
        .expect("a well-formed object-store request");
    Box::pin(router.dispatch(request)).await.status().as_u16()
}

/// Create the bucket and stage both truststore bundles through Amazon S3's own API.
async fn given_truststores(router: &MultiServiceRouter, clean: &str, mixed: &str) {
    let created = object_store(router, "PUT", &format!("/{BUCKET}"), "").await;
    assert_eq!(
        created, 200,
        "setup CreateBucket({BUCKET}): expected 200, got {created}"
    );
    for (key, bundle) in [(CLEAN_KEY, clean), (MIXED_KEY, mixed)] {
        let staged = object_store(router, "PUT", &format!("/{BUCKET}/{key}"), bundle).await;
        assert_eq!(
            staged, 200,
            "setup PutObject({BUCKET}, {key}): expected 200, got {staged}"
        );
    }
}

/// The `s3://` address of one staged bundle, which is what `TruststoreUri` names.
fn truststore_uri(key: &str) -> String {
    format!("s3://{BUCKET}/{key}")
}

// ---------------------------------------------------------------------------
// Real certificates: the authorities, and the client certificates they sign
// ---------------------------------------------------------------------------

/// One certificate authority a case signs client certificates with.
struct Authority {
    certificate: rcgen::Certificate,
    key: rcgen::KeyPair,
    /// Its own certificate as a truststore bundle holds it.
    pem: String,
}

/// A real certificate authority whose own distinguished name is the single common name
/// `common_name`, valid from the first day of `from_year` until the first day of `to_year` —
/// so a case can mint one whose validity window covers this run and one whose window closed
/// long before it.
fn authority(common_name: &str, from_year: i32, to_year: i32) -> Authority {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    params.key_usages = vec![
        rcgen::KeyUsagePurpose::KeyCertSign,
        rcgen::KeyUsagePurpose::CrlSign,
        rcgen::KeyUsagePurpose::DigitalSignature,
    ];
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(rcgen::DnType::CommonName, common_name);
    params.distinguished_name = subject;
    params.not_before = rcgen::date_time_ymd(from_year, 1, 1);
    params.not_after = rcgen::date_time_ymd(to_year, 1, 1);
    let certificate = params.self_signed(&key).expect("a self-signed authority");
    let pem = certificate.pem();
    Authority {
        certificate,
        key,
        pem,
    }
}

/// One client certificate a case presents: the material a `rustls` client presents it with,
/// and its own bytes, which is what the reported `clientCertPem` has to read back as.
struct ClientCertificate {
    certificate_der: Vec<u8>,
    private_key_pem: String,
}

/// A real client certificate signed by `signer`, carrying `organization` and `common_name` as
/// its subject (in that reading order) and `serial` as its serial number, valid over a window
/// that covers any plausible run of this suite.
fn client_certificate(
    signer: &Authority,
    organization: &str,
    common_name: &str,
    serial: &[u8],
) -> ClientCertificate {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = rcgen::DistinguishedName::new();
    // RFC 4514 renders a distinguished name in the REVERSE of the order the certificate
    // encodes its attributes, so the attribute pushed LAST is the one written first.
    subject.push(rcgen::DnType::CommonName, common_name);
    subject.push(rcgen::DnType::OrganizationName, organization);
    params.distinguished_name = subject;
    params.serial_number = Some(rcgen::SerialNumber::from(serial.to_vec()));
    params.not_before = rcgen::date_time_ymd(2020, 1, 1);
    params.not_after = rcgen::date_time_ymd(2100, 1, 1);
    let certificate = params
        .signed_by(&key, &signer.certificate, &signer.key)
        .expect("a signed client certificate");
    ClientCertificate {
        certificate_der: certificate.der().to_vec(),
        private_key_pem: key.serialize_pem(),
    }
}

// ---------------------------------------------------------------------------
// The record, and the address it publishes
// ---------------------------------------------------------------------------

/// `CreateDomainName` for a REGIONAL endpoint presenting `certificate_arn`, verified as the
/// account's own with `ownership_arn`, and enforcing the truststore at `truststore`; answers
/// the ADDRESS the record publishes for its endpoint.
///
/// The ownership-verification certificate is part of the request because the certificate the
/// endpoint presents here is one the client IMPORTED: "only required when configuring mutual
/// TLS and using an ACM imported or private CA certificate ARN as the regional certificate"
/// (`DomainNameConfiguration$OwnershipVerificationCertificateArn`).
async fn created_domain(
    emulator: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    certificate_arn: &str,
    ownership_arn: &str,
    truststore: &str,
) -> String {
    let (status, created) = control(
        emulator,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": DOMAIN,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn,
                "ownershipVerificationCertificateArn": ownership_arn,
                "endpointType": REGIONAL,
                "securityPolicy": SECURITY_POLICY
            }],
            "mutualTlsAuthentication": { "truststoreUri": truststore }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateDomainName must answer 201, got {status} {created}"
    );
    let published = created
        .pointer("/domainNameConfigurations/0/apiGatewayDomainName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let served_at = crate::api_lifecycle::served_domain_name_authority(engine, DOMAIN);
    // The member publishes the NAME of the endpoint serving the record, and that name stands for
    // the address this emulator serves it at — which is what the cases below dial.
    assert!(
        crate::api_lifecycle::names_an_endpoint_host(&published),
        "case {case:?}: expected the endpoint's own DNS host name, got {published:?}"
    );
    assert!(
        crate::api_lifecycle::publishes_an_endpoint_address(&served_at),
        "case {case:?}: expected the published name to stand for the address this emulator serves \
         the record at, got {served_at:?}"
    );
    served_at
}

/// `UpdateDomainName`, moving the record onto the truststore at `truststore`.
async fn configured_truststore(emulator: &MultiServiceRouter, case: &str, truststore: &str) {
    let (status, updated) = control(
        emulator,
        "PATCH",
        &format!("/v2/domainnames/{DOMAIN}"),
        Some(json!({ "mutualTlsAuthentication": { "truststoreUri": truststore } })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateDomainName must answer 200, got {status} {updated}"
    );
}

/// `GetDomainName`, looked at again until every configuration entry reports [`AVAILABLE`] or
/// the deadline passes; answers the record read back.
async fn settled(emulator: &MultiServiceRouter, case: &str) -> Value {
    let deadline = Instant::now() + SETTLED_DEADLINE;
    loop {
        let (status, record) = control(
            emulator,
            "GET",
            &format!("/v2/domainnames/{DOMAIN}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDomainName must answer 200, got {status} {record}"
        );
        let statuses: Vec<String> = record
            .pointer("/domainNameConfigurations")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| {
                        entry
                            .get("domainNameStatus")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !statuses.is_empty() && statuses.iter().all(|reported| reported == AVAILABLE) {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every endpoint to reach {AVAILABLE}, got {statuses:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

// ---------------------------------------------------------------------------
// The client: TLS to the published address, presenting a certificate or none
// ---------------------------------------------------------------------------

/// What one connection to the published address produced: the answer the request was given
/// through the tunnel, or NOTHING AT ALL — which is what a mutual-TLS front door gives a
/// client presenting no certificate, and why this suite reads an answer itself rather than
/// through the reader its siblings share (`published_invoke_socket_front_door::exchanged`),
/// which has no answer to hand back for a connection that carried none.
enum Exchange {
    Answered(Answered),
    NoAnswer(String),
}

/// Write one `GET PATH` carrying the custom domain name as its `Host` on `stream` and read
/// what comes back: the answer, or the reason there was none.
///
/// A connection a mutual-TLS front door ended at the TLS layer carries no HTTP bytes at all,
/// which arrives as a refused write, a failed read (an alert, a reset) or a zero-byte close —
/// each of them the absence of an answer rather than an answer of any kind.
async fn exchanged_or_nothing<Conn: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    case: &str,
    mut stream: Conn,
) -> Exchange {
    let wire = format!("GET {PATH} HTTP/1.1\r\nHost: {DOMAIN}\r\nConnection: close\r\n\r\n");
    match tokio::time::timeout(ANSWER_DEADLINE, stream.write_all(wire.as_bytes())).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => return Exchange::NoAnswer(format!("the request was refused: {error}")),
        Err(_elapsed) => {
            return Exchange::NoAnswer("the request could not be written in time".to_string())
        }
    }
    let mut raw = Vec::new();
    match tokio::time::timeout(ANSWER_DEADLINE, stream.read_to_end(&mut raw)).await {
        Ok(Ok(_read)) => {}
        Ok(Err(error)) => return Exchange::NoAnswer(format!("the connection ended: {error}")),
        Err(_elapsed) => return Exchange::NoAnswer("nothing was answered in time".to_string()),
    }
    if raw.is_empty() {
        return Exchange::NoAnswer("the connection was closed with no byte sent".to_string());
    }
    let answered = String::from_utf8_lossy(&raw).to_string();
    let Some((head, body)) = answered.split_once("\r\n\r\n") else {
        return Exchange::NoAnswer(format!("no HTTP answer was framed: {answered:?}"));
    };
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a status line, got {head:?}"));
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Exchange::Answered(Answered {
        status,
        headers,
        body: body.to_string(),
    })
}

/// Dial `authority`, complete a TLS handshake asking for the custom domain name (the SNI a
/// client that resolved its own DNS record sends, RFC 6066 §3) presenting `identity` when the
/// row has one, and send one `GET` carrying that same name as the `Host` — which is exactly
/// what a customer of the published value does.
async fn tls_request(
    case: &str,
    authority: &str,
    identity: Option<&ClientCertificate>,
) -> Exchange {
    let port = dialable_port(case, authority);
    let conn = tokio::time::timeout(
        HANDSHAKE_DEADLINE,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    .unwrap_or_else(|_| panic!("case {case:?}: {authority} did not accept a connection in time"))
    .unwrap_or_else(|error| panic!("case {case:?}: {authority} refused a connection: {error}"));
    let asked_for = rustls::pki_types::ServerName::try_from(DOMAIN.to_string())
        .unwrap_or_else(|error| panic!("case {case:?}: {DOMAIN} is no server name: {error}"));
    let presented = identity.map(|identity| {
        (
            identity.certificate_der.clone(),
            identity.private_key_pem.clone(),
        )
    });
    let connector = tokio_rustls::TlsConnector::from(client_config_presenting(presented.as_ref()));
    let handshake = tokio::time::timeout(HANDSHAKE_DEADLINE, connector.connect(asked_for, conn))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the handshake did not complete in time"));
    let stream = match handshake {
        Ok(stream) => stream,
        // A handshake the front door ended is exactly the refusal a client presenting no
        // certificate is owed: no HTTP response is ever written on such a connection. Which
        // SIDE observes the end depends on the version negotiated — under TLS 1.3 the client
        // finishes before the server's alert arrives — so the read below is the other half of
        // the same observation.
        Err(error) => return Exchange::NoAnswer(format!("the handshake ended: {error}")),
    };
    exchanged_or_nothing(case, stream).await
}

/// The answer an exchange the front door ANSWERED carries, and a failure naming the case for
/// one it did not.
fn answered(case: &str, exchange: Exchange) -> Answered {
    match exchange {
        Exchange::Answered(answer) => answer,
        Exchange::NoAnswer(reason) => {
            panic!("case {case:?}: expected an HTTP answer, got none: {reason}")
        }
    }
}

// ---------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------

/// What a row expects of the connection it makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The stage answers, and the call reports the certificate the client presented.
    Served,
    /// The handshake completes and the front door refuses the request in HTTP.
    Forbidden,
    /// No HTTP answer at all: the connection is ended at the TLS layer.
    NoHttpAnswer,
}

/// The subject the trusted client certificate carries, in the order RFC 4514 renders it, and
/// the serial it was minted with — both written out here rather than read back through the
/// code under test. The serial's octets are `0x01 0x02 0x03`, which is 66051 in decimal.
const TRUSTED_ORGANIZATION: &str = "Example Corp";
const TRUSTED_COMMON_NAME: &str = "ok.mtls.example.com";
const TRUSTED_SUBJECT_DN: &str = "O=Example Corp,CN=ok.mtls.example.com";
const TRUSTED_SERIAL: &[u8] = &[0x01, 0x02, 0x03];
const TRUSTED_SERIAL_NUMBER: &str = "66051";

/// The authorities: the one the truststore holds, one whose window has closed that the mixed
/// bundle also holds, and one no bundle holds at all.
const TRUSTED_AUTHORITY: &str = "trusted.mtls.example.com";
const STALE_AUTHORITY: &str = "stale.mtls.example.com";
const OUTSIDE_AUTHORITY: &str = "outside.mtls.example.com";

/// RULE: on the address a custom domain name configured for mutual TLS publishes, a client
/// presenting a certificate that chains to a certificate authority of the record's truststore
/// is served the stage its api mapping names — with the presented certificate reported to the
/// integration as the call's own `clientCert` — a client whose certificate chains to no
/// authority of that truststore is refused `403` `Forbidden` after its handshake completes,
/// and a client presenting no certificate at all gets no HTTP answer.
#[tokio::test(flavor = "multi_thread")]
async fn the_published_address_admits_only_a_client_the_truststore_trusts() {
    let case = "one mutual-TLS custom domain name, one api mapped behind it";
    let (emulator, engine, certificates) = emulator_with_mutual_tls();

    // The authorities, and the two bundles they make: the clean truststore holds the trusted
    // authority alone, and the mixed one holds it beside an authority whose window has closed.
    let trusted = authority(TRUSTED_AUTHORITY, 2020, 2100);
    let stale = authority(STALE_AUTHORITY, 2020, 2021);
    let outside = authority(OUTSIDE_AUTHORITY, 2020, 2100);
    given_truststores(
        &emulator,
        &trusted.pem,
        &format!("{}{}", trusted.pem, stale.pem),
    )
    .await;

    // The certificate the address PRESENTS, brought in the way a client brings its own, and
    // the certificate that validates ownership of the name beside it.
    let serving = mint(&[DOMAIN], None);
    let serving_arn = imported(
        &certificates,
        case,
        &serving.certificate_pem,
        &serving.private_key_pem,
    )
    .await;
    let ownership = mint(&[DOMAIN], None);
    let ownership_arn = imported(
        &certificates,
        case,
        &ownership.certificate_pem,
        &ownership.private_key_pem,
    )
    .await;

    // The api behind it: one route, answered by a function that echoes the event it was handed
    // in the payload format `2.0` the integration names.
    let function = given_function(&emulator, &engine, case, "mtls-who", ECHO_EVENT).await;
    let (api, _endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "2.0"),
        ROUTE,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;

    let published = created_domain(
        &emulator,
        &engine,
        case,
        &serving_arn,
        &ownership_arn,
        &truststore_uri(CLEAN_KEY),
    )
    .await;
    given_mapping(&emulator, case, DOMAIN, &api, "$default", None).await;
    settled(&emulator, case).await;

    // The client certificates: one the truststore's authority signed, one signed by an
    // authority no bundle holds, and one signed by the authority whose window has closed.
    let trusted_identity = client_certificate(
        &trusted,
        TRUSTED_ORGANIZATION,
        TRUSTED_COMMON_NAME,
        TRUSTED_SERIAL,
    );
    let outside_identity = client_certificate(
        &outside,
        "Another Corp",
        "outsider.mtls.example.com",
        &[0x2a],
    );
    let stale_identity = client_certificate(&stale, "Stale Corp", "stale-leaf.mtls.example.com", &[0x07]);

    // The rows, against the CLEAN truststore: the authority that signed the client's
    // certificate is what differs, plus the row that presents none at all.
    let rows: Vec<(&str, Option<&ClientCertificate>, Outcome)> = vec![
        (
            "a certificate the truststore's authority signed",
            Some(&trusted_identity),
            Outcome::Served,
        ),
        (
            "a certificate an authority outside the truststore signed",
            Some(&outside_identity),
            Outcome::Forbidden,
        ),
        (
            "a certificate signed by an authority the clean truststore does not hold",
            Some(&stale_identity),
            Outcome::Forbidden,
        ),
        ("no client certificate at all", None, Outcome::NoHttpAnswer),
    ];

    for (row, identity, outcome) in rows {
        let exchange = tls_request(row, &published, identity).await;
        match outcome {
            Outcome::Served => {
                let answer = answered(row, exchange);
                assert_eq!(
                    answer.status, SERVED,
                    "case {row:?}: expected {SERVED} from the mapped stage, got {} {:?}",
                    answer.status, answer.body
                );
                assert_presented_certificate(row, &answer, &trusted_identity);
            }
            Outcome::Forbidden => {
                let answer = answered(row, exchange);
                assert_eq!(
                    answer.status, REFUSED,
                    "case {row:?}: expected {REFUSED} from the front door, got {} {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.message(),
                    REFUSED_MESSAGE,
                    "case {row:?}: expected the body {:?}, got {:?}",
                    json!({ "message": REFUSED_MESSAGE }).to_string(),
                    answer.body
                );
            }
            Outcome::NoHttpAnswer => match exchange {
                Exchange::NoAnswer(_reason) => {}
                Exchange::Answered(answer) => panic!(
                    "case {row:?}: expected no HTTP answer at all, got {} {:?}",
                    answer.status, answer.body
                ),
            },
        }
    }
}

/// RULE: the truststore a record names is read PER CONNECTION, so the authorities a client is
/// judged against are the ones the object the CURRENT configuration addresses holds — a record
/// on a bundle that also holds an expired authority still admits a client the valid authority
/// signed and still refuses one no authority of the bundle signed, and a record moved onto
/// another bundle is judged against THAT bundle's authorities from the next connection on.
#[tokio::test(flavor = "multi_thread")]
async fn the_truststore_the_record_names_now_is_the_one_a_client_is_judged_against() {
    let case = "a record moved onto a bundle holding an expired authority";
    let (emulator, engine, certificates) = emulator_with_mutual_tls();

    let trusted = authority(TRUSTED_AUTHORITY, 2020, 2100);
    let stale = authority(STALE_AUTHORITY, 2020, 2021);
    let outside = authority(OUTSIDE_AUTHORITY, 2020, 2100);
    given_truststores(
        &emulator,
        &trusted.pem,
        &format!("{}{}", trusted.pem, stale.pem),
    )
    .await;

    let serving = mint(&[DOMAIN], None);
    let serving_arn = imported(
        &certificates,
        case,
        &serving.certificate_pem,
        &serving.private_key_pem,
    )
    .await;
    let ownership = mint(&[DOMAIN], None);
    let ownership_arn = imported(
        &certificates,
        case,
        &ownership.certificate_pem,
        &ownership.private_key_pem,
    )
    .await;

    let function = given_function(&emulator, &engine, case, "mtls-mixed-who", ECHO_EVENT).await;
    let (api, _endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "2.0"),
        ROUTE,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;

    // Created on the MIXED bundle, which is the one `TruststoreWarnings` reports the expired
    // authority of — the control-plane half `domain_name_truststore_warnings` owns.
    let published = created_domain(
        &emulator,
        &engine,
        case,
        &serving_arn,
        &ownership_arn,
        &truststore_uri(MIXED_KEY),
    )
    .await;
    given_mapping(&emulator, case, DOMAIN, &api, "$default", None).await;
    let record = settled(&emulator, case).await;
    let warnings = record
        .pointer("/mutualTlsAuthentication/truststoreWarnings")
        .and_then(Value::as_array)
        .map(|held| held.len())
        .unwrap_or_default();
    assert_eq!(
        warnings, 1,
        "case {case:?}: expected the expired authority of the bundle to be reported, got \
         {record}"
    );

    let trusted_identity = client_certificate(
        &trusted,
        TRUSTED_ORGANIZATION,
        TRUSTED_COMMON_NAME,
        TRUSTED_SERIAL,
    );
    let outside_identity = client_certificate(
        &outside,
        "Another Corp",
        "outsider.mtls.example.com",
        &[0x2a],
    );

    // The valid authority of the bundle still admits the client it signed — the bundle's own
    // expired authority is reported, not enforced, and the domain stays usable.
    let served = answered(
        "a client the valid authority of the mixed bundle signed",
        tls_request(
            "a client the valid authority of the mixed bundle signed",
            &published,
            Some(&trusted_identity),
        )
        .await,
    );
    assert_eq!(
        served.status, SERVED,
        "case {case:?}: expected {SERVED} for a client the valid authority signed, got {} {:?}",
        served.status, served.body
    );
    assert_presented_certificate(case, &served, &trusted_identity);

    // And a client no authority of that bundle signed is refused all the same.
    let refused = answered(
        "a client an authority the mixed bundle does not hold signed",
        tls_request(
            "a client an authority the mixed bundle does not hold signed",
            &published,
            Some(&outside_identity),
        )
        .await,
    );
    assert_eq!(
        refused.status, REFUSED,
        "case {case:?}: expected {REFUSED} for a client no authority of the bundle signed, got \
         {} {:?}",
        refused.status, refused.body
    );

    // And the record moved back onto the CLEAN bundle keeps admitting the client the authority
    // that bundle holds signed, with no warnings reported any more.
    configured_truststore(&emulator, case, &truststore_uri(CLEAN_KEY)).await;
    let record = settled(&emulator, case).await;
    assert!(
        record
            .pointer("/mutualTlsAuthentication/truststoreWarnings")
            .is_none(),
        "case {case:?}: expected no warnings for the clean bundle, got {record}"
    );
    let served = answered(
        "a client the clean truststore's authority signed",
        tls_request(
            "a client the clean truststore's authority signed",
            &published,
            Some(&trusted_identity),
        )
        .await,
    );
    assert_eq!(
        served.status, SERVED,
        "case {case:?}: expected {SERVED} after the truststore was replaced, got {} {:?}",
        served.status, served.body
    );
    assert_presented_certificate(case, &served, &trusted_identity);
}

/// Assert what the SERVED call reports about the certificate it arrived under: the event the
/// function echoed carries the presented certificate as the `clientCert` of its request
/// context, with every member read out of that certificate's own bytes.
fn assert_presented_certificate(case: &str, answer: &Answered, presented: &ClientCertificate) {
    let event = answer.json();
    let member = |path: &str| {
        event
            .pointer(path)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: no {path} in the event {event}"))
            .to_string()
    };
    for (path, expected) in [
        (
            "/requestContext/authentication/clientCert/subjectDN",
            TRUSTED_SUBJECT_DN.to_string(),
        ),
        (
            "/requestContext/authentication/clientCert/issuerDN",
            format!("CN={TRUSTED_AUTHORITY}"),
        ),
        (
            "/requestContext/authentication/clientCert/serialNumber",
            TRUSTED_SERIAL_NUMBER.to_string(),
        ),
    ] {
        let got = member(path);
        assert_eq!(
            got, expected,
            "case {case:?}: expected {path} to be {expected:?}, got {got:?}"
        );
    }
    // The reported PEM is the presented certificate's own bytes in the container a certificate
    // is encapsulated in, so it reads back as the very certificate the client presented.
    let pem = member("/requestContext/authentication/clientCert/clientCertPem");
    let mut reader = std::io::BufReader::new(pem.as_bytes());
    let read: Vec<Vec<u8>> = rustls_pemfile::certs(&mut reader)
        .filter_map(Result::ok)
        .map(|block| block.as_ref().to_vec())
        .collect();
    assert_eq!(
        read,
        vec![presented.certificate_der.clone()],
        "case {case:?}: expected the presented certificate's own bytes back out of {pem:?}"
    );
    // And the request the function was handed carries NO header of this emulator's own about
    // that certificate: what the gateway states on its internal hop is never part of the call.
    let headers = event
        .pointer("/headers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    assert!(
        !headers
            .keys()
            .any(|name| name.to_ascii_lowercase().contains("mtls-client-certificate")),
        "case {case:?}: expected no mutual-TLS header of the emulator's own in {headers:?}"
    );
}
