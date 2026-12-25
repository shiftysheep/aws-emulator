// SPDX-License-Identifier: CC0-1.0

//! What a REGIONAL custom domain name ANSWERS on the address it publishes, over TLS, with an
//! api mapping behind it: the certificate the handshake presents, the api and stage the
//! mapping key selects, the payload-`1.0` event that api's integration is handed, and what a
//! certificate rotation changes.
//!
//! The rule these cases assert, one level above the recorded case (one domain name, one
//! two-segment mapping key, one imported certificate, one rotation):
//!
//! > The value a custom domain name publishes
//! > (`DomainNameConfiguration$ApiGatewayDomainName`, "the domain name associated with the
//! > regional endpoint for this custom domain name") is the NAME of the endpoint that
//! > serves it \u2014 standing for the `host:port` a client that resolved it dials \u2014 and the front
//! > door at that address terminates TLS under the Certificate Manager certificate the record's
//! > current `DomainNameConfigurations` name (`DomainNameConfiguration$CertificateArn`) at a
//! > version no lower than their `SecurityPolicy`, then serves the request from BEHIND that
//! > terminator exactly as the plaintext front door does: the `ApiMapping` whose
//! > `ApiMappingKey` the path begins with \u2014 of however many segments \u2014 selects the
//! > `{ApiId, Stage}` that answers, a payload-format-`1.0` integration of it is handed an
//! > event whose `path` and `requestContext.path` keep the whole path the client wrote (the
//! > mapping key included), whose `resource` is the matched route's own key and whose
//! > `pathParameters` are what that key captured under the stripped mapping key, and a path
//! > no mapping of the record claims is refused `403` with the body `{"message":"Forbidden"}`.
//! > The certificate is read PER HANDSHAKE off the record, so an `UpdateDomainName` that
//! > swaps `CertificateArn` swaps the leaf presented on every later handshake while the
//! > published address, the `SecurityPolicy` and what that address serves all stay as they
//! > were.
//!
//! Why this suite exists beside its siblings: `custom_domain_certificate_presentation` drives
//! the TLS half of that address with NO api mapping behind it (so every row is the front
//! door's own `403`), and `custom_domain_mapping_key_prefix` drives the mapping half of it in
//! the CLEAR. Neither of them shows that a client which dials the published address, the way a
//! customer of AWS does \u2014 TLS, with the custom name as SNI and `Host` \u2014 reaches the mapped
//! api at all, nor that it still reaches it after the certificate on that address is rotated.
//!
//! The mapping key and the `{ApiId, Stage}` it binds are modelled (`CreateApiMapping`), as are
//! the configuration members (`CreateDomainName`/`UpdateDomainName`); the payload document,
//! the refusal and what the published address terminates are recorded behaviour.
//!
//! The rows span what the rule generalises over: the depth of the mapping key (one, two and
//! three segments), the path under it, the id the route captures, a path no key of the record
//! claims, and which of two imported leaves the record names \u2014 so no row can be answered by a
//! value fitted to one recorded key, path or certificate.
//!
//! Nothing asserted here is a value this emulator filled in: the certificates are minted by
//! `rcgen` and brought in through Certificate Manager's OWN `ImportCertificate`, the leaf is
//! read off the wire by a real `rustls` client, and every served row is answered by a FUNCTION
//! that ran and echoes the event it was handed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    DOMAIN_NAME_STATUS_AVAILABLE, ENFORCED_SECURITY_POLICY,
};

use crate::api_lifecycle::{
    names_an_endpoint_host, publishes_an_endpoint_address, served_domain_name_authority,
};
use crate::custom_domain_certificate_presentation::{
    at_or_above_the_floor, authority, client_config, mint, Minted,
};
use crate::custom_domain_mapping_invoke::{control, given_mapping};
use crate::http_api_backend_dispatch::{
    emulator_with_lambda, given_api, given_function, lambda_integration, ECHO_EVENT,
};
use crate::published_invoke_socket_front_door::{dialable_port, exchanged, Answered};

