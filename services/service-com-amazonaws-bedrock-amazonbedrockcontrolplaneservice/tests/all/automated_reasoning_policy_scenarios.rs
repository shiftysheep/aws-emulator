// SPDX-License-Identifier: CC0-1.0

//! The TEST SCENARIOS of an Automated Reasoning policy build workflow end-to-end:
//! `StartAutomatedReasoningPolicyBuildWorkflow` runs the build,
//! `GetAutomatedReasoningPolicyNextScenario` reports the next scenario to validate and
//! `UpdateAutomatedReasoningPolicyAnnotations` records the feedback that moves the interactive
//! refinement loop on, over the same `MultiServiceRouter` the emulator boots.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **Only a scenario-generating build holds a scenario set**: over every
//!    `AutomatedReasoningPolicyBuildWorkflowType` the model admits, a completed build of the
//!    type named for generating policy scenarios reports a scenario, and a completed build of
//!    every other type is refused `ResourceNotFoundException` carrying the scenario-asset
//!    sentence — whatever rules the policy it built holds. That sentence is FIXED text: over
//!    builds of different types, over policies stating different rules and under different
//!    identifiers it is the same bytes, and it names neither the policy nor the workflow the
//!    request addressed.
//! 2. **The set is the worlds the policy's rules admit**: over definitions stating one, two and
//!    three rules, a rule over an enum concept and two rules admitting one world, each scenario
//!    states ONE assignment of the concepts its rule names under which that rule holds — its
//!    `expression` that assignment as formal logic, its `alternateExpression` the same
//!    assignment in words (so the two members are two renderings rather than one value twice),
//!    the rule ids it was enumerated from, and `SATISFIABLE` as the outcome of checking one
//!    admitted world against the policy — and the definition the build runs on is the one its
//!    `sourceContent` carried where it carried one, the policy's draft otherwise.
//! 3. **The loop is walked by FEEDBACK, not by asking**: two reads taken with one annotation
//!    set report ONE scenario, writing scenario feedback for the scenario in hand reports the
//!    next one, and a set every scenario of which has been answered is reported as the 200
//!    carrying no `scenario` rather than as a refusal.
//! 4. **A build that has not generated them has none**: a scenario build the clock has not yet
//!    carried to its completion, one a cancel stopped, one whose policy states no rule and one
//!    whose every rule is logic this service does not decide are each refused with the same
//!    wording as a build of another kind.
//! 5. **A scenario is addressed by the policy AND the workflow**: an ARN naming no policy of
//!    this account, an id nothing started, and one policy's workflow id under another policy
//!    are each refused `ResourceNotFoundException` with this service's wording for the half
//!    that is missing.
//!
//! Every expectation is derived from the model, cited per row
//! (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyNextScenario")` /
//! `query="shape"`). The requests go through `crate::support` — the ONE harness every suite in
//! this crate drives the emulator with.

use std::time::Duration;

use serde_json::{json, Value};

use crate::support::{
    age_build_workflow, emulator, label, Emulator, Reply, ACCOUNT, REGION,
};

/// Every `AutomatedReasoningPolicyBuildWorkflowType` the model admits
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyBuildWorkflowType")`).
const WORKFLOW_TYPES: &[&str] = &[
    "INGEST_CONTENT",
    "REFINE_POLICY",
    "IMPORT_POLICY",
    "GENERATE_FIDELITY_REPORT",
    "GENERATE_POLICY_SCENARIOS",
    "RESOLVE_POLICY_AMBIGUITIES",
    "ITERATIVELY_REFINE_POLICY",
];

/// The one `AutomatedReasoningPolicyBuildWorkflowType` whose build generates the policy's test
/// scenarios, which is also the asset type those scenarios are published under
/// (`AutomatedReasoningPolicyBuildResultAssetType$POLICY_SCENARIOS`).
const SCENARIO_WORKFLOW_TYPE: &str = "GENERATE_POLICY_SCENARIOS";

