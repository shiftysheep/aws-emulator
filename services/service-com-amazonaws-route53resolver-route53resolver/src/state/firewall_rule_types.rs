// SPDX-License-Identifier: CC0-1.0

//! The rule-type variants and values DNS Firewall publishes for the
//! `FirewallRuleType` of a rule: the catalog `ListFirewallRuleTypes` reports,
//! and which the operations that write a rule admit a value out of.
//!
//! A rule-type definition belongs to the SERVICE and not to the account that
//! reads it, exactly as a published domain list does
//! ([`ManagedFirewallDomainList`]): no request creates one, nothing an account
//! does changes one, and every member a response reports for one is computed
//! from its catalog entry. So the definitions live here as a published catalog
//! rather than as stored records, and the ONE catalog is what the listing
//! reports and what a rule's value is checked against — a value the listing
//! reports is a value a rule can be created with, and a value it does not
//! report is refused ([`unpublished_rule_type_value`]).

use super::*;
use crate::ops::types::{FirewallRuleTypeDefinition, SubscriptionInfo};

/// `RuleType` of a definition whose value is one of the content categories
/// Amazon Web Services manages, from `RuleTypeName`'s doc
/// (`smithy_query(query="shape",shape="RuleTypeName")`): "Known values are
/// `FirewallAdvancedContentCategory`, `FirewallAdvancedThreatCategory`,
/// `DnsThreatProtection`, and `PartnerThreatProtection`". Each name is also the
/// `FirewallRuleType` union member that carries that variant's value.
pub const FIREWALL_RULE_TYPE_CONTENT_CATEGORY: &str = "FirewallAdvancedContentCategory";

/// `RuleType` of a definition whose value is one of the advanced threat
/// categories Amazon Web Services manages, from the same doc.
pub const FIREWALL_RULE_TYPE_THREAT_CATEGORY: &str = "FirewallAdvancedThreatCategory";

/// `RuleType` of a definition whose value is one of the built-in DNS Firewall
/// Advanced threat detectors, from the same doc.
pub const FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION: &str = "DnsThreatProtection";

/// `RuleType` of a definition whose value is a third-party threat-protection
/// product, from the same doc.
pub const FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION: &str = "PartnerThreatProtection";

/// The variants the catalog PUBLISHES definitions for, in the order the
/// operation's doc states them
/// (`smithy_query(query="doc",shape="ListFirewallRuleTypes")`): "The supported
/// `RuleType` filter values are `FirewallAdvancedContentCategory`,
/// `FirewallAdvancedThreatCategory`, `DnsThreatProtection`, and
/// `PartnerThreatProtection`."
///
/// The `AutoAllowlist` member of `FirewallRuleType` is deliberately NOT among
/// them: "This operation doesn't return the `AutoAllowlist` variant. Configure
/// an AutoAllowlist rule with `AutoAllowlistConfig`."
///
/// These are the variants the catalog HAS, not a vocabulary a `RuleType` filter
/// is checked against: the filter's shape is a plain string bounded only by
/// `@length` 0..128 (`smithy_query(query="shape",shape="RuleTypeName")`), so a
/// well-formed value naming none of them selects nothing and is reported as an
/// empty page.
pub const FIREWALL_RULE_TYPE_NAMES: &[&str] = &[
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
    FIREWALL_RULE_TYPE_THREAT_CATEGORY,
    FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
    FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
];

/// The order the catalog REPORTS its variants in, which is not the order the
/// operation's doc states the filter values in: the variant backed by an
/// external subscription leads the catalog, and the variants Amazon Web
/// Services manages follow it in the doc's order.
///
/// Held here as the one reading of the catalog's order, because an offset a
/// cursor carries indexes into the collection reported in exactly this order
/// ([`published_firewall_rule_types`]).
pub const FIREWALL_RULE_TYPE_CATALOG_ORDER: &[&str] = &[
    FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
    FIREWALL_RULE_TYPE_THREAT_CATEGORY,
    FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION,
];

