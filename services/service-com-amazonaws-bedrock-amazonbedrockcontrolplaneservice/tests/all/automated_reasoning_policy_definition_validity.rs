// SPDX-License-Identifier: CC0-1.0

//! Whether a policy definition is a VALID Automated Reasoning policy, end to end over
//! `CreateAutomatedReasoningPolicy` and `UpdateAutomatedReasoningPolicy`.
//!
//! The rule under test: **a definition is written only when its logic can be read — each name
//! it declares denotes one thing, each rule's expression is one expression whose groups close,
//! and each name a rule carries is one the definition declares or one of the language's own
//! words — and a definition breaking any of that is refused with the modelled
//! `ValidationException` (HTTP 400) and Amazon Bedrock's fixed sentence, before the write
//! lands.** A policy definition is "the formal logic rules, variables, and custom variable
//! types that define an Automated Reasoning policy"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinition")`), so a rule over a
//! concept the policy does not have, a rule under an id another rule also carries, or an
//! expression whose parentheses do not close, constrains nothing a model response could be
//! checked against: storing it would pin a definition every later build, test and read runs
//! against.
//!
//! The rows differ along what the rule generalises over: which part of the definition is
//! unreadable (a declared name, a rule id, a type value, an expression's groups, a name a rule
//! carries), which rule of several carries it, the FORM the expression is written in (the
//! parenthesised prefix form the recorded policies use and an infix comparison), whether a name
//! is one word or several, and whether the definition reaches the service through the create or
//! through the update.
//!
//! The refusal's wording follows from WHERE the defect is: a rule that names a concept the
//! definition does not declare is reported AS THAT RULE, in Amazon Bedrock's sentence naming it
//! ([`rule_refusal`]), while a definition that says two things under one name or carries an
//! expression that cannot be read at all is refused with the one fixed sentence that states
//! nothing but the verdict ([`NOT_VALID`]).

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply};

/// The modelled refusal a definition that is not a valid policy is answered with.
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "ValidationException";

/// Amazon Bedrock's sentence for a definition that is not a valid policy, word for word
/// (`src/state/automated_reasoning_policies.rs`). Entirely fixed text.
const NOT_VALID: &str = "Policy is not valid.";

/// Amazon Bedrock's sentence for a RULE that names a concept the definition does not declare:
/// fixed text around the offending rule's id, which is its only variable part.
fn rule_refusal(rule_id: &str) -> String {
    format!(
        "Rule \"{rule_id}\" uses a name that is not defined or does not evaluate to a boolean \
         value."
    )
}

/// The custom type every row below may name: an enum-based type with two values.
fn weather_type() -> Value {
    json!({
        "name": "Weather",
        "description": "the weather a claim is about",
        "values": [{ "value": "Rain" }, { "value": "Sun" }],
    })
}

/// One definition carrying the custom type above, the `variables` of `variables` as
/// `(name, type)` pairs, and `rules` as `(id, expression)` pairs.
fn definition(variables: &[(&str, &str)], rules: &[(&str, &str)]) -> Value {
    json!({
        "version": "1",
        "types": [weather_type()],
        "variables": variables
            .iter()
            .map(|(name, named_type)| json!({
                "name": name,
                "type": named_type,
                "description": format!("what {name} stands for"),
            }))
            .collect::<Vec<Value>>(),
        "rules": rules
            .iter()
            .map(|(id, expression)| json!({ "id": id, "expression": expression }))
            .collect::<Vec<Value>>(),
    })
}

/// The variables most rows declare: a count, a flag, a value of the custom type, and one whose
/// name is several words — the form `AutomatedReasoningPolicyDefinitionVariableName`'s own
/// pattern admits (`^\p{L}[\p{L}\p{M}0-9_]*( [\p{L}\p{M}0-9_]+)*$`).
const VARIABLES: [(&str, &str); 4] = [
    ("nightsBooked", "int"),
    ("breakfastIncluded", "bool"),
    ("observed", "Weather"),
    ("days since receipt", "int"),
];

