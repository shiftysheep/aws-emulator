// SPDX-License-Identifier: CC0-1.0

//! The AUTHORITY a read of an IAM OIDC provider reports its issuer under, end to end over the
//! awsQuery wire.
//!
//! RULE: `GetOpenIDConnectProvider$Url` is "the URL that the IAM OIDC provider resource object
//! is associated with" — the issuer the registration named, the value that "should correspond
//! to the iss claim in the provider's OpenID Connect ID tokens" — so a read reports the
//! registered URL with its `https://` scheme removed and every other character kept: the
//! authority the request carried, the port it did or did not carry, and the whole path. That
//! holds for every issuer, a host AWS publishes its OWN endpoints at included, and whatever
//! address this emulator is served at when the read is answered: the member carries the
//! provider's IDENTITY — it is what the ARN is derived from, what a second create collides
//! with and what the `oidc-provider` principal of a trust policy names — so nothing about the
//! serving endpoint may reach it.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: whether the
//! registered host is one AWS publishes endpoints at, which service's endpoint and which of the
//! endpoint zones it sits in, how many path segments the issuer carries, whether it carries a
//! path or a port at all, whether the host merely ends in an endpoint zone's label, and whether
//! its authority is already an address this emulator answers on. Each row is driven at every
//! address this emulator is SERVED at, and once more on an emulator served on no port at all.
//!
//! The awsQuery harness is `tests/all/user_lifecycle.rs`'s, the served router the one
//! `tests/all/open_id_connect_published_url.rs` owns, and the ARN derivation
//! `tests/all/open_id_connect_providers.rs`'s.

use crate::open_id_connect_providers::{expected_arn, issuer_of};
use crate::open_id_connect_published_url::served_router;
use crate::user_lifecycle::{account_id, call, element, router};

/// The addresses this emulator is served at across the suite: a loopback address with the
/// default data port, the same host on another port, and a name an operator serves it under —
/// so a reported value that took any part of the serving endpoint would differ between them.
const SERVED_BASES: &[&str] = &[
    "https://127.0.0.1:9297",
    "https://127.0.0.1:34177",
    "https://emulator.example.internal:8443",
];

/// One row: the issuer a create registers, and whether its host sits in a zone AWS publishes
/// its OWN service endpoints in.
struct Announced {
    case: &'static str,
    /// The `Url` the create carries, scheme included, as a caller supplies one.
    registered: &'static str,
    /// Whether the registered host is one AWS publishes its own endpoints at — the hosts an
    /// emulator has the most reason to substitute an address of its own for, and which the
    /// rule nonetheless reports as registered. Stated per row rather than derived, so the
    /// zones this suite calls AWS's own are its own statement: the shared list is
    /// `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`
    /// (`amazonaws.com`, `amazonaws.com.cn`, `api.aws`, `on.aws`).
    on_an_aws_endpoint_host: bool,
}

/// The rows, spanning the hosts an issuer is registered under.
const ANNOUNCED: &[Announced] = &[
    Announced {
        case: "a user-pool issuer, whose path is the pool id",
        registered: "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_A1b2C3d4E",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "a cluster issuer, whose path carries two segments",
        registered: "https://oidc.eks.eu-west-1.amazonaws.com/id/EXAMPLE86B0F0E1C2D3A4B5C6D7E8",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "an AWS-hosted issuer carrying no path at all",
        registered: "https://oidc.eks.us-east-1.amazonaws.com",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "an AWS-hosted issuer in the dual-stack endpoint zone",
        registered: "https://oidc.eks.us-east-2.api.aws/id/9F8E7D6C5B4A",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "an AWS-hosted issuer in the China partition's endpoint zone",
        registered: "https://cognito-idp.cn-north-1.amazonaws.com.cn/cn-north-1_Z9y8X7w6V",
        on_an_aws_endpoint_host: true,
    },
    Announced {
        case: "a third-party issuer with a path",
        registered: "https://token.actions.githubusercontent.com/oidc",
        on_an_aws_endpoint_host: false,
    },
    Announced {
        case: "a third-party issuer whose host carries a port",
        registered: "https://idp.example.net:8443/auth/realms/main",
        on_an_aws_endpoint_host: false,
    },
    Announced {
        case: "a third-party host that merely ends in an endpoint zone's label",
        registered: "https://amazonaws.com.example.net/oidc",
        on_an_aws_endpoint_host: false,
    },
    Announced {
        case: "an issuer registered on an address this emulator answers on",
        registered: "https://127.0.0.1:9297/tenant-oidc",
        on_an_aws_endpoint_host: false,
    },
];

