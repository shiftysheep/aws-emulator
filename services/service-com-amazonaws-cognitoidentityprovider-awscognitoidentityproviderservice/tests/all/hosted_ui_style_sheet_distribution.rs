// SPDX-License-Identifier: CC0-1.0

//! WHICH authority the hosted UI (classic) STYLE SHEET of a level of a user pool
//! is published under, driven through the router exactly as an SDK and a browser
//! drive it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`, then an anonymous `GET` of the
//! published path), on the harness [`super::hosted_ui_asset_domain`] already
//! builds for these operations.
//!
//! The rule the rows assert, one level above the recorded case (one write and
//! one read of a pool-level customization whose `CSSUrl` carried the address of
//! the process answering the call):
//!
//! > The style sheet of a level is published by the pool's HOSTED UI, so the
//! > locator published for it — on the write's own answer and on every later read
//! > — is rooted at the content-delivery distribution that fronts that pool's
//! > hosted UI assets, the host a read of the pool's own domain reports as
//! > `DomainDescriptionType.CloudFrontDistribution`, whichever endpoint the
//! > answered call reached. The uploaded LOGO beside it is a blob this process
//! > alone holds, so its locator names the endpoint of this emulator the call
//! > reached instead; the style sheet is served on the published path all the
//! > same, this emulator answering that path whatever authority addresses it.
//!
//! `UICustomizationType` models no `CSSUrl`
//! (`smithy_query(query="shape",shape="UICustomizationType")`), so what that
//! member carries is recorded behaviour: an absolute `https` locator of the
//! level's style sheet on the host the pool's hosted UI publishes its assets
//! under.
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
    authority, call_on, client, custom_domain, fetch, hosted_domain_distribution, path, pool, router,
    set_request, ALL_CLIENTS, VERSION_PLACEHOLDER,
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
    /// what decides the authority of the LOGO locator beside the style sheet's.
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
async fn ok_on(case: &str, router: &smithy_server_runtime::MultiServiceRouter, endpoint: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call_on(router, endpoint, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

#[tokio::test]
async fn a_style_sheet_is_published_under_the_pools_hosted_ui_distribution() {
    let mut published: Vec<(&str, String)> = Vec::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = router();
        let user_pool_id = pool(&router, &format!("css-distribution-{index}")).await;
        let app_client = client(&router, &user_pool_id, &format!("css-client-{index}")).await;
        // The distribution the pool's own domain announces, read over the wire,
        // so this suite names no host of its own.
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

            // The style sheet's authority is the pool's hosted UI asset
            // distribution, so a client that correlates it with the pool's own
            // domain sees one host.
            assert_eq!(
                authority(case, css_url),
                distribution,
                "case {case:?}: {answered_by} must publish the style sheet at \
                 {distribution:?}, got {css_url}"
            );
            assert_ne!(
                authority(case, css_url),
                row.endpoint,
                "case {case:?}: {answered_by} must not publish the style sheet at the host the \
                 call addressed, got {css_url}"
            );

            // The uploaded logo is a blob only this process holds, so its
            // locator names the endpoint the call reached — and that asset
            // distribution only for the caller that reached none.
            let image_url = rendered["ImageUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} publishes ImageUrl, got {rendered}")
            });
            let expected_logo_authority = if row.own_endpoint {
                row.endpoint
            } else {
                distribution.as_str()
            };
            assert_eq!(
                authority(case, image_url),
                expected_logo_authority,
                "case {case:?}: {answered_by} must publish the logo at \
                 {expected_logo_authority:?}, got {image_url}"
            );

            // The path names this level's document: the write states where it is
            // published and leaves the version for a client to substitute, and
            // the read names the revision it answered.
            let version_segment = if answered_by == "SetUICustomization" {
                VERSION_PLACEHOLDER.to_string()
            } else {
                version.clone()
            };
            assert_eq!(
                path(case, css_url),
                format!("/{user_pool_id}/{level}/{version_segment}/{CSS_FILE}"),
                "case {case:?}: {answered_by} must address this level's style sheet, got {css_url}"
            );

            // The published locator leads to the stored document: a client
            // substitutes the version in force into the template it was handed,
            // and this emulator answers the published path.
            let followed = css_url.replace(VERSION_PLACEHOLDER, &version);
            let (status, served) = fetch(&router, case, &followed).await;
            assert_eq!(
                (status, served == css.clone().into_bytes()),
                (200, true),
                "case {case:?}: {answered_by}'s style sheet locator must serve the stored \
                 document, got {status} with {} bytes",
                served.len()
            );
        }
        published.push((case, distribution));
    }

    // The host is the POOL's: two pools publish their style sheets under two
    // distributions, so the locator identifies the pool whose hosted UI serves it.
    for (left_index, (left_case, left)) in published.iter().enumerate() {
        for (right_case, right) in &published[left_index + 1..] {
            assert_ne!(
                left, right,
                "cases {left_case:?} and {right_case:?} are different pools, so their style \
                 sheets are published under different hosts, got {left:?} for both"
            );
        }
    }
}

#[tokio::test]
async fn two_callers_of_one_level_are_published_one_style_sheet_locator() {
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

    // The document is the pool's, and so is the host it is published on: neither
    // caller is published the address it reached.
    let mut published: Vec<(String, String)> = Vec::new();
    for endpoint in [AWS_ENDPOINT, own_endpoint] {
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
            distribution,
            "case {case:?}: the read at {endpoint} must publish the style sheet at \
             {distribution:?}, got {url}"
        );
        published.push((endpoint.to_string(), url));
    }
    // One level's style sheet has one locator, authority and path alike.
    assert_eq!(
        published[0].1, published[1].1,
        "case {case:?}: one level's style sheet has one locator, got {published:?}"
    );
}

/// A pool whose only hosted domain is a CUSTOM one still publishes its style
/// sheet under the distribution that fronts the POOL's hosted UI assets: a custom
/// domain provisions a distribution of its own, which is the caller's to point an
/// alias record at rather than where the pool's assets are served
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

    let written = ok_on(
        case,
        &router,
        "127.0.0.1:9297",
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

    // The pool's asset distribution, read over the wire from the Amazon Cognito
    // domain it is announced on — created AFTER the write, because the asset
    // domain belongs to the POOL and when its prefix domain is created changes
    // nothing about it.
    let distribution =
        hosted_domain_distribution(&router, &user_pool_id, "css-custom-domain").await;
    assert_eq!(
        authority(case, &url),
        distribution,
        "case {case:?}: the style sheet must be published under the pool's asset distribution \
         {distribution:?}, got {url}"
    );
    assert_ne!(
        authority(case, &url),
        own_distribution,
        "case {case:?}: a custom domain's own distribution is not where the pool's style sheet \
         is published, got {url}"
    );
}
