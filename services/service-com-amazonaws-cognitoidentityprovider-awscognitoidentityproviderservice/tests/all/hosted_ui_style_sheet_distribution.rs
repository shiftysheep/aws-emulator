// SPDX-License-Identifier: CC0-1.0

//! WHICH authority the hosted UI (classic) STYLE SHEET of a level of a user pool
//! is published under, driven through the router exactly as an SDK and a browser
//! drive it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`, then an anonymous `GET` of the
//! published path), on the harness [`super::hosted_ui_asset_domain`] already
//! builds for these operations.
//!
//! The rule the rows assert, one level above the recorded case (one write and
//! one read of a pool-level customization whose `CSSUrl` named a
//! content-delivery host this process answers nothing on, with a template token
//! where the version belongs):
//!
//! > The style sheet of a level is a document THIS process serves, so the
//! > locator published for it — on the write's own answer and on every later read
//! > — is rooted at the endpoint of this emulator the answered call reached, and at
//! > the content-delivery distribution that fronts that pool's
//! > hosted UI assets — the host a read of the pool's own domain reports as
//! > `DomainDescriptionType.CloudFrontDistribution` — only for a caller that
//! > reached no endpoint of this emulator at all. Every segment of its path is a
//! > value resolved from state, the stored `CSSVersion` included, so the client
//! > handed it fetches the document as the URL stands. The uploaded LOGO beside it
//! > is a blob this process alone holds and carries the same authority, so one
//! > answer publishes one host for both.
//!
//! `UICustomizationType` models no `CSSUrl`
//! (`smithy_query(query="shape",shape="UICustomizationType")`), so what that
//! member carries is recorded behaviour: an absolute `https` locator of the
//! level's style sheet on a host that serves it.
//!
//! The rows span what the rule generalises over: WHICH address the call reached
//! (the served data port, the loopback name, a bracketed IPv6 literal, and a host
//! AWS publishes this service at, which is no endpoint of this emulator), WHICH
//! level holds the customization (the pool-level `ALL` default or one app
//! client), and WHICH operation answered it (the write and the read-back).
//!
//! Each assertion names the case it is about and reports the value it saw.

use serde_json::{json, Value};

use crate::hosted_ui_asset_domain::{
    authority, call_on, client, custom_domain, fetch, hosted_domain_distribution, path, pool,
    router, set_request, ALL_CLIENTS, VERSION_PLACEHOLDER,
};

/// A host AWS itself publishes this service at, which is no endpoint of this
/// emulator: the caller that resolves AWS's own hostnames.
const AWS_ENDPOINT: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The path segment the style sheet of a level is served on, under the level and
/// the version in force.
const CSS_FILE: &str = "assets/CSS/custom-css.css";

/// One row: the endpoint the branding calls are addressed to, whether that host
/// is an address this emulator answers on, and the level the customization is
/// stored at.
struct Row {
    case: &'static str,
    endpoint: &'static str,
    /// Whether the endpoint is one of this emulator's own addresses, which is
    /// what decides the authority the published locator carries.
    own_endpoint: bool,
    client_level: bool,
}

/// The table. The endpoint forms span the shapes this emulator's own listener is
/// addressed by beside the host AWS publishes this service at.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the data port of this emulator, pool-level",
            endpoint: "127.0.0.1:9297",
            own_endpoint: true,
            client_level: false,
        },
        Row {
            case: "the loopback name and a port, at an app client",
            endpoint: "localhost:14443",
            own_endpoint: true,
            client_level: true,
        },
        Row {
            case: "a bracketed IPv6 literal, at an app client",
            endpoint: "[::1]:9297",
            own_endpoint: true,
            client_level: true,
        },
        Row {
            case: "a host AWS publishes this service at, pool-level",
            endpoint: AWS_ENDPOINT,
            own_endpoint: false,
            client_level: false,
        },
    ]
}

