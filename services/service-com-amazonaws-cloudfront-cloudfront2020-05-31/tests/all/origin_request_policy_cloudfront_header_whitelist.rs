// SPDX-License-Identifier: CC0-1.0

//! WHICH headers an origin request policy's `CloudFront-*` whitelist may name, end to end over
//! HTTP.
//!
//! RULE: under `allViewerAndWhitelistCloudFront`, "all HTTP headers in viewer requests **and
//! the additional CloudFront headers** that are listed in the `Headers` type are included in
//! requests that CloudFront sends to the origin. The additional headers are added by
//! CloudFront" (`smithy_query(query="shape",shape="OriginRequestPolicyHeadersConfig")`) — every
//! viewer header already travels under that behaviour, so the list can only add a header
//! CloudFront itself adds, which is one of its own `CloudFront-*` headers. A name outside that
//! namespace is refused with `InvalidArgument` (HTTP 400), naming the header the caller has to
//! fix, and no policy is created or changed. Under every OTHER behaviour the list names the
//! viewer's own headers, so any field name is one.
//!
//! What the rows span: headers inside the namespace in each case the namespace can be written
//! in, headers outside it (a header of the caller's own, a viewer header, the bare prefix, a
//! name that carries the namespace other than at the front), the position of the offending
//! entry in the list, a list that is empty and one left out altogether, and every other value
//! the model's `OriginRequestPolicyHeaderBehavior` admits. Both write paths are driven: the
//! create and the update that replaces a stored configuration.
//!
//! The harness (the router, the request helpers, the element scanner and the `Policy` writer)
//! is the [`crate::origin_request_policy_lifecycle`] suite's, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::ORIGIN_REQUEST_POLICY_HEADER_BEHAVIOR_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::origin_request_policy_lifecycle::{create_policy, get_policy, Policy};

/// The behaviour whose list names the headers CloudFront adds.
const CLOUDFRONT_WHITELIST: &str = "allViewerAndWhitelistCloudFront";

/// `PUT /2020-05-31/origin-request-policy/{Id}` with the configuration `body` under `if_match`.
async fn update_policy(
    router: &MultiServiceRouter,
    id: &str,
    body: &str,
    if_match: &str,
) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/origin-request-policy/{id}"),
        Some(body),
        Some(if_match),
    )
    .await
}

/// A configuration named `name` under `behavior` whose `Headers` list carries `headers`
/// (`None` leaves the wrapper out of the document entirely).
fn policy(name: &str, behavior: &str, headers: Option<&[&str]>) -> Policy {
    Policy {
        case: "a CloudFront header whitelist",
        name: name.to_string(),
        header_behavior: behavior.to_string(),
        headers: headers
            .map(|headers| headers.iter().map(|header| (*header).to_string()).collect()),
        ..Policy::default()
    }
}

/// The sentence the refusal states for `header`: fixed text around the one header the request
/// named that CloudFront does not add. Written out here as the service emits it.
fn expected_message(header: &str) -> String {
    format!("The parameter Headers contains {header} that is not a valid CloudFront-* header.")
}

/// Assert `answer` is the refusal naming `header`, and that it created nothing.
fn assert_refused(case: &str, header: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidArgument",
        "case {case:?}: expected InvalidArgument, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message,
        expected_message(header),
        "case {case:?}: expected {:?}, got {message:?}",
        expected_message(header)
    );
}

/// RULE: a `CloudFront-*` whitelist naming a header CloudFront does not add is refused, naming
/// that header — and nothing is created.
#[tokio::test]
async fn a_cloudfront_whitelist_names_only_cloudfront_headers() {
    let router = emulator();

    // (case, the list submitted, the header the refusal names)
    let rows: [(&str, &[&str], &str); 7] = [
        (
            "a header of the caller's own",
            &["x-sim-tenant"],
            "x-sim-tenant",
        ),
        ("a viewer header", &["X-Viewer-Probe"], "X-Viewer-Probe"),
        (
            "the second entry of the list",
            &["CloudFront-Viewer-Country", "x-sim-tenant"],
            "x-sim-tenant",
        ),
        (
            "the bare namespace prefix, which names no header under it",
            &["CloudFront-"],
            "CloudFront-",
        ),
        (
            "a name carrying the namespace other than at the front",
            &["X-CloudFront-Viewer-Country"],
            "X-CloudFront-Viewer-Country",
        ),
        (
            "an authorization header, which the viewer sends",
            &["authorization", "CloudFront-Viewer-City"],
            "authorization",
        ),
        (
            "a name written outside ASCII, whose characters straddle the namespace",
            &["ABCDEFGHIJÀ-Viewer-Country"],
            "ABCDEFGHIJÀ-Viewer-Country",
        ),
    ];

    for (index, (case, headers, named)) in rows.into_iter().enumerate() {
        let name = format!("cf-headers-refused-{index}");
        let answer = create_policy(&router, &policy(&name, CLOUDFRONT_WHITELIST, Some(headers)).xml())
            .await;
        assert_refused(case, named, &answer);
        assert!(
            answer.root().find_text("Id").is_none(),
            "case {case:?}: a refused create mints no policy, got {}",
            answer.raw
        );

        // The refusal spent nothing: the NAME it submitted is still free, so the same policy
        // under a list CloudFront does add is created under it.
        let accepted = create_policy(
            &router,
            &policy(
                &name,
                CLOUDFRONT_WHITELIST,
                Some(&["CloudFront-Viewer-Country"]),
            )
            .xml(),
        )
        .await;
        assert_eq!(
            accepted.status, 201,
            "case {case:?}: expected the corrected list to be accepted under the same name, got \
             {} with {}",
            accepted.status, accepted.raw
        );
    }
}

