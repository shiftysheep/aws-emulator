// SPDX-License-Identifier: CC0-1.0

//! The labels `DescribeManagedRuleGroup` publishes for a managed rule group, end to end
//! over the wire.
//!
//! The rule asserted here: `DescribeManagedRuleGroupResponse$AvailableLabels` is "the
//! labels that one or more rules in this rule group add to matching web requests"
//! (`smithy_query(query="operation",operation="DescribeManagedRuleGroup")`), and a vendor
//! publishes them FULLY QUALIFIED — "a fully qualified label is made up of the label
//! namespace from the rule group … and the label from the rule, separated by a colon"
//! (`…$LabelNamespace`) — so a group whose publisher states a label per RULE publishes one
//! entry for every rule the same answer lists in `Rules`, and a group whose publisher
//! states one label TEXT per rule publishes that text and not the rule's name. Either way
//! the list is the discovery surface a client writes a `LabelMatchStatement` against, so a
//! rule the describe lists is not left without a key.
//!
//! The rows span what the rule generalises over: which group is described, which of the
//! versions its vendor offers is asked about (the vendor's default, the newest rung, the
//! oldest one), and the namespace the call is made in.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::Waf;

/// The vendor that publishes the groups described here.
const VENDOR: &str = "AWS";

/// The group whose publisher states a label named after each of its rules.
const BOT_CONTROL: &str = "AWSManagedRulesBotControlRuleSet";

/// The namespace every label the Bot Control group's rules add carries.
///
/// Source: the WAF Developer Guide's label texts for the group
/// (`awswaf:managed:aws:bot-control:…`), whose group segment is the slug the guide
/// publishes the group under rather than its API name.
const BOT_CONTROL_NAMESPACE: &str = "awswaf:managed:aws:bot-control:";

/// The group whose publisher states ONE label text per rule, and that text differs from
/// the rule's own name — the rule names carry an upper-case component suffix
/// (`NoUserAgent_HEADER`) and the labels a title-cased one (`NoUserAgent_Header`).
///
/// Source: the guide's rule list for the core rule set, whose "Label" column states the
/// text beside each rule name.
const CORE_RULE_SET: &str = "AWSManagedRulesCommonRuleSet";

/// One rule of the core rule set and the label its publisher states for it, as
/// `(rule name, label text)` relative to the group's own namespace — a rule this issue's
/// report does not cite, so the catalogue is checked against the publisher.
const CORE_RULE_SET_RULE: (&str, &str) = ("NoUserAgent_HEADER", "NoUserAgent_Header");

/// The namespace of the core rule set's labels. Source: as [`BOT_CONTROL_NAMESPACE`].
const CORE_RULE_SET_NAMESPACE: &str = "awswaf:managed:aws:core-rule-set:";

/// `DescribeManagedRuleGroup` for `group` in `scope`, at `version` or at the vendor's
/// default when a row names none.
async fn describe(waf: &Waf, scope: &str, group: &str, version: Option<&str>) -> Value {
    let mut body = json!({
        "Scope": scope,
        "VendorName": VENDOR,
        "Name": group,
    });
    if let Some(version) = version {
        body["VersionName"] = json!(version);
    }
    waf.ok("DescribeManagedRuleGroup", body).await
}

/// The `Name` of every entry of the `member` list of `described`.
fn names(described: &Value, member: &str) -> Vec<String> {
    described[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry["Name"].as_str().map(str::to_string))
        .collect()
}

/// The versions the vendor offers of `group` in `scope`, newest first, and the one it
/// currently has as the default.
async fn offered(waf: &Waf, scope: &str, group: &str) -> (Vec<String>, String) {
    let listed = waf
        .ok(
            "ListAvailableManagedRuleGroupVersions",
            json!({
                "Scope": scope,
                "VendorName": VENDOR,
                "Name": group,
                "Limit": 100,
            }),
        )
        .await;
    (
        names(&listed, "Versions"),
        listed["CurrentDefaultVersion"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// Every rule the Bot Control group publishes carries its own label in the group's
/// `AvailableLabels`, at every version the vendor offers and in either namespace.
#[tokio::test]
async fn bot_control_publishes_a_label_for_every_rule_it_lists() {
    let waf = Waf::new();
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let (versions, default_version) = offered(&waf, scope, BOT_CONTROL).await;
        assert!(
            !versions.is_empty() && versions.contains(&default_version),
            "case {scope:?}: expected the vendor's default {default_version:?} among the \
             versions it offers, got {versions:?}"
        );
        // The vendor's default (named by no version at all, the way a client that pins
        // nothing calls), the newest rung and the oldest one still offered.
        let newest = versions.first().cloned().unwrap_or_default();
        let oldest = versions.last().cloned().unwrap_or_default();
        let rows: [(&str, Option<&str>); 3] = [
            ("the vendor's default version", None),
            ("the newest version offered", Some(newest.as_str())),
            ("the oldest version offered", Some(oldest.as_str())),
        ];
        for (asked, version) in rows {
            let case = format!("{scope} at {asked}");
            let described = describe(&waf, scope, BOT_CONTROL, version).await;
            let rules = names(&described, "Rules");
            let labels = names(&described, "AvailableLabels");
            assert!(
                !rules.is_empty(),
                "case {case:?}: expected the rules the group runs, got {described}"
            );
            let unlabelled: Vec<&String> = rules
                .iter()
                .filter(|rule| !labels.contains(&format!("{BOT_CONTROL_NAMESPACE}{rule}")))
                .collect();
            assert!(
                unlabelled.is_empty(),
                "case {case:?}: expected a label for every rule the group lists, got none \
                 for {unlabelled:?} among {labels:?}"
            );
            // The labels the group's own detection adds are published beside them: the
            // category a bot-category rule recognises is one of them (source: the guide's
            // label texts for the group).
            let detection = format!("{BOT_CONTROL_NAMESPACE}bot:category:search_engine");
            assert!(
                labels.contains(&detection),
                "case {case:?}: expected the detection label {detection:?} among {labels:?}"
            );
        }
    }
}

/// A group whose publisher states one label TEXT per rule publishes that text, and no
/// label named after a rule whose name differs from it: a label is what its publisher
/// published, never something derived from a rule's name.
#[tokio::test]
async fn a_group_publishes_the_label_texts_its_vendor_states() {
    let waf = Waf::new();
    let (rule, label) = CORE_RULE_SET_RULE;
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let described = describe(&waf, scope, CORE_RULE_SET, None).await;
        let rules = names(&described, "Rules");
        let labels = names(&described, "AvailableLabels");
        assert!(
            rules.iter().any(|named| named == rule),
            "case {scope:?}: expected the rule {rule:?} among {rules:?}"
        );
        let published = format!("{CORE_RULE_SET_NAMESPACE}{label}");
        assert!(
            labels.contains(&published),
            "case {scope:?}: expected the published label {published:?} among {labels:?}"
        );
        let derived = format!("{CORE_RULE_SET_NAMESPACE}{rule}");
        assert!(
            !labels.contains(&derived),
            "case {scope:?}: expected no label derived from the rule's name, got \
             {derived:?} among {labels:?}"
        );
    }
}