/// The Region every call below is signed for — the one the harnesses this suite reuses sign
/// for, so a function's ARN and a certificate's ARN name the Region their owner holds them in.
const REGION: &str = "us-east-1";

/// The custom domain name every case is made against, and the certificate authority its leaves
/// are signed by.
const DOMAIN: &str = "shop.tls-mapped.example.com";
const CA: &str = "ca.tls-mapped.example.com";

/// The route the mapped api declares, and the template a payload-`1.0` event reports for it as
/// its `resource`: the route key's path half.
const ROUTE: &str = "GET /orders/{id}";
const RESOURCE: &str = "/orders/{id}";

/// The `SecurityPolicy` the record is created with — a FLOOR the handshake may not negotiate
/// below (`DomainNameConfiguration$SecurityPolicy`): the one this service serves, read from
/// where it states it rather than written out here.
const SECURITY_POLICY: &str = ENFORCED_SECURITY_POLICY;

/// The endpoint type under test (`DomainNameConfiguration$EndpointType`).
const REGIONAL: &str = "REGIONAL";

/// The `DomainNameStatus` a settled record reports, the status under which "the domain can be
/// updated".
const AVAILABLE: &str = DOMAIN_NAME_STATUS_AVAILABLE;

/// The status the mapped stage's function answers with.
const SERVED: u16 = 200;

/// The refusal the front door of a custom domain name turns a path no mapping of it claims
/// away with.
const NO_MAPPING: u16 = 403;
const NO_MAPPING_MESSAGE: &str = "Forbidden";

/// How long one dial and handshake may take before a case fails: generous for a loaded
/// machine, and bounded so a handshake that will never complete fails instead of hanging the
/// suite. The HTTP exchange on top of it is bounded by the one deadline every suite that
/// drives these addresses shares.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits for every endpoint of the record to report [`AVAILABLE`], and how
/// often it looks again. The CONDITION is what is waited for; the deadline only bounds the
/// wait, and nothing here asserts on elapsed time.
const SETTLED_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

// ---------------------------------------------------------------------------
// The emulator: this service, the owner of functions and the owner of certificates
// ---------------------------------------------------------------------------

/// This service, AWS Lambda and Certificate Manager on ONE engine, with a certificate client
/// over the router's own in-process callback.
///
/// The function a mapped route is answered by lives in Lambda and the certificate the address
/// presents lives in Certificate Manager, so both are driven through the service that OWNS
/// them rather than planted in this service's store.
fn emulator_with_lambda_and_certificates(
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, ::aws_sdk_acm::Client) {
    let (mut router, engine) = emulator_with_lambda();
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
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
    let certificates = ::aws_sdk_acm::Client::from_conf(config);
    (router, engine, certificates)
}

/// Bring `minted` in through Certificate Manager's OWN `ImportCertificate`, and answer the ARN
/// it was stored under — the ARN a custom domain name's configuration then names.
async fn imported(certificates: &::aws_sdk_acm::Client, case: &str, minted: &Minted) -> String {
    let mut request = certificates
        .import_certificate()
        .certificate(::aws_smithy_types::Blob::new(
            minted.certificate_pem.clone().into_bytes(),
        ))
        .private_key(::aws_smithy_types::Blob::new(
            minted.private_key_pem.clone().into_bytes(),
        ));
    if let Some(chain) = minted.chain_pem.as_ref() {
        request =
            request.certificate_chain(::aws_smithy_types::Blob::new(chain.clone().into_bytes()));
    }
    let answer = request
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: ImportCertificate must succeed: {error:?}"));
    answer
        .certificate_arn()
        .unwrap_or_else(|| panic!("case {case:?}: ImportCertificate must answer the ARN it stored"))
        .to_string()
}

// ---------------------------------------------------------------------------
// The record, and the address it publishes
// ---------------------------------------------------------------------------

