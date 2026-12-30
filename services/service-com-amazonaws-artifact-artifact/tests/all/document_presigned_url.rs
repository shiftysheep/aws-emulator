// SPDX-License-Identifier: CC0-1.0

//! The SIGNATURE on every document URL this service announces, and what the document
//! planes serve it to.
//!
//! Two rules are pinned here, each over a SET of announced URLs rather than any one of
//! them:
//!
//! 1. **every `documentPresignedUrl` this service answers with is a SigV4 QUERY-PRESIGNED
//!    address**: it carries the six query-string-authentication fields — `X-Amz-Algorithm`,
//!    `X-Amz-Credential`, `X-Amz-Date`, `X-Amz-Expires`, `X-Amz-SignedHeaders` and
//!    `X-Amz-Signature`, exactly one pair each — with the algorithm, the credential scope,
//!    the signed-header list and the ONE window this service issues every document address
//!    under (`ISSUED_WINDOW_SECONDS`), which is a signed field and so the same integer on
//!    every call whatever the document is;
//! 2. **the plane behind it serves exactly what it signed**: the address as announced serves
//!    the stored document, while an address stating PART of a query-string authorization is
//!    refused `400 AuthorizationQueryParametersError` with the fixed sentence that class
//!    carries, one stating none of it is denied, one whose stated window has closed is an
//!    expired request, and one whose fields, path or endpoint host were rewritten — the
//!    window above all, which is a SIGNED field and therefore not a client's to extend — is
//!    refused `403 SignatureDoesNotMatch`.
//!
//! The rows span both document planes and every kind of document each publishes: the term
//! document `GetTermForReport` announces, the report document `GetReport` announces (at the
//! report's first and newest published versions) and the document
//! `ExportComplianceInquiry` announces — so a rule that held for only one plane, or for only
//! one receipt parameter, fails here. Every case goes through the router, which is the path
//! a client that follows such a URL takes.

use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::json;
use service_com_amazonaws_artifact_artifact::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{a_gated_report, call, emulator, get, xml_element, ENDPOINT};

/// The algorithm a SigV4 query-string authorization names in `X-Amz-Algorithm` (AWS General
/// Reference, *Authenticating Requests: Using Query Parameters (AWS Signature Version 4)*).
const SIGV4_ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// The six query fields version 4 of query-string authentication states an authorization
/// in, in the order that reference documents them. Written out here rather than imported, so
/// a changed set fails this suite instead of redefining what it asserts.
const QUERY_AUTH_FIELDS: [&str; 6] = [
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// The headers such an address signs: the endpoint it is followed through, which is what
/// binds the address to that endpoint.
const SIGNED_HEADERS: &str = "host";

/// The terminator every SigV4 credential scope ends with.
const SCOPE_TERMINATOR: &str = "aws4_request";

/// The signing name the scope of a presigned object address names: the OBJECT STORE's, because
/// a presigned address states the service the request it authorises is signed for and these
/// documents are "Presigned S3 url[s]"
/// (`smithy_query(query="operation",operation="GetReport")`).
const SIGNING_NAME: &str = "s3";

/// The longest window a query-string authorization may state: "the maximum value is 604800
/// seconds (seven days)" (the same reference, `X-Amz-Expires`).
const MAX_WINDOW_SECONDS: u64 = 604_800;

/// The wire code an address stating part of a query-string authorization is refused with,
/// and the entirely fixed sentence that class carries.
const QUERY_PARAMETERS_ERROR: &str = "AuthorizationQueryParametersError";
const QUERY_PARAMETERS_MESSAGE: &str = "Query-string authentication version 4 requires the \
     X-Amz-Algorithm, X-Amz-Credential, X-Amz-Signature, X-Amz-Date, X-Amz-SignedHeaders, and \
     X-Amz-Expires parameters.";

/// The wire code and fixed sentence an address whose signature was not computed over what
/// was presented is refused with.
const SIGNATURE_MISMATCH: &str = "SignatureDoesNotMatch";
const SIGNATURE_MISMATCH_MESSAGE: &str = "The request signature we calculated does not match \
     the signature you provided. Check your key and signing method.";

/// The wire code an anonymous fetch and an expired address are refused with, and the fixed
/// sentence each carries.
const ACCESS_DENIED: &str = "AccessDenied";
const UNSIGNED_MESSAGE: &str = "Access Denied";
const EXPIRED_MESSAGE: &str = "Request has expired";

/// One announced document URL, as the caller it was handed to holds it.
struct Announced {
    /// The case every assertion of a row names.
    case: String,
    /// The URL the control plane announced.
    url: String,
    /// The media type the plane serves this document under.
    content_type: &'static str,
    /// The bytes the served document begins with, for a document whose format declares
    /// them: a report document is a PDF, which begins with its magic bytes.
    begins_with: Option<&'static [u8]>,
}

/// What a fetch of a document address answered.
struct Fetched {
    status: u16,
    content_type: String,
    /// The `x-amzn-errortype` a refusal carries.
    error_type: String,
    bytes: Bytes,
}

impl Fetched {
    /// The `<Code>` or `<Message>` of the object store's `<Error>` document, or `None` for
    /// an answer that is not one.
    fn element(&self, name: &str) -> Option<String> {
        xml_element(&self.text(), name)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).to_string()
    }
}