/// The rows the rule is read over: the definition, and the sentence it is refused with —
/// `None` for a definition whose logic can be read.
fn rows() -> Vec<(&'static str, Value, Option<String>)> {
    vec![
        // The parenthesised prefix form the recorded policies are written in, over two
        // declared variables and a number.
        (
            "a parenthesised rule over declared variables",
            definition(
                &VARIABLES,
                &[("R00000000001", "(=> (>= nightsBooked 7) breakfastIncluded)")],
            ),
            None,
        ),
        // An infix comparison of a declared variable against a value its declared type
        // enumerates, beside a rule over a variable whose name is several words.
        (
            "an infix rule over a type value, and a multi-word variable",
            definition(
                &VARIABLES,
                &[
                    ("R00000000001", "observed == Rain"),
                    ("R00000000002", "days since receipt <= 30"),
                ],
            ),
            None,
        ),
        // The language's own words and numbers name no concept, so a rule built out of them
        // alone is readable.
        (
            "a rule of language words and numbers alone",
            definition(&VARIABLES, &[("R00000000001", "(not false)")]),
            None,
        ),
        // A quoted literal is text rather than a reference: neither the word inside it nor the
        // parenthesis inside it is part of the expression.
        (
            "a quoted literal carrying an undeclared word and a stray parenthesis",
            definition(
                &VARIABLES,
                &[("R00000000001", "(= observed \"lateCheckout (unknown\")")],
            ),
            None,
        ),
        // A definition with no rules declares no logic to read: the rule is over the rules
        // there are.
        ("no rules at all", definition(&VARIABLES, &[]), None),
        // The name a rule carries has to be one the definition declares: this one declares no
        // `lateCheckout`.
        (
            "a rule naming a variable the definition does not declare",
            definition(
                &VARIABLES,
                &[("R00000000001", "(=> (>= nightsBooked 7) lateCheckout)")],
            ),
            Some(rule_refusal("R00000000001")),
        ),
        // A value the named type does not enumerate is as undeclared as a missing variable.
        (
            "a rule naming a value the custom type does not enumerate",
            definition(&VARIABLES, &[("R00000000001", "observed == Snow")]),
            Some(rule_refusal("R00000000001")),
        ),
        // The offending rule is the LAST of several, every one before it readable: the whole
        // definition is read rather than its first rule.
        (
            "the last of several rules names an undeclared concept",
            definition(
                &VARIABLES,
                &[
                    ("R00000000001", "observed == Rain"),
                    ("R00000000002", "(>= nightsBooked 7)"),
                    ("R00000000003", "(=> breakfastIncluded dinnerIncluded)"),
                ],
            ),
            Some(rule_refusal("R00000000003")),
        ),
        // A group that never closes states no constraint, whatever its names are.
        (
            "an expression whose group does not close",
            definition(
                &VARIABLES,
                &[("R00000000001", "(=> (>= nightsBooked 7) breakfastIncluded")],
            ),
            Some(NOT_VALID.to_string()),
        ),
        // The same the other way round: a group closes that was never opened.
        (
            "an expression closing a group it never opened",
            definition(&VARIABLES, &[("R00000000001", "nightsBooked) >= 7")]),
            Some(NOT_VALID.to_string()),
        ),
        // An empty group is an operand that is nothing at all.
        (
            "an expression carrying an empty group",
            definition(
                &VARIABLES,
                &[("R00000000001", "(=> () breakfastIncluded)")],
            ),
            Some(NOT_VALID.to_string()),
        ),
        // A name that denotes two things denotes neither: two variables under one name.
        (
            "two variables declared under one name",
            definition(
                &[("nightsBooked", "int"), ("nightsBooked", "bool")],
                &[("R00000000001", "(>= nightsBooked 7)")],
            ),
            Some(NOT_VALID.to_string()),
        ),
        // Two rules under one id: an annotation addresses a rule by that id.
        (
            "two rules declared under one id",
            definition(
                &VARIABLES,
                &[
                    ("R00000000001", "(>= nightsBooked 7)"),
                    ("R00000000001", "breakfastIncluded"),
                ],
            ),
            Some(NOT_VALID.to_string()),
        ),
        // One type enumerating one value twice.
        (
            "a custom type enumerating one value twice",
            json!({
                "version": "1",
                "types": [{
                    "name": "Weather",
                    "description": "the weather a claim is about",
                    "values": [{ "value": "Rain" }, { "value": "Rain" }],
                }],
                "variables": [{
                    "name": "observed",
                    "type": "Weather",
                    "description": "what was observed",
                }],
                "rules": [{ "id": "R00000000001", "expression": "observed == Rain" }],
            }),
            Some(NOT_VALID.to_string()),
        ),
        // Two custom types under one name.
        (
            "two custom types declared under one name",
            json!({
                "version": "1",
                "types": [weather_type(), {
                    "name": "Weather",
                    "description": "another reading of the same name",
                    "values": [{ "value": "Storm" }],
                }],
                "variables": [{
                    "name": "observed",
                    "type": "Weather",
                    "description": "what was observed",
                }],
                "rules": [{ "id": "R00000000001", "expression": "observed == Rain" }],
            }),
            Some(NOT_VALID.to_string()),
        ),
    ]
}