/// The `host[:port]` of a served base — the address this emulator is reached at, and the one
/// value a read must take no part of.
fn authority_of(base: &str) -> &str {
    let after_scheme = base.split_once("://").map(|(_, rest)| rest).unwrap_or(base);
    after_scheme.split('/').next().unwrap_or(after_scheme)
}

/// What a read of the provider registered under `registered` REPORTS: the registered URL with
/// its scheme removed and every other character kept, whatever address served the read. THE
/// reader of that expectation for the suites that drive a reported `Url` as part of a wider
/// rule; this suite's own rows assert it against the registered text itself.
pub(crate) fn reported_issuer(registered: &str) -> String {
    issuer_of(registered).to_string()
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

/// RULE: a read reports the registered issuer, scheme removed and nothing else changed,
/// whichever host it names and whichever address this emulator is served at.
#[tokio::test]
async fn a_read_reports_the_issuer_the_registration_named() {
    for row in ANNOUNCED {
        for base in SERVED_BASES {
            // One account per pair, so the provider every read reports is this row's.
            let router = served_router(base);
            let authority = authority_of(base);
            let expected = reported_issuer(row.registered);

            let (arn, url) = registered_and_read(&router, row.case, row.registered).await;
            assert_eq!(
                url, expected,
                "case {:?} served at {base:?} (a host AWS publishes endpoints at: {}): expected \
                 the read to report {expected:?}, got {url:?}",
                row.case, row.on_an_aws_endpoint_host
            );
            // The authority the member carries is the REGISTERED one, whether or not AWS
            // publishes its own endpoints under that host: an issuer this emulator happens to
            // answer at is reported for having been registered that way, never for the
            // address that served the read.
            let reported_authority = url.split('/').next().unwrap_or(&url);
            let registered_authority = issuer_of(row.registered)
                .split('/')
                .next()
                .unwrap_or_default();
            assert_eq!(
                reported_authority, registered_authority,
                "case {:?} served at {base:?}: expected the registered authority \
                 {registered_authority:?} to stand, got {reported_authority:?}",
                row.case
            );
            if registered_authority != authority {
                assert!(
                    !url.contains(authority),
                    "case {:?} served at {base:?}: expected the reported issuer to carry none \
                     of the serving authority {authority:?}, got {url:?}",
                    row.case
                );
            }
            // The registered text is the provider's IDENTITY: the ARN is derived from it.
            assert_eq!(
                arn,
                expected_arn(row.registered),
                "case {:?} served at {base:?}: expected the ARN of the registered issuer, got \
                 {arn:?}",
                row.case
            );
            // A second read reports the same value, so nothing about it moves under a caller
            // that read the provider twice.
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

/// RULE, as a client depends on it: the issuer a read reports IS the provider's identity, so
/// the `oidc-provider` ARN a client composes out of that reported value
/// (`arn:aws:iam::<account>:oidc-provider/<Url>`) names the very provider it read — at every
/// address this emulator is served at, and for a host AWS publishes its own endpoints at as
/// much as for a third-party one. A read that reported any other authority would hand the
/// client an ARN the account holds no provider under.
#[tokio::test]
async fn an_arn_composed_from_the_reported_issuer_names_the_provider() {
    for row in ANNOUNCED {
        for base in SERVED_BASES {
            // One account per pair, as above, so the provider the composed ARN resolves to is
            // this row's.
            let router = served_router(base);
            let (arn, url) = registered_and_read(&router, row.case, row.registered).await;

            let composed = format!("arn:aws:iam::{}:oidc-provider/{url}", account_id());
            assert_eq!(
                composed, arn,
                "case {:?} served at {base:?}: expected the ARN composed from the reported \
                 issuer to be the one the create minted {arn:?}, got {composed:?}",
                row.case
            );

            let (status, resolved) = call(
                &router,
                "GetOpenIDConnectProvider",
                &[("OpenIDConnectProviderArn", composed.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?} served at {base:?}: the ARN composed from the reported issuer \
                 {composed:?} must name a provider of this account, got {status}: {resolved}",
                row.case
            );
            let resolved_url = element(&resolved, "Url");
            assert_eq!(
                resolved_url,
                reported_issuer(row.registered),
                "case {:?} served at {base:?}: expected the composed ARN to resolve to the \
                 registered issuer, got {resolved_url:?}",
                row.case
            );
        }
    }
}

/// RULE, at the other end of the axis: an emulator served on no port at all reports every
/// registered issuer the same way a served one does — the value comes from the registration
/// alone.
#[tokio::test]
async fn an_unserved_emulator_reports_the_registered_issuer() {
    for row in ANNOUNCED {
        // One account per row, as above.
        let router = router();
        let expected = reported_issuer(row.registered);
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
