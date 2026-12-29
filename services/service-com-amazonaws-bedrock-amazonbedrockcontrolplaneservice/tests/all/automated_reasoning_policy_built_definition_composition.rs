// SPDX-License-Identifier: CC0-1.0

//! What a COMPLETED Automated Reasoning policy build publishes as its `POLICY_DEFINITION` and
//! `QUALITY_REPORT` assets, end-to-end over the same `MultiServiceRouter` the emulator boots:
//! `StartAutomatedReasoningPolicyBuildWorkflow` runs the build and
//! `GetAutomatedReasoningPolicyBuildWorkflowResultAssets` reads what it produced.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded request:
//!
//! 1. **A build publishes the definition it was started on with its repair corrections applied**:
//!    over a repair that adds variables, one that adds a rule, one that deletes a rule, one that
//!    renames a variable the definition's rules are written over, one that corrects a custom type's
//!    values, one that repeats a correction already in the definition, one whose correction names
//!    an element the definition does not state, and a build carrying no correction at all.
//! 2. **The quality report's two unused-element members PARTITION the finding**: a custom type no
//!    variable and no rule names is reported ONCE, by name, in `unusedTypes`, and
//!    `unusedTypeValues` names only the values of the types that ARE in use — over definitions
//!    stating one unused type, two of them, and none at all.
//!
//! The expectations are derived from the model, cited per rule
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionQualityReport")` /
//! `query="shape",shape="AutomatedReasoningPolicyAnnotation"`). The requests go through
//! `crate::support` — the ONE harness every suite in this crate drives the emulator with.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{json, Value};

use crate::support::{age_build_workflow, emulator, label, Emulator, Reply};

/// How far a started build workflow must be aged for the clock to owe it every status of its
/// progression, so a build that has RUN is read without waiting for it.
const WHOLE_BUILD: Duration = Duration::from_secs(60);

/// The format version every read of a policy definition states, which is the member's own modelled
/// `@default` (`AutomatedReasoningPolicyDefinition$version`).
const DEFINITION_FORMAT_VERSION: &str = "1";

/// A build type whose work is to apply the repair annotations the start carried
/// (`AutomatedReasoningPolicyBuildWorkflowType$REFINE_POLICY`).
const REFINE_POLICY: &str = "REFINE_POLICY";

/// A build type built FROM the definition the request carries, which carries no correction at all
/// (`AutomatedReasoningPolicyBuildWorkflowType$IMPORT_POLICY`).
const IMPORT_POLICY: &str = "IMPORT_POLICY";

/// `CreateAutomatedReasoningPolicy`, with `policy_definition` as the draft the policy is created
/// with; hands back the `policyArn` it minted.
async fn policy(emu: &Emulator, name: &str, policy_definition: Option<Value>) -> String {
    let mut body = json!({ "name": name });
    if let Some(definition) = policy_definition {
        body["policyDefinition"] = definition;
    }
    let created = emu
        .call("POST", "/automated-reasoning-policies", Some(body))
        .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("policyArn")
}

/// `StartAutomatedReasoningPolicyBuildWorkflow` followed by ageing the workflow past its whole
/// progression, so what the build PRODUCED is read without waiting for it.
async fn built(emu: &Emulator, policy_arn: &str, workflow_type: &str, source: Value) -> String {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{workflow_type}/start",
                label(policy_arn)
            ),
            Some(source),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "StartAutomatedReasoningPolicyBuildWorkflow must answer 200, got {} {:?}",
        started.status, started.body
    );
    let id = started.text("buildWorkflowId");
    age_build_workflow(emu, policy_arn, &id, WHOLE_BUILD);
    id
}

/// `GetAutomatedReasoningPolicyBuildWorkflowResultAssets`: the policy ARN and the workflow id are
/// path labels and `assetType` is a query parameter.
async fn result_assets(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    asset_type: &str,
) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/result-assets\
             ?assetType={asset_type}",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// The asset a 200 reports under the union member `member`.
fn asset_of(case: &str, reply: &Reply, member: &str) -> Value {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the read must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let assets = reply.get("buildWorkflowAssets");
    assets.get(member).cloned().unwrap_or_else(|| {
        panic!("case {case:?}: the asset must be reported under {member:?}, got {assets:?}")
    })
}

/// The `POLICY_DEFINITION` asset of a completed build.
async fn published_definition(emu: &Emulator, case: &str, policy_arn: &str, id: &str) -> Value {
    let read = result_assets(emu, policy_arn, id, "POLICY_DEFINITION").await;
    let published = asset_of(case, &read, "policyDefinition");
    assert_eq!(
        published.get("version").and_then(Value::as_str),
        Some(DEFINITION_FORMAT_VERSION),
        "case {case:?}: the asset must state the format this service publishes definitions in, \
         got {published:?}"
    );
    published
}