/// The content categories DNS Firewall publishes for the
/// `FirewallAdvancedContentCategory` variant: "the identifier of an Amazon Web
/// Services-managed content category (for example, `VIOLENCE_AND_HATE_SPEECH`)"
/// (`smithy_query(query="shape",shape="FirewallAdvancedContentCategoryValue")`,
/// which names the one the model itself carries).
///
/// The categories are the SERVICE's and the same for every account, and the
/// only place the service publishes them is this listing — "to retrieve the
/// list of available content categories, call `ListFirewallRuleTypes` with
/// `RuleType` set to `FirewallAdvancedContentCategory`"
/// (`FirewallAdvancedContentCategoryConfig$Category`'s doc) — so they are held
/// here as the published catalog of that variant, in the order the listing
/// reports them.
///
/// That order is the SERVICE's own and not a sort of the identifiers: the
/// listing leads the variant with the category the model itself names and
/// reports the rest in the published order, so an offset a cursor carries
/// indexes into this sequence and not into an order this emulator picked.
pub const PUBLISHED_CONTENT_CATEGORIES: &[&str] = &[
    "VIOLENCE_AND_HATE_SPEECH",
    "FOR_KIDS",
    "ONLINE_ADS",
    "SCIENCE",
    "FAMILY_AND_PARENTING",
    "PETS",
    "CAREER_AND_JOB_SEARCH",
    "RELIGION",
    "ADULT_CONTENT",
    "ALCOHOL_AND_TOBACCO",
    "CRIMINAL_ACTIVITY",
    "DATING",
    "GAMBLING",
    "GAMING",
    "HACKING",
    "ILLEGAL_DRUGS",
    "NUDITY",
    "PEER_TO_PEER_FILE_SHARING",
    "SELF_HARM",
    "SOCIAL_NETWORKING",
    "STREAMING_MEDIA",
    "TERRORISM_AND_EXTREMISM",
    "WEAPONS",
];

/// What a definition of a content category says about the category, before the
/// category it names ([`content_category_display_name`]): the variant's values
/// are the categories the service curates, so the definition says which
/// category the value is and nothing more about it.
const CONTENT_CATEGORY_DESCRIPTION_PREFIX: &str = "Content category:";

/// The words a content category's `DisplayName` renders in lower case wherever
/// they are not the first word of the name: the display name is the category's
/// title, and a title lower-cases the conjunctions and short prepositions
/// inside it (`VIOLENCE_AND_HATE_SPEECH` -> "Violence and Hate Speech").
const DISPLAY_NAME_MINOR_WORDS: &[&str] = &[
    "a", "an", "and", "as", "at", "but", "by", "for", "in", "nor", "of", "on", "or", "the", "to",
    "with",
];

/// How a content category's `DisplayName` renders its identifier: the words of
/// the identifier as the category's TITLE — every word capitalised except the
/// conjunctions and short prepositions inside it, which a title lower-cases
/// unless they open it ([`DISPLAY_NAME_MINOR_WORDS`]).
fn content_category_display_name(value: &str) -> String {
    let mut title = String::with_capacity(value.len());
    for (position, word) in value.split('_').filter(|word| !word.is_empty()).enumerate() {
        if position > 0 {
            title.push(' ');
        }
        let word = word.to_lowercase();
        if position > 0 && DISPLAY_NAME_MINOR_WORDS.contains(&word.as_str()) {
            title.push_str(&word);
            continue;
        }
        let mut characters = word.chars();
        if let Some(initial) = characters.next() {
            title.extend(initial.to_uppercase());
            title.push_str(characters.as_str());
        }
    }
    title
}

/// The advanced threat categories DNS Firewall publishes for the
/// `FirewallAdvancedThreatCategory` variant: "the identifier of an Amazon Web
/// Services-managed advanced threat category (for example, `PHISHING`)"
/// (`smithy_query(query="shape",shape="FirewallAdvancedThreatCategoryValue")`),
/// beside the two kinds of threat the domain lists this service publishes to
/// every account are about ([`MANAGED_FIREWALL_DOMAIN_LISTS`] carries one list
/// for each). Held in the order the listing reports them, as for
/// [`PUBLISHED_CONTENT_CATEGORIES`].
pub const PUBLISHED_THREAT_CATEGORIES: &[&str] =
    &["BOTNET_COMMAND_AND_CONTROL", "MALWARE", "PHISHING"];

/// The sentence every partner definition's `Description` opens with, before the seller it
/// names: the products are the seller's and not Amazon Web Services', so what the
/// definition says about the feed is that the seller powers it.
const PARTNER_THREAT_PROTECTION_DESCRIPTION_PREFIX: &str = "Threat protection powered by";

