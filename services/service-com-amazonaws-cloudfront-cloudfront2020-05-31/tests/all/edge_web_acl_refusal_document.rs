// SPDX-License-Identifier: CC0-1.0

//! WHAT the edge answers a viewer request the web ACL in front of the distribution did not
//! let through — the document, not only the status — end to end over HTTP with both
//! services mounted on one router.
//!
//! The rule under test: a `Block` that words no `CustomResponse` is the one refusal WAF
//! leaves to the protected resource's own service, and CloudFront's own answer for it is the
//! error page it generates for every request it refuses itself — `text/html`, with the
//! detail line for a blocked request — while a response the web ACL DID configure is served
//! exactly as WAF composed it: that action's own status and headers, and none of
//! CloudFront's page.
//!
//! The rows differ along the one thing that decides which of the two it is: whether the
//! action that terminated the evaluation carries a `CustomResponse`. Both are driven over
//! the same distribution configuration and the same origin, so what decides each answer is
//! the web ACL and nothing else.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{past_propagation, API_VERSION, HOST};
use crate::edge_web_acl::emulator_with_waf;
use crate::waf_control_plane::SCOPE_CLOUDFRONT;

/// The viewer path every row asks for: the origin's own `DistributionList` document, which
/// is what an answer carrying the origin's bytes would contain.
fn served_path() -> String {
    format!("/{API_VERSION}/distribution")
}

/// The media type CloudFront's generated error page is served as.
const GENERATED_PAGE_MEDIA_TYPE: &str = "text/html";

/// The detail line that page carries for a request the web ACL blocked.
const REQUEST_BLOCKED_DETAIL: &str = "Request blocked.";

/// One `DistributionConfig` over the served origin, fronted by `web_acl_arn`.
fn config_xml(reference: &str, web_acl_arn: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL></DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>true</Enabled><WebACLId>{web_acl_arn}</WebACLId>\
         </DistributionConfig>"
    )
}

/// Create one distribution fronted by `web_acl_arn` and answer the domain name it published.
async fn distribution(router: &MultiServiceRouter, reference: &str, web_acl_arn: &str) -> String {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("/{API_VERSION}/distribution"))
        .header("host", HOST)
        .header("authorization", crate::distribution_lifecycle::AUTHORIZATION)
        .header("content-type", "application/xml")
        .body(::bytes::Bytes::from(config_xml(reference, web_acl_arn)))
        .expect("the create request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    assert_eq!(
        status, 201,
        "case {reference}: expected HTTP 201 creating the distribution, got {status} with {body}"
    );
    let marker = "<DomainName>";
    let start = body
        .find(marker)
        .unwrap_or_else(|| panic!("case {reference}: the create carries no DomainName: {body}"))
        + marker.len();
    let rest = &body[start..];
    let end = rest
        .find('<')
        .unwrap_or_else(|| panic!("case {reference}: the DomainName is unterminated: {body}"));
    rest[..end].to_string()
}

/// What the edge answered one viewer request with, down to the headers this rule is about.
struct Answered {
    status: u16,
    content_type: String,
    stamped: String,
    body: String,
}

/// One VIEWER request, addressed host-style at the name the distribution published.
async fn view(router: &MultiServiceRouter, domain: &str, stamped_header: &str) -> Answered {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(served_path())
        .header("host", domain)
        .body(::bytes::Bytes::new())
        .expect("the viewer request is well formed");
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
    let stamped = header(stamped_header);
    Answered {
        status,
        content_type,
        stamped,
        body: String::from_utf8_lossy(&response.into_body()).to_string(),
    }
}

/// A `Block` that words no response of its own is answered with CloudFront's generated page,
/// and one that configures a response is answered with exactly that response.
#[tokio::test]
async fn a_blocked_request_is_answered_by_whoever_worded_the_refusal() {
    let router = emulator_with_waf();
    // The header the configured response carries, which is how a row tells WAF's own answer
    // from the edge's.
    let stamped_header = "x-waf-refused";
    let wordless = crate::waf_control_plane::create_web_acl(
        &router,
        "edge-refusal-wordless",
        SCOPE_CLOUDFRONT,
        "{\"Block\":{}}",
        "",
    )
    .await
    .arn;
    let worded = crate::waf_control_plane::create_web_acl(
        &router,
        "edge-refusal-worded",
        SCOPE_CLOUDFRONT,
        "{\"Block\":{\"CustomResponse\":{\"ResponseCode\":406,\"ResponseHeaders\":\
         [{\"Name\":\"x-waf-refused\",\"Value\":\"by-the-web-acl\"}]}}}",
        "",
    )
    .await
    .arn;

    // (case, the web ACL in front of the distribution, the status, whether CloudFront's own
    // page is the answer, the value the configured response stamps)
    let rows: &[(&str, &str, u16, bool, &str)] = &[
        (
            "a Block wording no response of its own",
            &wordless,
            403,
            true,
            "",
        ),
        (
            "a Block wording its own response",
            &worded,
            406,
            false,
            "by-the-web-acl",
        ),
    ];
    for (index, (case, web_acl_arn, status, generated, stamped)) in rows.iter().enumerate() {
        let domain = distribution(&router, &format!("ref-edge-refusal-{index}"), web_acl_arn).await;
        // The distribution has to have reached the edge locations before a viewer is served.
        ::tokio::time::sleep(past_propagation()).await;
        let answer = view(&router, &domain, stamped_header).await;
        assert_eq!(
            answer.status, *status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            answer.status, answer.body
        );
        // Either way the refusal was answered at the edge: none of the origin's bytes are in
        // it.
        assert!(
            !answer.body.contains("DistributionList"),
            "case {case:?}: a refusal the edge produced carries none of the origin's bytes, \
             got {:?}",
            answer.body
        );
        if *generated {
            assert_eq!(
                answer.content_type, GENERATED_PAGE_MEDIA_TYPE,
                "case {case:?}: expected CloudFront's own page, got {:?} with {:?}",
                answer.content_type, answer.body
            );
            assert!(
                answer.body.contains(REQUEST_BLOCKED_DETAIL)
                    && answer.body.contains(&format!("{status} ERROR")),
                "case {case:?}: expected the generated page to state the blocked request, got \
                 {:?}",
                answer.body
            );
            continue;
        }
        // A response the web ACL worded is served as WAF composed it: its own status and
        // headers, and none of CloudFront's page.
        assert_eq!(
            answer.stamped, *stamped,
            "case {case:?}: expected the configured response's own header, got {:?}",
            answer.stamped
        );
        assert!(
            !answer.body.contains(REQUEST_BLOCKED_DETAIL)
                && answer.content_type != GENERATED_PAGE_MEDIA_TYPE,
            "case {case:?}: expected none of CloudFront's own page, got {:?} with {:?}",
            answer.content_type,
            answer.body
        );
    }
}
