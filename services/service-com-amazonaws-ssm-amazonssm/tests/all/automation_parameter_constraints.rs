// SPDX-License-Identifier: CC0-1.0

//! What `StartAutomationExecution` refuses when a parameter value is not one the runbook
//! declares the parameter to take, and how it words that refusal.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body.
//!
//! The rule under test: a value supplied for a declared parameter has to be one that
//! parameter's own declaration admits, and the refusal
//! (`InvalidAutomationExecutionParametersException`) states WHICH value was refused — the
//! parameter, the value and the enumeration it is outside of for a parameter declaring
//! `allowedValues`, and the parameter and the type it declares for a value that is not of
//! that type. A value the declaration does admit is served — and for a parameter of a LIST
//! type the values supplied are the list's own ELEMENTS, so one value of a `MapList` is one of
//! its maps, exactly as a declared default of such a parameter states its elements.
//!
//! A start may supply several values its runbook does not admit, and the refusal names ONE
//! parameter: the second rule under test is WHICH one — the first the request's own inputs are
//! read in, whatever order the runbook declares its parameters in.
//!
//! The third rule under test is the BANDS a declaration may state — `minChars`/`maxChars` over
//! each value's length and `minItems`/`maxItems` over how many values there may be: a value
//! outside one of them is refused naming the bound that was broken, the bound itself and the
//! length or count supplied against it, and a value inside the band is served.

use serde_json::{json, Value};

use crate::parameter_store::{call, error_code, error_message, router};

/// A document name for one row of a table ([`CreateDocument`]'s `Name` pattern).
fn document_name(prefix: &str, case: &str) -> String {
    let case: String = case
        .chars()
        .map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' })
        .collect();
    format!("{prefix}-{case}")
}

/// A runbook declaring `parameters`, whose one step waits out no span at all.
fn runbook_with(parameters: Value) -> Value {
    json!({
        "schemaVersion": "0.3",
        "parameters": parameters,
        "mainSteps": [{"name": "only", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}}],
    })
}

/// One row of the table: what the runbook declares, what the start supplies, and the refusal
/// it is answered with — or `None` for a value the declaration admits.
struct ConstraintRow {
    case: &'static str,
    declared: Value,
    supplied: Value,
    refused: Option<String>,
}