/// One Amazon Web Services Marketplace seller that publishes partner
/// threat-protection products, with the feeds it publishes.
///
/// A definition of the `PartnerThreatProtection` variant reports the seller as
/// `VendorName` — "the name of the Amazon Web Services Marketplace seller
/// (vendor) that publishes the partner threat-protection product (for example,
/// `Palo Alto Networks`)" — and that seller's own Marketplace product as
/// `ProductId` — "the Amazon Web Services Marketplace product identifier of the
/// partner threat-protection product. Use this value to verify or manage the
/// calling account's subscription"
/// (`smithy_query(query="shape",shape="SubscriptionInfo")`). A seller publishes
/// ONE product, so one subscription entitles an account to every feed that
/// seller publishes, and a feed is reported under the seller that publishes it
/// and under no other.
#[derive(Debug, Clone, Copy)]
pub struct PartnerThreatProtectionVendor {
    /// The seller, as the `VendorName` of every definition of its feeds.
    pub vendor_name: &'static str,
    /// The Marketplace product that backs every feed this seller publishes, as
    /// the `ProductId` of those definitions.
    pub product_id: &'static str,
    /// The feeds the seller publishes, each as the identifier a rule names it
    /// by — "the identifier of a partner threat-protection product, returned in
    /// the `Value` field of a `FirewallRuleTypeDefinition`"
    /// (`smithy_query(query="shape",shape="PartnerValue")`) — paired with the
    /// product's own name, which the definition's `DisplayName` renders after
    /// the seller ([`partner_rule_type_definition`]).
    pub products: &'static [(&'static str, &'static str)],
}

/// The sellers DNS Firewall publishes partner threat-protection products of,
/// each with its feeds, and together the whole `PartnerThreatProtection`
/// variant of the catalog.
///
/// The sellers and their feeds are the MARKETPLACE's catalog, not something the
/// model enumerates ([`PartnerValue`] is a plain string and `SubscriptionInfo`
/// names no seller beyond the one its doc gives as an example) or this emulator
/// can compute, so they are held here as the published catalog of that variant:
/// seller by seller in the order the listing reports the sellers, and inside a
/// seller in the order it reports that seller's feeds — so the variant is
/// reported seller-grouped, and the whole variant precedes the variants Amazon
/// Web Services manages ([`FIREWALL_RULE_TYPE_CATALOG_ORDER`]).
pub const PUBLISHED_PARTNER_VENDORS: &[PartnerThreatProtectionVendor] = &[
    PartnerThreatProtectionVendor {
        vendor_name: "Infoblox",
        product_id: "prod-hj7btqc2xlacw",
        products: &[
            ("INFOBLOX_INFORMATIONAL", "Informational"),
            ("INFOBLOX_LOW_RISK", "Low Risk"),
            ("INFOBLOX_MEDIUM_RISK", "Medium Risk"),
            ("INFOBLOX_HIGH_RISK", "High Risk"),
        ],
    },
    PartnerThreatProtectionVendor {
        vendor_name: "Palo Alto Networks",
        product_id: "prod-mc6bdgaeu2tfm",
        products: &[
            (
                "PANW_DYNAMIC_DNS_HOSTED_DOMAINS",
                "Dynamic DNS Hosted Domains",
            ),
            ("PANW_PARKED_DOMAINS", "Parked Domains"),
            (
                "PANW_PROXY_AVOIDANCE_AND_ANONYMIZERS",
                "Proxy Avoidance and Anonymizers",
            ),
            ("PANW_AD_TRACKING_DOMAINS", "Ad Tracking Domains"),
            ("PANW_NEWLY_REGISTERED_DOMAINS", "Newly Registered Domains"),
            ("PANW_GRAYWARE_DOMAINS", "Grayware Domains"),
            ("PANW_HIJACKED_DOMAINS", "Hijacked Domains"),
            ("PANW_MALWARE_DOMAINS", "Malware Domains"),
            ("PANW_PHISHING_DOMAINS", "Phishing Domains"),
            (
                "PANW_COMMAND_AND_CONTROL_DOMAINS",
                "Command and Control Domains",
            ),
        ],
    },
];

/// The seller that publishes `value`, with the product's own name — or nothing
/// when no seller's catalog carries it, which is what makes the value one no
/// rule can be created against ([`unpublished_rule_type_value`]).
pub fn partner_product_vendor(
    value: &str,
) -> Option<(&'static PartnerThreatProtectionVendor, &'static str)> {
    PUBLISHED_PARTNER_VENDORS.iter().find_map(|vendor| {
        vendor
            .products
            .iter()
            .find(|(published, _)| *published == value)
            .map(|(_, product)| (vendor, *product))
    })
}

