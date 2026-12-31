// SPDX-License-Identifier: CC0-1.0

//! The COMPLETE rule inventory `DescribeManagedRuleGroup` reports for a published
//! managed rule group — end to end over the wire.
//!
//! The rule asserted here: a describe of a published managed rule group answers with
//! the WHOLE rule list its vendor publishes for that group — every rule once, none
//! that the vendor does not publish, each carrying the one action its vendor states
//! for it. "Provides high-level information for a managed rule group, including
//! descriptions of the rules" is the operation's own doc, and
//! `DescribeManagedRuleGroupResponse$Rules` targets `RuleSummaries`, a list of
//! `RuleSummary` ("high-level information about a Rule … including the name and the
//! action") with no paging member of its own
//! (`smithy_query(query="operation",operation="DescribeManagedRuleGroup")`), so the
//! single answer IS the group's inventory: a client reads it to learn which rule names
//! it may write into an `ExcludedRules` or a `RuleActionOverrides` entry, and to plan
//! from the size of the group it is running. A short list hides rules that exist.
//!
//! [`crate::managed_rule_group_description`] checks a describe against the service's
//! own catalogue constant, which cannot catch a rule MISSING from that constant; the
//! table below is written out by hand from the WAF Developer Guide's published rule
//! list for each group, so it checks the served inventory against the publisher. The
//! rows span group SIZE (one rule, two, three, four, six, nine and eleven), groups
//! whose rules all act alike and groups that mix block, count and challenge, and both
//! the attack-pattern and the address-list and intelligent-threat families, so the
//! group the reported instance named is one row of a class rather than the whole test.
//!
//! [`crate::published_managed_rule_actions`] asserts the action a named rule reports;
//! this suite asserts that no rule of a group is left out of the answer at all.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::web_acl_lifecycle::Waf;

/// The operation under test, named once.
const OPERATION: &str = "DescribeManagedRuleGroup";

/// The vendor that publishes the groups below.
const AWS_VENDOR: &str = "AWS";

/// The complete published rule list of a group, as `(group, &[(rule, action member)])`.
///
/// Source: the WAF Developer Guide's rule list for each of these groups — the
/// "Baseline rule groups", "Use-case specific rule groups", "IP reputation rule
/// groups" and "Intelligent threat mitigation rule groups" pages, one of which is the
/// anti-DDoS rule group's own page
/// (<https://docs.aws.amazon.com/waf/latest/developerguide/aws-managed-rule-groups-anti-ddos.html>,
/// whose list is `ChallengeAllDuringEvent`, `ChallengeDDoSRequests` and
/// `DDoSRequests`). Each row is the WHOLE list that page states for its group, in the
/// order it states them, with the action it states per rule.
const PUBLISHED_INVENTORIES: &[(&str, &[(&str, &str)])] = &[
    // One rule: the smallest inventory a group can publish.
    (
        "AWSManagedRulesAdminProtectionRuleSet",
        &[("AdminProtection_URIPATH", "Block")],
    ),
    // Two rules, both blocking.
    (
        "AWSManagedRulesAnonymousIpList",
        &[
            ("AnonymousIPList", "Block"),
            ("HostingProviderIPList", "Block"),
        ],
    ),
    // Three rules that do NOT all act alike: the address-reputation and
    // reconnaissance rules block, the DDoS-address rule counts.
    (
        "AWSManagedRulesAmazonIpReputationList",
        &[
            ("AWSManagedIPReputationList", "Block"),
            ("AWSManagedReconnaissanceList", "Block"),
            ("AWSManagedIPDDoSList", "Count"),
        ],
    ),
    // Three rules: two challenge the traffic they recognise, one blocks the requests
    // taking part in the attack.
    (
        "AWSManagedRulesAntiDDoSRuleSet",
        &[
            ("ChallengeDDoSRequests", "Challenge"),
            ("ChallengeAllDuringEvent", "Challenge"),
            ("DDoSRequests", "Block"),
        ],
    ),
    // Three rules, each inspecting a different request component.
    (
        "AWSManagedRulesLinuxRuleSet",
        &[
            ("LFI_URIPATH", "Block"),
            ("LFI_QUERYSTRING", "Block"),
            ("LFI_HEADER", "Block"),
        ],
    ),
    // Four rules.
    (
        "AWSManagedRulesWindowsRuleSet",
        &[
            ("WindowsShellCommandsVariables_QUERYARGUMENTS", "Block"),
            ("WindowsShellCommandsVariables_BODY", "Block"),
            ("PowerShellCommandsVariables_QUERYARGUMENTS", "Block"),
            ("PowerShellCommandsVariables_BODY", "Block"),
        ],
    ),
    // Six rules.
    (
        "AWSManagedRulesSQLiRuleSet",
        &[
            ("SQLi_QUERYARGUMENTS", "Block"),
            ("SQLiExtendedPatterns_QUERYARGUMENTS", "Block"),
            ("SQLi_BODY", "Block"),
            ("SQLiExtendedPatterns_BODY", "Block"),
            ("SQLi_COOKIE", "Block"),
            ("SQLi_URIPATH", "Block"),
        ],
    ),
    // Nine rules, mixing a counting rule in with the blocking ones — an
    // intelligent-threat group, whose inventory a client reads to override the
    // detections it does not want enforced.
    (
        "AWSManagedRulesATPRuleSet",
        &[
            ("AllRequests", "Count"),
            ("UnsupportedCognitoIDP", "Block"),
            ("AttributeCompromisedCredentials", "Block"),
            ("AttributeUsernameTraversal", "Block"),
            ("AttributePasswordTraversal", "Block"),
            ("VolumetricIpHigh", "Block"),
            ("VolumetricSession", "Block"),
            ("SignalMissingCredential", "Block"),
            ("TokenRejected", "Block"),
        ],
    ),
    // Eleven rules.
    (
        "AWSManagedRulesKnownBadInputsRuleSet",
        &[
            ("JavaDeserializationRCE_HEADER", "Block"),
            ("JavaDeserializationRCE_BODY", "Block"),
            ("JavaDeserializationRCE_URIPATH", "Block"),
            ("JavaDeserializationRCE_QUERYSTRING", "Block"),
            ("Host_localhost_HEADER", "Block"),
            ("PROPFIND_METHOD", "Block"),
            ("ExploitablePaths_URIPATH", "Block"),
            ("Log4JRCE_HEADER", "Block"),
            ("Log4JRCE_QUERYSTRING", "Block"),
            ("Log4JRCE_BODY", "Block"),
            ("Log4JRCE_URIPATH", "Block"),
        ],
    ),
];