/// The `ResourceNotFoundException` message a read of the next scenario of a build workflow that
/// published no scenario ASSETS is answered with: every word of it is fixed text for this error
/// class, which states that the scenario assets are missing and that only a build of the
/// scenario-generating type produces them, so it is asserted verbatim.
const NO_SCENARIOS_MESSAGE: &str = "No scenario assets found. Scenarios are no longer generated \
     as part of INGEST_CONTENT, REFINE_POLICY, and IMPORT_POLICY build workflows. Please start a \
     separate build workflow with buildWorkflowType GENERATE_POLICY_SCENARIOS to generate \
     scenarios.";

/// The `ResourceNotFoundException` message a request addressing an Automated Reasoning policy
/// this account holds none of is answered with.
const POLICY_NOT_FOUND_MESSAGE: &str = "Policy does not exist";

/// The `ResourceNotFoundException` message a request addressed BY a `buildWorkflowId` this
/// policy holds no workflow under is answered with.
const WORKFLOW_NOT_FOUND_MESSAGE: &str = "Build workflow not found";

/// A `buildWorkflowId` nothing has minted that is still one the member's pattern admits
/// (`^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$`), so a request
/// carrying it is refused for the resource being absent rather than for the id being malformed.
const UNMINTED_WORKFLOW_ID: &str = "00000000-0000-4000-8000-000000000000";

/// How far a started build workflow must be aged for the clock to owe it every status of its
/// progression, so a build that has RUN is read without waiting for it.
const WHOLE_BUILD: Duration = Duration::from_secs(60);

/// The `expectedResult` a scenario generated out of the policy's own rules carries, named as
/// `AutomatedReasoningCheckResult` spells it
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckResult")`): a scenario states one
/// world the policy's rules ADMIT rather than one they entail, which is the result the model
/// defines for claims that "could be either true or false depending on additional assumptions"
/// (`smithy_query(query="doc",shape="AutomatedReasoningCheckSatisfiableFinding")`).
const EXPECTED_RESULT: &str = "SATISFIABLE";

/// A source document's bytes on the wire: `AutomatedReasoningPolicyBuildDocumentBlob` is a
/// `blob` (`@length(1, 5000000)`), which this protocol carries base64-encoded — this is
/// `policy rules`.
const DOCUMENT_BLOB: &str = "cG9saWN5IHJ1bGVz";

/// The variables every definition in this suite declares, so each rule expression below is
/// formal logic over concepts the definition itself states — which is what this service admits
/// a policy definition as (`AutomatedReasoningPolicyDefinition`). A variable's `type` is one of
/// the built-in names or a custom type the definition declares ([`types`]), the custom ones
/// being enum-based (`AutomatedReasoningPolicyDefinitionType`).
fn variables() -> Value {
    json!([
        {
            "name": "isOverdue",
            "type": "bool",
            "description": "whether the invoice is past its due date",
        },
        {
            "name": "lateFeeCharged",
            "type": "bool",
            "description": "whether a late fee has been charged",
        },
        {
            "name": "shipping",
            "type": "ShippingSpeed",
            "description": "how fast the order was shipped",
        },
        {
            "name": "daysSinceReceipt",
            "type": "int",
            "description": "how long ago the customer got the order",
        },
    ])
}

/// The custom variable type every definition in this suite declares: an enum-based type, which
/// is what a custom type of a policy definition is
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionType")`).
fn types() -> Value {
    json!([
        {
            "name": "ShippingSpeed",
            "description": "the shipping speeds this policy knows",
            "values": [
                { "value": "standard", "description": "the default speed" },
                { "value": "express", "description": "the faster speed" },
            ],
        },
    ])
}

/// A policy definition stating `rules`, as `AutomatedReasoningPolicyDefinition` spells one.
fn definition(rules: Value) -> Value {
    json!({
        "version": "1",
        "types": types(),
        "variables": variables(),
        "rules": rules,
    })
}

/// One rule of a definition: `id` is an `AutomatedReasoningPolicyDefinitionRuleId`
/// (`^[A-Z][0-9A-Z]{11}$`), and `alternate` is the human-readable form the member admits but
/// does not require.
fn rule(id: &str, expression: &str, alternate: Option<&str>) -> Value {
    match alternate {
        Some(alternate) => json!({
            "id": id,
            "expression": expression,
            "alternateExpression": alternate,
        }),
        None => json!({ "id": id, "expression": expression }),
    }
}

