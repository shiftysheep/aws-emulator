// SPDX-License-Identifier: CC0-1.0

//! `ListFirewallRuleTypes`: how DNS Firewall publishes the content categories
//! Amazon Web Services manages for the `FirewallAdvancedContentCategory`
//! variant.
//!
//! The rule under test: a definition of that variant is published as the
//! CATEGORY it names — the identifier as `Value`, the category's title as
//! `DisplayName`, and a `Description` that states which content category the
//! value is, before that same title — and the variant's definitions are
//! reported in the order the SERVICE publishes its categories, which is not a
//! sort of the identifiers, because the offset a `NextToken` carries indexes
//! into that published order. A value the listing publishes is a value a rule
//! can be created with, so the categories are asserted TOGETHER with a create
//! that names one.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use serde_json::{json, Value};

use service_com_amazonaws_route53resolver_route53resolver::state::{
    FIREWALL_RULE_TYPE_CONTENT_CATEGORY, PUBLISHED_CONTENT_CATEGORIES,
};

use super::harness::{emulator, ok, string_member, Emulator};

/// What every definition of this variant says about the value it carries,
/// before the category's own title.
const CONTENT_CATEGORY_DESCRIPTION_PREFIX: &str = "Content category: ";

/// The categories the listing reports for the variant, in the order it reports
/// them.
async fn published_categories(router: &Emulator) -> Vec<Value> {
    let body = ok(
        router,
        "ListFirewallRuleTypes",
        json!({ "RuleType": FIREWALL_RULE_TYPE_CONTENT_CATEGORY, "MaxResults": 100 }),
    )
    .await;
    body.get("FirewallRuleTypes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRuleTypes, got {body}"))
}

/// The `Value` of each reported definition, in the reported order.
fn reported_values(definitions: &[Value]) -> Vec<String> {
    definitions
        .iter()
        .map(|definition| string_member(definition, "Value"))
        .collect()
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

/// A content category is published as the category it names: the identifier, the
/// category's title and a description that states which content category the
/// value is.
///
/// The rows span what the projection generalises over — a one-word identifier,
/// a two-word one, and ones whose title carries a conjunction or a preposition
/// inside it — and the whole published variant is then held to the same rule, so
/// a category added to the catalog is published the same way.
#[tokio::test]
async fn a_content_category_is_published_as_the_category_it_names() {
    let router = emulator();
    let definitions = published_categories(&router).await;

    for (case, value, display_name) in [
        (
            "the category the model itself names",
            "VIOLENCE_AND_HATE_SPEECH",
            "Violence and Hate Speech",
        ),
        ("a two-word category", "FOR_KIDS", "For Kids"),
        ("a second two-word category", "ONLINE_ADS", "Online Ads"),
        ("a one-word category", "WEAPONS", "Weapons"),
        (
            "a title carrying a conjunction",
            "ALCOHOL_AND_TOBACCO",
            "Alcohol and Tobacco",
        ),
        (
            "a title carrying a preposition",
            "PEER_TO_PEER_FILE_SHARING",
            "Peer to Peer File Sharing",
        ),
    ] {
        let expected = json!({
            "RuleType": FIREWALL_RULE_TYPE_CONTENT_CATEGORY,
            "Value": value,
            "DisplayName": display_name,
            "Description": format!("{CONTENT_CATEGORY_DESCRIPTION_PREFIX}{display_name}"),
        });
        let reported = definitions
            .iter()
            .find(|definition| string_member(definition, "Value") == value)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the catalog must publish {value}, got {:?}",
                    reported_values(&definitions)
                )
            });
        assert_eq!(
            reported, &expected,
            "case {case:?}: expected {expected}, got {reported}"
        );
    }

    // The whole variant is published the same way: the description states the
    // category the definition's own title names, the title is the identifier
    // read as a title rather than the identifier itself, and a category Amazon
    // Web Services manages carries no subscription.
    assert!(
        !definitions.is_empty(),
        "the variant must publish the categories the service curates, got none"
    );
    for definition in &definitions {
        let value = string_member(definition, "Value");
        let display_name = string_member(definition, "DisplayName");
        assert_eq!(
            string_member(definition, "Description"),
            format!("{CONTENT_CATEGORY_DESCRIPTION_PREFIX}{display_name}"),
            "case {value:?}: the description must state the category the title names, got \
             {definition}"
        );
        assert_eq!(
            display_name.to_uppercase().replace(' ', "_"),
            value,
            "case {value:?}: the title must be the words of the identifier, got {definition}"
        );
        assert!(
            display_name
                .chars()
                .next()
                .is_some_and(|initial| initial.is_uppercase()),
            "case {value:?}: the title must open capitalised, got {definition}"
        );
        assert_eq!(
            definition.get("SubscriptionInfo"),
            None,
            "case {value:?}: a category Amazon Web Services manages carries no SubscriptionInfo, \
             got {definition}"
        );
    }
}

