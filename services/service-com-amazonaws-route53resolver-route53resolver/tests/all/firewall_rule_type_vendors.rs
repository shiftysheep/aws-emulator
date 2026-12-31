// SPDX-License-Identifier: CC0-1.0

//! `ListFirewallRuleTypes`: the Amazon Web Services Marketplace sellers whose
//! partner threat-protection feeds the rule-type catalog publishes.
//!
//! The rule under test is the one `SubscriptionInfo` states: a
//! `PartnerThreatProtection` definition is published by ONE Marketplace seller
//! and reports that seller as `VendorName`, that seller's own Marketplace
//! product as `ProductId` — "use this value to verify or manage the calling
//! account's subscription" — the seller and the product in `DisplayName`, and
//! the seller as what powers the feed in `Description`. So the variant is
//! reported seller by seller, every feed of a seller contiguous, and the whole
//! variant precedes the variants Amazon Web Services manage, whose definitions
//! carry no `SubscriptionInfo` at all.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use service_com_amazonaws_route53resolver_route53resolver::state::{
    partner_product_vendor, FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
};

use super::harness::{emulator, ok, string_member, Emulator};

/// The whole catalog, as one unfiltered call reports it.
async fn whole_catalog(router: &Emulator) -> Vec<Value> {
    let body = ok(
        router,
        "ListFirewallRuleTypes",
        json!({ "MaxResults": 100 }),
    )
    .await;
    body.get("FirewallRuleTypes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRuleTypes, got {body}"))
}

/// The feeds the service's catalog publishes, each as the whole definition the
/// listing reports for it, stated here as the published set itself rather than
/// read back out of the table the handler serves from — so a seller or a feed
/// dropped from that table is a failure here and not a quietly smaller catalog.
///
/// The rows are `(VendorName, ProductId, Value, DisplayName)`; the `RuleType`
/// and the `Description` follow from the seller, and are asserted as such
/// below. Their source is the service's own published catalog: the model
/// enumerates no seller and no feed
/// (`smithy_query(query="shape",shape="SubscriptionInfo,PartnerValue")` documents
/// the members and names one seller as an example only), so this table is the
/// catalog Route 53 Resolver serves, seller by seller.
const PUBLISHED_FEEDS: &[(&str, &str, &str, &str)] = &[
    (
        "Infoblox",
        "prod-hj7btqc2xlacw",
        "INFOBLOX_INFORMATIONAL",
        "Infoblox - Informational",
    ),
    (
        "Infoblox",
        "prod-hj7btqc2xlacw",
        "INFOBLOX_LOW_RISK",
        "Infoblox - Low Risk",
    ),
    (
        "Infoblox",
        "prod-hj7btqc2xlacw",
        "INFOBLOX_MEDIUM_RISK",
        "Infoblox - Medium Risk",
    ),
    (
        "Infoblox",
        "prod-hj7btqc2xlacw",
        "INFOBLOX_HIGH_RISK",
        "Infoblox - High Risk",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_DYNAMIC_DNS_HOSTED_DOMAINS",
        "Palo Alto Networks - Dynamic DNS Hosted Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_PARKED_DOMAINS",
        "Palo Alto Networks - Parked Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_PROXY_AVOIDANCE_AND_ANONYMIZERS",
        "Palo Alto Networks - Proxy Avoidance and Anonymizers",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_AD_TRACKING_DOMAINS",
        "Palo Alto Networks - Ad Tracking Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_NEWLY_REGISTERED_DOMAINS",
        "Palo Alto Networks - Newly Registered Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_GRAYWARE_DOMAINS",
        "Palo Alto Networks - Grayware Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_HIJACKED_DOMAINS",
        "Palo Alto Networks - Hijacked Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_MALWARE_DOMAINS",
        "Palo Alto Networks - Malware Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_PHISHING_DOMAINS",
        "Palo Alto Networks - Phishing Domains",
    ),
    (
        "Palo Alto Networks",
        "prod-mc6bdgaeu2tfm",
        "PANW_COMMAND_AND_CONTROL_DOMAINS",
        "Palo Alto Networks - Command and Control Domains",
    ),
];

