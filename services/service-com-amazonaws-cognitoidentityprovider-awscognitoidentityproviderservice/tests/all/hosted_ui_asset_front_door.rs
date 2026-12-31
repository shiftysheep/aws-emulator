// SPDX-License-Identifier: CC0-1.0

//! WHICH endpoint of this emulator the hosted UI (classic) asset locators are rooted
//! at when the client did NOT dial this process's own socket itself: a client behind
//! a forwarding front end, and one that resolved a hostname of AWS's own onto this
//! deployment and dialled the front door at its port.
//!
//! The rule the rows assert, one level above the recorded case (a locator whose
//! authority was a port no client of this deployment can reach):
//!
//! > A URL this service publishes for a client to FETCH LATER — the logo image and the
//! > style sheet of a level's hosted UI branding, which THIS process serves — is rooted
//! > at the front door of this emulator the CLIENT dialled, read from everything the
//! > request says about that address: what a forwarding front end states the client
//! > reached IT at, host and port, ahead of what the request states about itself,
//! > ahead of the port a client that resolves one of AWS's own endpoint hosts dialled
//! > this emulator's front door at, ahead of the one address this process is served at.
//! > The socket this process reports for itself is the LAST of those, never the first,
//! > so a locator is never published on a port the client cannot reach — and the write
//! > that stored the asset and every later read of it publish the one same locator.
//!
//! The rows span where that statement comes from: a front end stating host and port
//! together, a front end stating them in the two separate fields, a front end pointed
//! at one of AWS's own hostnames that states the port alone, a client that dialled an
//! AWS endpoint host at the front-door port, the same host dialled at the default port
//! of its scheme (which states nothing about a front door), and a client configured
//! with this emulator's own endpoint.
//!
//! The harness — the pool, the app client, the hosted domain, the branding request and
//! the anonymous fetch of a published locator — is [`super::hosted_ui_asset_domain`]'s
//! own, reached through the test crate root rather than written again.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use crate::hosted_ui_asset_domain::{
    authority, client, fetch, hosted_domain_distribution, pool, set_request, ALL_CLIENTS,
    AUTHORIZATION,
};

/// The base URL this emulator reports for itself in every row: the socket this process
/// answers on, which is what a locator falls back to and never what it leads with.
const SERVED_BASE: &str = "https://127.0.0.1:9297";

/// [`SERVED_BASE`]'s own authority, which the rows that state nothing about a front
/// door are owed.
const SERVED_AUTHORITY: &str = "127.0.0.1:9297";

/// A host AWS publishes this service's own endpoint at, which resolves nowhere near
/// this process unless an operator points it here.
const AWS_ENDPOINT_HOST: &str = "cognito-idp.us-west-2.amazonaws.com";

/// The port a row's front door is reached at, as the client dialled it: not the port
/// this process reports for itself, so a locator carrying it can only have been rooted
/// at what the request stated.
const FRONT_DOOR_PORT: u16 = 7443;

/// The two members a rendered UI customization publishes a locator in.
const LOCATOR_MEMBERS: [&str; 2] = ["ImageUrl", "CSSUrl"];

/// One deployment shape: what the branding calls say about where the client dialled,
/// and the authority both locators of the answer therefore carry.
struct Row {
    case: &'static str,
    /// The headers the branding calls carry beside the credential — the `Host` the
    /// request states about itself and whatever a forwarding front end states.
    headers: &'static [(&'static str, &'static str)],
    /// The authority BOTH locators must carry, written out in full so the row states
    /// the whole value rather than re-deriving it the way the code under test does.
    expected_authority: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a front end that states the host and port of its own front door together",
        headers: &[
            ("host", SERVED_AUTHORITY),
            ("x-forwarded-host", "198.51.100.9:8443"),
        ],
        expected_authority: "198.51.100.9:8443",
    },
    Row {
        case: "a front end that states its host and its port in the two separate fields",
        headers: &[
            ("host", SERVED_AUTHORITY),
            ("x-forwarded-host", "localhost"),
            ("x-forwarded-port", "8443"),
        ],
        expected_authority: "localhost:8443",
    },
    Row {
        case: "a front end serving one of AWS's own hostnames, which states the front-door \
               port alone",
        headers: &[
            ("host", SERVED_AUTHORITY),
            ("x-forwarded-host", AWS_ENDPOINT_HOST),
            ("x-forwarded-port", "7443"),
        ],
        expected_authority: "127.0.0.1:7443",
    },
    Row {
        case: "a client that resolved one of AWS's own hostnames onto this deployment and \
               dialled the front door at its port",
        headers: &[("host", "cognito-idp.us-west-2.amazonaws.com:7443")],
        expected_authority: "127.0.0.1:7443",
    },
    Row {
        case: "the same hostname dialled at the default port of its scheme, which states \
               nothing about a front door of this emulator",
        headers: &[("host", AWS_ENDPOINT_HOST)],
        expected_authority: SERVED_AUTHORITY,
    },
    Row {
        case: "a client configured with this emulator's own endpoint",
        headers: &[("host", SERVED_AUTHORITY)],
        expected_authority: SERVED_AUTHORITY,
    },
];

/// One emulator with just this service mounted, served at [`SERVED_BASE`].
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    router.set_url_base(EndpointUrl::parse(SERVED_BASE).expect("the served base URL parses"));
    router
}

