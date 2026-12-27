// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeRuleGroupMetadata`, the read that reports "high
//! level information about a rule group" for either collection this service
//! answers from, and for the reconciliation that read exists for: the capacity a
//! rule group reserves in a firewall policy that references it.
//!
//! `CreateRuleGroupRequest$Capacity` states the reservation — "when you reference
//! a rule group from a firewall policy, Network Firewall reserves this capacity
//! for the rule group" — and `FirewallPolicyResponse$ConsumedStatefulRuleCapacity`
//! is "the number of capacity units currently consumed by the policy's stateful
//! rules", so a policy's consumed stateful capacity is the sum of the capacities
//! of the stateful rule groups it references, each read from the rule group
//! itself. These tests bind the capacity from the rule group's own metadata, the
//! way a client reconciling a policy against its references does, rather than
//! from a constant written here.
//!
//! Every test drives the service the way a client does, through the shared
//! [`Harness`] in `crate::harness`, so what is asserted is the WIRE behaviour.

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, string_at, Harness, NOT_FOUND_MESSAGE, REGION};

/// Published rule groups this suite names, one per form the catalog publishes:
/// the `…ActionOrder` and `…StrictOrder` forms of a domain list and of a threat
/// signature set, and the engine form of a domain list and of the active threat
/// defense protection. Taken from the catalog in
/// `src/state/managed_rule_groups.rs`.
///
/// (case, ARN resource type, published name, `RuleGroupType`, the `RuleOrder` the
/// form is published for)
const PUBLISHED: [(&str, &str, &str, &str, Option<&str>); 6] = [
    (
        "domain-list-action-order",
        "stateful-rulegroup",
        "MalwareDomainsActionOrder",
        "STATEFUL",
        Some("DEFAULT_ACTION_ORDER"),
    ),
    (
        "domain-list-strict-order",
        "stateful-rulegroup",
        "AbusedLegitBotNetCommandAndControlDomainsStrictOrder",
        "STATEFUL",
        Some("STRICT_ORDER"),
    ),
    (
        "signatures-action-order",
        "stateful-rulegroup",
        "ThreatSignaturesScannersActionOrder",
        "STATEFUL",
        Some("DEFAULT_ACTION_ORDER"),
    ),
    (
        "signatures-strict-order",
        "stateful-rulegroup",
        "ThreatSignaturesIOCStrictOrder",
        "STATEFUL",
        Some("STRICT_ORDER"),
    ),
    (
        "engine-form-domain-list",
        "ips-rulegroup",
        "AbusedLegitMalwareDomains",
        "IPS",
        None,
    ),
    (
        "engine-form-active-threat-defense",
        "ips-rulegroup",
        "AttackInfrastructure",
        "IPS",
        None,
    ),
];

/// The ARN a published rule group carries in the Region these tests call.
fn published_arn(arn_type: &str, name: &str) -> String {
    format!("arn:aws:network-firewall:{REGION}:aws-managed:{arn_type}/{name}")
}

/// A firewall policy document referencing `arn` as a stateful rule group, under
/// `rule_order` when one is stated.
fn policy_referencing(arn: &str, rule_order: Option<&str>) -> Value {
    let mut document = json!({
        "StatelessDefaultActions": ["aws:forward_to_sfe"],
        "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
        "StatefulRuleGroupReferences": [{ "ResourceArn": arn, "Priority": 1 }],
    });
    if let Some(rule_order) = rule_order {
        document["StatefulEngineOptions"] = json!({ "RuleOrder": rule_order });
    }
    document
}

/// The `Capacity` the metadata read reports for the rule group `request` names.
async fn metadata_capacity(harness: &Harness, case: &str, request: &Value) -> i64 {
    let metadata = harness.ok("DescribeRuleGroupMetadata", request).await;
    metadata["Capacity"].as_i64().unwrap_or_else(|| {
        panic!("case {case}: expected a Capacity in the rule group's metadata, got {metadata:?}")
    })
}

