// SPDX-License-Identifier: CC0-1.0

//! WHERE a workload identity provider's published addresses are rooted: the base the
//! `OidcIssuerUri` and the `BundleEndpointUrl` of one provider carry, for the request being
//! answered.
//!
//! Both members exist to be DEREFERENCED by whoever holds them — `OidcIssuerUri` "is the
//! OpenID Connect (OIDC) discovery root for the provider's JSON Web Key Set (JWKS)" and
//! matches "the `iss` claim of the JWT SPIFFE Verifiable Identity Document (SVID) credentials
//! that the provider issues", `BundleEndpointUrl` is "the SPIFFE trust bundle endpoint for the
//! provider's trust domain" (`WorkloadIdentityOutboundSigners`) — so the rule under test is
//! that each names the address the client being answered REACHES this emulator at, spelled so
//! that client can dial it:
//!
//! * the endpoint the request reached this process at leads — what a forwarding front end
//!   states the client dialled it at, then what the request states about itself, each taken
//!   only where this process answers on that host — and the address this process reports for
//!   itself stands behind them, so a caller that reached another of this emulator's front
//!   doors is not handed the port this process reports for itself;
//! * an address LITERAL of the loopback interface is published under the name RFC 6761
//!   reserves for that interface, because what follows one of these addresses is an OIDC or
//!   SPIFFE client that resolves the host and presents it in the TLS `server_name` extension;
//! * and every address published this way is one this emulator ANSWERS at, which the rows
//!   prove by fetching the provider's own documents there.
//!
//! The table's rows differ along what the rule generalises over: what the request states about
//! where it reached this emulator (nothing, one of AWS's own endpoint hosts, this process's own
//! socket, another front door of it, the loopback interface by name, a host this process does
//! not answer on, an absolute-form target) and what a forwarding front end states instead. The
//! address a row's client dials is the variable part; the path under it is the provider's and
//! is fixed.
//!
//! The awsQuery harness (`param`, `borrowed`, `element`, `form_encode`) is the one
//! `tests/all/user_lifecycle.rs` and `tests/all/role_lifecycle.rs` own, and the served router is
//! `tests/all/workload_identity_providers.rs`'s, so a request is built exactly one way across
//! this crate.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{element, form_encode};
use crate::workload_identity_providers::router_at;

/// The address the suite's router reports as the one this process is SERVED at: an address
/// literal of the loopback interface with a port, which is what the emulator binary reports
/// for itself (`emulator_server`'s published endpoint URL).
const SERVED: &str = "https://127.0.0.1:41983";

/// The base [`SERVED`] is PUBLISHED under: the same socket, spelled by the name RFC 6761
/// reserves for the loopback interface, which is the spelling a client that dials the address
/// can present.
const SERVED_BASE: &str = "https://localhost:41983";

/// One way a request states where it reached this emulator, and the base the addresses
/// published for it must carry.
struct AddressCase {
    case: &'static str,
    /// The `Host` the request states, or `None` for a request that states none.
    host: Option<&'static str>,
    /// The request target: origin-form, unless the row states an absolute one.
    uri: &'static str,
    /// What a forwarding front end states about the hop it forwarded.
    forwarded: &'static [(&'static str, &'static str)],
    /// The `scheme://host[:port]` the published addresses must be rooted at.
    expected_base: &'static str,
}