/// `CreateAutomatedReasoningPolicy`, with `policy_definition` as the draft the policy is
/// created with; hands back the `policyArn` it minted.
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

/// `StartAutomatedReasoningPolicyBuildWorkflow`: the `sourceContent` is the request's
/// `@httpPayload`, and the policy ARN and the workflow type are path labels.
async fn start(emu: &Emulator, policy_arn: &str, workflow_type: &str, source: Value) -> String {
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
        "case {workflow_type:?}: StartAutomatedReasoningPolicyBuildWorkflow must answer 200, \
         got {} {:?}",
        started.status, started.body
    );
    started.text("buildWorkflowId")
}

/// The `sourceContent` a build of `workflow_type` is started from: the form that type is
/// documented as being built from, and the bare source for a type the model names no form for
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyWorkflowTypeContent")`).
fn source_for(workflow_type: &str) -> Value {
    match workflow_type {
        "INGEST_CONTENT" => json!({
            "workflowContent": {
                "documents": [{
                    "document": DOCUMENT_BLOB,
                    "documentContentType": "txt",
                    "documentName": "returns.txt",
                }],
            },
        }),
        "REFINE_POLICY" => json!({
            "workflowContent": { "policyRepairAssets": { "annotations": [] } },
        }),
        "GENERATE_FIDELITY_REPORT" => json!({
            "workflowContent": {
                "generateFidelityReportContent": {
                    "documents": [{
                        "document": DOCUMENT_BLOB,
                        "documentContentType": "pdf",
                        "documentName": "returns.pdf",
                    }],
                },
            },
        }),
        "ITERATIVELY_REFINE_POLICY" => json!({
            // A refinement is built FROM the definition the request carries, beside the
            // documents that guide it.
            "policyDefinition": { "version": "1", "types": [], "variables": [], "rules": [] },
            "workflowContent": {
                "iterativeRefinementContent": {
                    "documents": [{
                        "document": DOCUMENT_BLOB,
                        "documentContentType": "txt",
                        "documentName": "returns.txt",
                    }],
                    "feedback": "tighten the window",
                },
            },
        }),
        // An import builds the policy FROM the definition the request carries, so its source
        // states one (under the definition format version this service publishes).
        "IMPORT_POLICY" => json!({
            "policyDefinition": { "version": "1", "types": [], "variables": [], "rules": [] },
        }),
        // A type the model names no `workflowContent` form for is built from the policy
        // itself, so no form is wrong for it — but `sourceContent` still has to carry
        // CONTENT, so these are started from the document list every kind of build admits.
        _ => json!({
            "workflowContent": {
                "documents": [{
                    "document": DOCUMENT_BLOB,
                    "documentContentType": "txt",
                    "documentName": "returns.txt",
                }],
            },
        }),
    }
}

/// `GetAutomatedReasoningPolicyNextScenario`: the policy ARN and the workflow id are path labels
/// and the request carries no body at all.
async fn next_scenario(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/scenarios",
            label(policy_arn)
        ),
        None,
    )
    .await
}

/// `GetAutomatedReasoningPolicyAnnotations`, which is where the concurrency token a write to the
/// annotation set is held against comes from.
async fn annotation_set_hash(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> String {
    let read = emu
        .call(
            "GET",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/annotations",
                label(policy_arn)
            ),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "GetAutomatedReasoningPolicyAnnotations must answer 200, got {} {:?}",
        read.status, read.body
    );
    read.text("annotationSetHash")
}

/// Write `annotations` onto a workflow's annotation set through
/// `UpdateAutomatedReasoningPolicyAnnotations`, held against the hash the set carries now.
async fn write_annotations(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    annotations: &[Value],
) {
    let token = annotation_set_hash(emu, policy_arn, build_workflow_id).await;
    let written = emu
        .call(
            "PATCH",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{build_workflow_id}/annotations",
                label(policy_arn)
            ),
            Some(json!({
                "annotations": annotations,
                "lastUpdatedAnnotationSetHash": token,
            })),
        )
        .await;
    assert_eq!(
        written.status, 200,
        "UpdateAutomatedReasoningPolicyAnnotations must answer 200, got {} {:?}",
        written.status, written.body
    );
}