/// The whole published set is served: every feed of every seller the catalog
/// publishes is reported, with the seller and the product that publish it, and
/// the variant carries no feed beyond them.
///
/// The rows span the two sellers and all of their feeds, so what varies between
/// them is the seller, the product and the feed; the expectations are the
/// published set and not the table the handler reads, so a feed that stops being
/// published fails here.
#[tokio::test]
async fn the_whole_published_set_of_feeds_is_served() {
    let router = emulator();
    let definitions = whole_catalog(&router).await;

    for (vendor_name, product_id, value, display_name) in PUBLISHED_FEEDS {
        let case = format!("{vendor_name} / {value}");
        let expected = json!({
            "RuleType": FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
            "Value": value,
            "DisplayName": display_name,
            "Description": format!("Threat protection powered by {vendor_name}"),
            "SubscriptionInfo": { "VendorName": vendor_name, "ProductId": product_id },
        });
        let reported = definitions
            .iter()
            .find(|definition| string_member(definition, "Value") == *value)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the catalog must publish the feed, got {definitions:?}")
            });
        assert_eq!(
            reported, &expected,
            "case {case:?}: expected {expected}, got {reported}"
        );
    }

    let served: Vec<String> = definitions
        .iter()
        .filter(|definition| {
            string_member(definition, "RuleType") == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION
        })
        .map(|definition| string_member(definition, "Value"))
        .collect();
    assert_eq!(
        served,
        PUBLISHED_FEEDS
            .iter()
            .map(|(_, _, value, _)| (*value).to_string())
            .collect::<Vec<_>>(),
        "the variant must report the published feeds and no others, got {served:?}"
    );
}

/// The whole `PartnerThreatProtection` block leads the catalog and the variants
/// Amazon Web Services manage follow it, each of those carrying no
/// `SubscriptionInfo` — and the seller a served feed reports is the seller the
/// service places that feed with, so what the listing publishes and what a rule
/// naming a feed is resolved against are one reading.
///
/// (The `RuleType` filter's own selection of this block is asserted in
/// [`super::firewall_rule_types`], which owns the filter's rule.)
#[tokio::test]
async fn the_partner_block_leads_the_catalog_and_the_managed_variants_follow() {
    let router = emulator();
    let definitions = whole_catalog(&router).await;

    let variants: Vec<String> = definitions
        .iter()
        .map(|definition| string_member(definition, "RuleType"))
        .collect();
    let feeds = PUBLISHED_FEEDS.len();
    assert!(
        variants.len() > feeds,
        "the catalog must publish the managed variants beside the feeds, got {variants:?}"
    );
    assert!(
        variants
            .iter()
            .take(feeds)
            .all(|variant| variant.as_str() == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
        "the whole partner block must precede the managed variants, got {variants:?}"
    );
    assert!(
        variants
            .iter()
            .skip(feeds)
            .all(|variant| variant.as_str() != FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
        "no feed may follow a managed definition, got {variants:?}"
    );
    for definition in definitions.iter().skip(feeds) {
        assert_eq!(
            definition.get("SubscriptionInfo"),
            None,
            "case {:?}: a variant Amazon Web Services manages carries no SubscriptionInfo, got \
             {definition}",
            string_member(definition, "Value")
        );
    }

    for definition in definitions.iter().take(feeds) {
        let value = string_member(definition, "Value");
        let reported = definition
            .get("SubscriptionInfo")
            .map(|subscription| string_member(subscription, "VendorName"));
        let placed = partner_product_vendor(&value).map(|(vendor, _)| vendor.vendor_name.to_string());
        assert_eq!(
            reported, placed,
            "case {value:?}: the seller a feed is reported under must be the seller the service \
             places it with, got {reported:?}"
        );
    }
}