/// RULE: the metadata read reports the rule group the request names from the
/// collection its ARN belongs to — a rule group Amazon Web Services publishes
/// carries Amazon Web Services as its seller, the rule order its rules are
/// written for and the capacity it is published with; one the account created
/// carries the capacity it was created with and no seller at all.
///
/// Rows span both collections and, within the published one, every form the
/// catalog publishes.
#[tokio::test]
async fn the_metadata_read_reports_the_rule_group_from_either_collection() {
    let harness = Harness::new();

    for (case, arn_type, name, group_type, rule_order) in PUBLISHED {
        let arn = published_arn(arn_type, name);
        let metadata = harness
            .ok("DescribeRuleGroupMetadata", &json!({ "RuleGroupArn": arn }))
            .await;

        assert_eq!(
            (
                metadata["RuleGroupArn"].as_str(),
                metadata["RuleGroupName"].as_str(),
                metadata["Type"].as_str(),
                metadata["VendorName"].as_str(),
            ),
            (Some(arn.as_str()), Some(name), Some(group_type), Some("AWS")),
            "case {case}: expected the published rule group's identity and seller, \
             got {metadata:?}"
        );
        assert_eq!(
            metadata["StatefulRuleOptions"]["RuleOrder"].as_str(),
            rule_order,
            "case {case}: expected the rule order the form is published for, got {metadata:?}"
        );
        assert!(
            metadata["Capacity"].as_i64().is_some_and(|capacity| capacity > 0),
            "case {case}: expected the capacity it is published with, got {metadata:?}"
        );
    }

    // The account's own rule groups: the capacity each reports is the one its
    // create declared, which differs per rule group.
    let own: [(&str, &str, i64); 3] = [
        ("own-stateful", "STATEFUL", 7),
        ("own-stateless", "STATELESS", 120),
        ("own-large-stateful", "STATEFUL", 4_096),
    ];
    for (name, group_type, capacity) in own {
        let arn = harness.shared_rule_group(name, group_type, capacity).await;
        let metadata = harness
            .ok("DescribeRuleGroupMetadata", &json!({ "RuleGroupArn": arn }))
            .await;
        assert_eq!(
            (
                metadata["RuleGroupName"].as_str(),
                metadata["Type"].as_str(),
                metadata["Capacity"].as_i64(),
                metadata.get("VendorName"),
            ),
            (Some(name), Some(group_type), Some(capacity), None),
            "case {name}: expected the created rule group's own capacity and no seller, \
             got {metadata:?}"
        );
        // The same rule group answers by name and type, the way every other
        // rule-group read identifies one.
        let by_name = harness
            .ok(
                "DescribeRuleGroupMetadata",
                &json!({ "RuleGroupName": name, "Type": group_type }),
            )
            .await;
        assert_eq!(
            by_name["Capacity"].as_i64(),
            Some(capacity),
            "case {name}: expected the same capacity by name and type, got {by_name:?}"
        );
    }
}

/// RULE: a firewall policy's `ConsumedStatefulRuleCapacity` is the capacity the
/// stateful rule groups it references reserve — each reference reserving the
/// capacity that rule group's OWN metadata reports — and every projection of the
/// policy reports the same number: the create, the read-back and the delete.
///
/// Rows span both collections (a published rule group of each form, and account
/// rule groups created with capacities that differ from one another and from the
/// published figure), so the consumed capacity follows the reference rather than
/// any constant.
#[tokio::test]
async fn a_policy_reserves_the_capacity_its_referenced_rule_group_reports() {
    let harness = Harness::new();

    // (case, the metadata selector of the referenced rule group, its ARN, the
    //  policy's stated rule order)
    let mut cases: Vec<(String, Value, String, Option<&str>)> = PUBLISHED
        .iter()
        .map(|(case, arn_type, name, _, rule_order)| {
            let arn = published_arn(arn_type, name);
            (
                (*case).to_string(),
                json!({ "RuleGroupArn": arn }),
                arn,
                *rule_order,
            )
        })
        .collect();
    for (name, capacity) in [("reserved-small", 3_i64), ("reserved-large", 2_500)] {
        let arn = harness.shared_rule_group(name, "STATEFUL", capacity).await;
        cases.push((
            name.to_string(),
            json!({ "RuleGroupName": name, "Type": "STATEFUL" }),
            arn,
            None,
        ));
    }

    for (case, selector, arn, rule_order) in cases {
        // What the referenced rule group itself says it reserves.
        let reserved = metadata_capacity(&harness, &case, &selector).await;

        let policy_name = format!("reserves-{case}");
        let created = harness
            .ok(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": policy_name,
                    "FirewallPolicy": policy_referencing(&arn, rule_order),
                    "Tags": [{ "Key": "case", "Value": case }],
                }),
            )
            .await;
        assert_eq!(
            created["FirewallPolicyResponse"]["ConsumedStatefulRuleCapacity"].as_i64(),
            Some(reserved),
            "case {case}: expected the create to reserve the referenced rule group's own \
             capacity {reserved}, got {created:?}"
        );

        let described = harness
            .ok(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": policy_name }),
            )
            .await;
        assert_eq!(
            described["FirewallPolicyResponse"]["ConsumedStatefulRuleCapacity"].as_i64(),
            Some(reserved),
            "case {case}: expected the read-back to report the same reserved capacity \
             {reserved}, got {described:?}"
        );

        let deleted = harness
            .ok(
                "DeleteFirewallPolicy",
                &json!({ "FirewallPolicyName": policy_name }),
            )
            .await;
        assert_eq!(
            deleted["FirewallPolicyResponse"]["ConsumedStatefulRuleCapacity"].as_i64(),
            Some(reserved),
            "case {case}: expected the delete to report the same reserved capacity {reserved}, \
             got {deleted:?}"
        );
        // The delete released the policy's tags with the policy, so it reports
        // none of the tags the create carried.
        assert_eq!(
            deleted["FirewallPolicyResponse"]["Tags"],
            json!([]),
            "case {case}: expected the delete to release the policy's tags, got {deleted:?}"
        );
    }
}