/// The rules a describe reports, as `(Name, Action)` pairs in the reported order.
fn reported_rules(response: &Value) -> Vec<(String, Value)> {
    response["Rules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|rule| {
            (
                rule["Name"].as_str().unwrap_or_default().to_string(),
                rule["Action"].clone(),
            )
        })
        .collect()
}

/// Describe `(AWS, name)` in `scope`.
async fn describe(waf: &Waf, scope: &str, name: &str) -> Value {
    waf.ok(
        OPERATION,
        json!({ "Scope": scope, "VendorName": AWS_VENDOR, "Name": name }),
    )
    .await
}

/// Every group of the published table reports its WHOLE published rule list: no rule
/// the publisher lists is missing, no rule it does not list is reported, and no rule
/// is reported twice — in either scope, because a managed rule group is the vendor's
/// publication and a scope is only the namespace a request is made in.
#[tokio::test]
async fn every_published_group_reports_its_whole_published_rule_list() {
    for scope in ["REGIONAL", "CLOUDFRONT"] {
        let waf = Waf::new();
        for (group, published) in PUBLISHED_INVENTORIES {
            let case = format!("{scope} {group}");
            let described = describe(&waf, scope, group).await;
            let reported = reported_rules(&described);
            let reported_names: Vec<String> =
                reported.iter().map(|(name, _)| name.clone()).collect();
            let reported_set: BTreeSet<&str> =
                reported_names.iter().map(String::as_str).collect();
            let published_set: BTreeSet<&str> =
                published.iter().map(|(name, _)| *name).collect();

            let missing: Vec<&str> = published_set.difference(&reported_set).copied().collect();
            assert!(
                missing.is_empty(),
                "case {case:?}: the group must report every rule its vendor publishes, \
                 missing {missing:?} from {reported_names:?}"
            );
            let unpublished: Vec<&str> =
                reported_set.difference(&published_set).copied().collect();
            assert!(
                unpublished.is_empty(),
                "case {case:?}: the group must report only the rules its vendor \
                 publishes, got the unpublished {unpublished:?} in {reported_names:?}"
            );
            assert_eq!(
                reported_names.len(),
                reported_set.len(),
                "case {case:?}: a rule is reported once, got {reported_names:?}"
            );
        }
    }
}

/// Every rule of a published inventory carries the one action its vendor states for
/// it, written as that member's own empty structure — so a client that discovers a
/// rule from the inventory also learns what it does without it.
#[tokio::test]
async fn every_rule_of_a_published_inventory_carries_its_published_action() {
    let waf = Waf::new();
    for (group, published) in PUBLISHED_INVENTORIES {
        let described = describe(&waf, "REGIONAL", group).await;
        let reported = reported_rules(&described);
        for (rule, action) in *published {
            let case = format!("{group}/{rule}");
            let found = reported
                .iter()
                .find(|(name, _)| name == rule)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the group must report the rule, got {described}")
                });
            assert_eq!(
                found.1,
                Value::Object(
                    [((*action).to_string(), json!({}))]
                        .into_iter()
                        .collect()
                ),
                "case {case:?}: expected the published action {action} as an empty \
                 structure, got {}",
                found.1
            );
        }
    }
}
