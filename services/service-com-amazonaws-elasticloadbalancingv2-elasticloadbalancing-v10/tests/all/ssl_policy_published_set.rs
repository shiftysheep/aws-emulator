// SPDX-License-Identifier: CC0-1.0

//! The SET of predefined security policies `DescribeSSLPolicies` publishes, and what a name
//! outside it gets.
//!
//! `DescribeSSLPolicies` "Describes the specified policies or all policies used for SSL
//! negotiation" (`smithy_query(query="doc",shape="DescribeSSLPolicies")`) and its sole
//! modelled error is `SSLPolicyNotFoundException`, "The specified SSL policy does not exist"
//! (awsQuery code `SSLPolicyNotFound`, HTTP 400:
//! `smithy_query(query="operation",operation="DescribeSSLPolicies")`). The model enumerates
//! no policy, so the catalogue is the service's own published set — and the rule is that the
//! catalogue is exactly the set Elastic Load Balancing publishes, member for member and in
//! the published order: a policy the service does not publish is reported by no read of the
//! catalogue and accepted by no write that sets a listener's security policy, which answers
//! that modelled refusal for it instead.
//!
//! That matters past this one read: the catalogue is the single source every reader of a
//! policy in this crate goes through, so an entry it carried for a policy the service does
//! not publish would also make `CreateListener`/`ModifyListener` accept a listener set to a
//! security policy real ELBv2 refuses, and would move the `PageSize`/`Marker` page
//! boundaries of the catalogue.
//!
//! The rows below span what the rule generalises over: the whole published order (the list
//! `all/ssl_policy_families.rs` holds, every entry of it, not the one a recorded request
//! named), and, for the refusal, names of several kinds that the catalogue does not carry —
//! a generation the service does not publish, a shape a published generation does not carry,
//! a published name in another case, and a plausible future name.

use crate::catalog_reads::{describe, reported_policy_names};
use crate::provisioning_loop::{action, call, emulator, first_text, p};
use crate::ssl_policy_families::CATALOGUE;
use smithy_server_runtime::MultiServiceRouter;

/// Names in this service's own naming scheme that Elastic Load Balancing does NOT publish as
/// a predefined security policy, so neither this read nor a listener write may take one.
/// Each is a different kind of near-miss, rather than four spellings of one.
const UNPUBLISHED: &[&str] = &[
    // A generation the service does not publish at all.
    "ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07",
    "ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07",
    // A shape a published generation does not carry.
    "ELBSecurityPolicy-TLS13-1-1-PQ-2025-09",
    // A published name in another case: the catalogue, not the spelling, decides.
    "elbsecuritypolicy-2016-08",
    // A plausible future name in the published naming scheme.
    "ELBSecurityPolicy-TLS13-1-2-2099-01",
];

/// A certificate ARN for the HTTPS listener the write rows need. Nothing resolves it here:
/// this suite mounts this service alone, so the service that holds certificates answers
/// nothing about it; what the rows are about is the security policy beside it.
const CERTIFICATE: &str = "arn:aws:acm:us-west-2:000000000000:certificate/policy-set";

/// A policy the catalogue really carries, for the listener these rows modify.
const PUBLISHED_POLICY: &str = "ELBSecurityPolicy-2016-08";

#[tokio::test]
async fn the_catalogue_is_the_published_set_in_the_published_order() {
    let (router, _engine) = emulator();
    let reported = reported_policy_names(&describe(&router, "DescribeSSLPolicies", &[]).await);
    let expected: Vec<String> = CATALOGUE.iter().map(|name| (*name).to_string()).collect();

    // Member for member, in order: a surplus entry, a missing one and a reordering each
    // move the page boundaries a client pages this catalogue by.
    assert_eq!(
        reported, expected,
        "case whole catalogue: expected {expected:?}, got {reported:?}"
    );
    assert_eq!(
        reported.len(),
        CATALOGUE.len(),
        "case whole catalogue: expected {} published policies, got {}",
        CATALOGUE.len(),
        reported.len()
    );
}