/// The names a published definition declares its variables under.
fn variable_names(definition: &Value) -> Vec<String> {
    definition
        .get("variables")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|variable| variable.get("name").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The expressions a published definition states its rules as.
fn rule_expressions(definition: &Value) -> Vec<String> {
    definition
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|rule| rule.get("expression").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The ids a published definition states its rules under.
fn rule_identifiers(definition: &Value) -> Vec<String> {
    definition
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|rule| rule.get("id").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The seed definition a repair is applied to: one custom type with two values, one variable
/// declared of it, one boolean variable, and two rules over them — so a correction of each kind has
/// something of its own to act on and something to leave alone.
fn seed_definition() -> Value {
    json!({
        "version": DEFINITION_FORMAT_VERSION,
        "types": [{
            "name": "Tier",
            "description": "the tiers a guest may hold",
            "values": [
                { "value": "GOLD", "description": "the top tier" },
                { "value": "BASIC", "description": "the entry tier" },
            ],
        }],
        "variables": [
            {
                "name": "guest_count",
                "type": "int",
                "description": "how many guests the booking is for",
            },
            {
                "name": "guest_tier",
                "type": "Tier",
                "description": "the tier the guest holds",
            },
        ],
        "rules": [
            { "id": "SEED00000001", "expression": "guest_count <= 4" },
            { "id": "SEED00000002", "expression": "guest_tier == \"GOLD\"" },
        ],
    })
}

/// One row of rule 1: the corrections a repair carries, and what the definition it publishes must
/// then state.
struct RepairRow {
    case: &'static str,
    /// The `annotations` the start's `policyRepairAssets` carries.
    annotations: Value,
    /// The variable names the published definition must declare, in order.
    variables: &'static [&'static str],
    /// Expressions the published definition must state as rules, each exactly.
    states_rules: &'static [&'static str],
    /// Expressions the published definition must no longer state.
    drops_rules: &'static [&'static str],
    /// The values the custom type `Tier` must then state, in order, or `None` where the row does
    /// not correct them.
    type_values: Option<&'static [&'static str]>,
}