/// The feedback annotation that answers the scenario `expression` names, as
/// `AutomatedReasoningPolicyUpdateFromScenarioFeedbackAnnotation` spells one.
fn scenario_feedback(expression: &str) -> Value {
    json!({
        "updateFromScenarioFeedback": {
            "scenarioExpression": expression,
            "feedback": "this scenario reads correctly",
        },
    })
}

/// A policy with `rules` and a build of `workflow_type` over it that the clock has carried all
/// the way through its progression; hands back the policy ARN and the workflow id.
async fn built(emu: &Emulator, name: &str, workflow_type: &str, rules: Value) -> (String, String) {
    let policy_arn = policy(emu, name, Some(definition(rules))).await;
    let id = start(emu, &policy_arn, workflow_type, source_for(workflow_type)).await;
    age_build_workflow(emu, &policy_arn, &id, WHOLE_BUILD);
    (policy_arn, id)
}

/// The scenario a 200 reports, with every member the model requires on one
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyScenario")`) asserted present.
fn scenario_of(case: &str, reply: &Reply) -> Value {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the read must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let scenario = reply.get("scenario");
    assert!(
        scenario.is_object(),
        "case {case:?}: the read must report a scenario, got {scenario:?}"
    );
    scenario
}

/// The two rules rule 1 is asserted over, so no row of it depends on the policy holding
/// exactly one rule.
fn two_rules() -> Value {
    json!([
        rule(
            "R00000000001",
            "(=> isOverdue lateFeeCharged)",
            Some("an overdue invoice carries a late fee"),
        ),
        rule("R00000000002", "(= shipping express)", None),
    ])
}

/// The first world the first rule of [`two_rules`] admits: an implication holds wherever its
/// premise does not, so the first world tried — the premise false and the consequent true — is
/// one of them.
const FIRST_WORLD_OF_TWO_RULES: &str = "(and (= isOverdue false) (= lateFeeCharged true))";

#[tokio::test]
async fn only_a_scenario_generating_build_holds_a_scenario_set() {
    let emu = emulator();
    for (index, workflow_type) in WORKFLOW_TYPES.iter().enumerate() {
        // One policy per row: a policy a workflow is still building admits no second start,
        // so each row's build is a build of its own policy.
        let name = format!("scenario policy {index}");
        let (policy_arn, id) = built(&emu, &name, workflow_type, two_rules()).await;

        let read = next_scenario(&emu, &policy_arn, &id).await;
        if *workflow_type == SCENARIO_WORKFLOW_TYPE {
            let scenario = scenario_of(workflow_type, &read);
            assert_eq!(
                scenario.get("expression").and_then(Value::as_str),
                Some(FIRST_WORLD_OF_TWO_RULES),
                "case {workflow_type:?}: the scenario must state a world the policy's first rule \
                 admits, got {scenario:?}"
            );
            continue;
        }
        assert_eq!(
            read.status, 404,
            "case {workflow_type:?}: a build that generates no scenarios must answer 404, got {} \
             {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {workflow_type:?}: the refusal must be ResourceNotFoundException, got {:?}",
            read.error
        );
        assert_eq!(
            read.text("message"),
            NO_SCENARIOS_MESSAGE,
            "case {workflow_type:?}: the refusal must carry this service's wording for a \
             workflow that generated no scenarios, got {:?}",
            read.get("message")
        );
    }
}