/// RULE: every instant this service reports is a whole-second epoch timestamp, on
/// the metadata read as on every projection of a firewall policy — the create,
/// the read-back and the delete.
///
/// The rows are the places a `LastModifiedTime` reaches a client for one policy's
/// lifetime, plus the metadata read of the rule group it references.
#[tokio::test]
async fn every_reported_instant_is_a_whole_number_of_epoch_seconds() {
    let harness = Harness::new();
    let (_, arn_type, name, _, rule_order) = PUBLISHED[0];
    let arn = published_arn(arn_type, name);

    let metadata = harness
        .ok(
            "DescribeRuleGroupMetadata",
            &json!({ "RuleGroupArn": arn.clone() }),
        )
        .await;
    let created = harness
        .ok(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": "whole-seconds",
                "FirewallPolicy": policy_referencing(&arn, rule_order),
            }),
        )
        .await;
    let described = harness
        .ok(
            "DescribeFirewallPolicy",
            &json!({ "FirewallPolicyName": "whole-seconds" }),
        )
        .await;
    let deleted = harness
        .ok(
            "DeleteFirewallPolicy",
            &json!({ "FirewallPolicyName": "whole-seconds" }),
        )
        .await;

    let rows: [(&str, &Value, &[&str]); 4] = [
        ("rule-group-metadata", &metadata, &["LastModifiedTime"]),
        (
            "policy-create",
            &created,
            &["FirewallPolicyResponse", "LastModifiedTime"],
        ),
        (
            "policy-describe",
            &described,
            &["FirewallPolicyResponse", "LastModifiedTime"],
        ),
        (
            "policy-delete",
            &deleted,
            &["FirewallPolicyResponse", "LastModifiedTime"],
        ),
    ];

    for (case, body, path) in rows {
        let mut cursor = body;
        for step in path {
            cursor = cursor
                .get(step)
                .unwrap_or_else(|| panic!("case {case}: expected {path:?} in {body:?}"));
        }
        let reported = cursor
            .as_f64()
            .unwrap_or_else(|| panic!("case {case}: expected an epoch number, got {cursor:?}"));
        assert!(
            reported > 0.0 && reported.fract() == 0.0,
            "case {case}: expected a whole number of epoch seconds, got {reported}"
        );
    }
}

