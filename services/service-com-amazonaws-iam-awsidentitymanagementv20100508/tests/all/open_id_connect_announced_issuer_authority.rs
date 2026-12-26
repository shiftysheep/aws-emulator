// SPDX-License-Identifier: CC0-1.0

//! The AUTHORITY a read of an IAM OIDC provider announces its issuer at, end to end over the
//! awsQuery wire.
//!
//! RULE: `GetOpenIDConnectProvider$Url` is "the URL that the IAM OIDC provider resource object
//! is associated with" — a locator a relying party DEREFERENCES, fetching
//! `<Url>/.well-known/openid-configuration` and then the key set that document locates — so
//! the authority it names has to be one this emulator ANSWERS at. A provider registered on a
//! host AWS publishes its OWN endpoints at is therefore announced at the address this emulator
//! is reached at, with the registered PATH kept (the pool, cluster or tenant the issuer names),
//! because a client that resolved such a host would leave this emulated environment entirely.
//! Every other registered issuer is reported exactly as registered: a provider outside AWS's
//! endpoint zones is one nothing here hosts, so replacing its authority would announce an
//! issuer with no documents under it. The registered text itself stays the provider's IDENTITY
//! — it is what the ARN is derived from and what a second create collides with — so no read
//! moves it.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: whether the
//! registered host is one AWS publishes endpoints at, which service's endpoint and which of the
//! endpoint zones it sits in, how many path segments the issuer carries, whether it carries a
//! path or a port at all, whether the host merely ends in an endpoint zone's label, and whether
//! its authority is already an address this emulator answers on. Each row is driven at every
//! address this emulator is SERVED at, and once more on an emulator served on no port at all,
//! which has no address of its own to announce.
//!
//! The awsQuery harness is `tests/all/user_lifecycle.rs`'s, the served router the one
//! `tests/all/open_id_connect_published_url.rs` owns, and the ARN derivation
//! `tests/all/open_id_connect_providers.rs`'s.

use crate::open_id_connect_providers::{expected_arn, issuer_of};
use crate::open_id_connect_published_url::served_router;
use crate::user_lifecycle::{call, element, router};

/// The addresses this emulator is served at across the suite: a loopback address with the
/// default data port, the same host on another port, and a name an operator serves it under —
/// so an announced authority that is not read off the serving endpoint would differ between
/// them.
const SERVED_BASES: &[&str] = &[
    "https://127.0.0.1:9297",
    "https://127.0.0.1:34177",
    "https://emulator.example.internal:8443",
];

/// One row: the issuer a create registers, and whether this emulator ANNOUNCES that issuer at
/// an address of its own.
struct Announced {
    case: &'static str,
    /// The `Url` the create carries, scheme included, as a caller supplies one.
    registered: &'static str,
    /// The registered path, with its leading `/`, and `""` for an issuer carrying none — the
    /// part a reported locator keeps whichever authority it is announced at.
    path: &'static str,
    /// Whether the registered host is one AWS publishes its own endpoints at, which is what
    /// makes the issuer unreachable as written and so announced at this emulator's address.
    /// Stated per row rather than derived, so the zones this suite calls AWS's own are its own
    /// statement: the shared list is
    /// `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`
    /// (`amazonaws.com`, `amazonaws.com.cn`, `api.aws`, `on.aws`).
    on_an_aws_endpoint_host: bool,
}

/// The rows, spanning the hosts an issuer is registered under.
const ANNOUNCED: &[Announced] = &[
    Announced {
        case: "a user-pool issuer, whose path is the pool id",
        registered: "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
        path: "/us-west-2_A1b2C3d4E",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "a cluster issuer, whose path carries two segments",
        registered: "https://oidc.eks.eu-west-1.amazonaws.com/id/EXAMPLE86B0F0E1C2D3A4B5C6D7E8",
        path: "/id/EXAMPLE86B0F0E1C2D3A4B5C6D7E8",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "an AWS-hosted issuer carrying no path at all",
        registered: "https://oidc.eks.us-east-1.amazonaws.com",
        path: "",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "an AWS-hosted issuer in the dual-stack endpoint zone",
        registered: "https://oidc.eks.us-east-2.api.aws/id/9F8E7D6C5B4A",
        path: "/id/9F8E7D6C5B4A",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "an AWS-hosted issuer in the China partition's endpoint zone",
        registered: "https://cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_Z9y8X7w6V",
        path: "/cn-north-1_Z9y8X7w6V",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "a third-party issuer with a path",
        registered: "https://token.actions.githubusercontent.com/oidc",
        path: "/oidc",
        on_an_aws_endpoint_host: false,
    },
    Announced {
        case: "a third-party issuer whose host carries a port",
        registered: "https://idp.example.net:8443/auth/realms/main",
        path: "/auth/realms/main",
        on_an_aws_endpoint_host: false,
    },
    Announced {
        case: "a third-party host that merely ends in an endpoint zone's label",
        registered: "https://amazonaws.com.example.net/oidc",
        path: "/oidc",
        on_an_aws_endpoint_host: false,
    },
    Announced {
        case: "an issuer registered on an address this emulator answers on",
        registered: "https://127.0.0.1:9297/tenant-oidc",
        path: "/tenant-oidc",
        on_an_aws_endpoint_host: false,
    },
];

/// The `host[:port]` of a served base — the address this emulator is reached at.
fn authority_of(base: &str) -> &str {
    let after_scheme = base.split_once("://").map(|(_, rest)| rest).unwrap_or(base);
    after_scheme.split('/').next().unwrap_or(after_scheme)
}