#[tokio::test]
async fn the_no_scenario_assets_refusal_interpolates_nothing() {
    let emu = emulator();
    // The rows differ in the build workflow type that published no scenario assets, in the rules
    // the policy it built states and in both identifiers, so a sentence assembled from any part
    // of the request or of the state would differ between them.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "an import build of a two-rule policy",
            "IMPORT_POLICY",
            two_rules(),
        ),
        (
            "an ingest build of a one-rule policy",
            "INGEST_CONTENT",
            json!([rule("R00000000002", "(not lateFeeCharged)", None)]),
        ),
        (
            "a refine build of a policy stating no rule",
            "REFINE_POLICY",
            json!([]),
        ),
    ];
    for (index, (case, workflow_type, rules)) in rows.into_iter().enumerate() {
        let name = format!("fixed refusal policy {index}");
        let (policy_arn, id) = built(&emu, &name, workflow_type, rules).await;

        let read = next_scenario(&emu, &policy_arn, &id).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a workflow that published no scenario assets must answer 404, got {} \
             {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: the refusal must be ResourceNotFoundException, got {:?}",
            read.error
        );
        let message = read.text("message");
        assert_eq!(
            message, NO_SCENARIOS_MESSAGE,
            "case {case:?}: the refusal must carry the fixed scenario-asset sentence, got \
             {message:?}"
        );
        // Fixed text: the sentence names the resource and the build workflow type that produces
        // it, and nothing the request addressed it by.
        assert!(
            !message.contains(&id) && !message.contains(&label(&policy_arn)),
            "case {case:?}: the refusal must name neither the policy nor the workflow it was \
             addressed by, got {message:?}"
        );
    }
}

/// One row of the rule that a scenario set is the WORLDS a policy definition's rules admit: the
/// definition under test, where it travels, and the scenario a read must report first.
struct DerivedRow {
    case: &'static str,
    /// The `rules` the definition states.
    rules: Value,
    /// Whether that definition travels in the build's own `sourceContent` rather than as the
    /// policy's draft.
    from_source: bool,
    expression: &'static str,
    alternate: &'static str,
    rule_ids: Vec<&'static str>,
}

