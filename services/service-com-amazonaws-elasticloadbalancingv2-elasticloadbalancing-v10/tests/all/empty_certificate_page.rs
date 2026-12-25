// SPDX-License-Identifier: CC0-1.0

//! What `DescribeListenerCertificates` answers when the page it serves holds no certificate —
//! over the wire, through the router.
//!
//! The rule: a response list member the service has no element for is ABSENT from the
//! response document, not present and empty. `Certificates` present-and-empty and
//! `Certificates` absent are two different documents — the first serializes as an empty
//! wrapper element — so a client that diffs the answer or reads it by path is shown a member
//! the service never sent. Nothing else moves: the 200, the result element and the members
//! the service does have values for stay as they are.
//!
//! The rows differ along what the rule generalises over: whether the listener has
//! certificates at all (an HTTP listener has none, an HTTPS one has its default certificate
//! and then a list entry too), and the page the request asked for (none stated, and each
//! published bound of `PageSize`).

use crate::alb_https_listener_tls::{
    add_listener_certificate, create_listener, create_load_balancer, emulator, import, mint,
};
use crate::provisioning_loop::{action, call, members, p, Reply};
use smithy_server_runtime::MultiServiceRouter;

/// Read a listener's certificates, optionally asking for a page of `page_size`.
async fn describe(
    router: &MultiServiceRouter,
    listener_arn: &str,
    page_size: Option<&str>,
) -> Reply {
    let mut form = action("DescribeListenerCertificates");
    form.push(p("ListenerArn", listener_arn));
    if let Some(size) = page_size {
        form.push(p("PageSize", size));
    }
    call(router, &form).await
}

#[tokio::test]
async fn a_page_with_no_certificate_carries_no_certificates_element_at_all() {
    let (router, _engine) = emulator();
    let (load_balancer, _dns) = create_load_balancer(&router, "empty-cert-page-lb").await;
    // An HTTP listener terminates no TLS, so it holds neither a default certificate nor a
    // certificate list: the page this read serves holds nothing.
    let plaintext = create_listener(&router, &load_balancer, "HTTP", "80", None, None).await;

    // (case, the PageSize the request asks for) — nothing stated, and each published bound of
    // the member's range (`smithy_query(query="operation",operation="DescribeListenerCertificates")`
    // declares `PageSize` range 1..400).
    for (case, page_size) in [
        ("no page size at all", None),
        ("the smallest page the member admits", Some("1")),
        ("the largest page the member admits", Some("400")),
        ("a page size inside the range", Some("20")),
    ] {
        let reply = describe(&router, &plaintext, page_size).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200, got {} body {}",
            reply.status, reply.body
        );
        assert!(
            !reply.body.contains("<Certificates"),
            "case {case:?}: a page holding no certificate must carry no Certificates element, \
             got {}",
            reply.body
        );
        assert!(
            !reply.body.contains("<NextMarker"),
            "case {case:?}: a page that ends the walk must carry no NextMarker, got {}",
            reply.body
        );
    }

    // A page size outside the range is still the boundary validator's refusal, which says the
    // absence above is about the page's CONTENTS rather than about the request.
    let reply = describe(&router, &plaintext, Some("0")).await;
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, "ValidationError"),
        "case a page size under the member's minimum: expected 400 ValidationError, got {} body \
         {}",
        reply.status,
        reply.body
    );
}

#[tokio::test]
async fn a_page_that_holds_certificates_carries_them() {
    let (router, _engine) = emulator();
    let (load_balancer, _dns) = create_load_balancer(&router, "filled-cert-page-lb").await;
    let default = import(
        &router,
        "the default certificate",
        &mint(&["default.example.com"]),
    )
    .await;
    let listed = import(
        &router,
        "a listed certificate",
        &mint(&["listed.example.com"]),
    )
    .await;
    let secure = create_listener(
        &router,
        &load_balancer,
        "HTTPS",
        "443",
        Some(&default),
        None,
    )
    .await;

    // The other side of the rule: a listener that HAS a certificate reports it, so the
    // absence above is the empty page and not a member this read never sends.
    let reply = describe(&router, &secure, None).await;
    let reported = members(&reply.body, "Certificates");
    assert_eq!(
        (reply.status, reported.len()),
        (200, 1),
        "case the default certificate alone: expected one reported certificate, got {} body {}",
        reply.status,
        reply.body
    );

    add_listener_certificate(&router, &secure, &listed).await;
    let reply = describe(&router, &secure, None).await;
    let reported = members(&reply.body, "Certificates");
    assert_eq!(
        (reply.status, reported.len()),
        (200, 2),
        "case the default certificate and a list entry: expected two reported certificates, got \
         {} body {}",
        reply.status,
        reply.body
    );
}
