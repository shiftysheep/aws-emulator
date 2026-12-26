// SPDX-License-Identifier: CC0-1.0

//! The `Url` a read of an IAM OIDC provider reports is settled by what the create REGISTERED
//! and by where this emulator ANSWERS, end to end over the awsQuery wire.
//!
//! RULE: a provider's reported URL is the registered issuer with its scheme removed and its
//! path kept, announced at the address this emulator is reached at only where the registered
//! host is one AWS publishes its OWN endpoints at — the one case where the registered value
//! names an address this process does not answer on. For every other issuer no part of the
//! value comes from the call that registered or reported it: a client that configured a trust
//! relationship against such an issuer must still find that issuer after this emulator has
//! been restarted on another port. The ARN is derived from the registered text alone, so it
//! never names a serving address either.
//!
//! `tests/all/open_id_connect_published_url.rs` spans the HOSTS an issuer is registered
//! under, at one fixed serving address. This suite spans the other axis the rule generalises
//! over: the serving address itself — at create time and, independently, at read time — so a
//! create that derived any part of the `Url` from its OWN request, or a read that derived it
//! for an issuer this emulator has no reason to re-announce, is caught whatever that request's
//! authority happens to be. The rows therefore differ along the serving host and port (two
//! ports on one host, two hosts on one port, and a base carrying no port at all), along
//! whether the create and the read are served at the SAME address, and along the issuer's own
//! form (host alone, one path segment, nested segments, an issuer carrying a port, an issuer
//! AWS hosts, and an issuer whose authority is the very address the emulator answers on).
//!
//! The awsQuery harness is `tests/all/user_lifecycle.rs`'s, the served router the one
//! `tests/all/open_id_connect_published_url.rs` owns, the reported-locator expectation
//! `tests/all/open_id_connect_announced_issuer_authority.rs`'s, and the ARN derivation the one
//! `tests/all/open_id_connect_providers.rs` owns.

use smithy_server_runtime::EndpointUrl;

use crate::open_id_connect_announced_issuer_authority::announced_issuer;
use crate::open_id_connect_providers::expected_arn;
use crate::open_id_connect_published_url::served_router;
use crate::user_lifecycle::{call, element, elements};

/// The `host[:port]` of a served base — the authority a read could lift out of its own
/// serving endpoint.
fn authority_of(base: &str) -> &str {
    let after_scheme = base
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(base);
    after_scheme.split('/').next().unwrap_or(after_scheme)
}

/// What a read served at `read_at` must report for the provider registered as `registered`:
/// the registered host-and-path, announced at the reading endpoint's authority only where the
/// registered host is one of AWS's own endpoints
/// ([`announced_issuer`]).
fn expected_url(registered: &str, read_at: &str) -> String {
    announced_issuer(registered, Some(authority_of(read_at)))
}

/// The addresses this emulator is served at across the suite: a loopback address with the
/// default data port, the same host on another port, another host on that same port, and a
/// host carrying no port at all. Every one is an `https` base, the only form an endpoint
/// takes (`smithy_server_runtime::EndpointUrl::parse`).
const SERVED_BASES: &[&str] = &[
    "https://127.0.0.1:9297",
    "https://127.0.0.1:34177",
    "https://localhost:9297",
    "https://emulator.example.internal",
];

/// The issuers registered, spanning the forms the rule holds over.
const REGISTERED: &[(&str, &str)] = &[
    ("a host alone", "https://server.example.org"),
    ("one path segment", "https://example.com/oidc"),
    (
        "nested path segments under an issuer AWS hosts",
        "https://oidc.eks.eu-west-1.amazonaws.com/id/EXAMPLED539D4633E53DE1B716D3041E",
    ),
    (
        "an issuer whose host carries a port",
        "https://idp.example.net:8443/auth/realms/main",
    ),
    (
        // The issuer's authority is the very address the first served base answers on, so
        // the registered value and the serving endpoint COINCIDE at create time and then
        // part company when the read is served elsewhere.
        "an issuer registered under this emulator's own authority",
        "https://127.0.0.1:9297/tenant-oidc",
    ),
];

