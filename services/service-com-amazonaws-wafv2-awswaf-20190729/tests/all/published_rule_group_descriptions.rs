// SPDX-License-Identifier: CC0-1.0

//! The ROSTER of managed rule groups the Amazon Web Services Managed Rules catalogue
//! has to publish, end to end over the wire.
//!
//! The rule asserted here: the catalogue this service publishes holds one entry per
//! rule group that vendor offers — so a group the published list names is
//! discoverable from `ListAvailableManagedRuleGroups`, describes itself through
//! `DescribeManagedRuleGroup` with the capacity the published list states for it, and
//! is reported as a managed product by `DescribeAllManagedProducts`. A group missing
//! from the catalogue is reachable through none of the three, and a
//! `ManagedRuleGroupStatement` naming it is refused as a resource that does not
//! exist.
//!
//! This suite pins MEMBERSHIP and the published capacity as literals, which is what
//! no catalogue-driven suite can assert: a table composed from
//! `MANAGED_RULE_GROUP_CATALOGUE` says nothing about a group the catalogue forgot.
//! The publisher's own description sentences are pinned by
//! [`crate::published_managed_rule_catalog`], which groups are offered in named
//! versions by [`crate::managed_rule_group_versioning`], and running every catalogued
//! group from a web ACL by [`crate::managed_rule_groups`]; none of those is repeated
//! here.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::Waf;

/// The vendor that publishes these groups (`ManagedRuleGroupSummary$VendorName`),
/// written out here rather than imported so the table does not restate the code under
/// test.
const AWS_VENDOR: &str = "AWS";

/// Groups the published list names, each with the web ACL capacity that list states
/// for running it.
///
/// Source: the WAF Developer Guide's "AWS Managed Rules rule groups list" — each
/// entry's `Name` and its "Capacity units required" (WCU) column, which is what
/// `DescribeManagedRuleGroupResponse$Capacity` reports ("the web ACL capacity units
/// (WCUs) required for this rule group").
///
/// The rows span the published families rather than one cited entry: a baseline rule
/// set, a use-case-specific one, an IP-address-list group its vendor keeps up to date
/// in place, and three intelligent-threat-mitigation groups — among them the API
/// security group, whose detections are JSON-web-token constructs and client
/// behaviour, and the AI security group, which inspects model traffic. They differ in
/// capacity as well as in family, so a catalogue that priced every group alike would
/// fail here.
const PUBLISHED_ROSTER: &[(&str, i64)] = &[
    ("AWSManagedRulesCommonRuleSet", 700),
    ("AWSManagedRulesSQLiRuleSet", 200),
    ("AWSManagedRulesAnonymousIpList", 50),
    ("AWSManagedRulesAntiDDoSRuleSet", 50),
    ("AWSManagedRulesAPISecurityRuleSet", 50),
    ("AWSManagedRulesAISecurityRuleSet", 50),
];

/// The summary `ListAvailableManagedRuleGroups` lists for `name`, or `None` when the
/// listing holds no group under that name.
fn listed_summary(response: &Value, name: &str) -> Option<Value> {
    response["ManagedRuleGroups"]
        .as_array()?
        .iter()
        .find(|summary| summary["Name"] == json!(name))
        .cloned()
}

/// The product `DescribeAllManagedProducts` reports for the group `name`, or `None`
/// when the report holds none.
fn reported_product(response: &Value, name: &str) -> Option<Value> {
    response["ManagedProducts"]
        .as_array()?
        .iter()
        .find(|product| product["ManagedRuleSetName"] == json!(name))
        .cloned()
}

/// RULE: every group the published list names is in the catalogue, so the listing
/// offers it and the describe answers the capacity its publisher states for it.
///
/// One row per group in [`PUBLISHED_ROSTER`], crossed with both declared scopes — a
/// managed rule group is its vendor's publication and a scope is only the namespace a
/// request is made in, so neither the presence of a group nor its published capacity
/// may differ between the two.
#[tokio::test]
async fn every_group_the_published_list_names_is_offered_and_priced_as_published() {
    // Rows that all carried one capacity would be satisfied by a catalogue that
    // priced every group the same.
    assert!(
        PUBLISHED_ROSTER
            .iter()
            .any(|(_, capacity)| *capacity != PUBLISHED_ROSTER[0].1),
        "the table must span more than one published capacity, got {PUBLISHED_ROSTER:?}"
    );

    let waf = Waf::new();
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let listed = waf
            .ok("ListAvailableManagedRuleGroups", json!({ "Scope": scope }))
            .await;
        for (name, capacity) in PUBLISHED_ROSTER {
            let case = format!("{scope}/{name}");
            let summary = listed_summary(&listed, name).unwrap_or_else(|| {
                panic!("case {case:?}: the published group must be listed, got {listed}")
            });
            assert_eq!(
                summary["VendorName"],
                json!(AWS_VENDOR),
                "case {case:?}: expected the publishing vendor {AWS_VENDOR:?}, got \
                 {summary}"
            );

            let described = waf
                .ok(
                    "DescribeManagedRuleGroup",
                    json!({ "Scope": scope, "VendorName": AWS_VENDOR, "Name": name }),
                )
                .await;
            assert_eq!(
                described["Capacity"],
                json!(capacity),
                "case {case:?}: expected the published capacity {capacity}, got {}",
                described["Capacity"]
            );
            assert!(
                described["Rules"]
                    .as_array()
                    .is_some_and(|rules| !rules.is_empty()),
                "case {case:?}: a published group reports the rules it runs, got \
                 {described}"
            );
        }
    }
}

/// RULE, from the other reader of the same catalogue: a group the published list
/// names is reported as a managed PRODUCT, under the vendor that publishes it and the
/// identifier that product is published under.
///
/// One row per group in [`PUBLISHED_ROSTER`], crossed with both scopes: a group only
/// the listing knew about would leave a client that discovers products empty-handed.
#[tokio::test]
async fn every_group_the_published_list_names_is_reported_as_a_managed_product() {
    let waf = Waf::new();
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let products = waf
            .ok("DescribeAllManagedProducts", json!({ "Scope": scope }))
            .await;
        for (name, _) in PUBLISHED_ROSTER {
            let case = format!("{scope}/{name}");
            let product = reported_product(&products, name).unwrap_or_else(|| {
                panic!("case {case:?}: the published group must be reported as a product")
            });
            assert_eq!(
                product["VendorName"],
                json!(AWS_VENDOR),
                "case {case:?}: expected the publishing vendor {AWS_VENDOR:?}, got \
                 {product}"
            );
            assert!(
                product["ProductId"]
                    .as_str()
                    .is_some_and(|id| !id.trim().is_empty()),
                "case {case:?}: a reported product carries the identifier it is \
                 published under, got {product}"
            );
        }
    }
}