/// Call `operation` on `endpoint`, requiring success.
async fn ok_on(
    case: &str,
    router: &smithy_server_runtime::MultiServiceRouter,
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

#[tokio::test]
async fn a_style_sheet_is_published_at_the_endpoint_that_serves_it() {
    let mut published: Vec<(&str, String)> = Vec::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = router();
        let user_pool_id = pool(&router, &format!("css-distribution-{index}")).await;
        let app_client = client(&router, &user_pool_id, &format!("css-client-{index}")).await;
        // The distribution the pool's own domain announces, read over the wire,
        // so this suite names no host of its own. It is what a caller that
        // reached no endpoint of this emulator is published.
        let distribution =
            hosted_domain_distribution(&router, &user_pool_id, &format!("css-distribution-{index}"))
                .await;
        let level = if row.client_level {
            app_client.clone()
        } else {
            ALL_CLIENTS.to_string()
        };
        let css = format!(".case-{index} {{ color: #0d4f8b; }}");
        let logo: Vec<u8> = b"\x89PNG\r\n\x1a\n"
            .iter()
            .copied()
            .chain(format!("logo {index}").into_bytes())
            .collect();

        let written = ok_on(
            case,
            &router,
            row.endpoint,
            "SetUICustomization",
            &set_request(
                &user_pool_id,
                row.client_level.then_some(app_client.as_str()),
                Some(&css),
                Some(&logo),
            ),
        )
        .await;
        let written = written["UICustomization"].clone();
        let read = ok_on(
            case,
            &router,
            row.endpoint,
            "GetUICustomization",
            &json!({ "UserPoolId": user_pool_id, "ClientId": level }),
        )
        .await;
        let read = read["UICustomization"].clone();

        for (answered_by, rendered) in [
            ("SetUICustomization", &written),
            ("GetUICustomization", &read),
        ] {
            let version = rendered["CSSVersion"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {answered_by} reports the CSS version, got {rendered}")
                })
                .to_string();
            let css_url = rendered["CSSUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} publishes CSSUrl, got {rendered}")
            });

            // The style sheet's authority is an address that SERVES it: the
            // endpoint the call reached, and the pool's hosted UI asset
            // distribution only for the caller that reached none.
            let expected_authority = if row.own_endpoint {
                row.endpoint
            } else {
                distribution.as_str()
            };
            assert_eq!(
                authority(case, css_url),
                expected_authority,
                "case {case:?}: {answered_by} must publish the style sheet at \
                 {expected_authority:?}, got {css_url}"
            );

            // The uploaded logo is a blob only this process holds, so its
            // locator names the same authority: one answer, one host.
            let image_url = rendered["ImageUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} publishes ImageUrl, got {rendered}")
            });
            assert_eq!(
                authority(case, image_url),
                expected_authority,
                "case {case:?}: {answered_by} must publish the logo at \
                 {expected_authority:?}, got {image_url}"
            );

            // The path names this level's document at the version the answer
            // reports beside it, with no segment left for a client to
            // substitute.
            assert_eq!(
                path(case, css_url),
                format!("/{user_pool_id}/{level}/{version}/{CSS_FILE}"),
                "case {case:?}: {answered_by} must address this level's style sheet, got {css_url}"
            );
            assert!(
                !css_url.contains(VERSION_PLACEHOLDER),
                "case {case:?}: {answered_by} must publish no {VERSION_PLACEHOLDER} token, got \
                 {css_url}"
            );

            // The published locator leads to the stored document, fetched as it
            // stands.
            let (status, served) = fetch(&router, case, css_url).await;
            assert_eq!(
                (status, served == css.clone().into_bytes()),
                (200, true),
                "case {case:?}: {answered_by}'s style sheet locator must serve the stored \
                 document, got {status} with {} bytes",
                served.len()
            );
        }
        let read_url = read["CSSUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the read publishes CSSUrl, got {read}"))
            .to_string();
        published.push((case, path(case, &read_url)));
    }

    // The locator addresses the POOL's own document: two pools publish their style
    // sheets under two paths, so a client can tell whose document it fetches.
    for (left_index, (left_case, left)) in published.iter().enumerate() {
        for (right_case, right) in &published[left_index + 1..] {
            assert_ne!(
                left, right,
                "cases {left_case:?} and {right_case:?} are different pools, so their style \
                 sheets are published under different paths, got {left:?} for both"
            );
        }
    }
}