/// RULE: a read reports what the create settled, whatever address the emulator is served at
/// when the provider is read.
#[tokio::test]
async fn the_reported_url_is_the_one_the_create_settled() {
    for (case, registered) in REGISTERED {
        let expected_arn = expected_arn(registered);

        for created_at in SERVED_BASES {
            // One account per pair, so the provider every read reports is this row's.
            let mut router = served_router(created_at);
            let (status, created) =
                call(&router, "CreateOpenIDConnectProvider", &[("Url", registered)]).await;
            assert_eq!(
                status, 200,
                "case {case:?} created at {created_at:?}: CreateOpenIDConnectProvider must \
                 succeed, got {status}: {created}"
            );
            let arn = element(&created, "OpenIDConnectProviderArn");
            assert_eq!(
                arn, expected_arn,
                "case {case:?} created at {created_at:?}: expected the ARN of the registered \
                 issuer {expected_arn:?}, got {arn:?}"
            );

            for read_at in SERVED_BASES {
                // The address this emulator answers on MOVES under the stored record — a
                // restart on another port is exactly this — and the provider is read again.
                router.set_url_base(EndpointUrl::parse(read_at).expect("a served endpoint"));
                let settled = expected_url(registered, read_at);

                let (status, read) = call(
                    &router,
                    "GetOpenIDConnectProvider",
                    &[("OpenIDConnectProviderArn", arn.as_str())],
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?} created at {created_at:?}, read at {read_at:?}: \
                     GetOpenIDConnectProvider must succeed, got {status}: {read}"
                );
                let url = element(&read, "Url");
                assert_eq!(
                    url, settled,
                    "case {case:?} created at {created_at:?}, read at {read_at:?}: expected \
                     {settled:?}, got {url:?}"
                );
                // Nothing of the CREATE's serving address reaches the value: only the
                // endpoint the READ was served at can, and only for an issuer on one of AWS's
                // own endpoint hosts.
                let created_authority = authority_of(created_at);
                if !settled.contains(created_authority) {
                    assert!(
                        !url.contains(created_authority),
                        "case {case:?} created at {created_at:?}, read at {read_at:?}: \
                         expected the reported issuer to carry none of the CREATE's serving \
                         authority {created_authority:?}, got {url:?}"
                    );
                }

                // The listing reads the SAME record, so the ARN it reports names the issuer
                // the account registered, whatever a read announces it on.
                let (status, listed) = call(&router, "ListOpenIDConnectProviders", &[]).await;
                assert_eq!(
                    status, 200,
                    "case {case:?} created at {created_at:?}, read at {read_at:?}: \
                     ListOpenIDConnectProviders must succeed, got {status}: {listed}"
                );
                let arns = elements(&listed, "Arn");
                assert_eq!(
                    arns,
                    vec![expected_arn.clone()],
                    "case {case:?} created at {created_at:?}, read at {read_at:?}: expected \
                     the listing to report only {expected_arn:?}, got {arns:?}"
                );
            }
        }
    }
}

/// RULE: the registered issuer is the provider's identity, so a second create for it
/// collides on the text the request carried — whichever address either call was served at.
#[tokio::test]
async fn the_registered_issuer_collides_whatever_address_serves_the_second_create() {
    let registered = "https://oidc.eks.us-east-1.amazonaws.com/id/EXAMPLEB1C2D3E4F5A60718293A4B5C";
    for created_at in SERVED_BASES {
        let mut router = served_router(created_at);
        let (status, created) =
            call(&router, "CreateOpenIDConnectProvider", &[("Url", registered)]).await;
        assert_eq!(
            status, 200,
            "created at {created_at:?}: the first create must succeed, got {status}: {created}"
        );

        for retried_at in SERVED_BASES {
            router.set_url_base(EndpointUrl::parse(retried_at).expect("a served endpoint"));
            let (status, refused) =
                call(&router, "CreateOpenIDConnectProvider", &[("Url", registered)]).await;
            assert_eq!(
                status, 409,
                "created at {created_at:?}, retried at {retried_at:?}: a second create for the \
                 same issuer must be refused, got {status}: {refused}"
            );
            let message = element(&refused, "Message");
            let expected = format!(
                "An OIDC provider with the URL {registered} already exists. Review the existing \
                 providers and resolve the duplicate before trying again."
            );
            assert_eq!(
                message, expected,
                "created at {created_at:?}, retried at {retried_at:?}: expected the refusal to \
                 name the issuer the request carried, got {message:?}"
            );
        }
    }
}