/// RULE: the metadata read identifies the rule group the way every other
/// rule-group read does — a reference that names none locates no resource, and a
/// name without a type is a bad request because a rule group's name is unique
/// only within its type.
///
/// Rows span the refusals a reference can earn: an ARN in the published namespace
/// naming nothing published, an ARN in the account's namespace naming nothing
/// stored, a name with no type, and a published ARN contradicted by the name or
/// the type the same request carries.
#[tokio::test]
async fn the_metadata_read_refuses_a_reference_that_names_no_rule_group() {
    let harness = Harness::new();
    let published = published_arn("stateful-rulegroup", "MalwareDomainsActionOrder");

    // (case, request, expected error code suffix, expected message)
    let cases: [(&str, Value, &str, &str); 5] = [
        (
            // Amazon Web Services' namespace holds exactly what it publishes, so
            // an ARN there naming nothing published is not a rule-group ARN at
            // all — a malformed reference, not a resource that might appear.
            "published-name-nothing-publishes",
            json!({
                "RuleGroupArn":
                    published_arn("stateful-rulegroup", "NothingPublishesThis")
            }),
            "InvalidRequestException",
            "Resource ARN has an invalid format.",
        ),
        (
            "account-arn-nothing-stored",
            json!({
                "RuleGroupArn":
                    format!("arn:aws:network-firewall:{REGION}:000000000000:stateful-rulegroup/absent")
            }),
            "ResourceNotFoundException",
            NOT_FOUND_MESSAGE,
        ),
        (
            "name-without-a-type",
            json!({ "RuleGroupName": "own-stateful" }),
            "InvalidRequestException",
            "Type must be set when referring to RuleGroup by name",
        ),
        (
            "published-arn-contradicted-by-the-name",
            json!({ "RuleGroupArn": published.clone(), "RuleGroupName": "something-else" }),
            "InvalidRequestException",
            "Name and Arn(Name in Arn) do not match",
        ),
        (
            "published-arn-contradicted-by-the-type",
            json!({ "RuleGroupArn": published.clone(), "Type": "STATELESS" }),
            "InvalidRequestException",
            "Resource Type and Arn(Type in Arn) do not match",
        ),
    ];

    for (case, request, code, message) in cases {
        let (status, body) = harness.call("DescribeRuleGroupMetadata", &request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body:?}"
        );
        assert!(
            error_code(&body).ends_with(code),
            "case {case}: expected {code}, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            message,
            "case {case}: expected the refusal this service words for it, got {}",
            error_message(&body)
        );
    }

    // A published rule group whose ARN, name and type AGREE is still served, so
    // the refusals above are about the contradiction and not about the members.
    let metadata = harness
        .ok(
            "DescribeRuleGroupMetadata",
            &json!({
                "RuleGroupArn": published,
                "RuleGroupName": "MalwareDomainsActionOrder",
                "Type": "STATEFUL",
            }),
        )
        .await;
    assert_eq!(
        string_at(&metadata, &["RuleGroupName"]),
        "MalwareDomainsActionOrder",
        "case agreeing-members: expected the published rule group, got {metadata:?}"
    );
}

/// One rule group to create, and the capacity the rules it carries consume.
///
/// (case, `RuleGroupType`, the create request's rule specification, the capacity
/// those rules consume)
type ConsumedCase = (&'static str, &'static str, fn() -> Value, i64);

/// The rule specifications below, one per way this API lets a rule group carry
/// rules, with the capacity each consumes by the calculation
/// `CreateRuleGroupRequest$Capacity` documents: "the number of individual rules"
/// for a stateful rule group — one per `StatefulRules` entry, per rule line of a
/// Suricata `RulesString` (a blank or `#` line carries none) and per domain of a
/// `RulesSourceList` — and for a stateless one the sum over its rules of the
/// product of its match settings' element counts, an absent setting counting 1.
fn consumed_cases() -> [ConsumedCase; 4] {
    [
        (
            "stateful-two-rules",
            "STATEFUL",
            || {
                let rule = json!({
                    "Action": "PASS",
                    "Header": {
                        "Protocol": "TCP",
                        "Source": "ANY",
                        "SourcePort": "ANY",
                        "Direction": "ANY",
                        "Destination": "ANY",
                        "DestinationPort": "ANY",
                    },
                    "RuleOptions": [{ "Keyword": "sid", "Settings": ["1"] }],
                });
                json!({ "RuleGroup": { "RulesSource": {
                    "StatefulRules": [rule.clone(), rule],
                }}})
            },
            2,
        ),
        (
            "stateful-suricata-string",
            "STATEFUL",
            || {
                json!({
                    "Rules": "pass tcp any any -> any any (sid:1;)\n\n\
                              # a comment carries no rule\n\
                              pass tcp any any -> any any (sid:2;)\n   \n\
                              pass tcp any any -> any any (sid:3;)\n",
                })
            },
            3,
        ),
        (
            "stateful-domain-list",
            "STATEFUL_DOMAIN",
            || {
                json!({ "RuleGroup": { "RulesSource": { "RulesSourceList": {
                    "Targets": [".a.test", ".b.test", "c.test", "d.test"],
                    "TargetTypes": ["TLS_SNI"],
                    "GeneratedRulesType": "DENYLIST",
                }}}})
            },
            4,
        ),
        (
            "stateless-settings-multiply",
            "STATELESS",
            || {
                json!({ "RuleGroup": { "RulesSource": { "StatelessRulesAndCustomActions": {
                    "StatelessRules": [{
                        "Priority": 1,
                        "RuleDefinition": {
                            "Actions": ["aws:pass"],
                            "MatchAttributes": {
                                "Protocols": [6, 17],
                                "Sources": [
                                    { "AddressDefinition": "10.0.0.0/24" },
                                    { "AddressDefinition": "10.0.1.0/24" },
                                    { "AddressDefinition": "10.0.2.0/24" },
                                ],
                            },
                        },
                    }],
                }}}})
            },
            6,
        ),
    ]
}