#[tokio::test]
async fn a_build_publishes_the_definition_it_ran_on_with_its_corrections_applied() {
    let rows = [
        RepairRow {
            case: "variables added",
            annotations: json!([
                {
                    "addVariable": {
                        "name": "perk000",
                        "type": "bool",
                        "description": "whether the first perk applies",
                    },
                },
                {
                    "addVariable": {
                        "name": "perk001",
                        "type": "bool",
                        "description": "whether the second perk applies",
                    },
                },
            ]),
            variables: &["guest_count", "guest_tier", "perk000", "perk001"],
            states_rules: &["guest_count <= 4", "guest_tier == \"GOLD\""],
            drops_rules: &[],
            type_values: None,
        },
        RepairRow {
            case: "a rule added and a rule updated",
            annotations: json!([
                { "addRule": { "expression": "guest_count >= 1" } },
                {
                    "updateRule": {
                        "ruleId": "SEED00000001",
                        "expression": "guest_count <= 8",
                    },
                },
            ]),
            variables: &["guest_count", "guest_tier"],
            states_rules: &[
                "guest_count <= 8",
                "guest_tier == \"GOLD\"",
                "guest_count >= 1",
            ],
            drops_rules: &["guest_count <= 4"],
            type_values: None,
        },
        RepairRow {
            case: "a rule and a variable deleted",
            annotations: json!([
                { "deleteRule": { "ruleId": "SEED00000002" } },
                { "deleteVariable": { "name": "guest_tier" } },
            ]),
            variables: &["guest_count"],
            states_rules: &["guest_count <= 4"],
            drops_rules: &["guest_tier == \"GOLD\""],
            type_values: None,
        },
        RepairRow {
            case: "a variable renamed, with the rules written over it",
            annotations: json!([
                {
                    "updateVariable": {
                        "name": "guest_count",
                        "newName": "party_size",
                        "description": "how large the party is",
                    },
                },
            ]),
            variables: &["party_size", "guest_tier"],
            states_rules: &["party_size <= 4", "guest_tier == \"GOLD\""],
            drops_rules: &["guest_count <= 4"],
            type_values: None,
        },
        RepairRow {
            case: "a custom type's values corrected",
            annotations: json!([
                {
                    "updateType": {
                        "name": "Tier",
                        "values": [
                            { "deleteTypeValue": { "value": "BASIC" } },
                            {
                                "addTypeValue": {
                                    "value": "SILVER",
                                    "description": "the middle tier",
                                },
                            },
                        ],
                    },
                },
            ]),
            variables: &["guest_count", "guest_tier"],
            states_rules: &["guest_count <= 4", "guest_tier == \"GOLD\""],
            drops_rules: &[],
            type_values: Some(&["GOLD", "SILVER"]),
        },
        RepairRow {
            case: "a correction the definition already states",
            annotations: json!([
                {
                    "addVariable": {
                        "name": "guest_count",
                        "type": "bool",
                        "description": "a second declaration of a concept already declared",
                    },
                },
                { "addRule": { "expression": "guest_count <= 4" } },
            ]),
            variables: &["guest_count", "guest_tier"],
            states_rules: &["guest_count <= 4", "guest_tier == \"GOLD\""],
            drops_rules: &[],
            type_values: None,
        },
        RepairRow {
            case: "a correction naming an element the definition does not state",
            annotations: json!([
                { "deleteRule": { "ruleId": "ABSENT000001" } },
                { "deleteVariable": { "name": "absent_concept" } },
                { "updateType": { "name": "Absent", "newName": "Renamed", "values": [] } },
            ]),
            variables: &["guest_count", "guest_tier"],
            states_rules: &["guest_count <= 4", "guest_tier == \"GOLD\""],
            drops_rules: &[],
            type_values: Some(&["GOLD", "BASIC"]),
        },
        RepairRow {
            case: "no correction at all",
            annotations: json!([]),
            variables: &["guest_count", "guest_tier"],
            states_rules: &["guest_count <= 4", "guest_tier == \"GOLD\""],
            drops_rules: &[],
            type_values: Some(&["GOLD", "BASIC"]),
        },
    ];

    let emu = emulator();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One policy per row: a policy a workflow is still building admits no second start.
        let policy_arn = policy(
            &emu,
            &format!("repaired policy {index}"),
            Some(seed_definition()),
        )
        .await;
        let id = built(
            &emu,
            &policy_arn,
            REFINE_POLICY,
            json!({
                "policyDefinition": seed_definition(),
                "workflowContent": {
                    "policyRepairAssets": { "annotations": row.annotations.clone() },
                },
            }),
        )
        .await;

        let published = published_definition(&emu, case, &policy_arn, &id).await;
        assert_eq!(
            variable_names(&published),
            row.variables
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {case:?}: the published definition must declare exactly these variables, got \
             {published:?}"
        );
        let stated = rule_expressions(&published);
        for expression in row.states_rules {
            assert!(
                stated.iter().any(|held| held == expression),
                "case {case:?}: the published definition must state the rule {expression:?}, got \
                 {stated:?}"
            );
        }
        for expression in row.drops_rules {
            assert!(
                !stated.iter().any(|held| held == expression),
                "case {case:?}: the rule {expression:?} the repair replaced must be gone, got \
                 {stated:?}"
            );
        }
        assert_eq!(
            stated.len(),
            row.states_rules.len(),
            "case {case:?}: the published definition must state exactly these rules, got {stated:?}"
        );
        if let Some(values) = row.type_values {
            let held: Vec<String> = published
                .get("types")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .flat_map(|declared| {
                    declared
                        .get("values")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .filter_map(|value| {
                    value
                        .get("value")
                        .and_then(Value::as_str)
                        .map(ToString::to_string)
                })
                .collect();
            assert_eq!(
                held,
                values
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<String>>(),
                "case {case:?}: the published type must state exactly these values, got \
                 {published:?}"
            );
        }
        // Every rule a build publishes states its human-readable form, and every id it states is
        // one the model admits (`^[A-Z][0-9A-Z]{11}$`) and states once, whether the rule came from
        // the definition the build ran on or from a correction it applied.
        let ids = rule_identifiers(&published);
        for id in &ids {
            assert!(
                id.len() == 12
                    && id.starts_with(|first: char| first.is_ascii_uppercase())
                    && id
                        .chars()
                        .all(|digit| digit.is_ascii_uppercase() || digit.is_ascii_digit()),
                "case {case:?}: a published rule id must be one the model admits, got {id:?}"
            );
        }
        let distinct: BTreeSet<&String> = ids.iter().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case:?}: the published definition must state each rule id once, got {ids:?}"
        );
        for rule in published
            .get("rules")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            assert!(
                rule.get("alternateExpression")
                    .and_then(Value::as_str)
                    .is_some_and(|alternate| !alternate.is_empty()),
                "case {case:?}: a published rule must state its human-readable form, got {rule:?}"
            );
        }
    }
}

