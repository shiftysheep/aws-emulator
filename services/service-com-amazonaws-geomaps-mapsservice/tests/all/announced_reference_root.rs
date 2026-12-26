// SPDX-License-Identifier: CC0-1.0

//! The ONE rule behind every self-referential address a style document hands
//! back: a reference a client is expected to dial next names the endpoint THIS
//! REQUEST REACHED this emulator at.
//!
//! The client that dials those references is the renderer that fetched the
//! document: it holds the style and then fetches this style's sprites, glyphs
//! and tiles from the references in it, resolving nothing but the endpoint it
//! is already talking to. So the address announced is the one that caller
//! reached — what a forwarding front end states the client dialled it at, then
//! the address the request itself states — and a document rooted at an address
//! of some OTHER socket of this machine is dead for every client that did not
//! happen to dial that one.
//!
//! Two addresses a request can state are NOT addresses of this deployment, and
//! neither reaches a document: a host naming a SERVICE is an endpoint of AWS's
//! own, so a caller that resolved one onto this deployment is answered the
//! front door it dialled — the PORT it named under the address this process is
//! served at, and the served address itself where it named AWS's own port,
//! which says nothing about this process.
//!
//! The cases below vary every authority signal a request can carry, across
//! every published style, and assert the root announced for each one.

use std::collections::BTreeSet;

use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind};

use crate::map_assets::{
    assert_ok, authorization_for, style_references, Emulator, HOST, SERVED_AT, SIGNING_REGION,
};

/// One caller's addressing of this emulator: a case name, the request URI, the
/// `Host` it sent, the `x-forwarded-*` fields a front end put on it, and the
/// `scheme://authority` every reference of the answer must be rooted at.
type Addressing = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static str,
);

/// The host of the endpoint this process is served at, carrying the port a
/// caller dialled one of AWS's own endpoint hosts at: the front door such a
/// caller reached, spelled with an address this emulator answers on.
const SERVED_AT_DIALLED_PORT: &str = "https://127.0.0.1:40065";

/// Every way a caller can state where it reached this emulator: AWS's own
/// endpoint hosts (which resolve nothing here, at their own port and at a port
/// of this emulator's front door), another service's hostname, loopback
/// addresses with ports of the caller's own choosing (two different ones), an
/// IPv6 literal, and a front end stating a host, a port and a plaintext scheme.
const ADDRESSINGS: [Addressing; 8] = [
    (
        "an AWS endpoint host",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        HOST,
        &[],
        SERVED_AT,
    ),
    (
        "an absolute-form URI naming an AWS endpoint host",
        "https://geo-maps.us-east-1.amazonaws.com/v2/styles/{style}/descriptor?color-scheme={scheme}",
        HOST,
        &[],
        SERVED_AT,
    ),
    (
        "an AWS endpoint host dialled at a port of this emulator's front door",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "geo-maps.us-east-1.amazonaws.com:40065",
        &[],
        SERVED_AT_DIALLED_PORT,
    ),
    (
        "a hostname naming another service",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "places.geo.us-east-1.amazonaws.com",
        &[],
        SERVED_AT,
    ),
    (
        "a loopback address and the port the caller dialled",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "127.0.0.1:44807",
        &[],
        "https://127.0.0.1:44807",
    ),
    (
        "a loopback address and a different port in the same run",
        "https://127.0.0.1:45709/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "127.0.0.1:45709",
        &[],
        "https://127.0.0.1:45709",
    ),
    (
        "an IPv6 loopback literal",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "[::1]:8443",
        &[],
        "https://[::1]:8443",
    ),
    (
        "a front end stating a host, a port and a plaintext scheme",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        HOST,
        &[
            ("x-forwarded-host", "192.168.1.9"),
            ("x-forwarded-port", "8443"),
            ("x-forwarded-proto", "http"),
        ],
        "http://192.168.1.9:8443",
    ),
];

/// Every reference in the descriptor — each source's tile template, the sprite
/// stem and the glyph template — is rooted at the address this request reached
/// this emulator at, for every published style and every way a caller can state
/// that address.
#[tokio::test]
async fn every_announced_reference_names_the_endpoint_this_request_reached() {
    let emulator = Emulator::new();
    let mut announced: BTreeSet<String> = BTreeSet::new();

    for (addressing, uri_template, host, forwarded, root) in ADDRESSINGS {
        for style in MapStyleKind::ALL {
            for scheme in ColorSchemeKind::ALL {
                let uri = uri_template
                    .replace("{style}", style.as_wire())
                    .replace("{scheme}", scheme.as_wire());
                let case = format!(
                    "{addressing} ({host}) asking for {}/{}",
                    style.as_wire(),
                    scheme.as_wire()
                );
                let mut builder = http::Request::builder()
                    .method(http::Method::GET)
                    .uri(&uri)
                    .header(http::header::HOST, host)
                    .header(
                        http::header::AUTHORIZATION,
                        authorization_for(SIGNING_REGION),
                    );
                for (field, value) in forwarded {
                    builder = builder.header(*field, *value);
                }
                let response = emulator
                    .router
                    .dispatch(
                        builder
                            .body(bytes::Bytes::new())
                            .expect("a well-formed test request"),
                    )
                    .await;
                assert_ok(&case, &response);
                let document: serde_json::Value =
                    serde_json::from_slice(response.body().as_ref()).unwrap_or_else(|error| {
                        panic!("case {case:?}: a descriptor must be JSON, got {error}")
                    });

                let references = style_references(&document);
                assert!(
                    references.len() >= 3,
                    "case {case:?}: expected the tile, sprite and glyph references, got {references:?}"
                );
                for reference in &references {
                    let announced_root = root_of(&case, reference);
                    assert_eq!(
                        announced_root, root,
                        "case {case:?}: expected every reference rooted at {root}, got {reference}"
                    );
                    // No reference may name a zone AWS serves: a client that
                    // resolved one would leave the emulated environment.
                    assert!(
                        !reference.contains("amazonaws.com"),
                        "case {case:?}: no reference may name a zone AWS serves, got {reference}"
                    );
                    announced.insert(announced_root);
                }
            }
        }
    }

    // Every root announced is one of the rows' own: nothing was composed out of
    // a host naming a service, and no row read back another row's address.
    let expected: BTreeSet<String> = ADDRESSINGS
        .iter()
        .map(|(_, _, _, _, root)| (*root).to_string())
        .collect();
    assert_eq!(
        announced, expected,
        "every announced root must be the one its caller reached, got {announced:?}"
    );
}

/// The `scheme://authority` a reference is rooted at, which is the part of it
/// that decides where a client dials.
fn root_of(case: &str, reference: &str) -> String {
    let uri: http::Uri = reference
        .parse()
        .unwrap_or_else(|error| panic!("case {case:?}: {reference} must be a URL, got {error}"));
    let scheme = uri.scheme_str().unwrap_or_default();
    let authority = uri
        .authority()
        .map(http::uri::Authority::as_str)
        .unwrap_or_default();
    format!("{scheme}://{authority}")
}