/// The DNS zones AWS publishes its OWN service endpoints in, which are the hosts a read
/// announces at this emulator's address instead. Written out here rather than read from the
/// crate, so a drift in the zone list is what this suite notices; its source is the shared
/// list `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`.
pub(crate) const AWS_ENDPOINT_ZONES: [&str; 4] = [
    ".amazonaws.com",
    ".amazonaws.com.cn",
    ".api.aws",
    ".on.aws",
];

/// What a read of the provider registered under `registered` REPORTS on an emulator served at
/// `serving_authority` — `None` for one served on no port at all, which has no address of its
/// own to announce.
///
/// The registered host-and-path, with its authority replaced by the serving one when the
/// registered host sits in one of [`AWS_ENDPOINT_ZONES`]: such a host resolves nowhere near
/// this process, and the reported member is a locator a relying party dereferences. THE reader
/// of that expectation for the suites that drive a reported `Url` as part of a wider rule;
/// this suite's own rows state it literally.
pub(crate) fn announced_issuer(registered: &str, serving_authority: Option<&str>) -> String {
    let stored = issuer_of(registered);
    let (authority, path) = stored
        .find('/')
        .map_or((stored, ""), |slash| stored.split_at(slash));
    let host = authority
        .split(':')
        .next()
        .unwrap_or(authority)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let on_an_aws_endpoint_host = AWS_ENDPOINT_ZONES
        .iter()
        .any(|zone| host.ends_with(zone));
    match serving_authority.filter(|_| on_an_aws_endpoint_host) {
        Some(serving) => format!("{serving}{path}"),
        None => stored.to_string(),
    }
}

/// What a read must report for `row` on an emulator served at `authority`, and `None` for one
/// served on no port at all.
fn expected_url(row: &Announced, authority: Option<&str>) -> String {
    match (row.on_an_aws_endpoint_host, authority) {
        (true, Some(authority)) => format!("{authority}{}", row.path),
        _ => issuer_of(row.registered).to_string(),
    }
}

/// Register `registered`, then read the provider back: the ARN the create minted and the `Url`
/// the read reports.
async fn registered_and_read(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    registered: &str,
) -> (String, String) {
    let (status, created) =
        call(router, "CreateOpenIDConnectProvider", &[("Url", registered)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateOpenIDConnectProvider must succeed, got {status}: {created}"
    );
    let arn = element(&created, "OpenIDConnectProviderArn");
    let (status, read) = call(
        router,
        "GetOpenIDConnectProvider",
        &[("OpenIDConnectProviderArn", arn.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetOpenIDConnectProvider must succeed, got {status}: {read}"
    );
    (arn, element(&read, "Url"))
}

/// RULE: an issuer registered on one of AWS's own endpoint hosts is announced at the address
/// this emulator is reached at, keeping its path; every other issuer is reported as registered.
#[tokio::test]
async fn a_read_announces_the_issuer_at_an_address_this_emulator_answers() {
    for row in ANNOUNCED {
        for base in SERVED_BASES {
            // One account per pair, so the provider every read reports is this row's.
            let router = served_router(base);
            let authority = authority_of(base);
            let expected = expected_url(row, Some(authority));

            let (arn, url) = registered_and_read(&router, row.case, row.registered).await;
            assert_eq!(
                url, expected,
                "case {:?} served at {base:?}: expected the read to report {expected:?}, got \
                 {url:?}",
                row.case
            );
            // Whichever way the row falls, the reported authority is one this emulator
            // answers at: the serving address for an issuer on one of AWS's own hosts, and
            // the registered host for an issuer this emulator does not host — which is the
            // one thing a client can do with it.
            let reported_authority = url.split('/').next().unwrap_or(&url);
            if row.on_an_aws_endpoint_host {
                assert_eq!(
                    reported_authority, authority,
                    "case {:?} served at {base:?}: expected the serving authority \
                     {authority:?} in the reported issuer, got {reported_authority:?}",
                    row.case
                );
            } else {
                assert_eq!(
                    reported_authority,
                    issuer_of(row.registered)
                        .split('/')
                        .next()
                        .unwrap_or_default(),
                    "case {:?} served at {base:?}: expected the registered authority to \
                     stand, got {reported_authority:?}",
                    row.case
                );
            }
            // The registered text stays the provider's IDENTITY whatever a read announces:
            // the ARN is derived from it.
            assert_eq!(
                arn,
                expected_arn(row.registered),
                "case {:?} served at {base:?}: expected the ARN of the registered issuer, got \
                 {arn:?}",
                row.case
            );
            // A second read reports the same locator, so nothing about the value moves under
            // a caller that read the provider twice.
            let (status, again) = call(
                &router,
                "GetOpenIDConnectProvider",
                &[("OpenIDConnectProviderArn", arn.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?} served at {base:?}: the second read must succeed, got {status}: \
                 {again}",
                row.case
            );
            let repeated = element(&again, "Url");
            assert_eq!(
                repeated, url,
                "case {:?} served at {base:?}: expected the second read to report {url:?}, got \
                 {repeated:?}",
                row.case
            );
        }
    }
}

/// RULE, at the other end of the axis: an emulator served on no port at all has no address of
/// its own to announce, so every registered issuer — AWS-hosted or not — is reported exactly
/// as it was registered.
#[tokio::test]
async fn an_unserved_emulator_reports_the_registered_issuer() {
    for row in ANNOUNCED {
        // One account per row, as above.
        let router = router();
        let expected = expected_url(row, None);
        let (arn, url) = registered_and_read(&router, row.case, row.registered).await;
        assert_eq!(
            url, expected,
            "case {:?} on an unserved emulator: expected the registered issuer {expected:?}, \
             got {url:?}",
            row.case
        );
        assert_eq!(
            arn,
            expected_arn(row.registered),
            "case {:?} on an unserved emulator: expected the ARN of the registered issuer, got \
             {arn:?}",
            row.case
        );
    }
}