/// `CreateDomainName` for a REGIONAL endpoint holding `certificate_arn` under
/// [`SECURITY_POLICY`], the ADDRESS the record publishes for its endpoint, and the `host:port`
/// of the socket this emulator serves the record on, read back out of the shared engine — the
/// same value, read from the control plane and from the store.
async fn created_domain(
    emulator: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    certificate_arn: &str,
) -> (String, String) {
    let (status, created) = control(
        emulator,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": DOMAIN,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn,
                "endpointType": REGIONAL,
                "securityPolicy": SECURITY_POLICY
            }]
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateDomainName must answer 201, got {status} {created}"
    );
    let published = member(&created, "apiGatewayDomainName");
    assert!(
        names_an_endpoint_host(&published),
        "case {case:?}: expected the endpoint's own DNS name as the published value, got \
         {published:?}"
    );
    // What a client handed that name reaches is the socket this emulator serves the record
    // at, which is what every case below dials — so the name stands for that address.
    let served_at = served_domain_name_authority(engine, DOMAIN);
    assert!(
        publishes_an_endpoint_address(&served_at),
        "case {case:?}: expected the published name to stand for a dialable address, got \
         {served_at:?}"
    );
    (published, served_at)
}

/// One member of the record's first configuration entry, as text (`""` when it carries none).
fn member(record: &Value, name: &str) -> String {
    record
        .pointer(&format!("/domainNameConfigurations/0/{name}"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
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
// The client: TLS to the published address, then one request through the tunnel
// ---------------------------------------------------------------------------

/// What one exchange on the published address observed: the leaf the front door presented as
/// it travelled on the wire, the version the handshake negotiated, and the answer the request
/// was given through the tunnel.
struct Exchange {
    leaf: Vec<u8>,
    version: Option<rustls::ProtocolVersion>,
    answer: Answered,
}

/// Dial `authority`, complete a TLS handshake asking for the custom domain name (the SNI a
/// client that resolved its own DNS record sends, RFC 6066 §3), and send one `GET path`
/// carrying that same name as the `Host` — which is exactly what a customer of the published
/// value does.
///
/// The client's configuration and the HTTP reader are the ones this crate's suites share, so
/// neither the handshake nor the answer can be read here differently from anywhere else.
async fn tls_request(case: &str, authority: &str, path: &str) -> Exchange {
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
    let connector = tokio_rustls::TlsConnector::from(client_config());
    let stream = tokio::time::timeout(HANDSHAKE_DEADLINE, connector.connect(asked_for, conn))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the handshake did not complete in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the handshake must complete: {error}"));
    let leaf = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|chain| chain.first().map(|leaf| leaf.as_ref().to_vec()))
        .unwrap_or_else(|| panic!("case {case:?}: the front door presented no certificate"));
    let version = stream.get_ref().1.protocol_version();
    let answer = exchanged(case, stream, authority, "GET", path, DOMAIN, &[], "").await;
    Exchange {
        leaf,
        version,
        answer,
    }
}

/// Assert the handshake half of an exchange: the leaf presented is the one the record's
/// `CertificateArn` names, byte for byte, under a version at or above the record's policy.
fn assert_presented(case: &str, exchange: &Exchange, expected: &Minted) {
    assert_eq!(
        exchange.leaf,
        expected.der,
        "case {case:?}: expected the imported leaf of {} bytes, got {} bytes",
        expected.der.len(),
        exchange.leaf.len()
    );
    assert!(
        at_or_above_the_floor().contains(&exchange.version),
        "case {case:?}: expected a version at or above {SECURITY_POLICY}, got {:?}",
        exchange.version
    );
}

/// Assert the HTTP half of a SERVED exchange: the function answered, and the event it echoed
/// reports the path the client wrote, the route that matched and what that route captured.
fn assert_served(case: &str, exchange: &Exchange, path: &str, id: &str) {
    assert_eq!(
        exchange.answer.status, SERVED,
        "case {case:?}: expected {SERVED} from the mapped stage, got {} {:?}",
        exchange.answer.status, exchange.answer.body
    );
    let event = exchange.answer.json();
    assert_eq!(
        event.get("version").and_then(Value::as_str),
        Some("1.0"),
        "case {case:?}: expected a payload-1.0 event, got {event}"
    );
    // The `1.0` event's own path members: the path the CLIENT addressed the name at, mapping
    // key included and no stage segment at all.
    for member in ["/path", "/requestContext/path"] {
        assert_eq!(
            event.pointer(member).and_then(Value::as_str),
            Some(path),
            "case {case:?}: expected the event's {member} to be {path:?}, got {event}"
        );
    }
    // And the route that matched under the stripped key, with what it captured.
    assert_eq!(
        event.get("resource").and_then(Value::as_str),
        Some(RESOURCE),
        "case {case:?}: expected the matched route's own key as the event's resource, got {event}"
    );
    assert_eq!(
        event.pointer("/pathParameters/id").and_then(Value::as_str),
        Some(id),
        "case {case:?}: expected the route to capture id={id:?}, got {event}"
    );
}

// ---------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------

/// One row: the mapping key the api is bound under, the path a client asks the published
/// address for over TLS, and the id the route must capture from it.
struct Row {
    case: &'static str,
    key: &'static str,
    path: &'static str,
    id: &'static str,
}

/// The table. The rows differ in the DEPTH of the mapping key and in the path and id under it,
/// which is what the rule generalises over: the whole key is kept in the `1.0` path and
/// stripped before the route is resolved, however many segments it has.
const ROWS: &[Row] = &[
    Row {
        case: "a one-segment mapping key",
        key: "live",
        path: "/live/orders/4",
        id: "4",
    },
    Row {
        case: "a two-segment mapping key",
        key: "v1/shop",
        path: "/v1/shop/orders/9",
        id: "9",
    },
    Row {
        case: "a three-segment mapping key",
        key: "edge/v2/eu",
        path: "/edge/v2/eu/orders/137",
        id: "137",
    },
];

/// A path no key of the record claims: it reaches no api at all, so the front door refuses it
/// from behind the same terminator.
const UNCLAIMED: &str = "/nothing/orders/4";

/// RULE: the address a REGIONAL custom domain name publishes terminates TLS under the
/// certificate its configuration names and serves the request behind it through the record's
/// api mappings — the matched key kept in a payload-`1.0` event's `path` and stripped before
/// the route is resolved — and refuses a path no mapping claims with the gateway's own `403`.
#[tokio::test(flavor = "multi_thread")]
async fn the_published_address_serves_the_mapped_api_behind_the_certificate_it_presents() {
    let case = "one api mapped onto one custom domain name under three keys";
    let (emulator, engine, certificates) = emulator_with_lambda_and_certificates();

    // The certificate the record presents, brought in the way a client brings its own.
    let signer = authority(CA);
    let leaf = mint(&[DOMAIN], Some(&signer));
    let leaf_arn = imported(&certificates, case, &leaf).await;

    // The api behind it: one route, answered by a function that echoes the event it was handed
    // in the payload format `1.0` the integration names.
    let function = given_function(&emulator, &engine, case, "tls-mapped-echo", ECHO_EVENT).await;
    let (api, _endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "1.0"),
        ROUTE,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;

    let (published, served_at) = created_domain(&emulator, &engine, case, &leaf_arn).await;
    for row in ROWS {
        given_mapping(&emulator, row.case, DOMAIN, &api, "$default", Some(row.key)).await;
    }
    let record = settled(&emulator, case).await;
    assert_eq!(
        member(&record, "apiGatewayDomainName"),
        published,
        "case {case:?}: GetDomainName must report the host the create published, got {record}"
    );

    for row in ROWS {
        let exchange = tls_request(row.case, &served_at, row.path).await;
        assert_presented(row.case, &exchange, &leaf);
        assert_served(row.case, &exchange, row.path, row.id);
    }

    // The same terminator, a path no mapping of the record claims: the front door answers its
    // own refusal, which is also what proves the tunnel carried HTTP for a row no api served.
    let case = "a path no mapping key of the record claims";
    let exchange = tls_request(case, &served_at, UNCLAIMED).await;
    assert_presented(case, &exchange, &leaf);
    assert_eq!(
        exchange.answer.status, NO_MAPPING,
        "case {case:?}: expected {NO_MAPPING} from the front door, got {} {:?}",
        exchange.answer.status, exchange.answer.body
    );
    assert_eq!(
        exchange.answer.message(),
        NO_MAPPING_MESSAGE,
        "case {case:?}: expected the body {:?}, got {:?}",
        json!({ "message": NO_MAPPING_MESSAGE }).to_string(),
        exchange.answer.body
    );
}

/// RULE: an `UpdateDomainName` that swaps `CertificateArn` swaps the leaf every later
/// handshake on the published address presents, and changes nothing else about it: the address
/// stays the one a caller already pointed DNS at, the `SecurityPolicy` stays as configured, the
/// record settles back to `AVAILABLE` reporting the rotated ARN, and the mapped api is still
/// served through the tunnel.
#[tokio::test(flavor = "multi_thread")]
async fn a_rotated_certificate_is_presented_while_the_same_address_keeps_serving_the_mapping() {
    let case = "a certificate rotated under a live api mapping";
    let (emulator, engine, certificates) = emulator_with_lambda_and_certificates();

    let signer = authority(CA);
    let old = mint(&[DOMAIN], Some(&signer));
    let new = mint(&[DOMAIN], Some(&signer));
    assert_ne!(
        old.der, new.der,
        "case {case:?}: the two imported leaves must differ, or the rotation proves nothing"
    );
    let old_arn = imported(&certificates, case, &old).await;
    let new_arn = imported(&certificates, case, &new).await;

    let function = given_function(&emulator, &engine, case, "tls-rotated-echo", ECHO_EVENT).await;
    let (api, _endpoint) = given_api(
        &emulator,
        case,
        lambda_integration(&function, "1.0"),
        ROUTE,
        json!({ "stageName": "$default", "autoDeploy": true }),
    )
    .await;

    let (published, served_at) = created_domain(&emulator, &engine, case, &old_arn).await;
    let row = &ROWS[1];
    given_mapping(&emulator, case, DOMAIN, &api, "$default", Some(row.key)).await;
    settled(&emulator, case).await;

    // Before the rotation: the certificate the create named, with the mapping served behind it.
    let before = tls_request("before the rotation", &served_at, row.path).await;
    assert_presented("before the rotation", &before, &old);
    assert_served("before the rotation", &before, row.path, row.id);

    let (status, updated) = control(
        &emulator,
        "PATCH",
        &format!("/v2/domainnames/{DOMAIN}"),
        Some(json!({
            "domainNameConfigurations": [{ "certificateArn": new_arn }]
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateDomainName must answer 200, got {status} {updated}"
    );
    let record = settled(&emulator, case).await;
    assert_eq!(
        member(&record, "certificateArn"),
        new_arn,
        "case {case:?}: expected the rotated certificate to be reported, got {record}"
    );
    // The address a caller already pointed their own DNS record at is the resource's, and the
    // policy the record was created under is not something a certificate swap moves.
    assert_eq!(
        member(&record, "apiGatewayDomainName"),
        published,
        "case {case:?}: expected the published host to survive the rotation, got {record}"
    );
    assert_eq!(
        member(&record, "securityPolicy"),
        SECURITY_POLICY,
        "case {case:?}: expected the configured security policy to survive the rotation, got \
         {record}"
    );

    // Three handshakes after it: the new leaf is presented, it STAYS presented, and the mapped
    // api is served behind it exactly as before.
    for attempt in 1..=3 {
        let row_case = format!("handshake {attempt} after the rotation");
        let after = tls_request(&row_case, &served_at, row.path).await;
        assert_presented(&row_case, &after, &new);
        assert_served(&row_case, &after, row.path, row.id);
    }
}
