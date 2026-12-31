// SPDX-License-Identifier: CC0-1.0

//! What a Clean Rooms `ValidationException` says about the values a request carried.
//!
//! Three rules are under test, each over a TABLE whose rows differ along what the rule
//! generalises over rather than re-running one recorded request. Every request goes over the
//! wire through the same `MultiServiceRouter` the production router uses, so the restJson1
//! routing, the deserializer and the constraint walk all run.
//!
//! 1. A clause about a member whose value the MODEL does not disclose — marked `@sensitive`
//!    on the member itself or on any shape it was reached through — names the member and the
//!    requirement and quotes NO value, and the value appears nowhere in the response. Every
//!    other member's clause still quotes the value the request carried.
//! 2. A constraint one of a list's ELEMENTS broke is reported once at the LIST member, with
//!    the whole list quoted and the element shape's entire declared constraint set nested
//!    inside `Member must satisfy constraint: [ … ]` — never at a synthetic
//!    `<list>.<position>.member` path that is no input parameter.
//! 3. The value a clause about a COLLECTION quotes is the collection the request carried,
//!    element for element, whatever its elements are — a list of STRUCTURES included — rather
//!    than a count of what it held.
//!
//! The ORDER the clauses of one refusal are stated in is pinned where it is decided
//! (`service::stated_order`), so the tables below compare the reported entries as a set and
//! assert the sentence over the entries the body itself reports.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{error_code, error_message, Emulator};

/// An id in the form `MembershipIdentifier` declares (len 36..36, lowercase hex with
/// dashes). No create here mints it: every row below is refused before a handler could look
/// it up.
const MEMBERSHIP_ID: &str = "11111111-1111-1111-1111-111111111111";

/// An id in the form `CollaborationIdentifier` declares, likewise never minted here.
const COLLABORATION_ID: &str = "22222222-2222-2222-2222-222222222222";

/// `TableAlias`'s declared constraint set as a grouped clause nests it: the `@length`
/// maximum, the floor a `@length` with no declared minimum states, the expression without
/// the `^`/`$` pair the model writes around it, and the presence requirement an element of a
/// list that is not `@sparse` carries. From
/// `smithy_query(query="shape", shape="TableAliasList")`.
const TABLE_ALIAS_SET: &str = "Member must satisfy constraint: [Member must have length less \
                               than or equal to 128, Member must have length greater than or \
                               equal to 0, Member must satisfy regular expression pattern: \
                               [a-zA-Z0-9_](([a-zA-Z0-9_ ]+-)*([a-zA-Z0-9_ ]+))?, Member must \
                               not be null]";

/// `ParameterName`'s bounds, from `smithy_query(query="shape", shape="AnalysisParameter")`.
const PARAMETER_NAME_MAX: usize = 100;
const PARAMETER_NAME_MIN: usize = 1;

/// `ParameterName`'s expression as a clause advertises it: the model's text without the
/// `^`/`$` pair.
const PARAMETER_NAME_PATTERN: &str = "[0-9a-zA-Z_]+";

/// `AnalysisTemplateArn`'s expression as a clause advertises it, from
/// `smithy_query(query="shape", shape="PopulationAnalysisSqlParameters")`.
const ANALYSIS_TEMPLATE_ARN_PATTERN: &str = r"arn:aws[-a-z]*:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/analysistemplate/[\d\w-]+";

/// An analysis template ARN outside that expression, carrying an account id and a membership
/// id — the kind of value this rule exists to keep out of a response.
const MALFORMED_TEMPLATE_ARN: &str =
    "arn:aws:cleanrooms:us-west-2:000000000000:membership/11111111-1111-1111-1111-111111111111/\
     template/33333333-3333-3333-3333-333333333333";

/// The requirement half of a `@length` FLOOR clause.
fn must_be_at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement half of a `@length` CEILING clause.
fn must_be_at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement half of a `@pattern` clause.
fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The clause a member whose value this API does NOT disclose earns: the member and the
/// requirement, with no value between them.
fn withheld_clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause every other member earns: the value the request carried, the member, and the
/// requirement.
fn quoted_clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The whole sentence a refusal reporting `clauses` states: the singular form for one field
/// violation, and the plural, bracketed, comma-joined form for more than one.
fn invalid_parameter_sentence(clauses: &[&str]) -> String {
    match clauses {
        [only] => format!("The following request parameter is invalid: {only}."),
        several => format!(
            "The following request parameters are invalid: [{}].",
            several.join(", ")
        ),
    }
}

