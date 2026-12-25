// SPDX-License-Identifier: CC0-1.0

//! Which LISTENER TYPES each predefined security policy is published for, and what the
//! `LoadBalancerType` filter therefore selects.
//!
//! `SslPolicy$SupportedLoadBalancerTypes` is "The supported load balancers"
//! (`smithy_query(query="shape",shape="SslPolicy")`) and `DescribeSSLPoliciesInput$LoadBalancerType`
//! is "The type of load balancer. The default lists the SSL policies for all load balancers"
//! over `LoadBalancerTypeEnum` (`application`, `network`, `gateway`). So the rule is: the
//! catalogue reports every predefined policy the service publishes, each with the listener
//! types it is published for, and a stated `LoadBalancerType` reports exactly the policies
//! whose own `SupportedLoadBalancerTypes` carries that value — a policy published for one
//! listener type only is in the catalogue, and out of the other type's narrowed catalogue.
//!
//! The assertions below span the WHOLE catalogue (every entry, including the ones no issue
//! cited) and every value of the enum, rather than the one entry a recorded request named:
//! the filtered read is cross-checked against what the unfiltered read publishes for each
//! entry, so a policy published for one type only and a policy published for both are both
//! covered wherever they sit in the table.
//!
//! The names and documents of the policies spelled out here are the ones Elastic Load
//! Balancing publishes for its predefined policies ("Security policies" in the Application
//! Load Balancers Guide and in the Network Load Balancers Guide, the two documents this
//! operation's own model documentation points at).

use crate::catalog_reads::{describe, policy_name, reported_policies, reported_policy_names};
use crate::provisioning_loop::{emulator, first_text, members, p};

/// The predefined policies published for an HTTPS listener of an Application Load Balancer
/// only — the CNSA 2.0 generation, whose `SupportedLoadBalancerTypes` names `application`
/// and not `network`. Source: "Security policies" in the Application Load Balancers Guide.
///
/// `pub(crate)` because the suites that assert the catalogue's CONTENT
/// (`all/catalog_reads.rs`) and its FAMILIES (`all/ssl_policy_families.rs`) relate every
/// entry to the listener types it is published for, so one list serves all three.
pub(crate) const APPLICATION_ONLY_POLICIES: &[&str] = &[
    "ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07",
    "ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07",
];

/// The listener types the policy `name` is published for.
pub(crate) fn published_for(name: &str) -> Vec<String> {
    if APPLICATION_ONLY_POLICIES.contains(&name) {
        vec!["application".to_string()]
    } else {
        vec!["application".to_string(), "network".to_string()]
    }
}

