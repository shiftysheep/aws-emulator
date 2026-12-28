// SPDX-License-Identifier: CC0-1.0

//! `ListRuleTypes`, and the one law a stage condition's rule is held to, over the wire
//! the service actually speaks: `awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListRuleTypes`.
//!
//! The rules under test:
//!
//! * the listing reports every rule type the service publishes — `RuleOwner` declares
//!   the single value `AWS` and no operation registers one, so that catalog is the set
//!   in existence — each with the configuration parameters a declaration of it fills in,
//!   and neither `ruleOwnerFilter` nor `regionFilter` takes an entry away, because a
//!   rule the service publishes it publishes in every Region;
//! * each of those two filters is held to what the service admits for it — a Region
//!   label within `AWSRegionName`'s length that NAMES a Region, and an owner inside
//!   `RuleOwner`'s value set — so a filter outside the model's own bound is refused with
//!   the constraint, and one inside it that names no Region is refused by the Region
//!   lookup, rather than either being answered with the unfiltered catalog;
//! * a rule declared in a stage condition carries every configuration property its rule
//!   type reports as `required`, and a declaration leaving one out — like one naming a rule
//!   type the Region does not publish — is refused as a malformed ACTION declaration: this
//!   API words a condition rule's declaration as an action's
//!   (`RuleDeclaration$configuration`, "[t]he action configuration fields for the rule"),
//!   so `InvalidActionDeclarationException` is what states it and the sentence names the
//!   declaration as an action.
//!
//! Every assertion goes through the router, so nothing here can pass by reading a
//! handler's internals.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::{declaration, Emulator};

/// One rule type the service publishes: its provider, the configuration parameters the
/// CodePipeline rule reference (the page `RuleTypeId$provider` links to) documents as
/// REQUIRED for it, and the ones it documents as optional.
///
/// Written by hand from that reference rather than read back from the crate, so the
/// listing is checked against the documentation rather than against itself. `Commands`
/// is the entry the MODEL attests (`RuleDeclaration$commands`, "[t]he shell commands to
/// run with your commands rule in CodePipeline"), whose commands are declared on the
/// rule rather than configured.
#[derive(Debug, Clone, Copy)]
struct PublishedRule {
    provider: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

/// The table: one row per published rule type, differing in how many parameters the rule
/// requires (none, one, two) and how many it leaves optional.
const PUBLISHED_RULES: [PublishedRule; 6] = [
    PublishedRule {
        provider: "CloudWatchAlarm",
        required: &["AlarmName"],
        optional: &["WaitTime", "TreatMissingData"],
    },
    PublishedRule {
        provider: "CodeBuild",
        required: &["ProjectName"],
        optional: &[
            "EnvironmentVariables",
            "EnvironmentExportedVariables",
            "BuildspecOverride",
            "PrimarySource",
            "BatchEnabled",
            "CombineArtifacts",
            "ServiceRoleArnOverride",
        ],
    },
    PublishedRule {
        provider: "Commands",
        required: &[],
        optional: &[],
    },
    PublishedRule {
        provider: "DeploymentWindow",
        required: &["Cron"],
        optional: &["TimeZone"],
    },
    PublishedRule {
        provider: "LambdaInvoke",
        required: &["FunctionName"],
        optional: &["UserParameters"],
    },
    PublishedRule {
        provider: "VariableCheck",
        required: &["Variable", "Value"],
        optional: &["Operator"],
    },
];

/// A value for the configuration parameter `property`, within
/// `RuleConfigurationValue`'s modelled 1..10000 length.
fn configuration_value(property: &str) -> Value {
    match property {
        "Cron" => json!("cron(0 9 ? * MON-FRI *)"),
        "Value" => json!("1"),
        _ => json!(format!("the-{}", property.to_lowercase())),
    }
}

/// A `RuleDeclaration` of `provider` that fills in every configuration parameter that
/// provider REQUIRES, so the declaration is one the service accepts.
///
/// `pub(crate)` on this suite, which owns the rule-type catalog: the suites that declare
/// a condition rule incidentally (`stage_condition_rules`, `rule_executions`,
/// `pipeline_state`) build theirs through this one helper rather than each growing a
/// copy of what a provider requires.
pub(crate) fn rule_with_required_configuration(name: &str, provider: &str) -> Value {
    let configuration: serde_json::Map<String, Value> = PUBLISHED_RULES
        .iter()
        .find(|published| published.provider == provider)
        .into_iter()
        .flat_map(|published| published.required)
        .map(|property| ((*property).to_string(), configuration_value(property)))
        .collect();
    let mut declared = json!({
        "name": name,
        // `RuleTypeId` requires `category` and `provider`; `RuleCategory` declares the
        // single value `Rule` and `RuleOwner` the single value `AWS`.
        "ruleTypeId": {
            "category": "Rule",
            "owner": "AWS",
            "provider": provider,
            "version": "1",
        },
    });
    if !configuration.is_empty() {
        declared["configuration"] = Value::Object(configuration);
    }
    declared
}

/// The rule type the listing reports for `provider`.
fn reported<'a>(response: &'a Value, provider: &str) -> &'a Value {
    response["ruleTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("ruleTypes is a list, got {response}"))
        .iter()
        .find(|rule_type| rule_type["id"]["provider"] == provider)
        .unwrap_or_else(|| panic!("case {provider:?}: not listed, got {response}"))
}

