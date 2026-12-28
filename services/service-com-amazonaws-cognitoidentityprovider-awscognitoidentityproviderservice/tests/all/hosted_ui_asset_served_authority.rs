// SPDX-License-Identifier: CC0-1.0

//! WHICH authority the hosted UI (classic) asset locators carry on an emulator that
//! IS served on a port — the deployment every client of this emulator actually
//! talks to, and the one the sibling suites of this family do not build.
//!
//! The rule the rows assert, one level above the recorded case (an `ImageUrl`
//! whose host was a content-delivery name this process answers nothing on, so a
//! browser following it left the endpoint under test entirely):
//!
//! > A URL this service publishes for a client to FETCH LATER addresses a blob
//! > this process alone holds — the logo image a `SetUICustomization` uploaded
//! > (`UICustomizationType.ImageUrl`), which travels in no answer — so it carries
//! > the authority of an endpoint this emulator answers on: the `host[:port]` the
//! > answering request reached when it reached an endpoint of this emulator, and
//! > otherwise the address this process is served at. Only a deployment with no
//! > address of its own — an emulator served on no port, reached by a client that
//! > resolves AWS's own hostnames — publishes the pool's hosted UI asset
//! > distribution instead, which is the one case where this process has no
//! > address to announce at all. The style sheet locator beside it
//! > (`UICustomizationType.CSSUrl`) states where the pool's hosted UI publishes
//! > that document, so it carries that asset distribution throughout — and the
//! > document is served on the published path all the same, this emulator
//! > answering it by path.
//!
//! So on a SERVED emulator the logo locator of a rendered customization names no
//! content-delivery host, and no locator names a host AWS publishes its own
//! endpoints at, however the caller addressed this emulator: each one is followed
//! back to the very bytes `SetUICustomization` stored.
//!
//! The rows span what the rule generalises over: WHETHER this emulator is served at
//! all, WHICH address it is served at (a loopback address and port, a name an
//! operator serves it under, a bracketed IPv6 literal), WHICH endpoint the answering
//! request reached (that served address, another local address of the same process,
//! one of AWS's own hostnames, and no host at all), and WHICH level holds the assets
//! (the pool-level `ALL` default and one app client).
//!
//! The harness — the pool, the app client, the hosted domain and its distribution,
//! the branding request, the anonymous fetch and the two readings of a locator — is
//! [`super::hosted_ui_asset_domain`]'s own, reached through the test crate root
//! rather than written again; only the router, which this suite SERVES, and the
//! call, which addresses a host of the row's choosing, are this suite's.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use crate::hosted_ui_asset_domain::{
    authority, client, fetch, hosted_domain_distribution, path, pool, set_request, ALL_CLIENTS,
    AUTHORIZATION, CLOUDFRONT_SUFFIX, VERSION_PLACEHOLDER,
};

/// The two members a rendered UI customization publishes a locator in.
const LOCATOR_MEMBERS: [&str; 2] = ["ImageUrl", "CSSUrl"];

/// The path a hosted UI style sheet locator ends in
/// (`crate::hosted_ui_asset_domain`'s rule for the published layout).
const CSS_FILE: &str = "/assets/CSS/custom-css.css";

