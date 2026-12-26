// SPDX-License-Identifier: CC0-1.0

//! A request on the Amazon SimpleDB 2009-04-15 wire that names NO action.
//!
//! RULE: a request on this endpoint's root path that is attributed to this endpoint — by a
//! routing signal naming it, or, where nothing in the request names a service, by this API's
//! own `Version` — is a request of this API whether or not it spells an `Action`, so a
//! request that supplies none is refused in THIS API's own error document: HTTP 400
//! `MissingAction`, "No action was supplied with this request.", as `text/xml` in the
//! `<Response><Errors><Error><Code>…` envelope every answer of this wire carries.
//!
//! Why it matters: the action is what says WHICH API a request addressed in the shared query
//! wire form is for; it is not what says whether the request is of this wire at all. Reading
//! it as the latter left a conforming client's action-less call unclaimed by every surface of
//! this crate, so it was answered by the modelled `/v2/*` surface's `restJson1` renderer — a
//! document a client of this wire parses with an XML parser and cannot read at all, so the
//! error code never reaches the client's error branch.
//!
//! The rows span what the rule generalises over: how the request is attributed to this
//! endpoint (a SigV4 credential scope, the endpoint host, nothing but this API's own
//! `Version`), how the action is absent (no field at all, an empty field, a field of
//! whitespace alone, no parameters whatsoever), where the parameters travel (the form body,
//! the query string of a bodiless request) and the method that carries them (`POST`, and the
//! `GET` this API also accepts). The boundary is pinned too: a root-path request that states
//! nothing of this API is not claimed by it.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, the service's
//! request-claiming seam and the surface itself — so what is asserted is what a SimpleDB
//! client observes.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;

use crate::domain_export_lifecycle::{emulator, REGION};
use crate::simpledb_query_api::{served, text_of, texts_of};

/// The refusal this API publishes for a request that supplied no action, and the status it
/// carries (`src/service/sdb_query_api/envelope.rs`).
const MISSING_ACTION: &str = "MissingAction";
const MISSING_ACTION_SENTENCE: &str = "No action was supplied with this request.";
const CLIENT_ERROR: u16 = 400;

/// The media type every answer of this wire — document and refusal alike — is written in.
const XML_CONTENT_TYPE: &str = "text/xml";

/// How a request names this endpoint, which is what attributes an action-less request to
/// this API.
#[derive(Clone, Copy, Debug)]
enum Addressed {
    /// A SigV4 credential scope naming this endpoint's signing name, which is how this
    /// crate's own client of the API signs.
    CredentialScope,
    /// The endpoint host, which is what a client configured with the AWS endpoint sends.
    EndpointHost,
    /// Nothing at all: the emulator's own loopback address, which names no service, with no
    /// credential header. Such a request is this API's only where it states this API itself.
    Nothing,
}

/// Where a request carries its parameters: the form body of a `POST`, or the query string of
/// a request with no body, which are the two forms this API accepts.
#[derive(Clone, Copy, Debug)]
enum Carried {
    FormBody,
    QueryString,
}

/// What the emulator answered: the status, the media type it stated and the body.
#[derive(Debug)]
struct Answer {
    status: u16,
    content_type: String,
    body: String,
}

/// One row: how the request is addressed, the method and carrier it uses, and the parameters
/// it states.
struct Row<'a> {
    case: &'a str,
    method: &'a str,
    addressed: Addressed,
    carried: Carried,
    parameters: Vec<(&'a str, &'a str)>,
}

