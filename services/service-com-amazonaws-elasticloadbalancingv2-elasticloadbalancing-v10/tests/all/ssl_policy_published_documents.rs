// SPDX-License-Identifier: CC0-1.0

//! The DOCUMENT `DescribeSSLPolicies` reports for a predefined security policy, spelled out
//! per entry — including a generation published for ONE listener type.
//!
//! `DescribeSSLPolicies` "Describes the specified policies or all policies used for SSL
//! negotiation" (`smithy_query(query="doc",shape="DescribeSSLPolicies")`) and `SslPolicy`
//! carries `Name`, `SslProtocols`, `Ciphers` and `SupportedLoadBalancerTypes`, with
//! `SupportedLoadBalancerTypes` "The supported load balancers"
//! (`smithy_query(query="shape",shape="SslPolicy")`). The model enumerates no policy, so the
//! rule is: the catalogue reports every predefined policy Elastic Load Balancing publishes,
//! each carrying its own published protocol versions, its own ciphers in their published
//! priority order and its own listener types — and `LoadBalancerType`, "The type of load
//! balancer. The default lists the SSL policies for all load balancers"
//! (`smithy_query(query="operation",operation="DescribeSSLPolicies")`), reports exactly the
//! entries whose own `SupportedLoadBalancerTypes` carries the stated value, so a generation
//! published for an Application Load Balancer's HTTPS listener alone is out of the
//! `network` catalogue while still being in the unfiltered one.
//!
//! The rows below differ along what the rule generalises over: the generation (a
//! forward-secrecy one, a post-quantum one, the CNSA 2.0 one), the protocol versions
//! (TLS 1.2 only, TLS 1.2 with TLS 1.3, TLS 1.3 alone), the length of the cipher list (one,
//! two, three and four suites) and the listener types the entry is published for (both, and
//! an Application Load Balancer's alone). Two of the rows name entries no issue cited.
//!
//! The names and the documents are the ones Elastic Load Balancing publishes for its
//! predefined policies ("Security policies" in the Application Load Balancers Guide and in
//! the Network Load Balancers Guide, the two documents this operation's own model
//! documentation points at).

use crate::catalog_reads::{
    describe, policy_name, reported_ciphers, reported_policies, reported_policy_names,
};
use crate::provisioning_loop::{emulator, members, p};

/// One published policy, spelled out: its name, the protocol versions it negotiates, its
/// ciphers in the published priority order, and the listener types it is published for.
struct Published {
    name: &'static str,
    protocols: &'static [&'static str],
    ciphers: &'static [&'static str],
    load_balancer_types: &'static [&'static str],
}

/// The rows. Source: "Security policies" in the Application Load Balancers Guide and in the
/// Network Load Balancers Guide.
const ROWS: &[Published] = &[
    // An entry of the CNSA 2.0 generation that negotiates TLS 1.2 as well, published for an
    // Application Load Balancer's HTTPS listener only.
    Published {
        name: "ELBSecurityPolicy-TLS13-1-2-CNSA2-INTEROP2-FIPS-PQ-2026-07",
        protocols: &["TLSv1.2", "TLSv1.3"],
        ciphers: &[
            "TLS_AES_256_GCM_SHA384",
            "ECDHE-ECDSA-AES256-GCM-SHA384",
            "ECDHE-RSA-AES256-GCM-SHA384",
        ],
        load_balancer_types: &["application"],
    },
    // The TLS-1.3-only entry of that generation: one suite, one protocol version.
    Published {
        name: "ELBSecurityPolicy-TLS13-1-3-CNSA2-INTEROP1-FIPS-PQ-2026-07",
        protocols: &["TLSv1.3"],
        ciphers: &["TLS_AES_256_GCM_SHA384"],
        load_balancer_types: &["application"],
    },
    // An entry of the post-quantum generation, published for both TLS listener types.
    Published {
        name: "ELBSecurityPolicy-TLS13-1-3-FIPS-PQ-2025-09",
        protocols: &["TLSv1.3"],
        ciphers: &["TLS_AES_128_GCM_SHA256", "TLS_AES_256_GCM_SHA384"],
        load_balancer_types: &["application", "network"],
    },
    // And one of the generation that predates TLS 1.3, whose list leads with AES-128.
    Published {
        name: "ELBSecurityPolicy-FS-1-2-Res-2020-10",
        protocols: &["TLSv1.2"],
        ciphers: &[
            "ECDHE-ECDSA-AES128-GCM-SHA256",
            "ECDHE-RSA-AES128-GCM-SHA256",
            "ECDHE-ECDSA-AES256-GCM-SHA384",
            "ECDHE-RSA-AES256-GCM-SHA384",
        ],
        load_balancer_types: &["application", "network"],
    },
];