/// One deployment: how this emulator is served, which endpoint the branding calls
/// reach it at, the level they configure, and the authority both locators of the
/// answer must therefore carry.
struct Row {
    case: &'static str,
    /// The base URL this emulator reports as its endpoint, or `None` for one served
    /// on no port at all.
    served_base: Option<&'static str>,
    /// The `Host` the branding calls carry — `None` for a request naming no host.
    host: Option<&'static str>,
    /// Whether the customization is stored at an app client rather than at the
    /// pool-level default.
    client_level: bool,
    /// The authority the LOGO locator of the answer must carry, written out in full
    /// so the row states the whole value rather than re-deriving it the way the code
    /// under test does.
    /// `None` means "the pool's own hosted UI asset distribution", which is read off
    /// the wire because its label is minted per pool.
    expected_authority: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the served data port, addressed by the client configured with it",
        served_base: Some("https://127.0.0.1:9297"),
        host: Some("127.0.0.1:9297"),
        client_level: false,
        expected_authority: Some("127.0.0.1:9297"),
    },
    Row {
        case: "the replayed case: a client that resolves AWS's own hostnames talking to \
               a served emulator, which is published the address this process answers on",
        served_base: Some("https://127.0.0.1:9297"),
        host: Some("cognito-idp.us-west-2.amazonaws.com"),
        client_level: false,
        expected_authority: Some("127.0.0.1:9297"),
    },
    Row {
        case: "an app client's own branding, read by a client that resolves AWS's own \
               hostnames on an emulator an operator serves under a name of their own",
        served_base: Some("https://emulator.internal:8443"),
        host: Some("cognito-idp.eu-west-1.amazonaws.com"),
        client_level: true,
        expected_authority: Some("emulator.internal:8443"),
    },
    Row {
        case: "another local address of the same served emulator, named by the loopback name",
        served_base: Some("https://127.0.0.1:9297"),
        host: Some("localhost:4566"),
        client_level: true,
        expected_authority: Some("localhost:4566"),
    },
    Row {
        case: "a request naming no host at all, on an emulator served at a bracketed IPv6 \
               literal",
        served_base: Some("https://[::1]:8443"),
        host: None,
        client_level: false,
        expected_authority: Some("[::1]:8443"),
    },
    Row {
        case: "an emulator served on no port at all, reached by a client that resolves AWS's \
               own hostnames: the one deployment with no address of its own",
        served_base: None,
        host: Some("cognito-idp.sa-east-1.amazonaws.com"),
        client_level: true,
        expected_authority: None,
    },
];

/// One emulator with just this service mounted, served as `row` says.
fn router(row: &Row) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    if let Some(base) = row.served_base {
        router.set_url_base(EndpointUrl::parse(base).expect("the row's base URL must parse"));
    }
    router
}

/// Call `operation` through the endpoint `row.host` addresses, requiring success,
/// and answer the response body.
async fn ok(router: &MultiServiceRouter, row: &Row, operation: &str, body: &Value) -> Value {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION);
    if let Some(host) = row.host {
        request = request.header("host", host);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {:?}: {operation} answered a body that is not JSON ({error}): {:?}",
            row.case,
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "case {:?}: {operation} must succeed, got {status} with {payload}",
        row.case
    );
    payload
}

/// Every locator a rendered customization carries, as `(member, url)`.
fn locators(rendered: &Value) -> Vec<(&'static str, String)> {
    LOCATOR_MEMBERS
        .into_iter()
        .filter_map(|member| {
            let url = rendered.get(member).and_then(Value::as_str)?;
            Some((member, url.to_string()))
        })
        .collect()
}

