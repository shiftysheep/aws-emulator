// SPDX-License-Identifier: CC0-1.0

//! `ListFirewallRuleTypes`: WHICH content categories DNS Firewall publishes for
//! the `FirewallAdvancedContentCategory` variant, and at which position.
//!
//! The rule under test: the service publishes ONE rule-type catalog, and that
//! one catalog is both the collection the listing pages by offset and the
//! vocabulary a rule's `FirewallRuleType` value is admitted out of — so every
//! category the service publishes is reported at its published position,
//! reported there whether the listing is filtered to the variant or not and
//! whichever page size cuts the response, and accepted by a rule that names it.
//! A category the service publishes but the catalog omits therefore shows twice:
//! as a definition missing from every position after it, and as a rule value
//! refused that the service accepts.
//!
//! [`super::firewall_content_category_catalog`] owns how ONE definition of the
//! variant is SHAPED (its title and the sentence that describes it); this suite
//! owns which categories the catalog holds and where.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use service_com_amazonaws_route53resolver_route53resolver::state::{
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY, FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION,
};

use super::harness::{emulator, ok, string_member, Emulator};

/// The categories the service publishes at the head of the variant, each with
/// the title the definition renders it as, and in the published order: the
/// position in this table IS the position the listing reports the category at,
/// inside the variant.
///
/// Their source is the catalog Route 53 Resolver itself publishes: the model
/// enumerates no category at all — `FirewallAdvancedContentCategoryValue` is a
/// plain string naming one category as an example
/// (`smithy_query(query="shape",shape="FirewallAdvancedContentCategoryValue")`) —
/// and `FirewallAdvancedContentCategoryConfig$Category` states that this listing
/// is the only place the set is published, so the catalog this emulator serves
/// is what the service publishes, in the service's own order rather than a sort
/// of the identifiers.
const PUBLISHED_HEAD: &[(&str, &str)] = &[
    ("VIOLENCE_AND_HATE_SPEECH", "Violence and Hate Speech"),
    ("FOR_KIDS", "For Kids"),
    ("ONLINE_ADS", "Online Ads"),
    ("SCIENCE", "Science"),
    ("FAMILY_AND_PARENTING", "Family and Parenting"),
    ("PETS", "Pets"),
    ("CAREER_AND_JOB_SEARCH", "Career and Job Search"),
    ("RELIGION", "Religion"),
];

/// What a definition of this variant says about the category it names, before
/// the category's own title.
const DESCRIPTION_PREFIX: &str = "Content category: ";

/// The whole definition the listing must report for one published category.
fn published_definition(value: &str, display_name: &str) -> Value {
    json!({
        "RuleType": FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
        "Value": value,
        "DisplayName": display_name,
        "Description": format!("{DESCRIPTION_PREFIX}{display_name}"),
    })
}

/// The definitions one listing reports, with the cursor it answers.
async fn page(router: &Emulator, request: Value) -> (Vec<Value>, Option<String>) {
    let body = ok(router, "ListFirewallRuleTypes", request).await;
    let definitions = body
        .get("FirewallRuleTypes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRuleTypes, got {body}"));
    let token = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (definitions, token)
}

/// Create one rule group and answer the id Route 53 Resolver minted for it.
async fn rule_group(router: &Emulator, name: &str) -> String {
    let created = ok(
        router,
        "CreateFirewallRuleGroup",
        json!({ "CreatorRequestId": format!("group-{name}"), "Name": name }),
    )
    .await;
    let group = created
        .get("FirewallRuleGroup")
        .unwrap_or_else(|| panic!("the create answers with the FirewallRuleGroup, got {created}"));
    string_member(group, "Id")
}