/// The `fieldList` of a refusal body as the `(name, message)` pairs a client reads it as.
fn reported_fields(label: &str, body: &Value) -> Vec<(String, String)> {
    body.get("fieldList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {label:?}: expected a fieldList, got {body}"))
        .iter()
        .map(|entry| {
            let member = |name: &str| {
                entry
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {label:?}: a fieldList entry must carry {name}, got {entry}")
                    })
                    .to_string()
            };
            (member("name"), member("message"))
        })
        .collect()
}

/// Dispatch one refused request and answer the `fieldList` entries and the sentence, after
/// checking the refusal's own identity: a 400 `ValidationException` whose `reason` names the
/// field-validation class.
async fn refusal(
    emulator: &Emulator,
    label: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (Vec<(String, String)>, String, String) {
    let (status, answer) = emulator.call(method, path, Some(body)).await;
    assert_eq!(
        status, 400,
        "case {label:?}: expected 400 for a value outside a modelled constraint, got {status} \
         with {answer}"
    );
    assert_eq!(
        error_code(&answer),
        "ValidationException",
        "case {label:?}: expected ValidationException, got {answer}"
    );
    assert_eq!(
        answer.get("reason").and_then(Value::as_str),
        Some("FIELD_VALIDATION_FAILED"),
        "case {label:?}: a member-constraint failure must report the field-validation reason, \
         got {answer}"
    );
    (
        reported_fields(label, &answer),
        error_message(&answer),
        answer.to_string(),
    )
}

/// Assert that `reported` holds exactly `expected` as a SET, and that `sentence` states the
/// reported clauses inside this API's envelope. Which clause the validator states first is
/// pinned where that order is decided, not here.
fn states_the_entries(
    label: &str,
    reported: &[(String, String)],
    sentence: &str,
    expected: &[(&'static str, String)],
) {
    let mut sorted = reported.to_vec();
    sorted.sort();
    let mut wanted: Vec<(String, String)> = expected
        .iter()
        .map(|(name, clause)| ((*name).to_string(), clause.clone()))
        .collect();
    wanted.sort();
    assert_eq!(
        sorted, wanted,
        "case {label:?}: expected one fieldList entry per field violation, got {reported:?}"
    );
    let clauses: Vec<&str> = reported.iter().map(|(_, clause)| clause.as_str()).collect();
    assert_eq!(
        sentence,
        invalid_parameter_sentence(&clauses),
        "case {label:?}: the sentence must state the reported clauses inside the envelope, got \
         {sentence:?}"
    );
}

/// A `CreateAnalysisTemplate` body whose `name` is `name` and whose analysis parameters are
/// `parameters`; every other member satisfies the model.
fn analysis_template_body(name: &str, parameters: Value) -> Value {
    json!({
        "name": name,
        "format": "SQL",
        "source": { "text": "SELECT 1" },
        "analysisParameters": parameters,
    })
}

/// One analysis parameter named `name`, with a type the model declares.
fn parameter(name: &str) -> Value {
    json!({ "name": name, "type": "STRING" })
}

/// One row of the undisclosed-member table: a request, the entries its refusal reports, and
/// the values that refusal must disclose none of.
struct UndisclosedCase {
    label: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    /// The `(name, clause)` pairs the `fieldList` must hold.
    entries: Vec<(&'static str, String)>,
    /// The values the response must not carry anywhere.
    undisclosed: Vec<String>,
}

/// RULE: a clause about a member whose value the model does not disclose names the member
/// and the requirement and quotes no value, and that value reaches no part of the response;
/// every other member's clause still quotes the value the request carried.
#[tokio::test]
async fn a_clause_about_an_undisclosed_member_states_no_value() {
    let emulator = Emulator::new();
    let over_long_parameter = "p".repeat(PARAMETER_NAME_MAX + 1);
    let analysis_templates = format!("/memberships/{MEMBERSHIP_ID}/analysistemplates");
    let intermediate_tables = format!("/memberships/{MEMBERSHIP_ID}/intermediateTables");
    let protected_queries = format!("/memberships/{MEMBERSHIP_ID}/protectedQueries");

    let rows: Vec<UndisclosedCase> = vec![
        UndisclosedCase {
            label: "a parameter name past its length ceiling, inside a sensitive structure",
            method: "POST",
            path: analysis_templates.clone(),
            body: analysis_template_body(
                "template-one",
                json!([parameter(&over_long_parameter)]),
            ),
            entries: vec![(
                "name",
                withheld_clause(
                    "analysisParameters.1.member.name",
                    &must_be_at_most(PARAMETER_NAME_MAX),
                ),
            )],
            undisclosed: vec![over_long_parameter.clone()],
        },
        UndisclosedCase {
            label: "a parameter name outside two of its requirements at once",
            method: "POST",
            path: analysis_templates.clone(),
            body: analysis_template_body("template-two", json!([parameter("")])),
            entries: vec![
                (
                    "name",
                    withheld_clause(
                        "analysisParameters.1.member.name",
                        &must_be_at_least(PARAMETER_NAME_MIN),
                    ),
                ),
                (
                    "name",
                    withheld_clause(
                        "analysisParameters.1.member.name",
                        &must_match(PARAMETER_NAME_PATTERN),
                    ),
                ),
            ],
            undisclosed: Vec::new(),
        },
        UndisclosedCase {
            label: "the offending parameter at the second position",
            method: "POST",
            path: analysis_templates.clone(),
            body: analysis_template_body(
                "template-three",
                json!([parameter("ok_name"), parameter("bad name")]),
            ),
            entries: vec![(
                "name",
                withheld_clause(
                    "analysisParameters.2.member.name",
                    &must_match(PARAMETER_NAME_PATTERN),
                ),
            )],
            undisclosed: vec!["bad name".to_string()],
        },
        UndisclosedCase {
            label: "a template ARN under the sensitive sql parameters of an intermediate table",
            method: "POST",
            path: intermediate_tables,
            body: json!({
                "name": "intermediate-one",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "analysisTemplateArn": MALFORMED_TEMPLATE_ARN },
                },
            }),
            entries: vec![(
                "analysisTemplateArn",
                withheld_clause(
                    "populationAnalysisConfiguration.sqlParameters.analysisTemplateArn",
                    &must_match(ANALYSIS_TEMPLATE_ARN_PATTERN),
                ),
            )],
            undisclosed: vec![MALFORMED_TEMPLATE_ARN.to_string()],
        },
        UndisclosedCase {
            label: "the same member under the sensitive sql parameters of a protected query",
            method: "POST",
            path: protected_queries,
            body: json!({
                "type": "SQL",
                "sqlParameters": { "analysisTemplateArn": MALFORMED_TEMPLATE_ARN },
            }),
            entries: vec![(
                "analysisTemplateArn",
                withheld_clause(
                    "sqlParameters.analysisTemplateArn",
                    &must_match(ANALYSIS_TEMPLATE_ARN_PATTERN),
                ),
            )],
            undisclosed: vec![MALFORMED_TEMPLATE_ARN.to_string()],
        },
        UndisclosedCase {
            label: "an undisclosed member and a disclosed one broken in one request",
            method: "POST",
            path: analysis_templates,
            body: analysis_template_body("bad name!", json!([parameter("")])),
            entries: vec![
                (
                    "name",
                    quoted_clause(
                        "bad name!",
                        "name",
                        &must_match("[a-zA-Z0-9_](([a-zA-Z0-9_ ]+-)*([a-zA-Z0-9_ ]+))?"),
                    ),
                ),
                (
                    "name",
                    withheld_clause(
                        "analysisParameters.1.member.name",
                        &must_be_at_least(PARAMETER_NAME_MIN),
                    ),
                ),
                (
                    "name",
                    withheld_clause(
                        "analysisParameters.1.member.name",
                        &must_match(PARAMETER_NAME_PATTERN),
                    ),
                ),
            ],
            undisclosed: Vec::new(),
        },
    ];

    for case in rows {
        let (reported, sentence, rendered) =
            refusal(&emulator, case.label, case.method, &case.path, case.body).await;
        states_the_entries(case.label, &reported, &sentence, &case.entries);
        for value in case.undisclosed {
            assert!(
                !rendered.contains(&value),
                "case {:?}: the refusal must disclose none of the member's value, got {rendered}",
                case.label
            );
        }
    }
}

/// RULE: a constraint one of a list's elements broke is reported ONCE at the list member,
/// with the whole list quoted and the element shape's entire declared set nested inside — so
/// the input parameter a client reads off `fieldList[].name` is one the request sent.
#[tokio::test]
async fn an_element_constraint_is_reported_at_the_list_member() {
    let emulator = Emulator::new();
    let batch_schema = format!("/collaborations/{COLLABORATION_ID}/batch-schema");
    let over_long_alias = "s".repeat(129);

    // (label, the names the request sends)
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "one alias past the element's length ceiling",
            vec![over_long_alias.clone()],
        ),
        (
            "one alias outside the element's expression",
            vec!["bad!alias".to_string()],
        ),
        (
            "an offending alias at the third position",
            vec![
                "first".to_string(),
                "second".to_string(),
                "bad!alias".to_string(),
            ],
        ),
        (
            "two offending aliases, each breaking a different requirement",
            vec![over_long_alias.clone(), "bad!alias".to_string()],
        ),
        (
            "one alias breaking both of the element's requirements at once",
            vec![format!("{over_long_alias}!")],
        ),
    ];

    for (label, names) in rows {
        let (reported, sentence, rendered) = refusal(
            &emulator,
            label,
            "POST",
            &batch_schema,
            json!({ "names": names }),
        )
        .await;
        let clause = format!(
            "Value '[{}]' at 'names' failed to satisfy constraint: {TABLE_ALIAS_SET}",
            names.join(", ")
        );
        states_the_entries(label, &reported, &sentence, &[("names", clause)]);
        assert!(
            !rendered.contains(".member"),
            "case {label:?}: the refusal must name the input parameter rather than an element \
             position, got {rendered}"
        );
    }
}