/// Call `operation` carrying `row`'s own headers, requiring success, and answer the
/// response body.
async fn ok(
    router: &MultiServiceRouter,
    row: &Row,
    operation: &str,
    body: &Value,
) -> Value {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION);
    for (name, value) in row.headers {
        request = request.header(*name, *value);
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

#[tokio::test]
async fn a_published_asset_locator_is_rooted_at_the_front_door_the_client_dialled() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = router();
        // The pool, its app client and the hosted domain a customization belongs to,
        // created through the sibling harness's own endpoint: which endpoint the setup
        // was addressed at decides nothing about the locators of the answers below.
        let user_pool_id = pool(&router, &format!("front-door-{index}")).await;
        let app_client = client(&router, &user_pool_id, &format!("front-door-{index}")).await;
        let _distribution =
            hosted_domain_distribution(&router, &user_pool_id, &format!("front-door-{index}"))
                .await;
        // Both levels are spanned across the rows: the pool-level default and an app
        // client's own branding publish their locators the same way.
        let client_level = index % 2 == 0;
        let level = if client_level {
            app_client.clone()
        } else {
            ALL_CLIENTS.to_string()
        };

        let css = format!(".front-door-{index} {{ --brand: #0{index}11{index}2; }}");
        // A PNG signature followed by bytes of this row's own, so the logo served back
        // is this row's and no other's.
        let logo: Vec<u8> = b"\x89PNG\r\n\x1a\n"
            .iter()
            .copied()
            .chain(format!("front door logo {index}").into_bytes())
            .collect();

        let written = ok(
            &router,
            row,
            "SetUICustomization",
            &set_request(
                &user_pool_id,
                client_level.then_some(app_client.as_str()),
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

        for member in LOCATOR_MEMBERS {
            let published = written[member].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: the write publishes {member}, got {written}")
            });
            assert_eq!(
                authority(case, published),
                row.expected_authority,
                "case {case:?}: the write must publish {member} at {:?}, got {published}",
                row.expected_authority
            );
            // The read of the same level publishes the very locator the write handed
            // out, so a client that stored one and revalidates it with the other is
            // pointed at one document.
            assert_eq!(
                read[member],
                json!(published),
                "case {case:?}: the read must publish the write's {member}, got {read}"
            );
            // ...and the published address really serves the stored bytes, fetched as
            // the locator stands, which is what makes it an address and not a label.
            let expected_bytes = if member == "ImageUrl" {
                logo.clone()
            } else {
                css.as_bytes().to_vec()
            };
            let (status, served) = fetch(&router, case, published).await;
            assert_eq!(
                (status, served == expected_bytes),
                (200, true),
                "case {case:?}: {member} must serve the stored asset at the address it \
                 announces, got {status} with {} bytes",
                served.len()
            );
        }
    }
}

/// The port a client dialled this emulator's front door at is the port its locators
/// carry, whichever port that is: the rule is not keyed to one value, and the socket
/// this process reports for itself is only what a request that states no front door of
/// its own is answered.
#[tokio::test]
async fn the_locator_carries_whichever_front_door_port_the_client_dialled() {
    let router = router();
    let user_pool_id = pool(&router, "front-door-ports").await;
    let _distribution = hosted_domain_distribution(&router, &user_pool_id, "front-door-ports").await;

    // One port per row, spanning the range a front door can be served on: the lowest
    // port a user-space listener takes, an ephemeral-range port, and the highest port
    // there is. The default port of the scheme is NOT one of them — AWS answers its own
    // hostnames there, so it states nothing about a front door of this emulator — and
    // is the row below.
    for port in [1024_u16, FRONT_DOOR_PORT, 49_152, u16::MAX] {
        let case = format!("the front door dialled at port {port}");
        let headers = vec![("host".to_string(), format!("{AWS_ENDPOINT_HOST}:{port}"))];
        let published = published_css_url(&router, &user_pool_id, &headers, &case).await;
        assert_eq!(
            authority(&case, &published),
            format!("127.0.0.1:{port}"),
            "case {case:?}: the locator must carry the front-door port the client dialled, \
             got {published}"
        );
    }

    // The default port of the scheme is where AWS itself answers that hostname, so a
    // client dialling it states nothing about a front door of this emulator and is
    // answered the address this process is served at.
    for dialled in [
        AWS_ENDPOINT_HOST.to_string(),
        format!("{AWS_ENDPOINT_HOST}:443"),
    ] {
        let case = format!("the hostname dialled at {dialled}");
        let headers = vec![("host".to_string(), dialled.clone())];
        let published = published_css_url(&router, &user_pool_id, &headers, &case).await;
        assert_eq!(
            authority(&case, &published),
            SERVED_AUTHORITY,
            "case {case:?}: a request that states no front door of its own is answered the \
             address this process is served at, got {published}"
        );
    }
}

/// Write the pool-level branding of `user_pool_id` through a request carrying `headers`
/// and answer the `CSSUrl` it publishes.
async fn published_css_url(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    headers: &[(String, String)],
    case: &str,
) -> String {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "AWSCognitoIdentityProviderService.SetUICustomization",
        )
        .header("authorization", AUTHORIZATION);
    for (name, value) in headers {
        request = request.header(name.as_str(), value.as_str());
    }
    let body = set_request(user_pool_id, None, Some(".ports { color: #112233; }"), None);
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
            "case {case:?}: SetUICustomization answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "case {case:?}: SetUICustomization must succeed, got {status} with {payload}"
    );
    payload["UICustomization"]["CSSUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the write publishes a CSS locator, got {payload}"))
        .to_string()
}
