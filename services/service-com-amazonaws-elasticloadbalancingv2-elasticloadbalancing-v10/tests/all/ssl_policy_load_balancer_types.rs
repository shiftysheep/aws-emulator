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
//! whose own `SupportedLoadBalancerTypes` carries that value — so a type no policy is
//! published for reports an empty catalogue rather than the whole one.
//!
//! The assertions below span the WHOLE catalogue (every entry, including the ones no issue
//! cited) and every value of the enum, rather than the one entry a recorded request named:
//! the filtered read is cross-checked against what the unfiltered read publishes for each
//! entry, wherever that entry sits in the table.
//!
//! The names and documents of the policies spelled out here are the ones Elastic Load
//! Balancing publishes for its predefined policies ("Security policies" in the Application
//! Load Balancers Guide and in the Network Load Balancers Guide, the two documents this
//! operation's own model documentation points at).

use crate::catalog_reads::{describe, policy_name, reported_policies, reported_policy_names};
use crate::provisioning_loop::{emulator, members, p};

/// The listener types the predefined policy `name` is published for: an HTTPS listener of an
/// Application Load Balancer and, for every generation but the CNSA 2.0 one, a TLS listener
/// of a Network Load Balancer as well. Source: "Security policies" in the Application Load
/// Balancers Guide and in the Network Load Balancers Guide — the CNSA 2.0 generation appears
/// in the first and in the second only for the listener types it names there.
///
/// `pub(crate)` because the suites that assert the catalogue's CONTENT
/// (`all/catalog_reads.rs`) and its FAMILIES (`all/ssl_policy_families.rs`) relate every
/// entry to the listener types it is published for, so one source serves all three. It stays
/// a function of the name so a generation published for one listener type only is expressed
/// here, in one place, rather than in each of those suites.
pub(crate) fn published_for(name: &str) -> Vec<String> {
    assert!(
        name.starts_with("ELBSecurityPolicy-"),
        "case {name:?}: expected a predefined policy name"
    );
    if name.contains("-CNSA2-") {
        return vec!["application".to_string()];
    }
    vec!["application".to_string(), "network".to_string()]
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

        // A policy is reported BY NAME whatever the filter beside it, and the two filters
        // compose: naming it under a type it does not support reports nothing rather than
        // refusing the call. Asserted on the first and the last entry of the catalogue, so
        // the row is not keyed to one position in the table.
        for name in whole
            .first()
            .into_iter()
            .chain(whole.last())
            .map(|member| policy_name(member))
        {
            let case = format!("{name} under {lb_type}");
            let narrowed = describe(
                &router,
                "DescribeSSLPolicies",
                &[
                    p("Names.member.1", &name),
                    p("LoadBalancerType", lb_type),
                ],
            )
            .await;
            assert_eq!(
                narrowed.status, 200,
                "case {case:?}: expected 200, got {} body {}",
                narrowed.status, narrowed.body
            );
            let want: Vec<String> = if published_for(&name).contains(&lb_type.to_string()) {
                vec![name.clone()]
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