/// RULE, the other way round: a list of headers CloudFront DOES add is stored and read back,
/// whichever case the namespace is written in — and under every other behaviour the list names
/// the viewer's own headers, so a name outside the namespace is stored there.
#[tokio::test]
async fn every_admitted_header_list_round_trips() {
    let router = emulator();

    // (case, the behaviour, the list submitted)
    let mut rows: Vec<(String, String, Option<Vec<&str>>)> = vec![
        (
            "the namespace as the service writes it".to_string(),
            CLOUDFRONT_WHITELIST.to_string(),
            Some(vec!["CloudFront-Viewer-Country", "CloudFront-Viewer-City"]),
        ),
        (
            "the namespace in lower case, as the managed policy lists it".to_string(),
            CLOUDFRONT_WHITELIST.to_string(),
            Some(vec!["cloudfront-viewer-address", "cloudfront-is-mobile-viewer"]),
        ),
        (
            "the namespace in upper case".to_string(),
            CLOUDFRONT_WHITELIST.to_string(),
            Some(vec!["CLOUDFRONT-FORWARDED-PROTO"]),
        ),
        (
            "a CloudFront whitelist carrying an empty list".to_string(),
            CLOUDFRONT_WHITELIST.to_string(),
            Some(Vec::new()),
        ),
        (
            "a CloudFront whitelist stating no list at all".to_string(),
            CLOUDFRONT_WHITELIST.to_string(),
            None,
        ),
    ];
    // Every other value the model's catalog admits, each carrying a header of the caller's
    // own: those behaviours read the VIEWER's header names, so the namespace is no rule there.
    for behavior in ORIGIN_REQUEST_POLICY_HEADER_BEHAVIOR_VALUES
        .iter()
        .filter(|behavior| **behavior != CLOUDFRONT_WHITELIST)
    {
        rows.push((
            format!("{behavior} naming a header of the caller's own"),
            (*behavior).to_string(),
            Some(vec!["x-sim-tenant"]),
        ));
    }

    for (index, (case, behavior, headers)) in rows.into_iter().enumerate() {
        let name = format!("cf-headers-stored-{index}");
        let submitted: Option<Vec<&str>> = headers.clone();
        let answer = create_policy(
            &router,
            &policy(&name, &behavior, submitted.as_deref()).xml(),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case:?}: expected HTTP 201, got {} with {}",
            answer.status, answer.raw
        );
        let id = answer.root().find_text("Id").unwrap_or_default().to_string();

        // ROUND TRIP: the stored policy reports the list that was submitted.
        let read = get_policy(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the policy to read back, got {} with {}",
            read.status, read.raw
        );
        let stored: Vec<String> = read
            .root()
            .at("OriginRequestPolicyConfig/HeadersConfig/Headers/Items")
            .map(|items| {
                items
                    .children_named("Name")
                    .into_iter()
                    .map(|name| name.text().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<String> = headers
            .unwrap_or_default()
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            stored, expected,
            "case {case:?}: expected the stored list to be the one submitted, got {stored:?}"
        );
    }
}

/// RULE: the same reading on the UPDATE path — a configuration the create refuses cannot be
/// stored by an update either, and the stored policy is left exactly as it was.
#[tokio::test]
async fn an_update_cannot_store_a_header_cloudfront_does_not_add() {
    let router = emulator();
    let created = create_policy(
        &router,
        &policy(
            "cf-headers-update",
            CLOUDFRONT_WHITELIST,
            Some(&["CloudFront-Viewer-Country"]),
        )
        .xml(),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().find_text("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();

    for (case, header) in [
        ("a header of the caller's own", "x-sim-tenant"),
        ("a viewer header", "X-Viewer-Probe"),
    ] {
        let refused = update_policy(
            &router,
            &id,
            &policy("cf-headers-update", CLOUDFRONT_WHITELIST, Some(&[header])).xml(),
            &etag,
        )
        .await;
        assert_refused(case, header, &refused);

        let read = get_policy(&router, &id).await;
        assert_eq!(
            read.root()
                .text_at("OriginRequestPolicyConfig/HeadersConfig/Headers/Items/Name"),
            Some("CloudFront-Viewer-Country"),
            "case {case:?}: the refused update leaves the stored list in place, got {}",
            read.raw
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {case:?}: a refused update mints no new version, got {:?}",
            read.header("etag")
        );
    }
}
