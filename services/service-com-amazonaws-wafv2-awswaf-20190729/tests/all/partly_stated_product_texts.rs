// SPDX-License-Identifier: CC0-1.0

//! A managed product whose publisher's DISPLAY TEXTS are only partly stated, end to end
//! over the wire.
//!
//! The rule asserted here: the managed-product catalogue carries one descriptor per
//! product each publisher publishes — `DescribeAllManagedProducts` "provides high-level
//! information for the Amazon Web Services Managed Rules rule groups and Amazon Web
//! Services Marketplace managed rule groups" and `DescribeManagedProductsByVendor` the
//! same "for the managed rule groups owned by a specific vendor" (both operations' own
//! docs) — and each descriptor carries the members a source available to the catalogue
//! states for that product and no others. `ProductTitle` ("the display name for the
//! managed rule group") and `ProductDescription` ("a short description of the managed
//! rule group") are optional members of `ManagedProductDescriptor`, constrained only
//! once present (`@length min 1`, `@pattern \S`;
//! `smithy_query(query="shape",shape="ManagedProductDescriptor")`), so a product whose
//! publisher's text no source states is REPORTED without that member rather than
//! dropped from the catalogue a subscriber discovers it on or reported with a text
//! nobody published.
//!
//! The rows span what the rule generalises over — the three forms a published
//! descriptor's texts take: both texts stated, the display name alone stated, and
//! neither stated — crossed with the two `Scope` namespaces and the two operations that
//! report a managed product. Each row is a CITED descriptor, written out here rather
//! than read back out of the catalogue under test. The second table is the whole
//! catalogue of both vendor families, asserting the same rule as a property: a text
//! member is reported exactly where its publisher's value is stated and nowhere else.
//!
//! The sibling suites assert the shape of the whole report
//! ([`crate::managed_products`]), what one descriptor carries
//! ([`crate::managed_product_catalog_data`]), the per-seller view
//! ([`crate::marketplace_seller_families`]) and that a summary is never the display name
//! standing in for one ([`crate::managed_product_summary_text`]); what this one adds is
//! the product published with less text than its siblings.
//!
//! Every call goes through the router's front door (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), the same door an SDK uses.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    MANAGED_RULE_GROUP_CATALOGUE, MARKETPLACE_MANAGED_PRODUCT_CATALOGUE,
};

use crate::managed_products::{product_of, reported};
use crate::web_acl_lifecycle::Waf;

/// The two namespaces a request can be made in (`Scope`'s declared values), which both
/// tables cross: a managed product is a vendor's publication, so the same products are
/// reported in either.
const SCOPES: [&str; 2] = ["REGIONAL", "CLOUDFRONT"];

/// The two display-text members under test, each optional in the model.
const TEXT_MEMBERS: [&str; 2] = ["ProductTitle", "ProductDescription"];

/// Every descriptor the operation `describe` reports in `scope`, for the request body
/// that operation takes.
async fn described(waf: &Waf, describe: &str, scope: &str, vendor: Option<&str>) -> Vec<Value> {
    let mut request = json!({ "Scope": scope });
    if let Some(vendor) = vendor {
        request["VendorName"] = json!(vendor);
    }
    reported(&waf.ok(describe, request).await)
}

/// The whole descriptor each cited product is published with: one row per form the
/// publisher's display texts take.
///
/// The first row is a listing a source states both texts of, the second one it states
/// the display name of and no summary, and the third one it states neither text of —
/// and that third row is the only listing of its seller, so a catalogue that dropped a
/// product for want of its texts would report that seller not at all. Every row carries
/// the identity its publisher publishes the product under: the pair that identifies the
/// rule group, the identifier the seller assigns the product, the address of its product
/// page and the value published where a seller announces no changes for a product.
fn cited_products() -> Vec<Value> {
    vec![
        json!({
            "VendorName": "Imperva",
            "ManagedRuleSetName": "Imperva-IP-Reputation",
            "ProductId": "fc714dc4-09c5-4a5d-bbf5-122d55785bc0",
            "ProductLink": "https://aws.amazon.com/marketplace/pp/B07784QN39",
            "ProductTitle": "Imperva - Managed Rules for IP Reputation on AWS WAF",
            "ProductDescription": "Imperva's Managed Rules for IP Reputation allow you \
                 to take a proactive approach to threat prevention and security \
                 management by providing an extensive IP whitelist/blacklist that is \
                 regularly monitored and updated.",
            "SnsTopicArn": "n/a",
            "IsVersioningSupported": false,
            "IsAdvancedManagedRuleSet": false,
        }),
        json!({
            "VendorName": "F5",
            "ManagedRuleSetName": "OWASP_Managed",
            "ProductId": "b2430cdc-707c-418d-b253-871f4c0bd53d",
            "ProductLink": "https://aws.amazon.com/marketplace/pp/B077PJGPWH",
            "ProductTitle": "Web Exploits OWASP Rules",
            "SnsTopicArn": "n/a",
            "IsVersioningSupported": false,
            "IsAdvancedManagedRuleSet": false,
        }),
        json!({
            "VendorName": "ThreatSTOP",
            "ManagedRuleSetName": "Managed_ITAR_OFAC",
            "ProductId": "7cd28b45-fb89-4438-a5e9-4cce76c65a09",
            "ProductLink": "https://aws.amazon.com/marketplace/pp/B08LKGCTCB",
            "SnsTopicArn": "n/a",
            "IsVersioningSupported": false,
            "IsAdvancedManagedRuleSet": false,
        }),
    ]
}