/// The table.
const ADDRESS_CASES: &[AddressCase] = &[
    AddressCase {
        case: "a request that states no address of its own",
        host: None,
        uri: "/",
        forwarded: &[],
        expected_base: SERVED_BASE,
    },
    AddressCase {
        case: "a client that resolves AWS's own endpoint hostnames",
        host: Some("iam.amazonaws.com"),
        uri: "/",
        forwarded: &[],
        expected_base: SERVED_BASE,
    },
    AddressCase {
        case: "a client that resolved one of AWS's names onto this emulator's front door",
        host: Some("iam.amazonaws.com:9443"),
        uri: "/",
        forwarded: &[],
        expected_base: "https://localhost:9443",
    },
    AddressCase {
        case: "a client that dialled this process's own socket",
        host: Some("127.0.0.1:41983"),
        uri: "/",
        forwarded: &[],
        expected_base: SERVED_BASE,
    },
    AddressCase {
        case: "a client that dialled another front door of this process",
        host: Some("127.0.0.1:52000"),
        uri: "/",
        forwarded: &[],
        expected_base: "https://localhost:52000",
    },
    AddressCase {
        case: "a client that dialled the loopback interface by name",
        host: Some("localhost:8443"),
        uri: "/",
        forwarded: &[],
        expected_base: "https://localhost:8443",
    },
    AddressCase {
        case: "a request forwarded by a front end the client dialled",
        host: Some("127.0.0.1:41983"),
        uri: "/",
        forwarded: &[("x-forwarded-host", "localhost"), ("x-forwarded-port", "9443")],
        expected_base: "https://localhost:9443",
    },
    AddressCase {
        case: "a client claiming a host this process does not answer on",
        host: Some("provider.example.com"),
        uri: "/",
        forwarded: &[],
        expected_base: SERVED_BASE,
    },
    AddressCase {
        case: "an absolute-form request target",
        host: None,
        uri: "https://127.0.0.1:33333/",
        forwarded: &[],
        expected_base: "https://localhost:33333",
    },
];

/// The access key id every row presents, so the request is routed by its SigV4 credential
/// scope rather than by the host it addressed — which is what lets a row state ANY address as
/// the one it reached this emulator at. The suite registers no authenticator, so the header is
/// not verified; the scope's third component is the Region, as the shared harness writes it.
const SIGNING_KEY_ID: &str = "AKIAORDINARYACCOUNT01";

/// One awsQuery call made the way `addressing` states the client reached this emulator.
///
/// The body is built exactly as the shared harness builds one (`form_encode` over the
/// `Action`, the `Version` and the row's parameters); only where the request says it arrived
/// differs, which is the knob this suite turns.
async fn call_from(
    router: &MultiServiceRouter,
    addressing: &AddressCase,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let mut request = http::Request::builder()
        .method("POST")
        .uri(addressing.uri)
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={SIGNING_KEY_ID}/20260101/us-east-1/iam/aws4_request, \
                 SignedHeaders=host, Signature=0"
            ),
        );
    if let Some(host) = addressing.host {
        request = request.header("host", host);
    }
    for (name, value) in addressing.forwarded {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::from(body))
                .expect("a well-formed request"),
        )
        .await;
    let status = response.status().as_u16();
    let body = String::from_utf8(response.body().to_vec()).expect("a UTF-8 response body");
    (status, body)
}