/// Follow a document address exactly as a client follows a presigned URL: a `GET` of the
/// target it names, addressed to the endpoint it names, and with NO credential of any kind.
async fn fetch(router: &MultiServiceRouter, target: &str) -> Fetched {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(target)
        .header("host", ENDPOINT)
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let content_type = header("content-type");
    let error_type = header("x-amzn-errortype");
    Fetched {
        status,
        content_type,
        error_type,
        bytes: response.into_body(),
    }
}

/// The request target of an announced URL — its path and query — asserting the URL names
/// the endpoint the caller reached the emulator on.
fn target_of(case: &str, url: &str) -> String {
    let rest = url.strip_prefix(&format!("https://{ENDPOINT}")).unwrap_or_else(|| {
        panic!("case {case:?}: an announced URL names the caller's endpoint, got {url:?}")
    });
    assert!(
        rest.contains('?'),
        "case {case:?}: a presigned address carries a query string, got {url:?}"
    );
    rest.to_string()
}

/// The query pairs of an announced URL, exactly as it writes them.
fn pairs_of(case: &str, url: &str) -> Vec<(String, String)> {
    let (_target, query) = target_of(case, url)
        .split_once('?')
        .map(|(path, query)| (path.to_string(), query.to_string()))
        .expect("the target carries a query string");
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (name.to_string(), value.to_string())
        })
        .collect()
}

/// How many pairs of `url`'s query name `field`.
fn pairs_naming(case: &str, url: &str, field: &str) -> usize {
    pairs_of(case, url)
        .iter()
        .filter(|(name, _value)| name == field)
        .count()
}

/// The value `field` carries in `url`'s query, exactly as written.
fn field_of(case: &str, url: &str, field: &str) -> String {
    pairs_of(case, url)
        .into_iter()
        .find_map(|(name, value)| (name == field).then_some(value))
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} carries no {field}"))
}

/// `url`'s target with every pair naming `field` dropped and every other pair left
/// byte-identical — which is what a client that strips one field of a presigned URL
/// presents.
fn target_without(case: &str, url: &str, field: &str) -> String {
    rebuilt(case, url, |name| name != field, |_name, value| value)
}

/// `url`'s target with `field` set to `value`, every other pair left byte-identical.
fn target_with(case: &str, url: &str, field: &str, value: &str) -> String {
    rebuilt(
        case,
        url,
        |_name| true,
        |name, carried| {
            if name == field {
                value.to_string()
            } else {
                carried
            }
        },
    )
}