/// Every category the service publishes at the head of the variant is reported
/// there, whole, at its published position — under the filter and at the same
/// offset inside the unfiltered catalog, which is the one collection a cursor
/// indexes into.
///
/// The rows span what the published order generalises over: the categories the
/// catalog leads with, one-word and multi-word identifiers, and titles with and
/// without a conjunction inside them.
#[tokio::test]
async fn every_published_category_is_reported_at_its_published_position() {
    let router = emulator();
    let (filtered, _) = page(
        &router,
        json!({ "RuleType": FIREWALL_RULE_TYPE_CONTENT_CATEGORY, "MaxResults": 100 }),
    )
    .await;
    let (whole, _) = page(&router, json!({ "MaxResults": 100 })).await;

    // Inside the whole catalog the variant begins where the one variant an
    // external subscription backs ends, so the offset of a category is that
    // block's length plus its position in the variant.
    let before = whole
        .iter()
        .take_while(|definition| {
            string_member(definition, "RuleType") == FIREWALL_RULE_TYPE_PARTNER_THREAT_PROTECTION
        })
        .count();

    for (position, (value, display_name)) in PUBLISHED_HEAD.iter().enumerate() {
        let case = format!("{value} at position {position}");
        let expected = published_definition(value, display_name);
        let reported = filtered.get(position).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the variant must publish {} categories, got {}",
                PUBLISHED_HEAD.len(),
                filtered.len()
            )
        });
        assert_eq!(
            reported, &expected,
            "case {case:?}: expected {expected}, got {reported}"
        );
        let in_catalog = whole.get(before + position).unwrap_or_else(|| {
            panic!("case {case:?}: the catalog must reach offset {}", before + position)
        });
        assert_eq!(
            in_catalog, &expected,
            "case {case:?}: the unfiltered catalog must report the category at the same offset, \
             got {in_catalog}"
        );
    }
}

/// The position a category is published at is the position a PAGED read lands it
/// at: paging the catalog by offset reports the same collection in the same
/// order, whatever page size cuts it, so a caller that stores an offset or
/// resumes a cursor reads the same definition as one that read the whole list.
///
/// The rows span the page sizes that cut the published head in different places:
/// one definition at a time, a cut inside the head, and a cut past it.
#[tokio::test]
async fn paging_the_catalog_by_offset_lands_on_the_published_position() {
    let router = emulator();
    let (whole, _) = page(&router, json!({ "MaxResults": 100 })).await;

    for page_size in [1_u32, 5, 37] {
        let case = format!("MaxResults {page_size}");
        let mut paged: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({ "MaxResults": page_size });
            if let Some(cursor) = &token {
                request["NextToken"] = json!(cursor);
            }
            let (definitions, next) = page(&router, request).await;
            assert!(
                definitions.len() <= page_size as usize,
                "case {case:?}: a page must hold at most MaxResults definitions, got {}",
                definitions.len()
            );
            paged.extend(definitions);
            token = next;
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            paged, whole,
            "case {case:?}: paging must report the published collection in the published order, \
             got {paged:?}"
        );
    }
}

/// A category the catalog publishes is a category a rule can be created with,
/// and the rule the create reports is the rule the store holds: the listing and
/// the write path read ONE catalog, so a published category is never refused as
/// unpublished.
///
/// The rows are the published head, so every category the catalog publishes
/// there is exercised end to end and not only in the listing.
#[tokio::test]
async fn a_published_category_is_admitted_as_a_rule_value() {
    let router = emulator();
    let group = rule_group(&router, "published-category-group").await;

    for (priority, (value, _)) in (400..).zip(PUBLISHED_HEAD) {
        let case = format!("a rule naming {value}");
        let name = format!("rule-{}", value.to_lowercase().replace('_', "-"));
        let rule_type = json!({ FIREWALL_RULE_TYPE_CONTENT_CATEGORY: { "Category": value } });
        let created = ok(
            &router,
            "CreateFirewallRule",
            json!({
                "CreatorRequestId": format!("create-{name}"),
                "FirewallRuleGroupId": group,
                "Name": name,
                "Priority": priority,
                "Action": "ALERT",
                "FirewallRuleType": rule_type,
            }),
        )
        .await;
        let rule = created
            .get("FirewallRule")
            .unwrap_or_else(|| panic!("case {case:?}: the create answers with the rule, got {created}"));
        assert_eq!(
            rule.get("FirewallRuleType"),
            Some(&rule_type),
            "case {case:?}: the rule must name the published category it was created for, got \
             {rule}"
        );
    }

    // Read the group's rules back once: every published category the loop wrote
    // is held by the store under the value the create reported.
    let listed = ok(
        &router,
        "ListFirewallRules",
        json!({ "FirewallRuleGroupId": group, "MaxResults": 100 }),
    )
    .await;
    let stored = listed
        .get("FirewallRules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRules, got {listed}"));
    for (value, _) in PUBLISHED_HEAD {
        let name = format!("rule-{}", value.to_lowercase().replace('_', "-"));
        let rule = stored
            .iter()
            .find(|rule| string_member(rule, "Name") == name)
            .unwrap_or_else(|| {
                panic!("case {value:?}: the group must hold the rule created for the category")
            });
        assert_eq!(
            rule.get("FirewallRuleType"),
            Some(&json!({ FIREWALL_RULE_TYPE_CONTENT_CATEGORY: { "Category": value } })),
            "case {value:?}: the stored rule must name the category it was created for, got {rule}"
        );
    }
}
