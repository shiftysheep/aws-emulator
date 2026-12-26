// SPDX-License-Identifier: CC0-1.0

//! The AUTHORITY a cluster announces its OpenID Connect issuer at, and that the two
//! documents of that issuer answer there.
//!
//! RULE under test: `Cluster$identity.oidc.issuer` is a URL a relying party RESOLVES and
//! then DIALS — it fetches `<issuer>/.well-known/openid-configuration` and the key set that
//! document advertises — so the authority the member publishes is the authority this
//! emulator is reached at, WHOLE: the host of the endpoint it is served at, with no label
//! composed in front of it (a resolver answers the names a zone reserves and an address
//! literal, never a label somebody prepended to one) and with the port that address answers
//! on beside it, folded to the zone reserved for the loopback interface only where the
//! reached address is one no client can dial a name at. Fetching the member's own URL
//! therefore reaches this emulator, and both documents answer 200 under it.
//!
//! The documents' CONTENTS are the subject of `cluster_oidc_provider_documents.rs`, which
//! addresses them by path; what this suite adds is the ADDRESS half — that the announced
//! authority is this process's own and that a client dialling the member verbatim is served
//! — because the two ways a published issuer stops being fetchable are a host nothing
//! resolves and a missing port, neither of which a path-addressed fetch can notice.
//!
//! The rows differ along what the rule generalises over: the form of the address the
//! emulator is served at — a loopback literal with a port, a loopback NAME on another port,
//! a name an operator serves it under, a bracketed IPv6 literal and a wildcard bind (two
//! addresses no client can dial a NAME at) — and an emulator served on no address of its
//! own, where the regional host Amazon EKS itself publishes and resolves stands instead.

use serde_json::Value;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::cluster_oidc_provider_documents::{announced_issuer, fetch, DISCOVERY_PATH};
use crate::kubernetes_api::emulator_with_pod_identity;
use crate::certificate_authority::{create_cluster, REGION};

/// One row: the base this emulator is served at, and the authority a cluster created on it
/// must announce its issuer under.
struct Served {
    case: &'static str,
    /// The endpoint base the emulator answers on, or `None` for one served nowhere.
    base: Option<&'static str>,
    /// The `host[:port]` the announced issuer must carry.
    authority: &'static str,
}

/// The rows; see the module docs for what they span.
const ROWS: &[Served] = &[
    Served {
        case: "a loopback literal with a port",
        base: Some("https://127.0.0.1:45923"),
        authority: "127.0.0.1:45923",
    },
    Served {
        case: "the loopback named on another port",
        base: Some("https://localhost:9297"),
        authority: "localhost:9297",
    },
    Served {
        case: "a name an operator serves this emulator under",
        base: Some("https://emulator.test:8443"),
        authority: "emulator.test:8443",
    },
    Served {
        case: "a bracketed IPv6 literal, which no hostname member can carry",
        base: Some("https://[::1]:9443"),
        authority: "localhost:9443",
    },
    Served {
        case: "the wildcard bind, which names no one interface",
        base: Some("https://0.0.0.0:9297"),
        authority: "localhost:9297",
    },
    Served {
        case: "an emulator served on no address of its own",
        base: None,
        authority: "oidc.eks.us-west-2.amazonaws.com",
    },
];

/// The emulator under test, served at `base` — or on no address of its own, which is what
/// the harness leaves it as.
fn emulator_served_at(base: Option<&str>) -> MultiServiceRouter {
    let (mut router, _engine) = emulator_with_pod_identity();
    if let Some(base) = base {
        router.set_url_base(EndpointUrl::parse(base).expect("the test base is a bare https URL"));
    }
    router
}

/// The `host[:port]` of an announced `https` URL, and the path under it.
fn authority_and_path(case: &str, issuer: &str) -> (String, String) {
    let rest = issuer
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: the issuer must be an https URL, got {issuer:?}"));
    let slash = rest
        .find('/')
        .unwrap_or_else(|| panic!("case {case:?}: the issuer must carry a path, got {issuer:?}"));
    (rest[..slash].to_string(), rest[slash..].to_string())
}

/// RULE: see the module docs — the announced issuer names the authority this emulator
/// answers on, and a fetch of the member's own URL is served there.
#[tokio::test]
async fn the_announced_issuer_is_fetchable_at_the_address_this_emulator_answers_on() {
    for Served {
        case,
        base,
        authority,
    } in ROWS
    {
        let (case, authority) = (*case, *authority);
        let router = emulator_served_at(*base);
        let cluster = "oidc-issuer-address";
        let created = create_cluster(&router, REGION, cluster).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        let (issuer, _kubeconfig) = announced_issuer(&router, REGION, cluster).await;

        // The ADDRESS: the authority this emulator answers on, whole, with nothing composed
        // in front of it and nothing a URL of this member may not carry.
        let (announced, path) = authority_and_path(case, &issuer);
        assert_eq!(
            announced, authority,
            "case {case:?}: the issuer must be announced at the address this emulator answers \
             on, got {issuer:?}"
        );
        for forbidden in ['@', '?', '#', '['] {
            assert!(
                !issuer.contains(forbidden),
                "case {case:?}: the issuer must carry no {forbidden:?}, got {issuer:?}"
            );
        }
        assert!(
            path.starts_with("/id/"),
            "case {case:?}: a cluster's issuer is published under /id/<id>, got {issuer:?}"
        );

        // And it is FETCHABLE as published: the member's own URL, dialled verbatim, answers
        // the provider's discovery document, which names that very issuer and advertises a
        // key set under it that answers too.
        let discovery = fetch(&router, case, &format!("{issuer}{DISCOVERY_PATH}")).await;
        assert_eq!(
            discovery.status, 200,
            "case {case:?}: the announced issuer must serve its discovery document, got \
             {discovery:?}"
        );
        assert_eq!(
            discovery.body["issuer"],
            Value::String(issuer.clone()),
            "case {case:?}: the document must name the issuer it was fetched under, got {:?}",
            discovery.body
        );
        let jwks_uri = discovery.body["jwks_uri"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the document must advertise a jwks_uri, got {:?}",
                    discovery.body
                )
            })
            .to_string();
        assert!(
            jwks_uri.starts_with(&format!("https://{authority}/")),
            "case {case:?}: the key set must be advertised at the same authority, got {jwks_uri:?}"
        );
        let key_set = fetch(&router, case, &jwks_uri).await;
        assert_eq!(
            key_set.status, 200,
            "case {case:?}: the advertised key set must be served at {jwks_uri}, got {key_set:?}"
        );
        assert!(
            key_set.body["keys"]
                .as_array()
                .is_some_and(|keys| keys.len() == 1),
            "case {case:?}: the published key set carries the cluster's signing key, got {:?}",
            key_set.body
        );
    }
}