/// Every value of `LoadBalancerTypeEnum`
/// (`smithy_query(query="shape",shape="LoadBalancerTypeEnum")`).
const LOAD_BALANCER_TYPES: &[&str] = &["application", "network", "gateway"];

/// What this suite asserts about one reported member: its protocols, its ciphers with their
/// priorities, and its listener types.
fn document(member: &str) -> (Vec<String>, Vec<(String, String)>, Vec<String>) {
    (
        members(member, "SslProtocols"),
        reported_ciphers(member),
        members(member, "SupportedLoadBalancerTypes"),
    )
}

/// The row's own document, in the same form.
fn expected(row: &Published) -> (Vec<String>, Vec<(String, String)>, Vec<String>) {
    (
        row.protocols
            .iter()
            .map(|protocol| (*protocol).to_string())
            .collect(),
        row.ciphers
            .iter()
            .enumerate()
            .map(|(index, name)| ((*name).to_string(), (index + 1).to_string()))
            .collect(),
        row.load_balancer_types
            .iter()
            .map(|lb_type| (*lb_type).to_string())
            .collect(),
    )
}

#[tokio::test]
async fn every_published_policy_reports_its_own_document() {
    let (router, _engine) = emulator();
    let whole = reported_policies(&describe(&router, "DescribeSSLPolicies", &[]).await);

    for row in ROWS {
        let name = row.name;
        let member = whole
            .iter()
            .find(|member| policy_name(member) == name)
            .unwrap_or_else(|| {
                panic!(
                    "case {name:?}: expected it in the unfiltered catalogue, got {:?}",
                    whole.iter().map(|m| policy_name(m)).collect::<Vec<_>>()
                )
            });
        let reported = document(member);
        assert_eq!(
            reported,
            expected(row),
            "case {name:?}: expected {:?}, got {reported:?}",
            expected(row)
        );

        // Asked for BY NAME it is the same document: the catalogue is one table, not a
        // second answer per filter.
        let one = describe(
            &router,
            "DescribeSSLPolicies",
            &[p("Names.member.1", name)],
        )
        .await;
        assert_eq!(
            one.status, 200,
            "case {name:?}: expected 200 by name, got {} body {}",
            one.status, one.body
        );
        let by_name = reported_policies(&one);
        assert_eq!(
            by_name.len(),
            1,
            "case {name:?}: expected exactly that policy, got {by_name:?}"
        );
        assert_eq!(
            document(&by_name[0]),
            reported,
            "case {name:?}: expected the catalogue's document by name, got {}",
            one.body
        );
    }
}

#[tokio::test]
async fn the_load_balancer_type_filter_selects_on_each_entrys_own_types() {
    let (router, _engine) = emulator();

    for row in ROWS {
        let name = row.name;
        for lb_type in LOAD_BALANCER_TYPES {
            let case = format!("{name} under {lb_type}");
            let published = row.load_balancer_types.contains(lb_type);

            // The whole catalogue narrowed to this type carries the entry exactly when the
            // entry itself is published for it.
            let filtered = describe(
                &router,
                "DescribeSSLPolicies",
                &[p("LoadBalancerType", lb_type)],
            )
            .await;
            assert_eq!(
                filtered.status, 200,
                "case {case:?}: expected 200, got {} body {}",
                filtered.status, filtered.body
            );
            let narrowed = reported_policy_names(&filtered);
            assert_eq!(
                narrowed.contains(&name.to_string()),
                published,
                "case {case:?}: expected reported={published}, got {narrowed:?}"
            );

            // And the two filters compose: the entry named under a type it is not published
            // for is reported by nothing, rather than refused or reported anyway.
            let both = describe(
                &router,
                "DescribeSSLPolicies",
                &[p("Names.member.1", name), p("LoadBalancerType", lb_type)],
            )
            .await;
            assert_eq!(
                both.status, 200,
                "case {case:?}: expected 200, got {} body {}",
                both.status, both.body
            );
            let want: Vec<String> = if published {
                vec![name.to_string()]
            } else {
                Vec::new()
            };
            assert_eq!(
                reported_policy_names(&both),
                want,
                "case {case:?}: expected {want:?}, got {:?}",
                reported_policy_names(&both)
            );
        }
    }
}