/// RULE: the metadata read reports how much of a rule group's fixed capacity its
/// rules CONSUME beside the capacity itself — for a rule group the account
/// created, the capacity its stored rules require (the same count the describe
/// path reports, and it follows the rules when they change); for one Amazon Web
/// Services publishes, the capacity the published protection occupies.
///
/// Rows span every way this API lets a rule group carry rules
/// ([`consumed_cases`]) and both collections.
#[tokio::test]
async fn the_metadata_read_reports_the_capacity_the_rules_consume() {
    let harness = Harness::new();

    for (case, group_type, specification, consumed) in consumed_cases() {
        let mut request = json!({
            "RuleGroupName": case,
            "Type": group_type,
            // Declared well above what the rules consume, so the consumed figure
            // cannot be the declared one in disguise.
            "Capacity": 1_000,
        });
        merge(&mut request, specification());
        let created = harness.ok("CreateRuleGroup", &request).await;
        let arn = string_at(&created, &["RuleGroupResponse", "RuleGroupArn"]).to_string();

        let metadata = harness
            .ok("DescribeRuleGroupMetadata", &json!({ "RuleGroupArn": arn }))
            .await;
        assert_eq!(
            (
                metadata["ConsumedCapacity"].as_i64(),
                metadata["Capacity"].as_i64()
            ),
            (Some(consumed), Some(1_000)),
            "case {case}: expected the rules to consume {consumed} of the declared 1000, \
             got {metadata:?}"
        );
        // The describe path reports the same count for the same rule group, so
        // the two reads cannot disagree about one rule group's consumption.
        let described = harness
            .ok(
                "DescribeRuleGroup",
                &json!({ "RuleGroupName": case, "Type": group_type }),
            )
            .await;
        assert_eq!(
            described["RuleGroupResponse"]["ConsumedCapacity"].as_i64(),
            Some(consumed),
            "case {case}: expected the describe path to report the same consumed capacity \
             {consumed}, got {described:?}"
        );
    }

    // The count follows the RULES: an update that leaves fewer of them is
    // reported as consuming less, so the metadata is derived from the stored
    // document rather than fixed at creation the way `Capacity` is.
    let token = string_at(
        &harness
            .ok(
                "DescribeRuleGroup",
                &json!({ "RuleGroupName": "stateful-suricata-string", "Type": "STATEFUL" }),
            )
            .await,
        &["UpdateToken"],
    )
    .to_string();
    harness
        .ok(
            "UpdateRuleGroup",
            &json!({
                "RuleGroupName": "stateful-suricata-string",
                "Type": "STATEFUL",
                "UpdateToken": token,
                "Rules": "pass tcp any any -> any any (sid:9;)\n",
            }),
        )
        .await;
    let updated = harness
        .ok(
            "DescribeRuleGroupMetadata",
            &json!({ "RuleGroupName": "stateful-suricata-string", "Type": "STATEFUL" }),
        )
        .await;
    assert_eq!(
        (
            updated["ConsumedCapacity"].as_i64(),
            updated["Capacity"].as_i64()
        ),
        (Some(1), Some(1_000)),
        "case updated-rules: expected the one remaining rule to consume 1 of the fixed 1000, \
         got {updated:?}"
    );

    // A published rule group's rules fill the capacity it is published with, so
    // its metadata reports the two as one figure.
    for (case, arn_type, name, _, _) in PUBLISHED {
        let metadata = harness
            .ok(
                "DescribeRuleGroupMetadata",
                &json!({ "RuleGroupArn": published_arn(arn_type, name) }),
            )
            .await;
        let capacity = metadata["Capacity"].as_i64();
        assert_eq!(
            metadata["ConsumedCapacity"].as_i64(),
            capacity,
            "case {case}: expected the published rule group to consume the capacity it is \
             published with ({capacity:?}), got {metadata:?}"
        );
    }
}