/// The variant's definitions are reported in the order the service publishes its
/// categories: the same order under the filter and inside the whole catalog, the
/// same order on a second read, and NOT the identifiers sorted — a cursor's
/// offset indexes into that published order.
#[tokio::test]
async fn the_categories_are_reported_in_the_published_order() {
    let router = emulator();
    let reported = reported_values(&published_categories(&router).await);

    // The categories the recorded catalog leads the variant with, which is the
    // service's own order and not an order this emulator picked.
    let published_head = ["VIOLENCE_AND_HATE_SPEECH", "FOR_KIDS", "ONLINE_ADS"];
    assert_eq!(
        reported.iter().take(published_head.len()).collect::<Vec<_>>(),
        published_head.iter().collect::<Vec<_>>(),
        "the variant must lead with the published categories, got {reported:?}"
    );
    let mut sorted = reported.clone();
    sorted.sort_unstable();
    assert_ne!(
        reported, sorted,
        "the published order is the service's own and not the identifiers sorted, got {reported:?}"
    );
    assert_eq!(
        reported,
        PUBLISHED_CONTENT_CATEGORIES
            .iter()
            .map(|value| (*value).to_string())
            .collect::<Vec<_>>(),
        "the listing must report the categories the service publishes, in that order, got \
         {reported:?}"
    );

    // The same block, in the same order, inside the unfiltered catalog — the
    // collection a cursor indexes into is one collection — and unchanged by
    // being read.
    let whole = ok(&router, "ListFirewallRuleTypes", json!({ "MaxResults": 100 })).await;
    let inside_the_catalog: Vec<String> = whole
        .get("FirewallRuleTypes")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the listing must answer with FirewallRuleTypes, got {whole}"))
        .iter()
        .filter(|definition| {
            string_member(definition, "RuleType") == FIREWALL_RULE_TYPE_CONTENT_CATEGORY
        })
        .map(|definition| string_member(definition, "Value"))
        .collect();
    assert_eq!(
        inside_the_catalog, reported,
        "the unfiltered catalog must report the variant in the published order, got \
         {inside_the_catalog:?}"
    );
    assert_eq!(
        reported_values(&published_categories(&router).await),
        reported,
        "a second read must report the same categories in the same order, got {reported:?}"
    );
}

/// A category the listing publishes is a category a rule can be created with:
/// the create is served and the rule it reports is the rule the store holds,
/// read back through the listing of the group's rules.
///
/// The rows are the categories the published order leads with, so a category the
/// catalog gained is exercised end to end and not only in the listing.
#[tokio::test]
async fn a_published_category_builds_a_rule() {
    let router = emulator();
    let group = rule_group(&router, "content-category-group").await;
    let published = reported_values(&published_categories(&router).await);

    // Each rule takes its own priority, because two rules of one group may not
    // share one.
    for (priority, (case, value)) in (200..).zip([
        ("the category the model itself names", "VIOLENCE_AND_HATE_SPEECH"),
        ("a category the catalog publishes beside it", "FOR_KIDS"),
        ("a third published category", "ONLINE_ADS"),
    ]) {
        assert!(
            published.contains(&value.to_string()),
            "case {case:?}: the catalog must publish {value}, got {published:?}"
        );
        let name = format!("rule-{}", value.to_lowercase().replace('_', "-"));
        let rule_type = json!({
            FIREWALL_RULE_TYPE_CONTENT_CATEGORY: { "Category": value },
        });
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
            "case {case:?}: the rule must match the published category it was created for, got \
             {rule}"
        );

        let listed = ok(
            &router,
            "ListFirewallRules",
            json!({ "FirewallRuleGroupId": group, "MaxResults": 100 }),
        )
        .await;
        let stored = listed
            .get("FirewallRules")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must answer with FirewallRules, got {listed}"))
            .iter()
            .find(|stored| string_member(stored, "Name") == name)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the group must hold the created rule"));
        assert_eq!(
            stored.get("FirewallRuleType"),
            Some(&rule_type),
            "case {case:?}: the stored rule must match the category the create reported, got \
             {stored}"
        );
    }
}
