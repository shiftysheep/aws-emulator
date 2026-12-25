// SPDX-License-Identifier: CC0-1.0

//! The MEDIA TYPE a request body is framed in, over the domain's own REST data plane.
//!
//! The RULE, one level above the recorded case:
//!
//! > A cluster parses a request body only in a media type its REST layer reads. A body framed in
//! > any other media type is refused by that layer in front of every route — `406 Not Acceptable`,
//! > stating the media type that was presented — so nothing of the request is applied: no index is
//! > created, no document is written, and a later read of the id it named finds nothing. A request
//! > that carries NO body is not judged by the rule at all, whatever media type it states for the
//! > body it does not send.
//!
//! The rows span what the rule generalises over: the media types the layer reads and several it
//! does not, the parameters carried after one, the operation the request is made with (a write, a
//! read carrying a search body, a read carrying none), and the route it addresses (a document, a
//! search, an index create).
//!
//! The harness is this crate's own ([`super::domain_lifecycle`] and
//! [`super::domain_rest_data_plane`]); this suite adds a dispatch of its own only because every
//! other one frames its body as JSON and what is under test here is that framing.

use bytes::Bytes;
use serde_json::Value;

use super::data_source_registry::created_domain;
use super::domain_lifecycle::{Answer, Emulator, DEFAULT_ACCESS_KEY_ID, REGION};
use super::domain_rest_data_plane::endpoint_of;

/// The domain every row is served by.
const DOMAIN: &str = "media-type-domain";

/// The index the rows address.
const INDEX: &str = "catalog";

/// The status a body framed in a media type the REST layer does not read is refused with.
const NOT_ACCEPTABLE: u16 = 406;

/// One signed data-plane request framed in `content_type`, under the prefixed path addressing.
async fn rest_framed(
    emulator: &Emulator,
    method: &str,
    path: &str,
    content_type: Option<&str>,
    payload: &str,
) -> Answer {
    let host = endpoint_of(emulator, DOMAIN);
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("/_aws/es/{DOMAIN}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={DEFAULT_ACCESS_KEY_ID}/20260101/{REGION}/es/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        );
    if let Some(content_type) = content_type {
        request = request.header("content-type", content_type);
    }
    let request = request
        .body(Bytes::from(payload.to_string()))
        .expect("the test request is well formed");
    emulator.dispatch(request).await
}

/// One row: the request it makes and what the cluster must answer it.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The path under the domain, which names the index the row addresses.
    path: String,
    /// The media type the request states for its body, and `None` for one stating none.
    content_type: Option<&'static str>,
    /// The bytes it carries.
    payload: &'static str,
    /// The media type the refusal must name, and `None` for a body the cluster reads.
    refused: Option<&'static str>,
}