#[tokio::test]
async fn the_scenario_set_is_the_worlds_the_policy_definitions_rules_admit() {
    let emu = emulator();
    // Each row: a case name, the rules the definition states, whether the definition travels in
    // the build's own `sourceContent` rather than as the policy's draft, and the scenario the
    // read must report FIRST (expression, alternate expression, rule ids). The rows differ in
    // how many rules the definition states, in the connective each rule is written with, in
    // whether the concepts it names are truth values or the values of a custom enum type, and
    // in how many concepts one rule names.
    let rows: Vec<DerivedRow> = vec![
        DerivedRow {
            case: "an implication over two truth values",
            rules: json!([rule(
                "R00000000001",
                "(=> isOverdue lateFeeCharged)",
                Some("an overdue invoice carries a late fee"),
            )]),
            from_source: false,
            // An implication holds wherever its premise does not, so the first world tried —
            // its premise false and its consequent true — is one it admits. The rule's own
            // human-readable form is prose about the RULE rather than about one world, so a
            // scenario renders its own assignment instead.
            expression: "(and (= isOverdue false) (= lateFeeCharged true))",
            alternate: "isOverdue is false and lateFeeCharged is true",
            rule_ids: vec!["R00000000001"],
        },
        DerivedRow {
            case: "a conjunction over two truth values",
            rules: json!([rule("R00000000001", "(and isOverdue lateFeeCharged)", None)]),
            from_source: false,
            // A conjunction admits the one world: both of its concepts hold.
            expression: "(and (= isOverdue true) (= lateFeeCharged true))",
            alternate: "isOverdue is true and lateFeeCharged is true",
            rule_ids: vec!["R00000000001"],
        },
        DerivedRow {
            case: "a rule over one concept of a custom enum type",
            rules: json!([rule("R00000000001", "(= shipping express)", None)]),
            from_source: false,
            // One concept fixed is one equality rather than a conjunction of one.
            expression: "(= shipping express)",
            alternate: "shipping is express",
            rule_ids: vec!["R00000000001"],
        },
        DerivedRow {
            case: "two rules admitting one world",
            rules: json!([
                rule("R00000000001", "(and isOverdue lateFeeCharged)", None),
                rule("R00000000002", "(= isOverdue lateFeeCharged)", None),
            ]),
            from_source: false,
            // One world is one scenario of the set, naming every rule it was enumerated from.
            expression: "(and (= isOverdue true) (= lateFeeCharged true))",
            alternate: "isOverdue is true and lateFeeCharged is true",
            rule_ids: vec!["R00000000001", "R00000000002"],
        },
        DerivedRow {
            case: "three rules",
            rules: json!([
                rule("R00000000003", "(not lateFeeCharged)", Some("no late fee")),
                rule("R00000000001", "(= shipping standard)", None),
                rule("R00000000002", "(and isOverdue lateFeeCharged)", None),
            ]),
            from_source: false,
            // The set is walked rule by rule in the order the definition states them, so the
            // first scenario is a world of the first rule whatever the ids sort to; a negation
            // is satisfied by the concept it negates being false.
            expression: "(= lateFeeCharged false)",
            alternate: "lateFeeCharged is false",
            rule_ids: vec!["R00000000003"],
        },
        DerivedRow {
            case: "a definition the build's own source content carried",
            rules: json!([rule(
                "R00000000009",
                "(or isOverdue lateFeeCharged)",
                Some("either the invoice is overdue or a fee was charged"),
            )]),
            from_source: true,
            expression: "(and (= isOverdue true) (= lateFeeCharged true))",
            alternate: "isOverdue is true and lateFeeCharged is true",
            rule_ids: vec!["R00000000009"],
        },
    ];

    for (
        index,
        DerivedRow {
            case,
            rules,
            from_source,
            expression,
            alternate,
            rule_ids,
        },
    ) in rows.into_iter().enumerate()
    {
        let name = format!("derived scenario policy {index}");
        let (policy_arn, id) = if from_source {
            // A build started from "an existing policy definition that serves as the starting
            // point for the build workflow" runs on THAT definition, so the scenarios are its
            // rules rather than the (empty) draft's.
            let policy_arn = policy(&emu, &name, None).await;
            let id = start(
                &emu,
                &policy_arn,
                SCENARIO_WORKFLOW_TYPE,
                json!({ "policyDefinition": definition(rules) }),
            )
            .await;
            age_build_workflow(&emu, &policy_arn, &id, WHOLE_BUILD);
            (policy_arn, id)
        } else {
            built(&emu, &name, SCENARIO_WORKFLOW_TYPE, rules).await
        };

        let read = next_scenario(&emu, &policy_arn, &id).await;
        let scenario = scenario_of(case, &read);
        assert_eq!(
            read.text("policyArn"),
            policy_arn,
            "case {case:?}: the read must report the policy it was addressed under, got {:?}",
            read.get("policyArn")
        );
        assert_eq!(
            scenario.get("expression").and_then(Value::as_str),
            Some(expression),
            "case {case:?}: the scenario must state one world the rule admits, got {scenario:?}"
        );
        assert_eq!(
            scenario.get("alternateExpression").and_then(Value::as_str),
            Some(alternate),
            "case {case:?}: the scenario must render that same world in words, got {scenario:?}"
        );
        assert_ne!(
            scenario.get("alternateExpression"),
            scenario.get("expression"),
            "case {case:?}: the two renderings of a scenario must differ, got {scenario:?}"
        );
        assert_eq!(
            scenario.get("expectedResult").and_then(Value::as_str),
            Some(EXPECTED_RESULT),
            "case {case:?}: checking one world the policy admits against that policy is \
             expected to be possible rather than entailed, got {scenario:?}"
        );
        assert_eq!(
            scenario.get("ruleIds").and_then(Value::as_array),
            Some(
                &rule_ids
                    .iter()
                    .map(|id| Value::String((*id).to_string()))
                    .collect::<Vec<Value>>()
            ),
            "case {case:?}: the scenario must name the rules its world was enumerated from, got \
             {scenario:?}"
        );
        let expression = scenario
            .get("expression")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            expression.chars().count() <= 1024,
            "case {case:?}: `AutomatedReasoningPolicyScenarioExpression` is @length(max: 1024), \
             got {} characters",
            expression.chars().count()
        );
    }
}