/// Send one request to the assembled router exactly as a client of this wire sends one.
async fn dispatch(router: &MultiServiceRouter, row: &Row<'_>) -> Answer {
    let mut form = ::form_urlencoded::Serializer::new(String::new());
    for (name, value) in &row.parameters {
        form.append_pair(name, value);
    }
    let encoded = form.finish();
    let (uri, body) = match row.carried {
        Carried::FormBody => ("/".to_string(), encoded),
        Carried::QueryString => (format!("/?{encoded}"), String::new()),
    };
    let host = match row.addressed {
        // The emulator's own address, which names no service.
        Addressed::Nothing => "127.0.0.1:9297".to_string(),
        _ => format!("sdb.{REGION}.amazonaws.com"),
    };
    let mut request = http::Request::builder()
        .method(row.method)
        .uri(uri)
        .header("host", host)
        .header(
            "content-type",
            "application/x-www-form-urlencoded; charset=utf-8",
        );
    if matches!(row.addressed, Addressed::CredentialScope) {
        request = request.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDSDBTEST/20260101/{REGION}/sdb/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    Answer {
        status,
        content_type,
        body,
    }
}

/// The rows: one per way a request of this API can reach this endpoint without naming an
/// action.
fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "this API's version in a form body, with no Action field at all",
            method: "POST",
            addressed: Addressed::CredentialScope,
            carried: Carried::FormBody,
            parameters: vec![("Version", API_VERSION), ("DomainName", "a-domain")],
        },
        Row {
            case: "an Action field the request carries empty",
            method: "POST",
            addressed: Addressed::CredentialScope,
            carried: Carried::FormBody,
            parameters: vec![("Action", ""), ("Version", API_VERSION)],
        },
        Row {
            case: "an Action field of whitespace alone",
            method: "POST",
            addressed: Addressed::CredentialScope,
            carried: Carried::FormBody,
            parameters: vec![("Action", "   "), ("Version", API_VERSION)],
        },
        Row {
            case: "no parameters whatsoever",
            method: "POST",
            addressed: Addressed::CredentialScope,
            carried: Carried::FormBody,
            parameters: vec![],
        },
        Row {
            case: "no action and no version, addressed by this endpoint's host",
            method: "POST",
            addressed: Addressed::EndpointHost,
            carried: Carried::FormBody,
            parameters: vec![("DomainName", "a-domain")],
        },
        Row {
            // The action is missing whatever version the request states: there is no call to
            // judge a version for.
            case: "no action, under a version no Amazon SimpleDB API declares",
            method: "POST",
            addressed: Addressed::EndpointHost,
            carried: Carried::FormBody,
            parameters: vec![("Version", "2007-11-07")],
        },
        Row {
            case: "no action, with nothing but this API's version naming this API",
            method: "POST",
            addressed: Addressed::Nothing,
            carried: Carried::FormBody,
            parameters: vec![("Version", API_VERSION)],
        },
        Row {
            case: "no action, in the query string of a bodiless POST",
            method: "POST",
            addressed: Addressed::EndpointHost,
            carried: Carried::QueryString,
            parameters: vec![("Version", API_VERSION), ("DomainName", "a-domain")],
        },
        Row {
            case: "no action, in the query string of a GET, the other form this API accepts",
            method: "GET",
            addressed: Addressed::EndpointHost,
            carried: Carried::QueryString,
            parameters: vec![("Version", API_VERSION)],
        },
    ]
}

#[tokio::test]
async fn a_request_of_this_api_that_names_no_action_is_refused_in_this_apis_own_document() {
    let router = emulator();

    for row in rows() {
        let answer = dispatch(&router, &row).await;
        let case = row.case;
        let Answer {
            status,
            content_type,
            body,
        } = &answer;
        assert!(
            content_type.starts_with(XML_CONTENT_TYPE),
            "case {case:?}: a refusal on this wire is {XML_CONTENT_TYPE}, got {answer:?}"
        );
        assert!(
            body.contains("<Response><Errors><Error>") && !body.contains("__type"),
            "case {case:?}: expected this API's own error envelope, never the modelled \
             surface's JSON document, got {answer:?}"
        );
        assert_eq!(
            (
                *status,
                text_of(body, "Code").as_deref(),
                text_of(body, "Message").as_deref()
            ),
            (
                CLIENT_ERROR,
                Some(MISSING_ACTION),
                Some(MISSING_ACTION_SENTENCE)
            ),
            "case {case:?}: expected ({CLIENT_ERROR}, {MISSING_ACTION}, \
             {MISSING_ACTION_SENTENCE}), got {answer:?}"
        );
        assert!(
            text_of(body, "RequestID").is_some_and(|id| !id.is_empty()),
            "case {case:?}: the refusal names the request it answers, got {answer:?}"
        );
    }

    // No row created anything: a refused call writes nothing, and the read that proves it is
    // served by the same emulator.
    assert!(
        texts_of(&served(&router, "ListDomains", &[]).await, "DomainName").is_empty(),
        "case after every row: a request refused for its action writes nothing"
    );

    // And the wire still serves the requests that do name an action: the refusal above is the
    // absent action's, not a claim this surface stopped serving.
    served(&router, "CreateDomain", &[("DomainName", "still-served")]).await;
    assert_eq!(
        texts_of(&served(&router, "ListDomains", &[]).await, "DomainName"),
        vec!["still-served".to_string()],
        "case an action this API publishes: it must still be served on this wire"
    );
}

/// RULE, the boundary: the `Action` still says WHICH API a request in the SHARED query wire
/// form is for, so a root-path request that names no service and states nothing of this API —
/// no action of its own and not its version — is not claimed by this API at all, and is never
/// answered in its document.
#[tokio::test]
async fn a_request_that_states_nothing_of_this_api_is_not_claimed_by_it() {
    let router = emulator();
    let row = Row {
        case: "a root-path request naming no service, no action and no version",
        method: "POST",
        addressed: Addressed::Nothing,
        carried: Carried::FormBody,
        parameters: vec![("DomainName", "a-domain")],
    };
    let answer = dispatch(&router, &row).await;
    let case = row.case;
    assert!(
        !answer.body.contains("<Response><Errors><Error>")
            && !answer.body.contains(MISSING_ACTION),
        "case {case:?}: this API states nothing about a request that states nothing of it, \
         got {answer:?}"
    );
}
