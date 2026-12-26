// SPDX-License-Identifier: CC0-1.0

//! The BYTES the `MISSING_AUTHENTICATION_TOKEN` default body carries on a REST CUSTOM DOMAIN
//! NAME, over the PATHS a record's base path mappings do and do not claim.
//!
//! THE RULE UNDER TEST, one level above any one request:
//!
//! > The default body of the gateway response type a request the endpoint can place no
//! > credential or no route for is answered through is the document that type's own template
//! > renders followed by a single line feed, and the `Content-Length` the answer announces
//! > counts that byte. The terminator belongs to THAT RESPONSE TYPE's own default body, so it
//! > does not depend on the path asked for, on which of the record's mappings answered it, on
//! > the address the client stated, or on which host the request arrived on — the api's own
//! > `execute-api` endpoint and a custom domain name of the account answer the same bytes for
//! > the same refusal — while every other response type's default body is its document alone
//! > and an answer a METHOD served is the integration's own.
//!
//! Why it matters: a client that compares the refusal body byte for byte, hashes it, or reads
//! `Content-Length` (or the stage's own `$context.responseLength`) off it reads one byte fewer
//! than the service sends for every byte dropped from the end of that body — and a renderer that
//! terminated one host's answer and not the other's would make the host a client happened to use
//! decide whether its fixture matched.
//!
//! The sibling suites span the refusal CLASSES of one stage
//! ([`crate::served_refusal_body_terminator_by_class`]), what an api DECLARES for the refused
//! type ([`crate::default_gateway_response_body_terminator`],
//! [`crate::default_body_terminator_beside_other_customizations`]) and the classes one custom
//! domain name answers ([`crate::custom_domain_refusal_body_terminator`]). The rows here span the
//! dimension none of them does: WHICH PATH under a custom domain name earned that one class — a
//! single segment under the mapping that claims every path no base path does, a path under a
//! BASE PATH no mapping of the record claims (the request of the recorded instance), and a
//! deeper path carrying a query string under a named base path — crossed with the address the
//! client stated, and weighed against the same refusal on the api's own endpoint byte for byte.
//!
//! Recorded behaviour of the `execute-api` data plane, which no Smithy model covers: the model
//! carries the gateway-response SURFACE only (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#GatewayResponseType")` lists `MISSING_AUTHENTICATION_TOKEN`
//! and `ACCESS_DENIED` among its values, and `PutGatewayResponse$statusCode` is constrained
//! `^[1-5]\d\d$`) and nothing of any body.
//!
//! Nothing is staged in a store: the api, its method, its integration, its deployment, the
//! custom domain name and both mappings are created through this service's own API, and the rows
//! read the answers off the address the record published in this process and off the api's own
//! invoke endpoint.

use crate::custom_domain_arrival::{
    body_of, deployed_api, exchange, fronted_by, plain_get, RESOURCE, STAGE, STAGE_BODY,
};
use crate::custom_domain_refusal_body_terminator::header_value;
use crate::execute_api_data_plane::{invoke, Invoked};
use crate::rest_api_lifecycle::Gateway;

/// The custom domain name the api is fronted by.
const DOMAIN_NAME: &str = "line-feed.frontdoor.example.com";

/// The base paths the record maps to the deployed stage: the spelling that answers every path no
/// base path claims ("specify '(none)' if you do not want callers to specify any base path name
/// after the domain name", `BasePathMapping$basePath`) and a named one.
const UNCLAIMED_BASE_PATH: &str = "(none)";
const NAMED_BASE_PATH: &str = "v2";

/// The exception class the endpoint reports the refused class under.
const REFUSED_CLASS: &str = "MissingAuthenticationTokenException";

/// The document that response type's own default template renders, and the WHOLE default body
/// it is served as: that document and the single line feed that terminates it.
const MISSING_TOKEN_DOCUMENT: &str = "{\"message\":\"Missing Authentication Token\"}";
const MISSING_TOKEN_BODY: &str = "{\"message\":\"Missing Authentication Token\"}\n";

/// The status every refusal of this suite is answered under.
const REFUSED_STATUS: u16 = 403;

/// The header a client classifies an answer of this endpoint by.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// Which address a row states on the connection it opens to the published address.
#[derive(Debug, Clone, Copy)]
enum Stated {
    /// The record's own domain name.
    TheDomainName,
    /// The `host:port` the record published for a caller's DNS record to target.
    ThePublishedAddress,
}

/// One request a row sends, and the whole answer the rule owes it.
struct Row {
    case: &'static str,
    stated: Stated,
    /// The path asked for under the host.
    path: &'static str,
    /// The body VERBATIM, line feed included where the class's own default body carries one.
    body: &'static str,
    /// The exception class the answer names, or `None` for an answer a method served.
    class: Option<&'static str>,
    status: u16,
}