/// A parameter value outside what the runbook declares the parameter to take is refused, and
/// the refusal names the value and what the document accepts.
#[tokio::test]
async fn a_parameter_value_the_runbook_does_not_admit_is_refused() {
    let router = router();

    // One row per axis the rule generalises over: which kind of declaration the value is
    // outside of (the enumeration, the declared type), how many values the enumeration holds,
    // which type is declared, and a value the declaration admits.
    let rows = vec![
        ConstraintRow {
            case: "a value outside an enumeration of two",
            declared: json!({"env": {"type": "String", "allowedValues": ["dev", "prod"]}}),
            supplied: json!({"env": ["qa"]}),
            refused: Some(
                r#"Parameter "env" has value "qa" not found in [dev, prod]."#.to_string(),
            ),
        },
        ConstraintRow {
            case: "a value outside an enumeration of three",
            declared: json!({
                "tier": {"type": "String", "allowedValues": ["bronze", "silver", "gold"]},
            }),
            supplied: json!({"tier": ["platinum"]}),
            refused: Some(
                r#"Parameter "tier" has value "platinum" not found in [bronze, silver, gold]."#
                    .to_string(),
            ),
        },
        ConstraintRow {
            case: "a value the enumeration holds",
            declared: json!({"env": {"type": "String", "allowedValues": ["dev", "prod"]}}),
            supplied: json!({"env": ["prod"]}),
            refused: None,
        },
        ConstraintRow {
            case: "text where the runbook declares a whole number",
            declared: json!({"count": {"type": "Integer"}}),
            supplied: json!({"count": ["many"]}),
            refused: Some(
                "Parameter type error. The value supplied for count is not a valid Integer."
                    .to_string(),
            ),
        },
        ConstraintRow {
            case: "a whole number where the runbook declares one",
            declared: json!({"count": {"type": "Integer"}}),
            supplied: json!({"count": ["7"]}),
            refused: None,
        },
        ConstraintRow {
            case: "text where the runbook declares a boolean",
            declared: json!({"flag": {"type": "Boolean"}}),
            supplied: json!({"flag": ["yes"]}),
            refused: Some(
                "Parameter type error. The value supplied for flag is not a valid Boolean."
                    .to_string(),
            ),
        },
        ConstraintRow {
            case: "a boolean where the runbook declares one",
            declared: json!({"flag": {"type": "Boolean"}}),
            supplied: json!({"flag": ["true"]}),
            refused: None,
        },
        ConstraintRow {
            case: "text where the runbook declares a mapping",
            declared: json!({"mapping": {"type": "StringMap"}}),
            supplied: json!({"mapping": ["not-a-mapping"]}),
            refused: Some(
                "Parameter type error. The value supplied for mapping is not a valid StringMap."
                    .to_string(),
            ),
        },
        ConstraintRow {
            case: "a mapping where the runbook declares one",
            declared: json!({"mapping": {"type": "StringMap"}}),
            supplied: json!({"mapping": [r#"{"k":"v"}"#]}),
            refused: None,
        },
        ConstraintRow {
            case: "a list of text where the runbook declares a list of mappings",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": [r#"["a","b"]"#]}),
            refused: Some(
                "Parameter type error. The value supplied for rows is not a valid MapList."
                    .to_string(),
            ),
        },
        ConstraintRow {
            case: "a list of mappings where the runbook declares one",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": [r#"[{"k":"v"}]"#]}),
            refused: None,
        },
        ConstraintRow {
            // A parameter of a LIST type is supplied as the list's own ELEMENTS, so one value
            // of a `MapList` is one of its maps — the reading a declared default of such a
            // parameter is read back with.
            case: "one mapping as one element of a list of mappings",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": [r#"{"k":"v"}"#]}),
            refused: None,
        },
        ConstraintRow {
            case: "several mappings, one per element",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": [r#"{"k":"v"}"#, r#"{"other":"value"}"#, "{}"]}),
            refused: None,
        },
        ConstraintRow {
            case: "an element that is a number where a mapping belongs",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": [r#"{"k":"v"}"#, "7"]}),
            refused: Some(
                "Parameter type error. The value supplied for rows is not a valid MapList."
                    .to_string(),
            ),
        },
        ConstraintRow {
            case: "an element that is no JSON at all where a mapping belongs",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": ["not-a-mapping"]}),
            refused: Some(
                "Parameter type error. The value supplied for rows is not a valid MapList."
                    .to_string(),
            ),
        },
        ConstraintRow {
            // The list type a `MapList` is a list OF MAPS: a list of anything else is not one,
            // whichever of the two forms carries it.
            case: "a list of mappings carrying a list of text",
            declared: json!({"rows": {"type": "MapList"}}),
            supplied: json!({"rows": [r#"[{"k":"v"},["a"]]"#]}),
            refused: Some(
                "Parameter type error. The value supplied for rows is not a valid MapList."
                    .to_string(),
            ),
        },
        ConstraintRow {
            // A declared DEFAULT of a list type states the list's elements, and a start that
            // names no value for the parameter runs at that default: the two readings are one,
            // so the default of a `MapList` is admitted by the same reading. The start names
            // the other parameter, since `Parameters` carries at least one member.
            case: "a list of mappings left at the default the runbook declares",
            declared: json!({
                "rows": {"type": "MapList", "default": [{"k": "v"}, {"other": "value"}]},
                "note": {"type": "String"},
            }),
            supplied: json!({"note": ["anything"]}),
            refused: None,
        },
        ConstraintRow {
            case: "a value outside the enumeration of a parameter that also has a default",
            declared: json!({
                "env": {"type": "String", "default": "dev", "allowedValues": ["dev", "prod"]},
            }),
            supplied: json!({"env": ["qa"]}),
            refused: Some(
                r#"Parameter "env" has value "qa" not found in [dev, prod]."#.to_string(),
            ),
        },
    ];

    for ConstraintRow {
        case,
        declared,
        supplied,
        refused,
    } in rows
    {
        let name = document_name("Constraint", case);
        let (created, body) = call(
            &router,
            "CreateDocument",
            &json!({
                "Name": name,
                "DocumentType": "Automation",
                "Content": runbook_with(declared).to_string(),
            }),
        )
        .await;
        assert_eq!(
            created, 200,
            "case {case:?}: the runbook must be created first, got {created} with {body}"
        );
        let (status, response) = call(
            &router,
            "StartAutomationExecution",
            &json!({"DocumentName": name, "Parameters": supplied}),
        )
        .await;

        let Some(refused) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the start to be served, got {status} with {response}"
            );
            continue;
        };
        assert_eq!(
            (
                status,
                error_code(&response),
                error_message(&response)
            ),
            (
                400,
                "InvalidAutomationExecutionParametersException".to_string(),
                refused.clone()
            ),
            "case {case:?}: expected the refusal {refused:?}, got {status} with {response}"
        );
    }
}

/// RULE: a value supplied for a parameter whose declaration BOUNDS it is held to that bound,
/// and the refusal states WHICH bound was broken, the bound itself and what was supplied
/// against it — the characters of one value for `minChars`/`maxChars` and the number of values
/// for `minItems`/`maxItems` — while a value inside the band is served.
///
/// The rows differ along what the rule generalises over: which of the four bounds the
/// declaration states, which side of the band the value falls on, the declared type the band
/// belongs to (one value, a list of them), the bounds themselves, and the length or count
/// supplied — including each published bound exactly and one step past it.
#[tokio::test]
async fn a_parameter_value_outside_a_declared_bound_is_refused_by_that_bound() {
    let router = router();

    // (case, what the runbook declares, what the start supplies, the refusal — `None` for a
    //  value the band admits)
    let rows: Vec<(&str, Value, Value, Option<String>)> = vec![
        (
            "one character under a two-character floor",
            json!({"Label": {"type": "String", "minChars": 2, "maxChars": 5}}),
            json!({"Label": ["c"]}),
            Some(r#"Parameter "Label" values requires at least 2 characters, got 1."#.to_string()),
        ),
        (
            "one character over the five-character ceiling of the same band",
            json!({"Label": {"type": "String", "minChars": 2, "maxChars": 5}}),
            json!({"Label": ["dddddd"]}),
            Some(r#"Parameter "Label" values requires at most 5 characters, got 6."#.to_string()),
        ),
        (
            "a value AT the floor of that band",
            json!({"Label": {"type": "String", "minChars": 2, "maxChars": 5}}),
            json!({"Label": ["ab"]}),
            None,
        ),
        (
            "a value AT its ceiling",
            json!({"Label": {"type": "String", "minChars": 2, "maxChars": 5}}),
            json!({"Label": ["abcde"]}),
            None,
        ),
        (
            // Another parameter, another band and another gap below it: the sentence states
            // the document's own bound and the length that was sent, whatever either is.
            "four characters under a seven-character floor",
            json!({"Comment": {"type": "String", "minChars": 7}}),
            json!({"Comment": ["abc"]}),
            Some(
                r#"Parameter "Comment" values requires at least 7 characters, got 3."#.to_string(),
            ),
        ),
        (
            // One character short of a larger floor: the bound and the measurement are the
            // document's and the request's, whatever their size.
            "one character under a ten-character floor",
            json!({"Comment": {"type": "String", "minChars": 10}}),
            json!({"Comment": ["123456789"]}),
            Some(
                r#"Parameter "Comment" values requires at least 10 characters, got 9."#.to_string(),
            ),
        ),
        (
            // The characters a value is measured in are its CHARACTERS, not its bytes: a
            // three-character value of a multi-byte script is three.
            "a three-character value of a multi-byte script under a four-character floor",
            json!({"Comment": {"type": "String", "minChars": 4}}),
            json!({"Comment": ["αβγ"]}),
            Some(
                r#"Parameter "Comment" values requires at least 4 characters, got 3."#.to_string(),
            ),
        ),
        (
            // The band bounds EACH value of a list, so the first value outside it decides the
            // refusal — the second element here.
            "a list whose second value is over the ceiling each of them is held to",
            json!({"Tags": {"type": "StringList", "maxChars": 3}}),
            json!({"Tags": ["ok", "far-too-long"]}),
            Some(r#"Parameter "Tags" values requires at most 3 characters, got 12."#.to_string()),
        ),
        (
            "one value under a two-item floor",
            json!({"Zones": {"type": "StringList", "minItems": 2, "maxItems": 3}}),
            json!({"Zones": ["us-west-2a"]}),
            Some(r#"Parameter "Zones" requires at least 2 items, got 1."#.to_string()),
        ),
        (
            "four values over the three-item ceiling of the same band",
            json!({"Zones": {"type": "StringList", "minItems": 2, "maxItems": 3}}),
            json!({"Zones": ["a", "b", "c", "d"]}),
            Some(r#"Parameter "Zones" requires at most 3 items, got 4."#.to_string()),
        ),
        (
            "values AT the floor of that band",
            json!({"Zones": {"type": "StringList", "minItems": 2, "maxItems": 3}}),
            json!({"Zones": ["a", "b"]}),
            None,
        ),
        (
            "values AT its ceiling",
            json!({"Zones": {"type": "StringList", "minItems": 2, "maxItems": 3}}),
            json!({"Zones": ["a", "b", "c"]}),
            None,
        ),
        (
            // A list of MAPS is bounded by the same count, since the values supplied for a
            // parameter of a list type are that list's own elements.
            "one mapping under a two-item floor on a list of mappings",
            json!({"Rows": {"type": "MapList", "minItems": 2}}),
            json!({"Rows": [r#"{"k":"v"}"#]}),
            Some(r#"Parameter "Rows" requires at least 2 items, got 1."#.to_string()),
        ),
        (
            "one mapping over a one-item ceiling on the same list",
            json!({"Rows": {"type": "MapList", "maxItems": 1}}),
            json!({"Rows": [r#"{"k":"v"}"#, r#"{"other":"value"}"#]}),
            Some(r#"Parameter "Rows" requires at most 1 items, got 2."#.to_string()),
        ),
        (
            // The COUNT is read before the lengths: a list that carries the wrong number of
            // values is refused on that count whatever those values are.
            "too few values that are also too short",
            json!({"Zones": {"type": "StringList", "minItems": 3, "minChars": 4}}),
            json!({"Zones": ["ab"]}),
            Some(r#"Parameter "Zones" requires at least 3 items, got 1."#.to_string()),
        ),
    ];

    for (case, declared, supplied, refused) in rows {
        let name = document_name("Bound", case);
        let (created, body) = call(
            &router,
            "CreateDocument",
            &json!({
                "Name": name,
                "DocumentType": "Automation",
                "Content": runbook_with(declared).to_string(),
            }),
        )
        .await;
        assert_eq!(
            created, 200,
            "case {case:?}: the runbook must be created first, got {created} with {body}"
        );
        let (status, response) = call(
            &router,
            "StartAutomationExecution",
            &json!({"DocumentName": name, "Parameters": supplied.clone()}),
        )
        .await;

        let Some(refused) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the start to be served, got {status} with {response}"
            );
            // The start that was served really started an execution, with the values it was
            // given: read it back through the front door rather than trusting the answer.
            let id = response["AutomationExecutionId"].as_str().unwrap_or_default();
            let (read, execution) = call(
                &router,
                "GetAutomationExecution",
                &json!({"AutomationExecutionId": id}),
            )
            .await;
            assert_eq!(
                (read, &execution["AutomationExecution"]["Parameters"]),
                (200, &supplied),
                "case {case:?}: expected the execution to be readable with the values supplied, \
                 got {read} with {execution}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "InvalidAutomationExecutionParametersException".to_string(),
                refused.clone()
            ),
            "case {case:?}: expected the refusal {refused:?}, got {status} with {response}"
        );
    }
}

/// A runbook declaring `parameters` in the ORDER they are written here, whose one step waits
/// out no span at all.
///
/// Written as text rather than through `json!`, because a JSON object built there is keyed by
/// a map that orders its keys: what these rows need is the order the runbook DECLARES its
/// parameters in, which is the order a document's own content carries.
fn runbook_declaring(parameters: &str) -> String {
    format!(
        r#"{{"schemaVersion":"0.3","parameters":{{{parameters}}},"mainSteps":[{{"name":"only","action":"aws:sleep","inputs":{{"Duration":"PT0S"}}}}]}}"#
    )
}

/// RULE: a start supplying values of the wrong type for SEVERAL of its runbook's parameters is
/// refused naming ONE of them — the first its own inputs are read in, not the first the runbook
/// declares.
///
/// The rows differ along the order the runbook declares the parameters in against the order the
/// request's inputs are read in, along how many of the supplied values are of the wrong type,
/// and along which types they are.
#[tokio::test]
async fn a_type_refusal_names_the_parameter_the_requests_own_inputs_reach_first() {
    let router = router();

    // (case, the parameters the runbook declares in that order, what the start supplies, the
    //  parameter and type the refusal must name)
    let rows: Vec<(&str, &str, Value, (&str, &str))> = vec![
        (
            "two wrong values, the runbook declaring the later-read one first",
            r#""zulu":{"type":"Boolean"},"alpha":{"type":"Integer"}"#,
            json!({ "zulu": ["neither"], "alpha": ["many"] }),
            ("alpha", "Integer"),
        ),
        (
            "two wrong values, the runbook declaring the earlier-read one first",
            r#""alpha":{"type":"Integer"},"zulu":{"type":"Boolean"}"#,
            json!({ "zulu": ["neither"], "alpha": ["many"] }),
            ("alpha", "Integer"),
        ),
        (
            "three wrong values, the runbook declaring them in reverse",
            r#""mike":{"type":"StringMap"},"bravo":{"type":"MapList"},"yankee":{"type":"Boolean"}"#,
            json!({
                "mike": ["not-a-mapping"],
                "bravo": ["not-a-list"],
                "yankee": ["neither"],
            }),
            ("bravo", "MapList"),
        ),
        (
            // Only the LATER-read value is wrong, so that one is named: the rule is about the
            // order the inputs are read in, not about naming the first of them.
            "one wrong value, read after a value the runbook admits",
            r#""zulu":{"type":"Boolean"},"alpha":{"type":"Integer"}"#,
            json!({ "zulu": ["neither"], "alpha": ["7"] }),
            ("zulu", "Boolean"),
        ),
    ];

    for (case, declared, supplied, (parameter, declared_type)) in rows {
        let name = document_name("TypeOrder", case);
        let (created, body) = call(
            &router,
            "CreateDocument",
            &json!({
                "Name": name,
                "DocumentType": "Automation",
                "Content": runbook_declaring(declared),
            }),
        )
        .await;
        assert_eq!(
            created, 200,
            "case {case:?}: the runbook must be created first, got {created} with {body}"
        );

        let (status, response) = call(
            &router,
            "StartAutomationExecution",
            &json!({ "DocumentName": name, "Parameters": supplied }),
        )
        .await;
        let expected = format!(
            "Parameter type error. The value supplied for {parameter} is not a valid \
             {declared_type}."
        );
        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (
                400,
                "InvalidAutomationExecutionParametersException".to_string(),
                expected.clone()
            ),
            "case {case:?}: expected the refusal {expected:?}, got {status} with {response}"
        );
    }
}