/// One row of rule 2: a definition's types and the rules written over them, with the two
/// unused-element members the report must state for it.
struct QualityRow {
    case: &'static str,
    /// The custom types the definition declares, as `(name, values)`.
    types: &'static [(&'static str, &'static [&'static str])],
    /// The variables the definition declares, as `(name, type)`.
    variables: &'static [(&'static str, &'static str)],
    /// The rules it states, as `(id, expression)`.
    rules: &'static [(&'static str, &'static str)],
    /// `unusedTypes`: the custom types no variable and no rule names.
    unused_types: &'static [&'static str],
    /// `unusedTypeValues`: the values of the types that ARE in use that no rule names, as
    /// `(typeName, valueName)`.
    unused_type_values: &'static [(&'static str, &'static str)],
}

#[tokio::test]
async fn the_quality_reports_unused_members_partition_the_finding() {
    let rows = [
        QualityRow {
            case: "one type in use and one nothing uses",
            types: &[
                ("Beverage", &["TEA", "COFFEE", "JUICE"]),
                ("Lane", &["EXPRESS", "STANDARD"]),
            ],
            variables: &[("drink", "Beverage")],
            rules: &[("R00000000001", "drink == \"TEA\"")],
            unused_types: &["Lane"],
            unused_type_values: &[("Beverage", "COFFEE"), ("Beverage", "JUICE")],
        },
        QualityRow {
            case: "two types nothing uses",
            types: &[
                ("Beverage", &["TEA", "COFFEE"]),
                ("Lane", &["EXPRESS"]),
                ("WrapStyle", &["PLAIN", "RIBBON"]),
            ],
            variables: &[("drink", "Beverage")],
            rules: &[("R00000000001", "drink == \"TEA\"")],
            unused_types: &["Lane", "WrapStyle"],
            unused_type_values: &[("Beverage", "COFFEE")],
        },
        QualityRow {
            case: "every type in use and every value named",
            types: &[("Beverage", &["TEA", "COFFEE"])],
            variables: &[("drink", "Beverage")],
            rules: &[("R00000000001", "drink == \"TEA\" or drink == \"COFFEE\"")],
            unused_types: &[],
            unused_type_values: &[],
        },
        QualityRow {
            case: "a type a rule names without any variable being declared of it",
            types: &[("Beverage", &["TEA", "COFFEE"]), ("Lane", &["EXPRESS"])],
            variables: &[("drink", "Beverage")],
            rules: &[
                ("R00000000001", "drink == \"TEA\""),
                ("R00000000002", "Lane == \"EXPRESS\""),
            ],
            unused_types: &[],
            unused_type_values: &[("Beverage", "COFFEE")],
        },
    ];

    let emu = emulator();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let definition = json!({
            "version": DEFINITION_FORMAT_VERSION,
            "types": row
                .types
                .iter()
                .map(|(name, values)| json!({
                    "name": name,
                    "description": format!("the {name} type"),
                    "values": values
                        .iter()
                        .map(|value| json!({ "value": value }))
                        .collect::<Vec<Value>>(),
                }))
                .collect::<Vec<Value>>(),
            "variables": row
                .variables
                .iter()
                .map(|(name, named_type)| json!({
                    "name": name,
                    "type": named_type,
                    "description": format!("the {name} concept"),
                }))
                .collect::<Vec<Value>>(),
            "rules": row
                .rules
                .iter()
                .map(|(id, expression)| json!({ "id": id, "expression": expression }))
                .collect::<Vec<Value>>(),
        });
        let policy_arn = policy(&emu, &format!("quality policy {index}"), None).await;
        let id = built(
            &emu,
            &policy_arn,
            IMPORT_POLICY,
            json!({ "policyDefinition": definition }),
        )
        .await;

        let read = result_assets(&emu, &policy_arn, &id, "QUALITY_REPORT").await;
        let report = asset_of(case, &read, "qualityReport");
        assert_eq!(
            report.get("unusedTypes"),
            Some(&json!(row.unused_types)),
            "case {case:?}: a type nothing names must be reported once, by name, got {report:?}"
        );
        assert_eq!(
            report.get("unusedTypeValues"),
            Some(&json!(row
                .unused_type_values
                .iter()
                .map(|(type_name, value_name)| json!({
                    "typeName": type_name,
                    "valueName": value_name,
                }))
                .collect::<Vec<Value>>())),
            "case {case:?}: only the unused values of the types IN USE may be reported, got \
             {report:?}"
        );
        // The two members partition the finding: no value of a type `unusedTypes` names is
        // reported again one by one.
        let reported: BTreeSet<&str> = report
            .get("unusedTypeValues")
            .and_then(Value::as_array)
            .map(|pairs| {
                pairs
                    .iter()
                    .filter_map(|pair| pair.get("typeName").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        for unused in row.unused_types {
            assert!(
                !reported.contains(unused),
                "case {case:?}: the values of the unused type {unused:?} must not be reported \
                 again, got {report:?}"
            );
        }
    }
}