/// The values the catalog publishes for one variant, in the order
/// `ListFirewallRuleTypes` reports them, and nothing for a variant it publishes
/// nothing for.
///
/// This is the ONE reading of what exists: the listing pages it
/// ([`published_firewall_rule_types`]) and a rule's value is checked against it
/// ([`firewall_rule_settings_fault`]), so the two cannot disagree about which
/// values a variant has.
pub fn published_rule_type_values(rule_type: &str) -> Vec<&'static str> {
    if rule_type == FIREWALL_RULE_TYPE_CONTENT_CATEGORY {
        return PUBLISHED_CONTENT_CATEGORIES.to_vec();
    }
    if rule_type == FIREWALL_RULE_TYPE_THREAT_CATEGORY {
        return PUBLISHED_THREAT_CATEGORIES.to_vec();
    }
    if rule_type == FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION {
        // The built-in detectors are the model's own enum — "known values are
        // `DGA`, `DNS_TUNNELING`, and `DICTIONARY_DGA`"
        // (`DnsThreatProtectionRuleTypeValue`'s doc) — so the variant publishes
        // exactly the values a rule's top-level `DnsThreatProtection` admits.
        return crate::ops::types::DNS_THREAT_PROTECTION_VALUES.to_vec();
    }
    if rule_type == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
        // The variant publishes the seller's feeds whether or not THIS account
        // holds the subscription: the definition is what tells a caller which
        // Marketplace product to subscribe to ("use this value to verify or
        // manage the calling account's subscription"), and whether the
        // subscription is held is what a rule naming the feed reports while it
        // provisions ([`partner_subscription_missing`]) — not something the
        // catalog withholds.
        //
        // Seller by seller, so the values this reports are the values the
        // listing reports for the variant, in the same order
        // ([`published_partner_definitions`]).
        return PUBLISHED_PARTNER_VENDORS
            .iter()
            .flat_map(|vendor| vendor.products.iter().map(|(value, _)| *value))
            .collect();
    }
    Vec::new()
}

/// How a definition's `DisplayName` renders its published value: "the display
/// name of the rule type", which is the identifier as a reader sees it — the
/// words of the identifier, as a sentence.
fn rule_type_display_name(value: &str) -> String {
    let mut words = value.to_lowercase().replace('_', " ");
    if let Some(initial) = words.get_mut(..1) {
        initial.make_ascii_uppercase();
    }
    words
}

/// One published PARTNER product as the modelled definition reports it: the
/// identifier a rule names the feed by, the SELLER that publishes it and the
/// product as its `DisplayName`, the seller as what powers the feed, and the
/// `SubscriptionInfo` that identifies that seller's Marketplace product — "for
/// rule types that require an external subscription (today, only the
/// `PartnerThreatProtection` variant), describes the Amazon Web Services
/// Marketplace product that backs the rule type".
///
/// Every member comes from the seller the feed belongs to, so a feed is never
/// reported under another seller's name or product.
fn partner_rule_type_definition(
    vendor: &PartnerThreatProtectionVendor,
    value: &str,
    product: &str,
) -> FirewallRuleTypeDefinition {
    let vendor_name = vendor.vendor_name;
    FirewallRuleTypeDefinition {
        rule_type: Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION.to_string()),
        value: Some(value.to_string()),
        display_name: Some(format!("{vendor_name} - {product}")),
        description: Some(format!(
            "{PARTNER_THREAT_PROTECTION_DESCRIPTION_PREFIX} {vendor_name}"
        )),
        subscription_info: Some(SubscriptionInfo {
            vendor_name: Some(vendor_name.to_string()),
            product_id: Some(vendor.product_id.to_string()),
        }),
    }
}

/// The whole `PartnerThreatProtection` variant as the listing reports it:
/// seller-grouped, the sellers in the order the catalog publishes them and each
/// seller's feeds in the order it publishes those
/// ([`PUBLISHED_PARTNER_VENDORS`]) — so a seller's block is contiguous and the
/// values reported here are exactly the values
/// [`published_rule_type_values`] reports for the variant, in the same order.
fn published_partner_definitions() -> Vec<FirewallRuleTypeDefinition> {
    PUBLISHED_PARTNER_VENDORS
        .iter()
        .flat_map(|vendor| {
            vendor
                .products
                .iter()
                .map(move |(value, product)| partner_rule_type_definition(vendor, value, product))
        })
        .collect()
}

