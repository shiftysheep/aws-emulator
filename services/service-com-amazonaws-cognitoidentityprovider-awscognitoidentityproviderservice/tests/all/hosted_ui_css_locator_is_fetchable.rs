// SPDX-License-Identifier: CC0-1.0

//! The hosted UI (classic) STYLE SHEET a `SetUICustomization` stored, fetched
//! back through the locator the answer published — driven through the router
//! exactly as an SDK and a browser drive it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`, then an anonymous `GET` of the
//! published URL at the authority it carries).
//!
//! The rule the rows assert, one level above the recorded case (a write and a
//! read whose `CSSUrl` named a content-delivery host this process answers
//! nothing on, the write's carrying a template token where the version belongs):
//!
//! > A URL this service publishes for a caller to FETCH LATER carries the
//! > authority of an endpoint this emulator answers on, as that endpoint was
//! > addressed — the `host[:port]` the answered request reached — and every
//! > segment of its path is a value resolved from this service's own state, so
//! > the caller handed it dereferences the URL as it stands and is answered the
//! > stored resource: for `UICustomizationType.CSSUrl`, the style sheet of that
//! > level at the `CSSVersion` the same answer reports.
//!
//! `UICustomizationType` models no `CSSUrl`
//! (`smithy_query(query="shape",shape="UICustomizationType")`), so what that
//! member carries is recorded behaviour: an absolute `https` locator of the
//! level's style sheet, under the level and the version in force.
//!
//! The rows span what the rule generalises over: WHICH address the branding call
//! reached (a loopback address with and without a port, the loopback name, a
//! bracketed IPv6 literal, and a host AWS publishes this service at, which is no
//! endpoint of this emulator), WHICH level holds the document (the pool-level
//! `ALL` default and one app client), and the SIZE and character set of the
//! document — a single byte, non-ASCII text and the modelled length maximum of
//! `CSSType` included.
//!
//! The harness — the router, the calls, the pool, the app client, the hosted
//! domain and its distribution, the branding request, the anonymous fetch and the
//! two readings of a locator — is [`super::hosted_ui_asset_domain`]'s own,
//! reached through the test crate root rather than written again.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_ui_asset_domain::{
    authority, call_on, client, fetch, hosted_domain_distribution, path, pool, router, set_request,
    ALL_CLIENTS, VERSION_PLACEHOLDER,
};

/// A host AWS itself publishes this service at, which is no endpoint of this
/// emulator: the caller that resolves AWS's own hostnames, and the one caller
/// published the pool's own asset distribution because this suite's emulator is
/// served on no port at all.
const AWS_ENDPOINT: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The file name the style sheet of a level is served under, below the level and
/// the version in force.
const CSS_FILE: &str = "assets/CSS/custom-css.css";

/// The modelled length maximum of `CSSType`, the type of
/// `SetUICustomization.CSS` (`smithy_query(query="shape",shape="CSSType")`).
const MAX_CSS: usize = 131_072;

/// Call `operation` on `endpoint`, requiring success.
async fn ok_on(
    router: &MultiServiceRouter,
    case: &str,
    endpoint: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, payload) = call_on(router, endpoint, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// One row: the endpoint of this emulator the branding calls reached, whether
/// that host is one of its own addresses, the level the document is stored at,
/// and the document itself.
struct Row {
    case: &'static str,
    /// The `Host` the branding calls carry.
    endpoint: &'static str,
    /// Whether that host is an address this emulator answers on, which is what
    /// decides the authority the published locator carries.
    own_endpoint: bool,
    /// Whether the document is stored at an app client rather than at the
    /// pool-level default.
    client_level: bool,
    /// The style sheet stored by the write.
    css: String,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an ASCII style sheet at the pool-level default, reached at a loopback \
                   address and port",
            endpoint: "127.0.0.1:9297",
            own_endpoint: true,
            client_level: false,
            css: ".banner-customizable { padding: 25px 0; }".to_string(),
        },
        Row {
            case: "a style sheet of one byte at an app client, reached at a loopback address \
                   with no port",
            endpoint: "127.0.0.1",
            own_endpoint: true,
            client_level: true,
            css: "a".to_string(),
        },
        Row {
            case: "a non-ASCII style sheet at an app client, reached at the loopback name and \
                   a port",
            endpoint: "localhost:14443",
            own_endpoint: true,
            client_level: true,
            css: ".banner::after { content: \"ロゴ 🎨 e\u{301} مرحبا\"; }".to_string(),
        },
        Row {
            case: "a style sheet at the modelled length maximum, at the pool-level default, \
                   reached at a bracketed IPv6 literal",
            endpoint: "[::1]:9297",
            own_endpoint: true,
            client_level: false,
            css: "a".repeat(MAX_CSS),
        },
        Row {
            case: "an ASCII style sheet at an app client, reached at a host AWS publishes this \
                   service at",
            endpoint: AWS_ENDPOINT,
            own_endpoint: false,
            client_level: true,
            css: "#root { --brand: #00ff88; }".to_string(),
        },
    ]
}