/// The `(name, required)` of every configuration property a reported rule type carries,
/// in the order it reports them.
fn properties(rule_type: &Value) -> Vec<(String, bool)> {
    rule_type["ruleConfigurationProperties"]
        .as_array()
        .unwrap_or_else(|| panic!("ruleConfigurationProperties is a list, got {rule_type}"))
        .iter()
        .map(|property| {
            (
                property["name"]
                    .as_str()
                    .unwrap_or_else(|| panic!("name is a string, got {property}"))
                    .to_string(),
                property["required"]
                    .as_bool()
                    .unwrap_or_else(|| panic!("required is a boolean, got {property}")),
            )
        })
        .collect()
}

/// The providers the listing reports, in the order it reports them.
fn providers(response: &Value) -> Vec<String> {
    response["ruleTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("ruleTypes is a list, got {response}"))
        .iter()
        .map(|rule_type| {
            rule_type["id"]["provider"]
                .as_str()
                .unwrap_or_else(|| panic!("id.provider is a string, got {rule_type}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn every_published_rule_type_is_reported_with_its_configuration_properties() {
    let emulator = Emulator::new();
    let response = emulator.ok("ListRuleTypes", &json!({})).await;

    for case in PUBLISHED_RULES {
        let rule_type = reported(&response, case.provider);
        assert_eq!(
            (
                &rule_type["id"]["category"],
                &rule_type["id"]["owner"],
                &rule_type["id"]["version"],
            ),
            (&json!("Rule"), &json!("AWS"), &json!("1")),
            "case {case:?}: unexpected rule type id, got {rule_type}"
        );

        let reported_properties = properties(rule_type);
        let mut required: Vec<&str> = reported_properties
            .iter()
            .filter(|(_, required)| *required)
            .map(|(name, _)| name.as_str())
            .collect();
        required.sort_unstable();
        let mut documented = case.required.to_vec();
        documented.sort_unstable();
        assert_eq!(
            required, documented,
            "case {case:?}: unexpected required configuration properties, got {rule_type}"
        );
        for property in case.optional {
            assert!(
                reported_properties
                    .iter()
                    .any(|(name, required)| name == property && !required),
                "case {case:?}: {property} is reported as an optional property, got {rule_type}"
            );
        }

        // Every property of every published rule carries the text a console displays
        // beside the field, and none of them is a key, a secret or queryable (no rule is
        // run by a job worker of the caller's account).
        for property in rule_type["ruleConfigurationProperties"]
            .as_array()
            .into_iter()
            .flatten()
        {
            assert!(
                property["description"].as_str().is_some_and(|text| !text.is_empty()),
                "case {case:?}: every published property describes itself, got {property}"
            );
            assert_eq!(
                (
                    &property["key"],
                    &property["secret"],
                    &property["queryable"],
                ),
                (&json!(false), &json!(false), &json!(false)),
                "case {case:?}: unexpected property flags, got {property}"
            );
        }

        // `RuleType$inputArtifactDetails` carries each provider's own published counts;
        // which counts those are is pinned, entry by entry, in
        // `published_rule_type_detail`, and the law that a PUBLISHED count is reported
        // rather than cut down to the bound a submitted one is held to in
        // `published_rule_type_publication` — so this suite, which is about a rule type's
        // configuration parameters, asserts nothing about them.

        // `RuleType$settings` is reported by every entry, carrying the links that entry
        // publishes and nothing else.
        assert!(
            rule_type["settings"].is_object(),
            "case {case:?}: every published rule type reports its settings, got {rule_type}"
        );
    }

    let listed = providers(&response);
    let mut unique = listed.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        listed.len(),
        "the listing reports each rule type exactly once, got {listed:?}"
    );
    assert_eq!(
        listed.len(),
        PUBLISHED_RULES.len(),
        "the listing reports every published rule type and nothing else, got {listed:?}"
    );
}

#[tokio::test]
async fn neither_filter_takes_a_published_rule_type_away() {
    let emulator = Emulator::new();
    let unfiltered = providers(&emulator.ok("ListRuleTypes", &json!({})).await);

    // (case, the Region the call is signed for, the request body): the one `RuleOwner`
    // value, the Region the call was signed for, a Region it was not, a call signed for a
    // Region in another geography, and both filters together.
    let cases: [(&str, &str, Value); 6] = [
        ("no filter", "us-east-1", json!({})),
        ("the one owner", "us-east-1", json!({"ruleOwnerFilter": "AWS"})),
        (
            "the Region the call was signed for",
            "eu-west-1",
            json!({"regionFilter": "eu-west-1"}),
        ),
        (
            "another Region",
            "us-east-1",
            json!({"regionFilter": "ap-south-1"}),
        ),
        ("no filter, called elsewhere", "ap-northeast-1", json!({})),
        (
            "both filters",
            "us-west-2",
            json!({"ruleOwnerFilter": "AWS", "regionFilter": "us-west-2"}),
        ),
    ];

    for (case, region, body) in cases {
        let (status, response) = emulator.call_in(region, "ListRuleTypes", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {response}"
        );
        assert_eq!(
            providers(&response),
            unfiltered,
            "case {case:?}: a rule type the service publishes belongs to every Region, got {response}"
        );
    }
}

/// The `@length` bounds `ListRuleTypesInput$regionFilter` is held to
/// (`smithy_query(query="operation", operation="ListRuleTypes")` reports the member's
/// target `AWSRegionName` with `length 4..30`).
///
/// Spelled here as the independent expectation rather than read back from the crate, so
/// the listing's input is checked against the MODEL rather than against itself.
const REGION_FILTER_LENGTH: (usize, usize) = (4, 30);

#[tokio::test]
async fn a_filter_outside_the_modelled_bounds_is_refused() {
    let emulator = Emulator::new();
    let published = providers(&emulator.ok("ListRuleTypes", &json!({})).await);
    let (shortest, longest) = REGION_FILTER_LENGTH;

    // A Region the filter names is one the listing answers — whichever Region it is,
    // because a rule the service publishes it publishes in every Region. The rows differ
    // in which geography the Region sits in and whether it is the one the call was
    // signed for.
    for (case, filter) in [
        ("the Region the call was signed for", "us-east-1"),
        ("another Region of the same partition", "eu-west-3"),
        ("a Region of another partition", "cn-northwest-1"),
    ] {
        let (status, response) = emulator
            .call("ListRuleTypes", &json!({"regionFilter": filter}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {response}"
        );
        assert_eq!(
            providers(&response),
            published,
            "case {case:?}: a rule type the service publishes belongs to every Region, \
             got {response}"
        );
    }

    // One character PAST either bound is outside what the member admits, so the call is
    // refused with the constraint the model states for it — and the refusal names the
    // member and the bound rather than the value it rejected.
    for (case, filter, requirement) in [
        (
            "one character under the lower bound",
            "r".repeat(shortest - 1),
            format!("Member must have length greater than or equal to {shortest}"),
        ),
        (
            "one character over the upper bound",
            "r".repeat(longest + 1),
            format!("Member must have length less than or equal to {longest}"),
        ),
    ] {
        let refusal = emulator
            .refusal("ListRuleTypes", &json!({"regionFilter": filter.clone()}))
            .await;
        assert_eq!(
            refusal,
            (
                400,
                "ValidationException".to_string(),
                format!(
                    "1 validation error detected: Value at 'regionFilter' failed to \
                     satisfy constraint: {requirement}"
                )
            ),
            "case {case:?}: unexpected ListRuleTypes refusal"
        );
        assert!(
            !refusal.2.contains(&filter),
            "case {case:?}: the rejected value is not echoed back, got {:?}",
            refusal.2
        );
    }

    // A label INSIDE those bounds that names no Region passes the constraint and is then
    // refused by the Region lookup, which names the value and says nothing about length:
    // the catalog of one Region is what the filter asks for, so a filter naming no Region
    // asks for nothing that exists. The rows sit at each bound of the admitted length and
    // one in between.
    for (case, filter) in [
        ("the shortest label the member admits", "r".repeat(shortest)),
        ("a well-formed label of no Region", "us-nowhere-1".to_string()),
        ("the longest label the member admits", "r".repeat(longest)),
    ] {
        let refusal = emulator
            .refusal("ListRuleTypes", &json!({"regionFilter": filter.clone()}))
            .await;
        assert_eq!(
            refusal,
            (
                400,
                "ValidationException".to_string(),
                format!(
                    "The region filter {filter} for the request is not a valid AWS \
                     region. Check the configured Region and try again."
                )
            ),
            "case {case:?}: unexpected ListRuleTypes refusal"
        );
        assert!(
            !refusal.2.contains("length"),
            "case {case:?}: a label the member admits is not refused for its length, got {:?}",
            refusal.2
        );
    }

    // And an owner outside `RuleOwner`'s value set is refused the same way: the catalog is
    // closed, so `AWS` is the only owner a filter can name.
    let refusal = emulator
        .refusal("ListRuleTypes", &json!({"ruleOwnerFilter": "ThirdParty"}))
        .await;
    assert_eq!(
        refusal,
        (
            400,
            "ValidationException".to_string(),
            "1 validation error detected: Value at 'ruleOwnerFilter' failed to satisfy \
             constraint: Member must satisfy enum value set: [AWS]"
                .to_string()
        ),
        "an owner outside the modelled value set is refused"
    );
}

/// A declaration whose SECOND stage gates itself with one condition rule at `site`.
fn gated_declaration(name: &str, site: &str, rule: Value) -> Value {
    let mut body = declaration(name);
    body["stages"][1][site] = json!({"conditions": [{"result": "FAIL", "rules": [rule]}]});
    body
}

/// The three members a stage declares conditions at (`StageDeclaration$beforeEntry`,
/// `$onSuccess`, `$onFailure`).
const CONDITION_SITES: [&str; 3] = ["beforeEntry", "onSuccess", "onFailure"];

#[tokio::test]
async fn a_rule_filling_in_its_required_configuration_is_accepted() {
    let emulator = Emulator::new();

    for (index, case) in PUBLISHED_RULES.iter().enumerate() {
        for (site_index, site) in CONDITION_SITES.iter().enumerate() {
            let pipeline = format!("gated-{index}-{site_index}");
            let body = gated_declaration(
                &pipeline,
                site,
                rule_with_required_configuration("Gate", case.provider),
            );
            let response = emulator
                .ok("CreatePipeline", &json!({"pipeline": body}))
                .await;
            let stored = emulator
                .ok("GetPipeline", &json!({"name": pipeline}))
                .await;
            assert_eq!(
                stored["pipeline"]["stages"][1][site],
                response["pipeline"]["stages"][1][site],
                "case {case:?} at {site}: the stored declaration must report the condition \
                 the create accepted, got {stored}"
            );
            assert_eq!(
                stored["pipeline"]["stages"][1][site]["conditions"][0]["rules"][0]["ruleTypeId"]
                    ["provider"],
                json!(case.provider),
                "case {case:?} at {site}: the stored rule names the rule type declared, got {stored}"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_missing_a_required_configuration_property_is_refused() {
    let emulator = Emulator::new();

    for (index, case) in PUBLISHED_RULES.iter().enumerate() {
        for (omitted_index, omitted) in case.required.iter().enumerate() {
            for (site_index, site) in CONDITION_SITES.iter().enumerate() {
                let pipeline = format!("gate-{index}-{omitted_index}-{site_index}");
                let mut rule = rule_with_required_configuration("Gate", case.provider);
                rule["configuration"]
                    .as_object_mut()
                    .unwrap_or_else(|| panic!("case {case:?}: the rule carries a configuration"))
                    .remove(*omitted);
                let incomplete = gated_declaration(&pipeline, site, rule);
                let expected = (
                    400,
                    "InvalidActionDeclarationException".to_string(),
                    format!(
                        "Action configuration for action 'Gate' is missing required \
                         configuration '{omitted}'"
                    ),
                );

                let refusal = emulator
                    .refusal("CreatePipeline", &json!({"pipeline": incomplete}))
                    .await;
                assert_eq!(
                    refusal, expected,
                    "case {case:?} at {site} without {omitted}: unexpected CreatePipeline refusal"
                );
                // A refused declaration stores nothing.
                let (status, _) = emulator
                    .call("GetPipeline", &json!({"name": pipeline}))
                    .await;
                assert_eq!(
                    status, 400,
                    "case {case:?} at {site} without {omitted}: a refused declaration must \
                     store no pipeline"
                );

                // The same declaration with the parameter FILLED IN is accepted, and
                // taking it away again through `UpdatePipeline` is refused in the same
                // words: one law and one sentence, whichever operation the declaration
                // arrives through.
                let complete = gated_declaration(
                    &pipeline,
                    site,
                    rule_with_required_configuration("Gate", case.provider),
                );
                emulator
                    .ok("CreatePipeline", &json!({"pipeline": complete}))
                    .await;
                let refusal = emulator
                    .refusal("UpdatePipeline", &json!({"pipeline": incomplete}))
                    .await;
                assert_eq!(
                    refusal, expected,
                    "case {case:?} at {site} without {omitted}: unexpected UpdatePipeline refusal"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_rule_naming_an_unpublished_rule_type_is_refused() {
    let emulator = Emulator::new();

    // A rule naming a rule type the catalog does not publish names no rule type at all:
    // the published set is closed, so the condition could never be evaluated. The rows
    // differ along WHICH member of the id is unpublished.
    let region = "US_EAST_1";
    let unpublished: [(&str, Value, &str); 3] = [
        (
            "a provider no rule reference publishes",
            json!({"category": "Rule", "provider": "NoSuchRule"}),
            "ActionType (Category: 'Rule', Provider: 'NoSuchRule', Owner: 'AWS', Version: '1')",
        ),
        (
            "a version the catalog does not publish",
            json!({"category": "Rule", "owner": "AWS", "provider": "VariableCheck", "version": "9"}),
            "ActionType (Category: 'Rule', Provider: 'VariableCheck', Owner: 'AWS', Version: '9')",
        ),
        (
            "an action type's provider that publishes no rule",
            json!({"category": "Rule", "owner": "AWS", "provider": "CodeDeploy", "version": "1"}),
            "ActionType (Category: 'Rule', Provider: 'CodeDeploy', Owner: 'AWS', Version: '1')",
        ),
    ];
    for (case, rule_type_id, identity) in unpublished {
        let mut rule = rule_with_required_configuration("Gate", "VariableCheck");
        rule["ruleTypeId"] = rule_type_id;
        let unknown = gated_declaration("unpublished-rule", "beforeEntry", rule);
        let expected = (
            400,
            "InvalidActionDeclarationException".to_string(),
            format!("{identity} in action 'Gate' is not available in region '{region}'"),
        );
        let refusal = emulator
            .refusal("CreatePipeline", &json!({"pipeline": unknown}))
            .await;
        assert_eq!(
            refusal, expected,
            "case {case:?}: unexpected CreatePipeline refusal"
        );
        // The same declaration through `UpdatePipeline`, against a pipeline whose rule
        // names a PUBLISHED rule type, is refused in the same words.
        let (status, _) = emulator
            .call("GetPipeline", &json!({"name": "unpublished-rule"}))
            .await;
        if status != 200 {
            emulator
                .ok(
                    "CreatePipeline",
                    &json!({
                        "pipeline": gated_declaration(
                            "unpublished-rule",
                            "beforeEntry",
                            rule_with_required_configuration("Gate", "VariableCheck"),
                        ),
                    }),
                )
                .await;
        }
        let refusal = emulator
            .refusal("UpdatePipeline", &json!({"pipeline": unknown}))
            .await;
        assert_eq!(
            refusal, expected,
            "case {case:?}: unexpected UpdatePipeline refusal"
        );
    }
}