/// Create an Application Load Balancer and an HTTP target group for the listener rows, and
/// answer their ARNs.
async fn forwarding_target(router: &MultiServiceRouter) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "policy-set-lb"));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    let load_balancer = first_text(&reply.body, "LoadBalancerArn")
        .unwrap_or_else(|| panic!("setup: no LoadBalancerArn in {}", reply.body));

    let mut form = action("CreateTargetGroup");
    form.push(p("Name", "policy-set-tg"));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("VpcId", "vpc-12345678"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    let group = first_text(&reply.body, "TargetGroupArn")
        .unwrap_or_else(|| panic!("setup: no TargetGroupArn in {}", reply.body));

    (load_balancer, group)
}

/// The `CreateListener` form of an HTTPS listener on `load_balancer`, at `policy` when one
/// is named.
fn https_listener(
    load_balancer: &str,
    group: &str,
    port: u16,
    policy: Option<&str>,
) -> Vec<(String, String)> {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", load_balancer));
    form.push(p("Protocol", "HTTPS"));
    form.push(p("Port", &port.to_string()));
    form.push(p("Certificates.member.1.CertificateArn", CERTIFICATE));
    if let Some(policy) = policy {
        form.push(p("SslPolicy", policy));
    }
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", group));
    form
}

#[tokio::test]
async fn a_policy_the_service_does_not_publish_is_in_no_read_of_the_catalogue() {
    let (router, _engine) = emulator();
    let whole = reported_policy_names(&describe(&router, "DescribeSSLPolicies", &[]).await);

    for name in UNPUBLISHED {
        assert!(
            !whole.contains(&(*name).to_string()),
            "case {name:?}: expected it in no catalogue read, got {whole:?}"
        );

        // Asked for by name it is the operation's own modelled refusal, not a 200 with an
        // empty list — "The specified SSL policy does not exist".
        let refused = describe(
            &router,
            "DescribeSSLPolicies",
            &[p("Names.member.1", name)],
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "SSLPolicyNotFound"),
            "case {name:?}: expected 400 SSLPolicyNotFound, got {} body {}",
            refused.status,
            refused.body
        );
        assert!(
            !refused.body.contains("<SslPolicies"),
            "case {name:?}: a refusal reports no policy, got {}",
            refused.body
        );
    }
}

#[tokio::test]
async fn a_policy_the_service_does_not_publish_is_on_no_listener() {
    let (router, _engine) = emulator();
    let (load_balancer, group) = forwarding_target(&router).await;

    // The listener these rows try to move onto an unpublished policy: created at one the
    // catalogue really carries, so the refusals below are about the policy named in the
    // write and nothing else.
    let created = call(
        &router,
        &https_listener(&load_balancer, &group, 443, Some(PUBLISHED_POLICY)),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected the HTTPS listener to be created, got {} body {}",
        created.status, created.body
    );
    let listener = first_text(&created.body, "ListenerArn")
        .unwrap_or_else(|| panic!("setup: no ListenerArn in {}", created.body));

    for (index, name) in UNPUBLISHED.iter().enumerate() {
        // A listener is not CREATED at a policy the service publishes nothing for.
        let port = 8000 + u16::try_from(index).unwrap_or_default();
        let refused = call(
            &router,
            &https_listener(&load_balancer, &group, port, Some(name)),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "SSLPolicyNotFound"),
            "case create at {name:?}: expected 400 SSLPolicyNotFound, got {} body {}",
            refused.status,
            refused.body
        );
        assert!(
            refused.body.contains(*name),
            "case create at {name:?}: expected the refusal to name the policy asked for, got {}",
            refused.body
        );

        // Nor MOVED onto one: the listener stays at the published policy it was created
        // at, which is what a later read of it reports.
        let mut form = action("ModifyListener");
        form.push(p("ListenerArn", &listener));
        form.push(p("SslPolicy", name));
        let refused = call(&router, &form).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "SSLPolicyNotFound"),
            "case modify onto {name:?}: expected 400 SSLPolicyNotFound, got {} body {}",
            refused.status,
            refused.body
        );

        let mut form = action("DescribeListeners");
        form.push(p("ListenerArns.member.1", &listener));
        let read_back = call(&router, &form).await;
        assert_eq!(
            first_text(&read_back.body, "SslPolicy").as_deref(),
            Some(PUBLISHED_POLICY),
            "case modify onto {name:?}: expected the listener left at {PUBLISHED_POLICY}, got {}",
            read_back.body
        );
    }
}