/// Both halves of the hosted UI customization round trip announce the uploaded
/// logo on an address this emulator answers on and the style sheet on the pool's
/// own asset distribution, and each announced address serves the stored bytes
/// back.
#[tokio::test]
async fn a_served_emulator_announces_its_hosted_ui_assets_on_its_own_address() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router(row);
        // The setup is addressed wherever the sibling harness addresses it: the
        // authority a locator carries is a property of the request being ANSWERED,
        // so which endpoint the pool was created through decides nothing here.
        let user_pool_id = pool(&router, &format!("served-authority-{index}")).await;
        let app_client = client(&router, &user_pool_id, &format!("served-authority-{index}")).await;
        // A hosted domain, which a customization belongs to, and the pool's own asset
        // distribution read off the wire — the authority the style sheet carries
        // throughout, and the one the ONE deployment with no address of its own is
        // owed for the logo too.
        let distribution =
            hosted_domain_distribution(&router, &user_pool_id, &format!("served-authority-{index}"))
                .await;
        let expected_logo_authority = row
            .expected_authority
            .map_or_else(|| distribution.clone(), ToString::to_string);
        // Which authority each member is owed: the style sheet is published by the
        // pool's hosted UI, the logo by this process.
        let expected_authority = |member: &str| -> String {
            if member == "CSSUrl" {
                distribution.clone()
            } else {
                expected_logo_authority.clone()
            }
        };
        let level = if row.client_level {
            app_client.clone()
        } else {
            ALL_CLIENTS.to_string()
        };

        let css = format!(".case-{index} {{ --brand: #11{index}2{index}33; }}");
        // A PNG signature followed by bytes of this row's own, so the logo served
        // back is this row's and no other's.
        let logo: Vec<u8> = b"\x89PNG\r\n\x1a\n"
            .iter()
            .copied()
            .chain(format!("served logo {index}").into_bytes())
            .collect();
        let written = ok(
            &router,
            row,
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
        let read = ok(
            &router,
            row,
            "GetUICustomization",
            &json!({ "UserPoolId": user_pool_id, "ClientId": level }),
        )
        .await;
        let read = read["UICustomization"].clone();

        for (answered_by, rendered) in [
            ("SetUICustomization", &written),
            ("GetUICustomization", &read),
        ] {
            let carried = locators(rendered);
            assert_eq!(
                carried
                    .iter()
                    .map(|(member, _)| *member)
                    .collect::<Vec<&str>>(),
                LOCATOR_MEMBERS.to_vec(),
                "case {case:?}: {answered_by} must publish a locator per stored asset, got \
                 {rendered}"
            );
            let version = rendered["CSSVersion"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: {answered_by} reports the CSS version, got {rendered}")
            });

            for (member, url) in carried {
                let carried_authority = authority(case, &url);
                let expected_authority = expected_authority(member);
                assert_eq!(
                    carried_authority, expected_authority,
                    "case {case:?}: {answered_by} must announce {member} on \
                     {expected_authority:?}, got {url}"
                );
                // On a served emulator the authority announced for the blob this
                // process alone holds is its own: never a content-delivery name and
                // never a host AWS publishes its own endpoints at, both of which
                // resolve nowhere near this process.
                if row.served_base.is_some() && member != "CSSUrl" {
                    assert!(
                        !carried_authority.ends_with(CLOUDFRONT_SUFFIX)
                            && !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                                &carried_authority
                            ),
                        "case {case:?}: {answered_by} must not announce {member} on a host no \
                         client of this emulator resolves to it, got {url}"
                    );
                }
                // The level's own assets, under the layout a client parses: the pool,
                // the level, and — for the style sheet — the version segment and the
                // document's own file name.
                let published_path = path(case, &url);
                assert!(
                    published_path.starts_with(&format!("/{user_pool_id}/{level}/")),
                    "case {case:?}: {answered_by}'s {member} must address this level's assets, \
                     got {url}"
                );
                if member == "CSSUrl" {
                    assert!(
                        published_path.ends_with(CSS_FILE),
                        "case {case:?}: {answered_by}'s {member} must address the level's style \
                         sheet, got {url}"
                    );
                }

                // ...and the announced address really serves the stored bytes, which is
                // what makes it an address and not a label. A style sheet locator a
                // WRITE publishes is a template, so it is followed with the version in
                // force substituted, exactly as its holder does.
                let expected_bytes = if member == "ImageUrl" {
                    logo.clone()
                } else {
                    css.as_bytes().to_vec()
                };
                let (status, served) =
                    fetch(&router, case, &url.replace(VERSION_PLACEHOLDER, version)).await;
                assert_eq!(
                    (status, served == expected_bytes),
                    (200, true),
                    "case {case:?}: {answered_by}'s {member} must serve the stored asset at the \
                     address it announces, got {status} with {} bytes",
                    served.len()
                );
            }
        }

        // The write's answer and the read-back announce ONE authority per member, so a
        // client that keeps the write's locator and one that re-reads it are pointed at
        // the same process.
        let authorities = |rendered: &Value| -> Vec<(&'static str, String)> {
            locators(rendered)
                .into_iter()
                .map(|(member, url)| (member, authority(case, &url)))
                .collect()
        };
        assert_eq!(
            authorities(&written),
            authorities(&read),
            "case {case:?}: the read-back must announce the write's authority, got {read}"
        );
    }
}