/// The locator every answer publishes is an address this emulator answers on,
/// with no segment left for the caller to substitute, and the browser handed it
/// gets the stored document back — from the write's own answer and from every
/// later read alike.
#[tokio::test]
async fn a_stored_style_sheet_is_fetched_back_through_the_published_locator() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = router();
        let user_pool_id = pool(&router, &format!("css-fetchable-{index}")).await;
        let app_client = client(&router, &user_pool_id, &format!("css-fetchable-{index}")).await;
        // A hosted domain, which a customization belongs to, and the pool's own
        // asset distribution read off the wire: what the caller that reached no
        // endpoint of this emulator is published, there being no address of this
        // process to hand it.
        let distribution =
            hosted_domain_distribution(&router, &user_pool_id, &format!("css-fetchable-{index}"))
                .await;
        let expected_authority = if row.own_endpoint {
            row.endpoint.to_string()
        } else {
            distribution.clone()
        };
        let level = if row.client_level {
            app_client.clone()
        } else {
            ALL_CLIENTS.to_string()
        };

        let written = ok_on(
            &router,
            case,
            row.endpoint,
            "SetUICustomization",
            &set_request(
                &user_pool_id,
                row.client_level.then_some(app_client.as_str()),
                Some(&row.css),
                None,
            ),
        )
        .await;
        let read = ok_on(
            &router,
            case,
            row.endpoint,
            "GetUICustomization",
            &json!({ "UserPoolId": user_pool_id, "ClientId": level }),
        )
        .await;

        let mut published: Vec<String> = Vec::new();
        for (answered_by, rendered) in [
            ("SetUICustomization", &written["UICustomization"]),
            ("GetUICustomization", &read["UICustomization"]),
        ] {
            let version = rendered["CSSVersion"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} reports the CSS version, got {rendered}")
            });
            let url = rendered["CSSUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} publishes CSSUrl, got {rendered}")
            });

            // The authority is an endpoint that serves the document.
            assert_eq!(
                authority(case, url),
                expected_authority,
                "case {case:?}: {answered_by} must publish the style sheet at \
                 {expected_authority:?}, got {url}"
            );
            // Every segment of the path is a resolved value: the pool, the level
            // and the version the same answer reports — never a template token.
            assert_eq!(
                path(case, url),
                format!("/{user_pool_id}/{level}/{version}/{CSS_FILE}"),
                "case {case:?}: {answered_by} must address this level's document at version \
                 {version}, got {url}"
            );
            assert!(
                !url.contains(VERSION_PLACEHOLDER) && !url.contains("{{"),
                "case {case:?}: {answered_by} must publish no template token, got {url}"
            );

            // The locator leads back to the stored document, fetched as it
            // stands and twice over: a read of the document changes nothing
            // about it.
            for attempt in 1..=2 {
                let (status, served) = fetch(&router, case, url).await;
                assert_eq!(
                    (status, served == row.css.as_bytes()),
                    (200, true),
                    "case {case:?}: fetch {attempt} of {answered_by}'s CSSUrl must serve the {} \
                     stored bytes, got {status} with {} bytes",
                    row.css.len(),
                    served.len()
                );
            }

            // A version this level holds no document at is published by nobody,
            // so nothing is served under it.
            let other_version = format!("{version}0");
            let stale = format!(
                "https://{expected_authority}/{user_pool_id}/{level}/{other_version}/{CSS_FILE}"
            );
            let (status, _) = fetch(&router, case, &stale).await;
            assert_ne!(
                status, 200,
                "case {case:?}: a version this level holds no document at must serve nothing to \
                 {answered_by}'s caller"
            );

            published.push(url.to_string());
        }

        // The write's answer and the read-back publish ONE locator, so a client
        // that stores the write's URL and one that re-reads it fetch the same
        // document.
        assert!(
            published.windows(2).all(|pair| pair[0] == pair[1]),
            "case {case:?}: the write and the read must publish one locator, got {published:?}"
        );
    }
}