/// One published variant + value combination of a variant Amazon Web Services
/// MANAGES, as the modelled `FirewallRuleTypeDefinition`
/// `ListFirewallRuleTypes` reports it.
///
/// `DisplayName` and `Description` say what the variant's own doc says about
/// the value it carries, so a definition reports no more about a value than the
/// model does. The one variant an external subscription backs is reported by
/// [`published_partner_definitions`] instead, because its members come from the
/// seller of the feed and not from the value.
fn managed_rule_type_definition(rule_type: &str, value: &str) -> FirewallRuleTypeDefinition {
    debug_assert_ne!(
        rule_type, FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
        "a feed of the subscription-backed variant is reported under its seller"
    );
    // Each sentence the built-in detectors are described by is the one
    // `CreateFirewallRule$DnsThreatProtection`'s doc states for that detector
    // (`smithy_query(query="doc",shape="CreateFirewallRuleRequest",member="DnsThreatProtection")`).
    let detector = match value {
        "DGA" => Some((
            "Domain generation algorithms detection",
            "DGAs are used by attackers to generate a large number of domains to launch malware \
             attacks.",
        )),
        "DNS_TUNNELING" => Some((
            "DNS tunneling detection",
            "DNS tunneling is used by attackers to exfiltrate data from the client by using the \
             DNS tunnel without making a network connection to the client.",
        )),
        "DICTIONARY_DGA" => Some((
            "Dictionary-based domain generation algorithms detection",
            "Dictionary DGAs use wordlists to generate domains that appear more legitimate, \
             making them harder to detect than traditional DGAs.",
        )),
        _ => None,
    };
    let display_name = rule_type_display_name(value);
    let (display_name, description) = match (rule_type, detector) {
        (FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION, Some((display_name, description))) => {
            (display_name.to_string(), description.to_string())
        }
        (FIREWALL_RULE_TYPE_THREAT_CATEGORY, _) => {
            let description = format!(
                "Matches DNS queries for domains in the Amazon Web Services-managed {} advanced \
                 threat category.",
                display_name.to_lowercase()
            );
            (display_name, description)
        }
        _ => {
            // A content category is reported as the category it is: its title,
            // and a description that names that title.
            let display_name = content_category_display_name(value);
            let description = format!("{CONTENT_CATEGORY_DESCRIPTION_PREFIX} {display_name}");
            (display_name, description)
        }
    };
    FirewallRuleTypeDefinition {
        rule_type: Some(rule_type.to_string()),
        value: Some(value.to_string()),
        display_name: Some(display_name),
        description: Some(description),
        // "For rule types that require an external subscription (today, only
        // the `PartnerThreatProtection` variant), describes the Amazon Web
        // Services Marketplace product that backs the rule type. Absent for
        // rule types that are managed by Amazon Web Services and do not require
        // a separate subscription." The one variant that requires one is
        // reported by [`published_partner_definitions`] above, so every
        // definition reported here is a managed one and carries none.
        subscription_info: None,
    }
}