async fn create(emu: &Emulator, name: &str, definition: Value) -> Reply {
    emu.call(
        "POST",
        "/automated-reasoning-policies",
        Some(json!({ "name": name, "policyDefinition": definition })),
    )
    .await
}

/// Assert `reply` is the modelled refusal, worded with `expected`.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        reply.status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS} for a definition that is not a valid \
         policy, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some(REFUSED_CODE),
        "case {case:?}: expected the modelled {REFUSED_CODE}, got {:?}",
        reply.error
    );
    assert_eq!(
        reply.text("message"),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got {:?}",
        reply.body
    );
}

/// `CreateAutomatedReasoningPolicy` mints the policy exactly for the definitions whose logic can
/// be read, and refuses the rest — writing nothing, which the listing shows.
#[tokio::test]
async fn a_create_admits_a_definition_whose_logic_can_be_read() {
    let emu = emulator();
    let mut minted = 0;
    for (index, (case, declared, refusal)) in rows().into_iter().enumerate() {
        let reply = create(&emu, &format!("validity-{index}"), declared).await;
        let Some(expected) = refusal else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the definition to be admitted, got {} with {:?}",
                reply.status, reply.body
            );
            minted += 1;
            continue;
        };
        assert_refused(case, &reply, &expected);
    }

    let listed = emu.call("GET", "/automated-reasoning-policies", None).await;
    assert_eq!(
        listed.status, 200,
        "case \"the listing\": expected HTTP 200, got {} with {:?}",
        listed.status, listed.body
    );
    let held = listed
        .get("automatedReasoningPolicySummaries")
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        held, minted,
        "case \"the listing\": expected only the admitted definitions to have been minted, got \
         {:?}",
        listed.body
    );
}

/// `UpdateAutomatedReasoningPolicy` is held to the same rule, and a refused update leaves the
/// draft exactly as it was — the definition hash included, which is how a client sees that the
/// refused definition was never stored.
#[tokio::test]
async fn an_update_is_held_to_the_same_rule_and_leaves_the_refused_draft_alone() {
    let emu = emulator();
    let created = create(
        &emu,
        "validity-updated",
        definition(
            &VARIABLES,
            &[("R00000000001", "(=> (>= nightsBooked 7) breakfastIncluded)")],
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"the policy to update\": expected HTTP 200, got {} with {:?}",
        created.status, created.body
    );
    let policy_arn = created.text("policyArn");
    let read_path = format!("/automated-reasoning-policies/{}", label(&policy_arn));

    for (case, declared, refusal) in rows() {
        let before = emu.call("GET", &read_path, None).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: expected the draft to read back, got {} with {:?}",
            before.status, before.body
        );
        let held = before.text("definitionHash");

        let reply = emu
            .call("PATCH", &read_path, Some(json!({ "policyDefinition": declared })))
            .await;
        let after = emu.call("GET", &read_path, None).await;
        let Some(expected) = refusal else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the update to be admitted, got {} with {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.text("definitionHash"),
                after.text("definitionHash"),
                "case {case:?}: expected the draft to carry what the admitted update wrote, got \
                 {:?}",
                after.body
            );
            continue;
        };
        assert_refused(case, &reply, &expected);
        assert_eq!(
            after.text("definitionHash"),
            held,
            "case {case:?}: expected the refused update to leave the draft untouched, got {:?}",
            after.body
        );
    }
}