/// RULE: see the module header. Each row frames one body in one media type and asserts what the
/// cluster answered.
#[tokio::test]
async fn a_body_is_read_only_in_a_media_type_the_rest_layer_reads() {
    let emulator = Emulator::new();
    created_domain(&emulator, DOMAIN).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a document written as JSON",
            method: "PUT",
            path: format!("/{INDEX}/_doc/read-1"),
            content_type: Some("application/json"),
            payload: r#"{"title":"written"}"#,
            refused: None,
        },
        Row {
            case: "a document written as JSON with a charset parameter",
            method: "PUT",
            path: format!("/{INDEX}/_doc/read-2"),
            content_type: Some("application/json; charset=UTF-8"),
            payload: r#"{"title":"written"}"#,
            refused: None,
        },
        Row {
            case: "an index created with no media type stated at all",
            method: "PUT",
            path: format!("/{INDEX}-plain"),
            content_type: None,
            payload: "{}",
            refused: None,
        },
        Row {
            case: "a search framed as JSON",
            method: "POST",
            path: format!("/{INDEX}/_search"),
            content_type: Some("application/json"),
            payload: r#"{"query":{"match_all":{}}}"#,
            refused: None,
        },
        Row {
            case: "a read carrying no body, with a media type stated for one",
            method: "GET",
            path: format!("/{INDEX}/_doc/read-1"),
            content_type: Some("text/plain"),
            payload: "",
            refused: None,
        },
        Row {
            case: "a document written as plain text",
            method: "PUT",
            path: format!("/{INDEX}/_doc/refused-1"),
            content_type: Some("text/plain"),
            payload: r#"{"title":"never written"}"#,
            refused: Some("text/plain"),
        },
        Row {
            case: "a document written as plain text with a charset parameter",
            method: "PUT",
            path: format!("/{INDEX}/_doc/refused-2"),
            content_type: Some("text/plain; charset=UTF-8"),
            payload: r#"{"title":"never written"}"#,
            refused: Some("text/plain; charset=UTF-8"),
        },
        Row {
            case: "a document written as form encoding",
            method: "PUT",
            path: format!("/{INDEX}/_doc/refused-3"),
            content_type: Some("application/x-www-form-urlencoded"),
            payload: r#"{"title":"never written"}"#,
            refused: Some("application/x-www-form-urlencoded"),
        },
        Row {
            case: "a search framed as an octet stream",
            method: "POST",
            path: format!("/{INDEX}/_search"),
            content_type: Some("application/octet-stream"),
            payload: r#"{"query":{"match_all":{}}}"#,
            refused: Some("application/octet-stream"),
        },
        Row {
            case: "an index created with an XML body",
            method: "PUT",
            path: format!("/{INDEX}-xml"),
            content_type: Some("text/xml"),
            payload: "{}",
            refused: Some("text/xml"),
        },
    ];

    for row in &rows {
        let Row {
            case,
            method,
            path,
            content_type,
            payload,
            refused,
        } = row;
        let answer = rest_framed(&emulator, method, path, *content_type, payload).await;
        match refused {
            None => assert!(
                (200..300).contains(&answer.status),
                "case {case:?}: expected the cluster to read the body, got {} with {}",
                answer.status,
                answer.body
            ),
            Some(media_type) => {
                assert_eq!(
                    answer.status, NOT_ACCEPTABLE,
                    "case {case:?}: expected {NOT_ACCEPTABLE}, got {} with {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.body["error"].as_str(),
                    Some(format!("Content-Type header [{media_type}] is not supported").as_str()),
                    "case {case:?}: expected the refusal to name the media type, got {}",
                    answer.body
                );
                assert_eq!(
                    answer.body["status"].as_u64(),
                    Some(u64::from(NOT_ACCEPTABLE)),
                    "case {case:?}: the refusal states its status, got {}",
                    answer.body
                );
            }
        }
    }

    // NOTHING a refused request asked for was applied: neither the documents it named nor the
    // indexes it would have created exist, read back through the cluster's own routes.
    for id in ["refused-1", "refused-2", "refused-3"] {
        let read = rest_framed(
            &emulator,
            "GET",
            &format!("/{INDEX}/_doc/{id}"),
            Some("application/json"),
            "",
        )
        .await;
        assert_eq!(
            read.body["found"].as_bool(),
            Some(false),
            "case {id:?}: a refused write leaves no document, got {} with {}",
            read.status,
            read.body
        );
    }
    let missing: Value = rest_framed(
        &emulator,
        "GET",
        &format!("/{INDEX}-xml"),
        Some("application/json"),
        "",
    )
    .await
    .body;
    assert_eq!(
        missing["error"]["type"].as_str(),
        Some("index_not_found_exception"),
        "a refused create leaves no index, got {missing}"
    );

    // ... while the documents the rows the cluster READ wrote are the ones it holds.
    let read = rest_framed(
        &emulator,
        "GET",
        &format!("/{INDEX}/_doc/read-1"),
        Some("application/json"),
        "",
    )
    .await;
    assert_eq!(
        read.body["_source"]["title"].as_str(),
        Some("written"),
        "a body the cluster read is the document it holds, got {} with {}",
        read.status,
        read.body
    );
}