/// RULE: the value a clause about a collection quotes is the collection the request carried,
/// element for element — a list of STRUCTURES included — rather than a count of what it held.
#[tokio::test]
async fn a_collection_clause_quotes_the_collection_element_for_element() {
    let emulator = Emulator::new();
    let batch_rules = format!("/collaborations/{COLLABORATION_ID}/batch-schema-analysis-rule");

    // (label, the requests the batch sends: one (name, type) per element)
    let rows: Vec<(&str, Vec<(String, &str)>)> = vec![
        (
            "one element past the list's ceiling",
            (0..26)
                .map(|index| (format!("alias_{index:02}"), "AGGREGATION"))
                .collect(),
        ),
        (
            "five elements past the ceiling, each a different rule type",
            (0..30)
                .map(|index| {
                    (
                        format!("alias_{index:02}"),
                        ["AGGREGATION", "LIST", "CUSTOM", "ID_MAPPING_TABLE"][index % 4],
                    )
                })
                .collect(),
        ),
        (
            "an empty batch, under the list's floor",
            Vec::new(),
        ),
    ];

    for (label, requests) in rows {
        let sent: Vec<Value> = requests
            .iter()
            .map(|(name, kind)| json!({ "name": name, "type": kind }))
            .collect();
        let (reported, sentence, _) = refusal(
            &emulator,
            label,
            "POST",
            &batch_rules,
            json!({ "schemaAnalysisRuleRequests": sent }),
        )
        .await;
        // Each element is quoted as the structure it is, with the members the request set.
        let rendered: Vec<String> = requests
            .iter()
            .map(|(name, kind)| format!("SchemaAnalysisRuleRequest(name={name}, type={kind})"))
            .collect();
        let requirement = if requests.is_empty() {
            must_be_at_least(1)
        } else {
            must_be_at_most(25)
        };
        let clause = quoted_clause(
            &format!("[{}]", rendered.join(", ")),
            "schemaAnalysisRuleRequests",
            &requirement,
        );
        states_the_entries(
            label,
            &reported,
            &sentence,
            &[("schemaAnalysisRuleRequests", clause)],
        );
    }
}