/// Every cited product is reported with the whole descriptor it is published with — the
/// members its publisher's catalogue entry is stated to carry, and no member for a text
/// no source states — by both describes and in both namespaces.
#[tokio::test]
async fn a_product_is_reported_with_exactly_the_texts_its_publisher_states() {
    let cited = cited_products();
    // The rows only span the class if they really differ in how much text is stated.
    let stated: Vec<usize> = cited
        .iter()
        .map(|product| {
            TEXT_MEMBERS
                .iter()
                .filter(|member| product.get(*member).is_some())
                .count()
        })
        .collect();
    assert_eq!(
        stated,
        vec![2, 1, 0],
        "the cited rows must span both texts stated, the display name alone and \
         neither, got {stated:?}"
    );

    let waf = Waf::new();
    for scope in SCOPES {
        for published in &cited {
            let vendor = published["VendorName"].as_str().unwrap_or_default();
            let name = published["ManagedRuleSetName"].as_str().unwrap_or_default();
            for describe in [
                "DescribeAllManagedProducts",
                "DescribeManagedProductsByVendor",
            ] {
                let case = format!("{scope}/{describe}/{vendor}/{name}");
                let vendor_filter = (describe == "DescribeManagedProductsByVendor").then_some(vendor);
                let reported = described(&waf, describe, scope, vendor_filter).await;
                let Some(product) = product_of(&reported, vendor, name) else {
                    panic!("case {case:?}: this published product must be reported, got {reported:?}");
                };
                assert_eq!(
                    product, published,
                    "case {case:?}: expected the descriptor this product is published \
                     with, got {product}"
                );
                // A text no source states is left OUT: not an empty string, and not
                // another member's text standing in for it.
                for member in TEXT_MEMBERS {
                    if published.get(member).is_some() {
                        continue;
                    }
                    assert!(
                        product[member].is_null(),
                        "case {case:?}: {member} is left out where its publisher's text \
                         is not stated, got {product}"
                    );
                }
            }
        }
    }
}

/// The same rule as a property over the WHOLE catalogue: a descriptor carries a display
/// text exactly where the catalogue states one for that product, carries it verbatim,
/// and carries none where the catalogue states none — in both namespaces.
///
/// One row per published product of either vendor family, so the rows span every
/// Marketplace seller's listings and the Amazon Web Services Managed Rules family, whose
/// every entry is published with both texts.
#[tokio::test]
async fn a_text_member_is_reported_exactly_where_its_publisher_states_one() {
    // Both forms must be in the catalogue for the property to be worth asserting: a
    // listing the catalogue states a summary of and one it does not.
    let unsummarised = MARKETPLACE_MANAGED_PRODUCT_CATALOGUE
        .iter()
        .filter(|listing| listing.product_description.is_none())
        .count();
    assert!(
        unsummarised > 0 && unsummarised < MARKETPLACE_MANAGED_PRODUCT_CATALOGUE.len(),
        "the catalogue must publish listings of both forms for this property to span \
         the class, got {unsummarised} of {} with no stated summary",
        MARKETPLACE_MANAGED_PRODUCT_CATALOGUE.len()
    );

    let waf = Waf::new();
    for scope in SCOPES {
        let all = described(&waf, "DescribeAllManagedProducts", scope, None).await;
        for listing in MARKETPLACE_MANAGED_PRODUCT_CATALOGUE {
            let vendor = listing.seller.vendor_name;
            let name = listing.managed_rule_set_name;
            let case = format!("{scope}/{vendor}/{name}");
            let Some(product) = product_of(&all, vendor, name) else {
                panic!("case {case:?}: this seller's listing must be reported, got {all:?}");
            };
            for (member, stated) in [
                ("ProductTitle", listing.product_title),
                ("ProductDescription", listing.product_description),
            ] {
                assert_eq!(
                    product[member].as_str(),
                    stated,
                    "case {case:?}: expected {member} to carry the publisher's stated \
                     text {stated:?}, got {product}"
                );
            }
        }

        // The contrast family: the Amazon Web Services Managed Rules catalogue states
        // both texts of every entry, so none of those descriptors leaves either out.
        for group in MANAGED_RULE_GROUP_CATALOGUE {
            let case = format!("{scope}/{}/{}", group.vendor_name, group.name);
            let Some(product) = product_of(&all, group.vendor_name, group.name) else {
                panic!("case {case:?}: the published rule set must be reported, got {all:?}");
            };
            assert_eq!(
                (
                    product["ProductTitle"].as_str(),
                    product["ProductDescription"].as_str()
                ),
                (Some(group.product_title), Some(group.product_description)),
                "case {case:?}: expected both published texts of this rule set, got \
                 {product}"
            );
        }
    }
}
