// SPDX-License-Identifier: CC0-1.0

//! How a request this service's routing table resolves to NO operation announces its
//! refusal's JSON payload.
//!
//! The rule this suite asserts: **the generic `application/json` is announced for the
//! ARN-addressed tagging surface, and that surface is exactly the paths the framework's
//! REST router resolves to one of the operations bound to it — so a path it resolves to no
//! operation at all negotiates its media type from the request, wherever that path sits.**
//!
//! All three tagging operations are bound to `/tags/{resourceArn}` (`TagResource`,
//! `UntagResource` and `ListTagsForResource`, `smithy_query(query="digest")`): one literal
//! segment and one NON-greedy `@httpLabel`. A path carrying no label, or more segments than
//! that, therefore resolves to none of them and is answered by the framework's
//! routing-failure renderer, which this service's response path also passes through — so its
//! refusal must be announced the way every other unroutable path's refusal is, and not as
//! the tagging surface's.
//!
//! The rows span what the rule generalises over: how many segments the path carries beyond
//! the route (none, one, several), whether the label is empty, whether the separators of an
//! ARN were encoded into the label at all, the prefix the path sits under (`/tags`, this
//! service's own routes, a path bound to nothing), the method, and the media type the
//! request named for its own payload. `tests/all/response_media_type.rs` asserts the other
//! half — that a path which DOES resolve to a tagging operation is announced generically —
//! and the last test here pins the two against each other on one emulator.

use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The region the suite signs with.
const REGION: &str = "eu-west-2";

/// The canonical placeholder account every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The media type this service announces a JSON payload with when the request named none.
const DEFAULT_MEDIA_TYPE: &str = "application/x-amz-json-1.1";

/// The generic JSON media type: the one the ARN-addressed tagging surface announces every
/// payload with, and one a request can also name for its own payload.
const GENERIC_JSON: &str = "application/json";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Percent-encode one `@httpLabel` value, the way an AWS SDK does.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Send one request, naming `content_type` for its own payload when it names one at all, and
/// return the answer's status, the media type it announced and its body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    content_type: Option<&str>,
) -> (u16, Option<String>, String) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization());
    if let Some(content_type) = content_type {
        request = request.header("content-type", content_type);
    }
    let response = router
        .dispatch(
            request
                .body(bytes::Bytes::new())
                .expect("a well-formed request"),
        )
        .await;
    let status = response.status().as_u16();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, media_type, body)
}

/// The media types a request can name for its own payload, and the media type this service
/// announces its answer with when the request resolves to no operation: the JSON dialect the
/// request named, and this service's own when it named none or named no JSON at all.
fn negotiated() -> Vec<(&'static str, Option<&'static str>, &'static str)> {
    vec![
        ("naming no media type", None, DEFAULT_MEDIA_TYPE),
        ("naming the generic JSON media type", Some(GENERIC_JSON), GENERIC_JSON),
        ("naming this service's own", Some(DEFAULT_MEDIA_TYPE), DEFAULT_MEDIA_TYPE),
        (
            "naming another AWS JSON version",
            Some("application/x-amz-json-1.0"),
            "application/x-amz-json-1.0",
        ),
        (
            "naming a media type that is not JSON",
            Some("application/xml"),
            DEFAULT_MEDIA_TYPE,
        ),
    ]
}

/// Paths this service's routing table resolves to no operation, with the method each is
/// sent with. The ones under `/tags` are the point: `/tags/{resourceArn}` binds ONE literal
/// segment and ONE non-greedy label, so none of these reaches a tagging operation.
fn unroutable_paths() -> Vec<(&'static str, &'static str, String)> {
    let arn = format!("arn:aws:docdb-elastic:{REGION}:{ACCOUNT}:cluster/abcdefghijkl");
    vec![
        ("one extra segment under the tagging path", "POST", "/tags/a/b".to_string()),
        (
            "several extra segments under the tagging path",
            "GET",
            "/tags/a/b/c/d".to_string(),
        ),
        (
            "an extra segment under the tagging path, with a query string",
            "DELETE",
            "/tags/a/b?tagKeys=Project".to_string(),
        ),
        (
            "an ARN whose separators were not encoded into the label",
            "GET",
            format!("/tags/{arn}"),
        ),
        (
            "an encoded ARN with one segment appended",
            "POST",
            format!("/tags/{}/extra", label(&arn)),
        ),
        ("the tagging path with an empty label", "GET", "/tags/".to_string()),
        ("the tagging path with no label", "GET", "/tags".to_string()),
        ("a path bound to nothing at all", "GET", "/not-an-operation".to_string()),
        (
            "an extra segment under this service's own cluster route",
            "GET",
            format!("/cluster/{}/b", label(&arn)),
        ),
        ("an extra segment under a listing route", "GET", "/clusters/a/b".to_string()),
        ("a method no operation binds", "PATCH", "/clusters".to_string()),
    ]
}