/// The definitions the catalog publishes for `rule_type`, or all of them when a
/// request names no variant: "An optional filter that restricts the response to
/// a single `FirewallRuleType` variant. ... If omitted, definitions across all
/// variants are returned."
///
/// Variant by variant, in the order the catalog reports the variants
/// ([`FIREWALL_RULE_TYPE_CATALOG_ORDER`]), and inside a variant in the order that
/// variant publishes its values — so the collection a cursor indexes into is the
/// same for every caller and does not move under a caller that is paging it.
pub fn published_firewall_rule_types(rule_type: Option<&str>) -> Vec<FirewallRuleTypeDefinition> {
    FIREWALL_RULE_TYPE_CATALOG_ORDER
        .iter()
        .filter(|published| rule_type.is_none_or(|wanted| **published == wanted))
        .flat_map(|published| {
            // The variant an external subscription backs is reported under the
            // seller of each feed, which is the seller's own and not the
            // variant's; every other variant is managed by Amazon Web Services
            // and its value is all a definition is computed from.
            if *published == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
                return published_partner_definitions();
            }
            published_rule_type_values(published)
                .into_iter()
                .map(|value| managed_rule_type_definition(published, value))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The cursor scope of one `ListFirewallRuleTypes` query.
///
/// The offset a cursor carries is an index into the collection the query
/// selects, which the `RuleType` filter narrows
/// (`smithy_query(query="operation",operation="ListFirewallRuleTypes")`), so —
/// for the same reason as [`firewall_rule_list_scope`] — resuming with a
/// different variant (or with none) is answered as a cursor this query does not
/// accept rather than with a page cut at the wrong position.
pub fn firewall_rule_type_list_scope(rule_type: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ListFirewallRuleTypes/rule-type/v1");
    if let Some(rule_type) = rule_type {
        feed_field(&mut hasher, rule_type.as_bytes());
    }
    format!(
        "ListFirewallRuleTypes/{}",
        hex::encode(&hasher.finalize()[..8])
    )
}

/// The service error code Route 53 Resolver reports a `FirewallRuleType` value
/// outside the published catalog under, carried for the same reason as
/// [`RSLVR_CODE_INVALID_NEXT_TOKEN`]: the status (400) and the exception shape
/// say only that a parameter was bad, so the code says which parameter the
/// service read.
pub const RSLVR_CODE_INVALID_RULE_TYPE_VALUE: &str = "RSLVR-02610";

/// The `ValidationException` an operation that writes a rule answers for a
/// `FirewallRuleType` value the published catalog does not carry.
///
/// ONE sentence for the whole class, whichever variant the value arrived in:
/// the service error code for the fault and the value that named no definition.
/// The value is its one variable part, so two values give two messages, and —
/// unlike the sentences [`rslvr_message`] renders — this one is not closed by a
/// period.
pub fn unpublished_rule_type_value(value: &str) -> ValidationException {
    ValidationException {
        message: Some(format!(
            "[{RSLVR_CODE_INVALID_RULE_TYPE_VALUE}] Invalid FirewallRuleType value: {value}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalog publishes exactly the three detectors the model's
    /// `DnsThreatProtection` enum carries, so the values
    /// `ListFirewallRuleTypes` reports for that variant and the values a rule's
    /// top-level `DnsThreatProtection` admits are the same set.
    #[test]
    fn the_published_detectors_are_the_modelled_enum() {
        let published = published_rule_type_values(FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION);
        assert_eq!(
            published,
            crate::ops::types::DNS_THREAT_PROTECTION_VALUES,
            "the published DnsThreatProtection values must be the modelled enum, got {published:?}"
        );

        // And each is described as the detector it is: a value of that variant
        // never falls through to the sentence a managed CATEGORY is described
        // by, which is what a detector added to the modelled enum but not to
        // the sentences would otherwise be published as.
        for value in published {
            let definition =
                managed_rule_type_definition(FIREWALL_RULE_TYPE_DNS_THREAT_PROTECTION, value);
            let description = definition.description.clone().unwrap_or_default();
            assert!(
                !description.contains("category"),
                "case {value:?}: a detector is described as a detector and not as a managed \
                 category, got {definition:?}"
            );
        }
    }

    /// Every published definition names the variant it was selected under,
    /// carries the value and the two descriptive members, and carries a
    /// `SubscriptionInfo` exactly when its variant requires an external
    /// subscription; and no variant publishes one value twice.
    #[test]
    fn every_published_definition_is_reported_whole() {
        let mut seen: Vec<(String, String)> = Vec::new();
        for rule_type in FIREWALL_RULE_TYPE_NAMES {
            for definition in published_firewall_rule_types(Some(rule_type)) {
                let value = definition.value.clone().unwrap_or_default();
                let case = format!("{rule_type}+{value}");
                assert_eq!(
                    definition.rule_type.as_deref(),
                    Some(*rule_type),
                    "case {case:?}: a definition reports the variant it belongs to, got \
                     {definition:?}"
                );
                assert!(
                    !value.is_empty()
                        && definition
                            .display_name
                            .as_deref()
                            .is_some_and(|name| !name.is_empty())
                        && definition
                            .description
                            .as_deref()
                            .is_some_and(|text| !text.is_empty()),
                    "case {case:?}: Value, DisplayName and Description are all reported, got \
                     {definition:?}"
                );
                let subscription = definition.subscription_info.as_ref();
                if *rule_type == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION {
                    let subscription = subscription.unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a variant backed by an external subscription reports \
                             SubscriptionInfo, got {definition:?}"
                        )
                    });
                    let (vendor, _) = partner_product_vendor(&value).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a published feed belongs to a seller, got \
                             {definition:?}"
                        )
                    });
                    assert_eq!(
                        (
                            subscription.vendor_name.as_deref(),
                            subscription.product_id.as_deref()
                        ),
                        (Some(vendor.vendor_name), Some(vendor.product_id)),
                        "case {case:?}: SubscriptionInfo names the seller that publishes the feed \
                         and that seller's Marketplace product, got {subscription:?}"
                    );
                } else {
                    assert!(
                        subscription.is_none(),
                        "case {case:?}: a variant Amazon Web Services manages carries no \
                         SubscriptionInfo, got {definition:?}"
                    );
                }
                let key = (rule_type.to_string(), value);
                assert!(
                    !seen.contains(&key),
                    "case {key:?}: a variant publishes one value once, got it twice"
                );
                seen.push(key);
            }
        }
        assert_eq!(
            seen.len(),
            published_firewall_rule_types(None).len(),
            "the filters together must report the whole catalog, got {seen:?}"
        );
    }

    /// A partner definition reports the seller's own product, whichever seller
    /// publishes the feed: the identifier the catalog publishes as `Value`,
    /// "<seller> - <product>" as `DisplayName`, that seller as what powers the
    /// feed, and that seller's Marketplace product as what backs it.
    #[test]
    fn a_partner_definition_names_the_seller_and_its_product() {
        for vendor in PUBLISHED_PARTNER_VENDORS {
            for (value, product) in vendor.products {
                let definition = partner_rule_type_definition(vendor, value, product);
                let case = format!("{}: {value}", vendor.vendor_name);
                assert_eq!(
                    (
                        definition.rule_type.as_deref(),
                        definition.value.as_deref(),
                        definition.display_name.as_deref(),
                        definition.description.as_deref(),
                        definition
                            .subscription_info
                            .as_ref()
                            .and_then(|info| info.vendor_name.as_deref()),
                        definition
                            .subscription_info
                            .as_ref()
                            .and_then(|info| info.product_id.as_deref()),
                    ),
                    (
                        Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
                        Some(*value),
                        Some(format!("{} - {product}", vendor.vendor_name).as_str()),
                        Some(
                            format!(
                                "{PARTNER_THREAT_PROTECTION_DESCRIPTION_PREFIX} {}",
                                vendor.vendor_name
                            )
                            .as_str()
                        ),
                        Some(vendor.vendor_name),
                        Some(vendor.product_id),
                    ),
                    "case {case:?}: expected the seller's own product, got {definition:?}"
                );
            }
        }

        // A seller publishes a feed under its own name and no other seller's:
        // the lookup a definition is computed from answers the publishing seller
        // for every published feed, and nothing for an identifier no seller's
        // catalog carries.
        for vendor in PUBLISHED_PARTNER_VENDORS {
            for (value, product) in vendor.products {
                let found = partner_product_vendor(value)
                    .map(|(found, product)| (found.vendor_name, found.product_id, product));
                assert_eq!(
                    found,
                    Some((vendor.vendor_name, vendor.product_id, *product)),
                    "case {value:?}: the feed belongs to the seller that publishes it, got \
                     {found:?}"
                );
            }
        }
        for value in ["PANW_X", "INFOBLOX_X", "", "ADULT_CONTENT"] {
            let found = partner_product_vendor(value).map(|(vendor, _)| vendor.vendor_name);
            assert_eq!(
                found, None,
                "case {value:?}: an identifier no seller publishes belongs to no seller, got \
                 {found:?}"
            );
        }
    }

    /// The `PartnerThreatProtection` variant is reported seller-grouped: the
    /// sellers in the order the catalog publishes them, each seller's feeds in
    /// the order it publishes those, every feed of a seller contiguous, and the
    /// whole variant before the first definition of a variant Amazon Web
    /// Services manages.
    #[test]
    fn the_partner_variant_is_reported_seller_grouped() {
        let expected: Vec<(&str, &str)> = PUBLISHED_PARTNER_VENDORS
            .iter()
            .flat_map(|vendor| {
                vendor
                    .products
                    .iter()
                    .map(move |(value, _)| (vendor.vendor_name, *value))
            })
            .collect();
        let whole = published_firewall_rule_types(None);
        let reported: Vec<(&str, &str)> = whole
            .iter()
            .filter(|definition| {
                definition.rule_type.as_deref() == Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION)
            })
            .map(|definition| {
                (
                    definition
                        .subscription_info
                        .as_ref()
                        .and_then(|info| info.vendor_name.as_deref())
                        .unwrap_or_default(),
                    definition.value.as_deref().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            reported, expected,
            "the partner variant must be reported seller by seller in the published order, got \
             {reported:?}"
        );

        // The block is contiguous and leads the catalog, so no managed
        // definition sits between two feeds of the variant.
        let variants: Vec<&str> = whole
            .iter()
            .map(|definition| definition.rule_type.as_deref().unwrap_or_default())
            .collect();
        let partner_rows = variants
            .iter()
            .filter(|variant| **variant == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION)
            .count();
        assert_eq!(
            partner_rows,
            expected.len(),
            "the catalog must report every published feed once, got {variants:?}"
        );
        assert!(
            variants
                .iter()
                .take(partner_rows)
                .all(|variant| *variant == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
            "the whole partner block must precede the variants Amazon Web Services manages, got \
             {variants:?}"
        );
    }

    /// The catalog leads with the variant an external subscription backs and
    /// follows it with the variants Amazon Web Services manages, and the two
    /// readings of what the catalog holds — the variants it orders and the
    /// values each publishes — are the same vocabulary.
    #[test]
    fn the_catalog_leads_with_the_subscription_backed_variant() {
        let mut ordered = FIREWALL_RULE_TYPE_CATALOG_ORDER.to_vec();
        ordered.sort_unstable();
        let mut named = FIREWALL_RULE_TYPE_NAMES.to_vec();
        named.sort_unstable();
        assert_eq!(
            ordered, named,
            "the catalog must order exactly the variants the filter selects on, got \
             {FIREWALL_RULE_TYPE_CATALOG_ORDER:?}"
        );

        let reported: Vec<(String, String)> = published_firewall_rule_types(None)
            .into_iter()
            .map(|definition| {
                (
                    definition.rule_type.unwrap_or_default(),
                    definition.value.unwrap_or_default(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = FIREWALL_RULE_TYPE_CATALOG_ORDER
            .iter()
            .flat_map(|rule_type| {
                published_rule_type_values(rule_type)
                    .into_iter()
                    .map(|value| (rule_type.to_string(), value.to_string()))
            })
            .collect();
        assert_eq!(
            reported, expected,
            "the catalog must report its variants in the published order, got {reported:?}"
        );
        assert_eq!(
            reported.first().map(|(rule_type, _)| rule_type.as_str()),
            Some(FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION),
            "the catalog must lead with the subscription-backed variant, got {reported:?}"
        );
    }

    /// A display name renders the published identifier as a sentence, whatever
    /// the shape of the identifier.
    #[test]
    fn a_display_name_renders_the_published_identifier() {
        for (case, value, expected) in [
            ("one word", "PHISHING", "Phishing"),
            (
                "several words",
                "VIOLENCE_AND_HATE_SPEECH",
                "Violence and hate speech",
            ),
            ("an empty identifier", "", ""),
        ] {
            let rendered = rule_type_display_name(value);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }
    }

    /// A content category is published as the category's TITLE: every word
    /// capitalised, except the conjunctions and short prepositions inside the
    /// title, which a title lower-cases unless they open it — and the
    /// definition's `Description` states which content category the value is,
    /// before that same title.
    ///
    /// The rows span what the projection generalises over: one word, two words,
    /// a conjunction inside the title, a preposition inside it, a minor word
    /// OPENING the title (which is capitalised because it opens it), and an
    /// identifier with nothing in it.
    #[test]
    fn a_content_category_is_published_as_its_title() {
        for (case, value, expected) in [
            ("one word", "WEAPONS", "Weapons"),
            ("two words", "ONLINE_ADS", "Online Ads"),
            (
                "a conjunction inside the title",
                "VIOLENCE_AND_HATE_SPEECH",
                "Violence and Hate Speech",
            ),
            (
                "a preposition inside the title",
                "PEER_TO_PEER_FILE_SHARING",
                "Peer to Peer File Sharing",
            ),
            ("a minor word opening the title", "FOR_KIDS", "For Kids"),
            ("an empty identifier", "", ""),
        ] {
            let rendered = content_category_display_name(value);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );

            let definition = managed_rule_type_definition(FIREWALL_RULE_TYPE_CONTENT_CATEGORY, value);
            assert_eq!(
                (
                    definition.display_name.as_deref(),
                    definition.description.as_deref(),
                ),
                (
                    Some(expected),
                    Some(format!("{CONTENT_CATEGORY_DESCRIPTION_PREFIX} {expected}").as_str()),
                ),
                "case {case:?}: the definition must name the category's title, got {definition:?}"
            );
        }

        // Every category the catalog publishes is published that way, and the
        // variant's published order is the service's own: not the identifiers
        // sorted, which is what a cursor's offset would otherwise index into.
        let mut sorted = PUBLISHED_CONTENT_CATEGORIES.to_vec();
        sorted.sort_unstable();
        assert_ne!(
            PUBLISHED_CONTENT_CATEGORIES.to_vec(),
            sorted,
            "the published order must be the service's own, got \
             {PUBLISHED_CONTENT_CATEGORIES:?}"
        );
        for value in PUBLISHED_CONTENT_CATEGORIES {
            let definition = managed_rule_type_definition(FIREWALL_RULE_TYPE_CONTENT_CATEGORY, value);
            let display_name = definition.display_name.clone().unwrap_or_default();
            assert_eq!(
                definition.description.as_deref(),
                Some(format!("{CONTENT_CATEGORY_DESCRIPTION_PREFIX} {display_name}").as_str()),
                "case {value:?}: the description must state the category the title names, got \
                 {definition:?}"
            );
        }
    }
}