/// One anonymous `GET` of a published address, as the relying party that was told to fetch it
/// makes it: no credential, no `Action`, the absolute locator the provider reported, dialled
/// at the authority that locator names.
async fn fetch(router: &MultiServiceRouter, url: &str) -> (u16, Value) {
    let authority = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("a well-formed fetch of a published document");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = response.into_body();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create one SPIFFE provider — the kind that HOLDS signing material, so the kind that
/// publishes addresses at all — answering the create's body.
async fn create_provider(
    router: &MultiServiceRouter,
    addressing: &AddressCase,
    name: &str,
    domain: &str,
) -> String {
    let params = vec![
        param("ProviderName", name),
        param("Scheme", "SPIFFE"),
        param("WorkloadIdentityDomain", domain),
    ];
    let (status, created) = call_from(
        router,
        addressing,
        "CreateWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the fixture create must succeed, got {status}: {created}",
        addressing.case
    );
    created
}

/// Read one provider back, with the request addressed the way `addressing` states.
async fn read_provider(
    router: &MultiServiceRouter,
    addressing: &AddressCase,
    arn: &str,
) -> String {
    let params = vec![param("WorkloadIdentityProviderArn", arn)];
    let (status, read) = call_from(
        router,
        addressing,
        "GetWorkloadIdentityProvider",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the read of the created provider must succeed, got {status}: {read}",
        addressing.case
    );
    read
}

/// The two addresses a report carries, as a holder of the response reads them.
fn published(body: &str) -> (String, String) {
    (
        element(body, "OidcIssuerUri"),
        element(body, "BundleEndpointUrl"),
    )
}

// ---------------------------------------------------------------------------
// Which address the published URIs are rooted at
// ---------------------------------------------------------------------------

/// RULE: the issuer and bundle addresses a create and a read report are rooted at the address
/// the answered request reached this emulator at, spelled so the client that follows them can
/// dial it, with the provider's own path under it.
#[tokio::test]
async fn published_addresses_are_rooted_at_the_address_the_caller_reached() {
    let (router, _engine) = router_at(SERVED);
    for (row, addressing) in ADDRESS_CASES.iter().enumerate() {
        let name = format!("Provider{row}");
        let domain = format!("row{row}.example.com");
        let created = create_provider(&router, addressing, &name, &domain).await;
        let provider_id = element(&created, "ProviderId");
        let arn = element(&created, "Arn");
        let read = read_provider(&router, addressing, &arn).await;

        let expected_issuer = format!(
            "{}/workload-identity-provider/{provider_id}",
            addressing.expected_base
        );
        let expected_bundle = format!("{expected_issuer}/bundle");
        for (reader, body) in [
            ("CreateWorkloadIdentityProvider", &created),
            ("GetWorkloadIdentityProvider", &read),
        ] {
            let named = format!("{} read by {reader}", addressing.case);
            let (issuer, bundle) = published(body);
            assert_eq!(
                issuer, expected_issuer,
                "case {named:?}: expected the issuer rooted at the address the caller reached, \
                 got {issuer:?}"
            );
            assert_eq!(
                bundle, expected_bundle,
                "case {named:?}: expected the trust bundle endpoint under that issuer, got \
                 {bundle:?}"
            );
            // `workloadIdentitySignerUriType` is modelled @length 1..255.
            for (member, value) in [("OidcIssuerUri", &issuer), ("BundleEndpointUrl", &bundle)] {
                assert!(
                    (1..=255).contains(&value.len()),
                    "case {named:?}: expected {member} to be 1..255 characters, got {} in \
                     {value:?}",
                    value.len()
                );
            }
        }
    }
}

/// RULE: no published address carries an address literal of the loopback interface, and none
/// carries a host of AWS's own — a holder of either would be sent somewhere this emulator is
/// not.
#[tokio::test]
async fn no_published_address_names_a_literal_or_a_host_of_aws_own() {
    let (router, _engine) = router_at(SERVED);
    for (row, addressing) in ADDRESS_CASES.iter().enumerate() {
        let name = format!("Spelling{row}");
        let domain = format!("spelling{row}.example.org");
        let created = create_provider(&router, addressing, &name, &domain).await;
        let (issuer, bundle) = published(&created);
        for (member, value) in [("OidcIssuerUri", &issuer), ("BundleEndpointUrl", &bundle)] {
            let authority = value
                .split_once("://")
                .map_or(value.as_str(), |(_, rest)| rest)
                .split('/')
                .next()
                .unwrap_or_default();
            let host = authority.rsplit_once(':').map_or(authority, |(host, _)| host);
            assert!(
                host.parse::<std::net::IpAddr>().is_err(),
                "case {:?}: expected {member} to name a host rather than an address literal, \
                 got {value:?}",
                addressing.case
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
                "case {:?}: expected {member} to name no endpoint of AWS's own, got {value:?}",
                addressing.case
            );
            assert!(
                value.starts_with("https://"),
                "case {:?}: expected {member} to be an https address, got {value:?}",
                addressing.case
            );
        }
    }
}

// ---------------------------------------------------------------------------
// That the published address is one this emulator answers at
// ---------------------------------------------------------------------------

/// RULE: every address published this way is an address this emulator ANSWERS at — the
/// discovery root serves the discovery document, stating back the very issuer the report
/// carried, and the bundle endpoint serves the trust bundle of the provider's trust domain.
#[tokio::test]
async fn every_published_address_is_answered_where_it_was_published() {
    let (router, _engine) = router_at(SERVED);
    for (row, addressing) in ADDRESS_CASES.iter().enumerate() {
        let name = format!("Served{row}");
        let domain = format!("served{row}.example.net");
        let created = create_provider(&router, addressing, &name, &domain).await;
        let (issuer, bundle) = published(&created);

        let (status, document) = fetch(&router, &format!("{issuer}/.well-known/openid-configuration")).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the discovery document to be served at the published root, got \
             {status}: {document}",
            addressing.case
        );
        // "The `issuer` value returned MUST be identical to the issuer URL that was used as the
        // prefix to `/.well-known/openid-configuration`" (RFC 8414 §3.3) — which is the value
        // the report carried, since that is the root the holder was sent to.
        assert_eq!(
            document.get("issuer").and_then(Value::as_str),
            Some(issuer.as_str()),
            "case {:?}: expected the document to state the published issuer, got {document}",
            addressing.case
        );
        assert_eq!(
            document.get("jwks_uri").and_then(Value::as_str),
            Some(format!("{issuer}/.well-known/jwks.json").as_str()),
            "case {:?}: expected the key set announced under the published root, got {document}",
            addressing.case
        );

        let (status, keys) = fetch(&router, &format!("{issuer}/.well-known/jwks.json")).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the key set to be served under the published root, got \
             {status}: {keys}",
            addressing.case
        );
        let (status, published_bundle) = fetch(&router, &bundle).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the trust bundle to be served at the published endpoint, got \
             {status}: {published_bundle}",
            addressing.case
        );
        // A SPIFFE trust bundle is a JWK Set carrying the refresh hint, so it has keys.
        let entries = published_bundle
            .get("keys")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert!(
            entries > 0,
            "case {:?}: expected the bundle to carry the trust domain's authorities, got \
             {published_bundle}",
            addressing.case
        );
    }
}