#[tokio::test]
async fn an_unroutable_path_under_the_tagging_prefix_negotiates_like_any_other() {
    // Every row resolves to no operation, so every row is answered by the framework's
    // routing-failure renderer: the media type it announces must follow the request, not
    // the prefix the path happens to sit under.
    let router = emulator();

    for (named_case, request_media_type, expected) in negotiated() {
        for (path_case, method, path) in unroutable_paths() {
            let case = format!("{path_case} / {named_case}");
            let (status, media_type, body) = call(&router, method, &path, request_media_type).await;
            assert!(
                status >= 400,
                "case {case:?}: a request naming no operation is a failure, got {status} with \
                 {body}"
            );
            assert_eq!(
                media_type.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {media_type:?}"
            );
        }
    }
}

#[tokio::test]
async fn one_unroutable_path_is_announced_like_every_other_whatever_its_prefix() {
    // The property the rule exists for: the identical refusal on two unroutable paths
    // cannot be announced two ways because one of them starts with the tagging prefix.
    let router = emulator();

    for (named_case, request_media_type, _) in negotiated() {
        let mut announced = BTreeSet::new();
        for (path_case, method, path) in unroutable_paths() {
            let (_, media_type, body) = call(&router, method, &path, request_media_type).await;
            assert!(
                media_type.is_some(),
                "case {path_case:?} / {named_case:?}: the refusal must announce a media type, \
                 got none with {body}"
            );
            announced.insert(media_type.unwrap_or_default());
        }
        assert_eq!(
            announced.len(),
            1,
            "case {named_case:?}: every unroutable path must be announced alike, got \
             {announced:?}"
        );
    }
}

#[tokio::test]
async fn a_path_that_does_resolve_to_a_tagging_operation_is_still_announced_generically() {
    // The scope of the rule above: one label segment DOES resolve to the tagging surface,
    // which announces the generic media type whatever the request named — so the fix narrows
    // the surface to its route and does not retire it. The rows span all three tagging
    // operations and both forms of the route the router accepts (with and without the
    // separator that follows the label).
    let router = emulator();
    let unheld = format!(
        "arn:aws:docdb-elastic:{REGION}:{ACCOUNT}:cluster/00000000-0000-0000-0000-000000000000"
    );

    for (named_case, request_media_type, _) in negotiated() {
        for (route_case, method, path) in [
            ("ListTagsForResource", "GET", format!("/tags/{}", label(&unheld))),
            (
                "UntagResource",
                "DELETE",
                format!("/tags/{}?tagKeys=Project", label(&unheld)),
            ),
            ("TagResource", "POST", format!("/tags/{}", label(&unheld))),
            (
                "a separator after the label",
                "GET",
                format!("/tags/{}/", label(&unheld)),
            ),
        ] {
            let case = format!("{route_case} / {named_case}");
            let (status, media_type, body) = call(&router, method, &path, request_media_type).await;
            assert_eq!(
                media_type.as_deref(),
                Some(GENERIC_JSON),
                "case {case:?}: expected {GENERIC_JSON:?}, got {media_type:?} with {status} and \
                 {body}"
            );
        }
    }
}

#[tokio::test]
async fn an_unroutable_path_keeps_the_body_and_status_the_framework_rendered() {
    // Nothing but the announced media type moves: the same unroutable path answers the same
    // status and the same payload whichever media type the request named for its own.
    let router = emulator();

    for (path_case, method, path) in unroutable_paths() {
        let mut answers = BTreeSet::new();
        for (named_case, request_media_type, _) in negotiated() {
            let (status, _, body) = call(&router, method, &path, request_media_type).await;
            let _ = named_case;
            answers.insert((status, body));
        }
        assert_eq!(
            answers.len(),
            1,
            "case {path_case:?}: the status and payload must not follow the media type the \
             request named, got {answers:?}"
        );
    }
}