#[tokio::test]
async fn the_loop_is_walked_by_feedback_rather_than_by_asking() {
    let emu = emulator();
    // One rule over two truth values, so the set the loop walks is every world that rule admits:
    // an implication rules out only the world where its premise holds and its consequent does
    // not, and the worlds are tried with each concept's satisfying value first.
    let rules = json!([rule("R00000000001", "(=> isOverdue lateFeeCharged)", None)]);
    let worlds = [
        "(and (= isOverdue false) (= lateFeeCharged true))",
        "(and (= isOverdue true) (= lateFeeCharged true))",
        "(and (= isOverdue false) (= lateFeeCharged false))",
    ];
    let (policy_arn, id) = built(&emu, "walked scenario policy", SCENARIO_WORKFLOW_TYPE, rules).await;

    // Asking twice over does not move the loop on: the read is `@readonly`, so what a second
    // caller sees is what the first one saw.
    let first = scenario_of("the first read", &next_scenario(&emu, &policy_arn, &id).await);
    let again = scenario_of("a second read", &next_scenario(&emu, &policy_arn, &id).await);
    assert_eq!(
        first, again,
        "two reads taken with one annotation set must report ONE scenario, got {first:?} then \
         {again:?}"
    );

    // The caller's own feedback is what moves it on, world by world, in the order the set is
    // enumerated — and the set is every world the rule admits and no other.
    let mut answered: Vec<Value> = Vec::new();
    for (index, world) in worlds.iter().enumerate() {
        let read = next_scenario(&emu, &policy_arn, &id).await;
        let scenario = scenario_of(world, &read);
        assert_eq!(
            scenario.get("expression").and_then(Value::as_str),
            Some(*world),
            "case {index}: the read must report the next world the rule admits, got {scenario:?}"
        );
        answered.push(scenario_feedback(world));
        write_annotations(&emu, &policy_arn, &id, &answered).await;
    }

    // A set every scenario of which has been answered is reported rather than refused:
    // `scenario` is an optional output member, so the 200 simply carries none.
    let exhausted = next_scenario(&emu, &policy_arn, &id).await;
    assert_eq!(
        exhausted.status, 200,
        "an answered set must still answer 200, got {} {:?}",
        exhausted.status, exhausted.body
    );
    assert_eq!(
        exhausted.get("scenario"),
        Value::Null,
        "an answered set must carry no scenario, got {:?}",
        exhausted.get("scenario")
    );
    assert_eq!(
        exhausted.text("policyArn"),
        policy_arn,
        "the read must still report the policy it was addressed under, got {:?}",
        exhausted.get("policyArn")
    );
}