// ---------------------------------------------------------------------------
// A reader that arrives at another front door
// ---------------------------------------------------------------------------

/// RULE: the address is the ANSWERED request's, not the one that minted the provider: a reader
/// arriving at another of this emulator's front doors is told that door, so the address it is
/// handed is one it can reach.
#[tokio::test]
async fn a_reader_at_another_front_door_is_told_that_door() {
    let (router, _engine) = router_at(SERVED);
    let minted = &ADDRESS_CASES[2];
    let created = create_provider(&router, minted, "ReadElsewhere", "elsewhere.example.com").await;
    let provider_id = element(&created, "ProviderId");
    let arn = element(&created, "Arn");

    for addressing in ADDRESS_CASES {
        let read = read_provider(&router, addressing, &arn).await;
        let (issuer, bundle) = published(&read);
        let expected_issuer = format!(
            "{}/workload-identity-provider/{provider_id}",
            addressing.expected_base
        );
        assert_eq!(
            issuer, expected_issuer,
            "case {:?}: expected the read to report the issuer at the door it arrived on, got \
             {issuer:?}",
            addressing.case
        );
        assert_eq!(
            bundle,
            format!("{expected_issuer}/bundle"),
            "case {:?}: expected the bundle endpoint under that issuer, got {bundle:?}",
            addressing.case
        );
        let (status, document) =
            fetch(&router, &format!("{issuer}/.well-known/openid-configuration")).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the reported root to be served, got {status}: {document}",
            addressing.case
        );
    }
}