const ROWS: &[Row] = &[
    Row {
        case: "a path the mapped stage holds no method for, under the (none) mapping",
        stated: Stated::TheDomainName,
        path: "/nowhere",
        body: MISSING_TOKEN_BODY,
        class: Some(REFUSED_CLASS),
        status: REFUSED_STATUS,
    },
    Row {
        case: "a path under a base path no mapping of the record claims",
        stated: Stated::TheDomainName,
        path: "/v3/pets",
        body: MISSING_TOKEN_BODY,
        class: Some(REFUSED_CLASS),
        status: REFUSED_STATUS,
    },
    Row {
        case: "a deeper unmatched path carrying a query string, under the named base path",
        stated: Stated::TheDomainName,
        path: "/v2/nowhere/deeper?page=2",
        body: MISSING_TOKEN_BODY,
        class: Some(REFUSED_CLASS),
        status: REFUSED_STATUS,
    },
    Row {
        case: "that same class addressed by the address the record published",
        stated: Stated::ThePublishedAddress,
        path: "/nowhere",
        body: MISSING_TOKEN_BODY,
        class: Some(REFUSED_CLASS),
        status: REFUSED_STATUS,
    },
    Row {
        case: "the method the mapped stage does serve, under the (none) mapping",
        stated: Stated::TheDomainName,
        path: "/pets",
        body: STAGE_BODY,
        class: None,
        status: 200,
    },
];

/// RULE: the `MISSING_AUTHENTICATION_TOKEN` default body is the rendered document and one line
/// feed, under the length the answer announces and beside its own exception class, whichever
/// path under a custom domain name earned it and whichever address the client stated — and they
/// are the bytes the api's own `execute-api` endpoint answers the same refusal with, while the
/// method the stage serves answers the integration's own document.
#[tokio::test]
async fn the_default_missing_token_body_carries_one_line_feed_on_every_path() {
    // The line feed is ONE byte past the document, which is what the rows below read off the
    // wire and what the announced length has to count.
    assert_eq!(
        MISSING_TOKEN_BODY.len(),
        MISSING_TOKEN_DOCUMENT.len() + 1,
        "the default body is the document and one line feed, got {MISSING_TOKEN_BODY:?}"
    );

    let gateway = Gateway::new();
    let api = deployed_api(&gateway, "missing-token-line-feed", false).await;
    let published = fronted_by(
        &gateway,
        DOMAIN_NAME,
        &api,
        &[UNCLAIMED_BASE_PATH, NAMED_BASE_PATH],
    )
    .await;

    for row in ROWS {
        let host = match row.stated {
            Stated::TheDomainName => DOMAIN_NAME.to_string(),
            Stated::ThePublishedAddress => published.clone(),
        };
        let answer = exchange(row.case, &published, &plain_get(&host, row.path)).await;
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {}", row.status)),
            "case {:?}: expected HTTP {}, got {answer:?}",
            row.case,
            row.status
        );
        assert_eq!(
            body_of(&answer),
            row.body,
            "case {:?}: expected the body {:?} byte for byte, got {:?}",
            row.case,
            row.body,
            body_of(&answer)
        );
        assert_eq!(
            header_value(&answer, "content-length"),
            Some(row.body.len().to_string().as_str()),
            "case {:?}: expected the announced length {}, got {:?}",
            row.case,
            row.body.len(),
            header_value(&answer, "content-length")
        );
        assert_eq!(
            header_value(&answer, ERROR_TYPE_HEADER),
            row.class,
            "case {:?}: expected the class {:?}, got {:?}",
            row.case,
            row.class,
            header_value(&answer, ERROR_TYPE_HEADER)
        );
    }

    // The SAME api on its own `execute-api` endpoint: one renderer answers both hosts, so the
    // bytes and the announced length are the ones every row above read.
    let on_the_api = invoke(&gateway, &api, "GET", &format!("/{STAGE}/nowhere"), &[]).await;
    assert_answered(
        "the same unplaceable route on the api's own execute-api endpoint",
        &on_the_api,
        REFUSED_STATUS,
        MISSING_TOKEN_BODY,
        Some(REFUSED_CLASS),
    );
    // And the control on that host: the method the deployment serves answers the integration's
    // own document, so the line feed above is the DEFAULT BODY's and not a byte the endpoint
    // appends to whatever it sends.
    let served = invoke(&gateway, &api, "GET", &format!("/{STAGE}/{RESOURCE}"), &[]).await;
    assert_answered(
        "the method the deployment serves",
        &served,
        200,
        STAGE_BODY,
        None,
    );
}

/// Assert one answer of the api's own invoke endpoint: its status, the body byte for byte, the
/// length it announces — that body's own byte count, which a renderer dropping or adding a byte
/// would misstate — and the exception class it names.
fn assert_answered(case: &str, answered: &Invoked, status: u16, body: &str, class: Option<&str>) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.body, body,
        "case {case:?}: expected the body {body:?} byte for byte, got {:?}",
        answered.body
    );
    assert_eq!(
        answered.header("content-length"),
        Some(body.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        body.len(),
        answered.header("content-length")
    );
    assert_eq!(
        answered.header(ERROR_TYPE_HEADER),
        class,
        "case {case:?}: expected the class {class:?}, got {:?}",
        answered.header(ERROR_TYPE_HEADER)
    );
}