#[tokio::test]
async fn a_build_that_has_not_generated_scenarios_has_none() {
    let emu = emulator();
    let rules = json!([rule("R00000000001", "(=> isOverdue lateFeeCharged)", None)]);

    // A scenario build the clock has not carried to its completion yet has generated nothing,
    // whatever its policy states.
    let running_arn = policy(&emu, "running scenario policy", Some(definition(rules.clone()))).await;
    let running = start(
        &emu,
        &running_arn,
        SCENARIO_WORKFLOW_TYPE,
        source_for(SCENARIO_WORKFLOW_TYPE),
    )
    .await;

    // A scenario build a cancel stopped never finishes, so it never generates them.
    let cancelled_arn = policy(
        &emu,
        "cancelled scenario policy",
        Some(definition(rules.clone())),
    )
    .await;
    let cancelled = start(
        &emu,
        &cancelled_arn,
        SCENARIO_WORKFLOW_TYPE,
        source_for(SCENARIO_WORKFLOW_TYPE),
    )
    .await;
    let stopped = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{cancelled}/cancel",
                label(&cancelled_arn)
            ),
            Some(json!({})),
        )
        .await;
    // `@http(code: 202)` on the cancel
    // (`smithy_query(query="operation",operation="CancelAutomatedReasoningPolicyBuildWorkflow")`).
    assert_eq!(
        stopped.status, 202,
        "CancelAutomatedReasoningPolicyBuildWorkflow must answer 202, got {} {:?}",
        stopped.status, stopped.body
    );
    age_build_workflow(&emu, &cancelled_arn, &cancelled, WHOLE_BUILD);

    // A completed scenario build of a policy stating NO rule has no condition to put to it.
    let (ruleless_arn, ruleless) = built(
        &emu,
        "ruleless scenario policy",
        SCENARIO_WORKFLOW_TYPE,
        json!([]),
    )
    .await;

    // And one whose policy carries no definition at all.
    let bare_arn = policy(&emu, "bare scenario policy", None).await;
    let bare = start(
        &emu,
        &bare_arn,
        SCENARIO_WORKFLOW_TYPE,
        source_for(SCENARIO_WORKFLOW_TYPE),
    )
    .await;
    age_build_workflow(&emu, &bare_arn, &bare, WHOLE_BUILD);

    // And one whose every rule is logic this service does not decide: a comparison over a
    // concept that ranges over the numbers states a condition over worlds no enumeration walks,
    // so no world of it is put to the policy as a scenario.
    let (undecided_arn, undecided) = built(
        &emu,
        "undecided scenario policy",
        SCENARIO_WORKFLOW_TYPE,
        json!([rule("R00000000001", "(< daysSinceReceipt 30)", None)]),
    )
    .await;

    let rows: Vec<(&str, &str, &str)> = vec![
        ("a build that is still running", &running_arn, &running),
        ("a build a cancel stopped", &cancelled_arn, &cancelled),
        ("a policy stating no rule", &ruleless_arn, &ruleless),
        ("a policy carrying no definition", &bare_arn, &bare),
        (
            "a policy whose rule is not decided here",
            &undecided_arn,
            &undecided,
        ),
    ];
    for (case, policy_arn, build_workflow_id) in rows {
        let read = next_scenario(&emu, policy_arn, build_workflow_id).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a workflow that generated no scenarios must answer 404, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: the refusal must be ResourceNotFoundException, got {:?}",
            read.error
        );
        assert_eq!(
            read.text("message"),
            NO_SCENARIOS_MESSAGE,
            "case {case:?}: the refusal must carry this service's wording for a workflow that \
             generated no scenarios, got {:?}",
            read.get("message")
        );
    }

    // The build that DID run its scenarios answers one, so the rows above were refused for the
    // scenarios they addressed and not because the operation refuses everything.
    let (built_arn, built_id) = built(
        &emu,
        "generated scenario policy",
        SCENARIO_WORKFLOW_TYPE,
        rules,
    )
    .await;
    scenario_of(
        "a completed scenario build",
        &next_scenario(&emu, &built_arn, &built_id).await,
    );
}

#[tokio::test]
async fn the_next_scenario_is_addressed_by_the_policy_and_the_workflow() {
    let emu = emulator();
    let rules = json!([rule("R00000000001", "(=> isOverdue lateFeeCharged)", None)]);
    let (policy_arn, id) = built(
        &emu,
        "addressed scenario policy",
        SCENARIO_WORKFLOW_TYPE,
        rules,
    )
    .await;
    let other_arn = policy(&emu, "another scenario policy", None).await;

    let rows: Vec<(&str, String, String, &str)> = vec![
        (
            "an ARN naming no policy of this account",
            format!("arn:aws:bedrock:{REGION}:{ACCOUNT}:automated-reasoning-policy/zzzzzzzzzzzz"),
            id.clone(),
            POLICY_NOT_FOUND_MESSAGE,
        ),
        (
            "a version of a policy that has cut none",
            format!("{policy_arn}:1"),
            id.clone(),
            POLICY_NOT_FOUND_MESSAGE,
        ),
        (
            "an id nothing started",
            policy_arn.clone(),
            UNMINTED_WORKFLOW_ID.to_string(),
            WORKFLOW_NOT_FOUND_MESSAGE,
        ),
        (
            "one policy's workflow id under another policy",
            other_arn.clone(),
            id.clone(),
            WORKFLOW_NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, arn, build_workflow_id, expected) in rows {
        let read = next_scenario(&emu, &arn, &build_workflow_id).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: the read must answer 404, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: the read must be refused ResourceNotFoundException, got {:?}",
            read.error
        );
        assert_eq!(
            read.text("message"),
            expected,
            "case {case:?}: the refusal must carry this service's wording for the half that is \
             missing, got {:?}",
            read.get("message")
        );
    }

    // The pair that DOES name a scenario still answers it.
    scenario_of(
        "the pair that names a scenario",
        &next_scenario(&emu, &policy_arn, &id).await,
    );
}