#[tokio::test]
async fn two_callers_of_one_level_are_published_the_endpoint_each_reached() {
    let case = "one level, two callers";
    let router = router();
    let user_pool_id = pool(&router, "css-distribution-shared").await;
    let distribution =
        hosted_domain_distribution(&router, &user_pool_id, "css-distribution-shared").await;
    let own_endpoint = "127.0.0.1:9297";
    ok_on(
        case,
        &router,
        AWS_ENDPOINT,
        "SetUICustomization",
        &set_request(
            &user_pool_id,
            None,
            Some(".shared { color: #114477; }"),
            None,
        ),
    )
    .await;

    // The document is the pool's, and the host it is published on is the one that
    // serves it: each caller is published the endpoint it reached, and the caller
    // that reached none is published the pool's asset distribution.
    let mut published: Vec<(String, String)> = Vec::new();
    for (endpoint, expected_authority) in [
        (AWS_ENDPOINT, distribution.as_str()),
        (own_endpoint, own_endpoint),
    ] {
        let read = ok_on(
            case,
            &router,
            endpoint,
            "GetUICustomization",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        let url = read["UICustomization"]["CSSUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the read at {endpoint} publishes CSSUrl"))
            .to_string();
        assert_eq!(
            authority(case, &url),
            expected_authority,
            "case {case:?}: the read at {endpoint} must publish the style sheet at \
             {expected_authority:?}, got {url}"
        );
        published.push((path(case, &url), url));
    }
    // One level's style sheet has one PATH, whichever caller is published it: the
    // authority alone follows the caller.
    assert_eq!(
        published[0].0, published[1].0,
        "case {case:?}: one level's style sheet has one path, got {published:?}"
    );
}

/// A pool whose only hosted domain is a CUSTOM one publishes its style
/// sheet at the endpoint that serves it, and never at the distribution that custom
/// domain provisioned: that one is the caller's to point an alias record at rather
/// than a host this emulator answers on
/// (`hosted_ui_asset_domain` holds the same rule for both locators).
#[tokio::test]
async fn a_custom_domains_own_distribution_is_not_where_the_style_sheet_is_published() {
    let case = "a pool whose only hosted domain is a custom one";
    let router = router();
    let user_pool_id = pool(&router, "css-custom-domain").await;
    let own_distribution = custom_domain(
        &router,
        &user_pool_id,
        "auth.css-custom-domain.example.com",
        "arn:aws:acm:us-east-1:123456789012:certificate/11111111-2222-3333-4444-555555555555",
    )
    .await;

    let endpoint = "127.0.0.1:9297";
    let written = ok_on(
        case,
        &router,
        endpoint,
        "SetUICustomization",
        &set_request(
            &user_pool_id,
            None,
            Some(".custom-domain { color: #336699; }"),
            None,
        ),
    )
    .await;
    let url = written["UICustomization"]["CSSUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the write publishes CSSUrl, got {written}"))
        .to_string();

    assert_eq!(
        authority(case, &url),
        endpoint,
        "case {case:?}: the style sheet must be published at the endpoint the write reached, \
         got {url}"
    );
    assert_ne!(
        authority(case, &url),
        own_distribution,
        "case {case:?}: a custom domain's own distribution is not an address this process \
         answers on, got {url}"
    );
    let (status, served) = fetch(&router, case, &url).await;
    assert_eq!(
        (status, String::from_utf8_lossy(&served).to_string()),
        (200, ".custom-domain { color: #336699; }".to_string()),
        "case {case:?}: the published locator must serve the stored document, got {status}"
    );
}