/// `url`'s target rebuilt: the pairs `keep` admits, each value through `rewrite`.
fn rebuilt(
    case: &str,
    url: &str,
    keep: impl Fn(&str) -> bool,
    rewrite: impl Fn(&str, String) -> String,
) -> String {
    let target = target_of(case, url);
    let (path, _query) = target
        .split_once('?')
        .expect("a presigned address carries a query string");
    let query: Vec<String> = pairs_of(case, url)
        .into_iter()
        .filter(|(name, _value)| keep(name))
        .map(|(name, value)| {
            let value = rewrite(&name, value);
            format!("{name}={value}")
        })
        .collect();
    if query.is_empty() {
        return path.to_string();
    }
    format!("{path}?{}", query.join("&"))
}

/// Every announced document URL this suite drives both planes over: the term and report
/// documents of a published report, at its first and its newest published version, and the
/// document exported from an inquiry this suite creates.
async fn announced(router: &MultiServiceRouter) -> Vec<Announced> {
    let mut rows = Vec::new();

    let report = a_gated_report();
    let mut versions = vec![report.versions.first().copied().unwrap_or(1), report.latest()];
    versions.dedup();
    for version in versions {
        let term = get(
            router,
            &format!(
                "/v1/report/getTermForReport?reportId={}&reportVersion={version}",
                report.id
            ),
        )
        .await;
        assert_eq!(
            term.status, 200,
            "GetTermForReport on {} v{version} must be served, got {} with {:?}",
            report.id, term.status, term.body
        );
        let token = term.body["termToken"]
            .as_str()
            .unwrap_or_else(|| panic!("GetTermForReport carries a termToken: {:?}", term.body))
            .to_string();
        rows.push(Announced {
            case: format!("the term document of {} v{version}", report.id),
            url: term.body["documentPresignedUrl"]
                .as_str()
                .unwrap_or_else(|| panic!("GetTermForReport announces a URL: {:?}", term.body))
                .to_string(),
            // A `.txt` term document is `text/plain`, by the extension mapping in
            // `src/state.rs` (`content_type_of`).
            content_type: "text/plain",
            begins_with: None,
        });

        let download = get(
            router,
            &format!(
                "/v1/report/get?reportId={}&reportVersion={version}&termToken={token}",
                report.id
            ),
        )
        .await;
        assert_eq!(
            download.status, 200,
            "GetReport on {} v{version} must be served under its term grant, got {} with {:?}",
            report.id, download.status, download.body
        );
        rows.push(Announced {
            case: format!("the report document of {} v{version}", report.id),
            url: download.body["documentPresignedUrl"]
                .as_str()
                .unwrap_or_else(|| panic!("GetReport announces a URL: {:?}", download.body))
                .to_string(),
            content_type: "application/pdf",
            begins_with: Some(b"%PDF-"),
        });
    }

    let created = call(
        router,
        "POST",
        "/v1/compliance-inquiry/create",
        Bytes::from(
            json!({
                "name": "Document presigned URL",
                "inquiryContent": { "query": "Where is customer data stored?" }
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the create must be accepted, got {} with {:?}",
        created.status, created.body
    );
    let inquiry_id = created.body["complianceInquirySummary"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the create carries an inquiry id: {:?}", created.body))
        .to_string();
    // An export is served from an inquiry whose processing is over, so this waits for that
    // condition before asking for one.
    crate::harness::settled_inquiry_status(router, "the exported document", &inquiry_id).await;
    let exported = call(
        router,
        "POST",
        "/v1/compliance-inquiry/export",
        Bytes::from(json!({ "complianceInquiryId": inquiry_id }).to_string()),
    )
    .await;
    assert_eq!(
        exported.status, 200,
        "the export must be served, got {} with {:?}",
        exported.status, exported.body
    );
    rows.push(Announced {
        case: format!("the exported document of {inquiry_id}"),
        url: exported.body["documentPresignedUrl"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "ExportComplianceInquiry announces a URL: {:?}",
                    exported.body
                )
            })
            .to_string(),
        // `crate::state`'s `INQUIRY_EXPORT_CONTENT_TYPE`.
        content_type: "application/json",
        begins_with: None,
    });

    rows
}

#[tokio::test]
async fn every_announced_document_url_is_a_query_presigned_address_that_serves_its_document() {
    let router = emulator();
    let rows = announced(&router).await;
    assert!(
        rows.len() >= 3,
        "the rows must span both document planes, got {} of them",
        rows.len()
    );

    for row in &rows {
        let case = &row.case;
        let url = &row.url;

        // 1. The address states a whole query-string authorization: each of the six fields
        //    exactly once, and nothing of it empty.
        for field in QUERY_AUTH_FIELDS {
            let found = pairs_naming(case, url, field);
            assert_eq!(
                found, 1,
                "case {case:?}: a presigned address carries exactly one {field} pair, got \
                 {found} in {url:?}"
            );
            assert!(
                !field_of(case, url, field).is_empty(),
                "case {case:?}: {field} must carry a value, got {url:?}"
            );
        }

        // The algorithm, the signed-header list and the scope are what the signature was
        // computed under, so each says what it was computed under.
        assert_eq!(
            field_of(case, url, "X-Amz-Algorithm"),
            SIGV4_ALGORITHM,
            "case {case:?}: expected the SigV4 algorithm, got {url:?}"
        );
        assert_eq!(
            field_of(case, url, "X-Amz-SignedHeaders"),
            SIGNED_HEADERS,
            "case {case:?}: an address followed by a plain client signs its host, got {url:?}"
        );
        // The scope is `<key>/<date>/<region>/<service>/aws4_request`, with its separators
        // percent-encoded as a query value.
        let scope = field_of(case, url, "X-Amz-Credential").replace("%2F", "/");
        let fields: Vec<&str> = scope.split('/').collect();
        assert_eq!(
            fields.len(),
            5,
            "case {case:?}: a credential scope carries five fields, got {scope:?}"
        );
        assert_eq!(
            fields.last().copied(),
            Some(SCOPE_TERMINATOR),
            "case {case:?}: a credential scope ends with its terminator, got {scope:?}"
        );
        assert_eq!(
            fields.get(3).copied(),
            Some(SIGNING_NAME),
            "case {case:?}: the scope must name the service that serves the object, got \
             {scope:?}"
        );
        assert!(
            fields.first().is_some_and(|key| !key.is_empty()),
            "case {case:?}: the scope names the key the address was signed with, got {scope:?}"
        );

        // The window is a positive number of seconds inside the bound such an address may
        // state.
        let window = field_of(case, url, "X-Amz-Expires");
        let seconds: u64 = window
            .parse()
            .unwrap_or_else(|_| panic!("case {case:?}: X-Amz-Expires is a number, got {window:?}"));
        assert!(
            (1..=MAX_WINDOW_SECONDS).contains(&seconds),
            "case {case:?}: expected a window in 1..={MAX_WINDOW_SECONDS} seconds, got {seconds}"
        );

        // 2. And the address as announced serves the stored document.
        let served = fetch(&router, &target_of(case, url)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the announced address must serve its document, got {} with {:?}",
            served.status,
            served.text()
        );
        assert_eq!(
            served.content_type, row.content_type,
            "case {case:?}: expected content type {:?}, got {:?}",
            row.content_type, served.content_type
        );
        assert!(
            !served.bytes.is_empty(),
            "case {case:?}: the served document must carry content"
        );
        if let Some(prefix) = row.begins_with {
            assert!(
                served.bytes.starts_with(prefix),
                "case {case:?}: expected a document beginning {:?}, got {:?}",
                String::from_utf8_lossy(prefix),
                String::from_utf8_lossy(&served.bytes[..served.bytes.len().min(16)])
            );
        }
    }
}

#[tokio::test]
async fn an_address_stating_part_of_a_query_authorization_is_refused() {
    let router = emulator();
    let rows = announced(&router).await;

    for row in &rows {
        let url = &row.url;
        // The rows differ along WHICH of the six an address leaves out, and along the two
        // ways it can state nothing for one: dropped, and present with no value.
        let mut cases: Vec<(String, String)> = Vec::new();
        for field in QUERY_AUTH_FIELDS {
            cases.push((
                format!("{} without its {field}", row.case),
                target_without(&row.case, url, field),
            ));
            cases.push((
                format!("{} with an empty {field}", row.case),
                target_with(&row.case, url, field, ""),
            ));
        }
        for (case, target) in cases {
            let answer = fetch(&router, &target).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: an incomplete query-string authorization must be refused 400, \
                 got {} with {:?}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_type, QUERY_PARAMETERS_ERROR,
                "case {case:?}: expected the {QUERY_PARAMETERS_ERROR:?} error type, got {:?}",
                answer.error_type
            );
            assert_eq!(
                answer.element("Code").as_deref(),
                Some(QUERY_PARAMETERS_ERROR),
                "case {case:?}: expected the {QUERY_PARAMETERS_ERROR:?} code, got {:?}",
                answer.text()
            );
            assert_eq!(
                answer.element("Message").as_deref(),
                Some(QUERY_PARAMETERS_MESSAGE),
                "case {case:?}: expected the query-authentication sentence, got {:?}",
                answer.text()
            );
            if let Some(prefix) = row.begins_with {
                assert!(
                    !answer.bytes.starts_with(prefix),
                    "case {case:?}: a refused fetch must serve no document"
                );
            }
        }

        // An address stating NONE of the six presents no credential at all, which is an
        // anonymous fetch of a document only a presigned address reaches.
        let anonymous = rebuilt(
            &row.case,
            url,
            |name| !QUERY_AUTH_FIELDS.contains(&name),
            |_name, value| value,
        );
        let answer = fetch(&router, &anonymous).await;
        let case = format!("{} with no authorization at all", row.case);
        assert_eq!(
            answer.status, 403,
            "case {case:?}: an anonymous fetch must be denied, got {} with {:?}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.element("Code").as_deref(),
            Some(ACCESS_DENIED),
            "case {case:?}: expected the {ACCESS_DENIED:?} code, got {:?}",
            answer.text()
        );
        assert_eq!(
            answer.element("Message").as_deref(),
            Some(UNSIGNED_MESSAGE),
            "case {case:?}: expected the access-denied sentence, got {:?}",
            answer.text()
        );
    }
}

#[tokio::test]
async fn an_address_this_service_did_not_sign_does_not_verify() {
    let router = emulator();
    let rows = announced(&router).await;

    for row in &rows {
        let url = &row.url;
        let signature = field_of(&row.case, url, "X-Amz-Signature");
        let mut cases: Vec<(String, String)> = Vec::new();
        // Every one of the six rewritten: each is a field the signature was computed
        // under, so rewriting any of them presents one that was not computed over what was
        // presented. The window is here too — extending it by hand is exactly what a
        // signed window prevents.
        for (field, value) in [
            ("X-Amz-Algorithm", "AWS4-ECDSA-P256-SHA256".to_string()),
            (
                "X-Amz-Credential",
                "AKIDEXAMPLE%2F20260101%2Fus-east-1%2Fartifact%2Faws4_request".to_string(),
            ),
            ("X-Amz-Date", "20260101T000000Z".to_string()),
            ("X-Amz-Expires", "60".to_string()),
            ("X-Amz-SignedHeaders", "host%3Bx-amz-date".to_string()),
            ("X-Amz-Signature", flipped(&signature)),
        ] {
            cases.push((
                format!("{} with its {field} rewritten", row.case),
                target_with(&row.case, url, field, &value),
            ));
        }
        // And the address itself: another object under the same receipt and signature, and
        // a field of a client's own appended to the signed query.
        let target = target_of(&row.case, url);
        let (path, query) = target
            .split_once('?')
            .expect("a presigned address carries a query string");
        let (parent, object) = path
            .rsplit_once('/')
            .expect("a document path names an object");
        cases.push((
            format!("{} under another object", row.case),
            format!("{parent}/not-published-{object}?{query}"),
        ));
        cases.push((
            format!("{} with a field appended", row.case),
            format!("{target}&response-content-type=text%2Fplain"),
        ));

        for (case, target) in cases {
            let answer = fetch(&router, &target).await;
            assert_eq!(
                answer.status, 403,
                "case {case:?}: an address this service did not sign must be refused 403, got \
                 {} with {:?}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_type, SIGNATURE_MISMATCH,
                "case {case:?}: expected the {SIGNATURE_MISMATCH:?} error type, got {:?}",
                answer.error_type
            );
            assert_eq!(
                answer.element("Code").as_deref(),
                Some(SIGNATURE_MISMATCH),
                "case {case:?}: expected the {SIGNATURE_MISMATCH:?} code, got {:?}",
                answer.text()
            );
            assert_eq!(
                answer.element("Message").as_deref(),
                Some(SIGNATURE_MISMATCH_MESSAGE),
                "case {case:?}: expected the signature-mismatch sentence, got {:?}",
                answer.text()
            );
        }

        // None of that changed what the announced address serves: a fetch is a read, and a
        // refused one serves nothing at all.
        let served = fetch(&router, &target_of(&row.case, url)).await;
        assert_eq!(
            served.status, 200,
            "case {:?}: the announced address must still serve its document, got {} with {:?}",
            row.case,
            served.status,
            served.text()
        );
    }
}

/// The window, in seconds, every document address AWS Artifact issues states in its
/// `X-Amz-Expires`: ONE fixed integer, the same on every call and for every kind of
/// document, because the member that carries the address
/// (`GetReport -> GetReportResponse$documentPresignedUrl`,
/// `smithy_query(query="operation",operation="GetReport")`) documents only that it is
/// presigned and states no window at all. Written out here rather than read from the crate,
/// so a changed constant fails this suite instead of redefining what it asserts.
const ISSUED_WINDOW_SECONDS: u64 = 899;

#[tokio::test]
async fn every_announced_document_url_states_the_one_issued_window_and_signs_it() {
    let router = emulator();
    let rows = announced(&router).await;
    assert!(
        rows.len() >= 3,
        "the rows must span both document planes, got {} of them",
        rows.len()
    );

    for row in &rows {
        let case = &row.case;
        let url = &row.url;

        // 1. The window the address states is that one integer, whichever plane, document
        //    and receipt parameter the address belongs to.
        let stated = field_of(case, url, "X-Amz-Expires");
        assert_eq!(
            stated,
            ISSUED_WINDOW_SECONDS.to_string(),
            "case {case:?}: expected a stated window of {ISSUED_WINDOW_SECONDS} seconds, got \
             {stated:?} in {url:?}"
        );

        // 2. And it is SIGNED: moving it by hand — down as well as up, by one second as
        //    well as to the longest such an address may state — presents an address this
        //    service did not mint, so the window is not a field the holder of a URL may
        //    choose.
        for moved in [
            ISSUED_WINDOW_SECONDS - 1,
            ISSUED_WINDOW_SECONDS + 1,
            ISSUED_WINDOW_SECONDS * 2,
            MAX_WINDOW_SECONDS,
        ] {
            let case = format!("{case} with its window rewritten to {moved}");
            let target = target_with(&case, url, "X-Amz-Expires", &moved.to_string());
            let answer = fetch(&router, &target).await;
            assert_eq!(
                answer.status, 403,
                "case {case:?}: a rewritten window must be refused 403, got {} with {:?}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.element("Code").as_deref(),
                Some(SIGNATURE_MISMATCH),
                "case {case:?}: expected the {SIGNATURE_MISMATCH:?} code, got {:?}",
                answer.text()
            );
            assert_eq!(
                answer.element("Message").as_deref(),
                Some(SIGNATURE_MISMATCH_MESSAGE),
                "case {case:?}: expected the signature-mismatch sentence, got {:?}",
                answer.text()
            );
        }

        // 3. The address exactly as issued still serves its document: the window above is
        //    the one this service signed.
        let served = fetch(&router, &target_of(case, url)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the address as issued must serve its document, got {} with {:?}",
            served.status,
            served.text()
        );
        assert_eq!(
            served.content_type, row.content_type,
            "case {case:?}: expected content type {:?}, got {:?}",
            row.content_type, served.content_type
        );
        if let Some(prefix) = row.begins_with {
            assert!(
                served.bytes.starts_with(prefix),
                "case {case:?}: expected a document beginning {:?}, got {:?}",
                String::from_utf8_lossy(prefix),
                String::from_utf8_lossy(&served.bytes[..served.bytes.len().min(16)])
            );
        }
    }
}

/// `signature` with the last hexadecimal digit of its value changed, which is a signature
/// this service computed for nothing.
fn flipped(signature: &str) -> String {
    let kept: String = signature
        .chars()
        .take(signature.chars().count().saturating_sub(1))
        .collect();
    let last = signature.chars().next_back().unwrap_or('0');
    let replacement = if last == '0' { '1' } else { '0' };
    format!("{kept}{replacement}")
}

#[tokio::test]
async fn an_address_is_served_inside_the_window_it_states_and_refused_past_it() {
    let router = emulator();
    let rows = announced(&router).await;

    for row in &rows {
        let case = &row.case;
        let target = target_of(case, &row.url);
        let path = target
            .split_once('?')
            .map(|(path, _query)| path)
            .expect("a presigned address carries a query string");
        // The receipt the announced address carries, read by name: everything else in its
        // query is the signature over the address.
        let receipt: Vec<(String, String)> = pairs_of(case, &row.url)
            .into_iter()
            .filter(|(name, _value)| !QUERY_AUTH_FIELDS.contains(&name.as_str()))
            .collect();
        let receipt: Vec<(&str, &str)> = receipt
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();

        // The window is driven by the instant the address is SIGNED at rather than by
        // waiting for one to pass: an address signed its whole window ago is one whose
        // window has closed, and one signed now is inside it.
        let window = state::DOCUMENT_URL_TTL;
        for (how, signed_at, expected, expected_code, expected_message) in [
            (
                "signed now",
                SystemTime::now(),
                200,
                None,
                None,
            ),
            (
                "signed its whole window ago",
                SystemTime::now() - window - Duration::from_secs(1),
                403,
                Some(ACCESS_DENIED),
                Some(EXPIRED_MESSAGE),
            ),
        ] {
            let url = state::presigned_document_url(ENDPOINT, path, &receipt, signed_at, window);
            let answer = fetch(&router, &target_of(case, &url)).await;
            let case = format!("{case}: {how}");
            assert_eq!(
                answer.status, expected,
                "case {case:?}: expected HTTP {expected}, got {} with {:?}",
                answer.status,
                answer.text()
            );
            if let Some(code) = expected_code {
                assert_eq!(
                    answer.element("Code").as_deref(),
                    Some(code),
                    "case {case:?}: expected the {code:?} code, got {:?}",
                    answer.text()
                );
            }
            if let Some(message) = expected_message {
                assert_eq!(
                    answer.element("Message").as_deref(),
                    Some(message),
                    "case {case:?}: expected {message:?}, got {:?}",
                    answer.text()
                );
            }
        }

        // A window LONGER than any this service mints is not one it ever signed, whatever
        // the signature over it says.
        let url = state::presigned_document_url(
            ENDPOINT,
            path,
            &receipt,
            SystemTime::now(),
            window + Duration::from_secs(1),
        );
        let answer = fetch(&router, &target_of(case, &url)).await;
        assert_eq!(
            answer.status, 403,
            "case {case:?}: a window longer than this service mints must be refused, got {} \
             with {:?}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.element("Code").as_deref(),
            Some(SIGNATURE_MISMATCH),
            "case {case:?}: expected the {SIGNATURE_MISMATCH:?} code, got {:?}",
            answer.text()
        );
    }
}