/// RULE: the metadata read reports the rule group's description from the
/// collection it belongs to — the description of the protection a published rule
/// group carries, one description per protection however many forms it is
/// published in, and for a rule group the account created the description its
/// last write stored (and none when it stored none).
///
/// Rows span the three forms one published protection takes, a second protection
/// (whose description differs), and an account rule group described at create, at
/// update and not at all.
#[tokio::test]
async fn the_metadata_read_reports_the_description_of_either_collection() {
    let harness = Harness::new();

    /// The published description of the rule group `arn_type/name` reports.
    async fn description_of(harness: &Harness, arn_type: &str, name: &str) -> String {
        let metadata = harness
            .ok(
                "DescribeRuleGroupMetadata",
                &json!({ "RuleGroupArn": published_arn(arn_type, name) }),
            )
            .await;
        metadata["Description"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {name}: expected a published description, got {metadata:?}")
            })
            .to_string()
    }

    // The forms one protection is published in — its engine form and its two
    // rule orders — carry one description, because they carry one protection.
    // (The names are the catalog's, `src/state/managed_rule_groups.rs`.)
    let forms: [(&str, &str); 3] = [
        ("ips-rulegroup", "MalwareDomains"),
        ("stateful-rulegroup", "MalwareDomainsActionOrder"),
        ("stateful-rulegroup", "MalwareDomainsStrictOrder"),
    ];
    let mut described = Vec::new();
    for (arn_type, name) in forms {
        described.push(description_of(&harness, arn_type, name).await);
    }
    for (index, (_, name)) in forms.iter().enumerate() {
        assert_eq!(
            described[index], described[0],
            "case {name}: expected every form of one protection to report its one description \
             {:?}, got {:?}",
            described[0], described[index]
        );
        assert!(
            !described[index].is_empty() && described[index].len() <= 512,
            "case {name}: expected a description within Description's declared length, got {:?}",
            described[index]
        );
    }
    // Another protection describes itself, not this one.
    let other = description_of(&harness, "stateful-rulegroup", "ThreatSignaturesIOCStrictOrder").await;
    assert_ne!(
        other, described[0],
        "case ThreatSignaturesIOCStrictOrder: expected a protection of its own, got {other:?}"
    );

    // A rule group the account created reports what its own writes stored.
    let created = harness
        .ok(
            "CreateRuleGroup",
            &json!({
                "RuleGroupName": "described-stateful",
                "Type": "STATEFUL",
                "Capacity": 10,
                "Description": "what this rule group is for",
                "Rules": "pass tcp any any -> any any (sid:1;)\n",
            }),
        )
        .await;
    let selector = json!({ "RuleGroupName": "described-stateful", "Type": "STATEFUL" });
    let metadata = harness.ok("DescribeRuleGroupMetadata", &selector).await;
    assert_eq!(
        metadata["Description"].as_str(),
        Some("what this rule group is for"),
        "case created-with-a-description: expected the stored description, got {metadata:?}"
    );

    harness
        .ok(
            "UpdateRuleGroup",
            &json!({
                "RuleGroupName": "described-stateful",
                "Type": "STATEFUL",
                "UpdateToken": string_at(&created, &["UpdateToken"]),
                "Description": "what it is for now",
            }),
        )
        .await;
    let updated = harness.ok("DescribeRuleGroupMetadata", &selector).await;
    assert_eq!(
        updated["Description"].as_str(),
        Some("what it is for now"),
        "case updated-description: expected the description the update stored, got {updated:?}"
    );

    harness
        .shared_rule_group("undescribed-stateful", "STATEFUL", 10)
        .await;
    let undescribed = harness
        .ok(
            "DescribeRuleGroupMetadata",
            &json!({ "RuleGroupName": "undescribed-stateful", "Type": "STATEFUL" }),
        )
        .await;
    assert_eq!(
        undescribed.get("Description"),
        None,
        "case created-without-a-description: expected no description at all, \
         got {undescribed:?}"
    );
}

/// Copy every member of `extra` into the object `request`.
fn merge(request: &mut Value, extra: Value) {
    let Some(members) = extra.as_object() else {
        return;
    };
    for (member, value) in members {
        request[member] = value.clone();
    }
}