#[tokio::test]
async fn each_policy_reports_the_listener_types_it_is_published_for() {
    let (router, _engine) = emulator();
    let whole = reported_policies(&describe(&router, "DescribeSSLPolicies", &[]).await);

    for member in &whole {
        let name = policy_name(member);
        let reported = members(member, "SupportedLoadBalancerTypes");
        let expected = published_for(&name);
        assert_eq!(
            reported, expected,
            "case {name:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn the_load_balancer_type_filter_reports_exactly_the_policies_that_support_it() {
    let (router, _engine) = emulator();
    let whole = reported_policies(&describe(&router, "DescribeSSLPolicies", &[]).await);

    // One row per value of `LoadBalancerTypeEnum`, plus the absent member: the filtered
    // read must report exactly the entries whose own `SupportedLoadBalancerTypes` carries
    // the stated value, in catalogue order, and the absent member filters nothing.
    for lb_type in ["application", "network", "gateway"] {
        let expected: Vec<String> = whole
            .iter()
            .filter(|member| {
                members(member, "SupportedLoadBalancerTypes").contains(&lb_type.to_string())
            })
            .map(|member| policy_name(member))
            .collect();
        let reply = describe(
            &router,
            "DescribeSSLPolicies",
            &[p("LoadBalancerType", lb_type)],
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {lb_type:?}: expected 200, got {} body {}",
            reply.status, reply.body
        );
        let reported = reported_policy_names(&reply);
        assert_eq!(
            reported, expected,
            "case {lb_type:?}: expected {expected:?}, got {reported:?}"
        );

        // A policy published for one listener type only is reported BY NAME whatever the
        // filter beside it: the two filters compose, so naming it under the type it does
        // not support reports nothing rather than refusing the call.
        for name in APPLICATION_ONLY_POLICIES {
            let case = format!("{name} under {lb_type}");
            let narrowed = describe(
                &router,
                "DescribeSSLPolicies",
                &[
                    p("Names.member.1", name),
                    p("LoadBalancerType", lb_type),
                ],
            )
            .await;
            assert_eq!(
                narrowed.status, 200,
                "case {case:?}: expected 200, got {} body {}",
                narrowed.status, narrowed.body
            );
            let want: Vec<String> = if published_for(name).contains(&lb_type.to_string()) {
                vec![(*name).to_string()]
            } else {
                Vec::new()
            };
            assert_eq!(
                reported_policy_names(&narrowed),
                want,
                "case {case:?}: expected {want:?}, got {:?}",
                reported_policy_names(&narrowed)
            );
        }
    }

    // `gateway` is the enum value no TLS listener exists for, so its catalogue is empty
    // while `application`'s is not — the filter narrows rather than reporting everything.
    let gateway = describe(
        &router,
        "DescribeSSLPolicies",
        &[p("LoadBalancerType", "gateway")],
    )
    .await;
    assert!(
        reported_policy_names(&gateway).is_empty(),
        "case gateway: expected no policy at all, got {:?}",
        reported_policy_names(&gateway)
    );
}

#[tokio::test]
async fn the_cnsa2_generation_is_published_with_its_suites_and_protocols() {
    let (router, _engine) = emulator();

    /// One expected document: the policy name, its protocol versions, and its ciphers in
    /// published preference order (`Cipher$Priority` is the 1-based position).
    type Row = (&'static str, &'static [&'static str], &'static [&'static str]);

    // The CNSA 2.0 generation, as the Application Load Balancers Guide publishes it: the
    // suite admits AES-256-GCM only, the shape decides the protocol versions, and the
    // interoperability step decides how many suites are offered.
    let rows: &[Row] = &[
        (
            "ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07",
            &["TLSv1.2", "TLSv1.3"],
            &[
                "TLS_AES_256_GCM_SHA384",
                "ECDHE-ECDSA-AES256-GCM-SHA384",
                "ECDHE-RSA-AES256-GCM-SHA384",
            ],
        ),
        (
            "ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07",
            &["TLSv1.3"],
            &["TLS_AES_256_GCM_SHA384"],
        ),
    ];

    for (name, protocols, ciphers) in rows {
        let reply = describe(
            &router,
            "DescribeSSLPolicies",
            &[p("Names.member.1", name)],
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {name:?}: expected 200 for a published policy, got {} body {}",
            reply.status, reply.body
        );
        let reported = reported_policies(&reply);
        assert_eq!(
            reported.len(),
            1,
            "case {name:?}: expected exactly that policy, got {reported:?}"
        );
        let member = &reported[0];

        assert_eq!(
            members(member, "SslProtocols"),
            protocols.to_vec(),
            "case {name:?}: expected {protocols:?}, got {:?}",
            members(member, "SslProtocols")
        );

        let reported_ciphers: Vec<(String, String)> = members(member, "Ciphers")
            .iter()
            .map(|cipher| {
                (
                    first_text(cipher, "Name").unwrap_or_default(),
                    first_text(cipher, "Priority").unwrap_or_default(),
                )
            })
            .collect();
        let expected_ciphers: Vec<(String, String)> = ciphers
            .iter()
            .enumerate()
            .map(|(index, cipher)| ((*cipher).to_string(), (index + 1).to_string()))
            .collect();
        assert_eq!(
            reported_ciphers, expected_ciphers,
            "case {name:?}: expected {expected_ciphers:?}, got {reported_ciphers:?}"
        );

        // This generation is published for an Application Load Balancer's HTTPS listener
        // only.
        assert_eq!(
            members(member, "SupportedLoadBalancerTypes"),
            vec!["application".to_string()],
            "case {name:?}: expected the application listener type only, got {:?}",
            members(member, "SupportedLoadBalancerTypes")
        );
    }
}
