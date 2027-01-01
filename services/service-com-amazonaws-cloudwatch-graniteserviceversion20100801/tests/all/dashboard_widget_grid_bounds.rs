// SPDX-License-Identifier: CC0-1.0

//! Where a widget sits on the dashboard GRID and how big it is, as `PutDashboard` judges it.
//!
//! RULE under test: **every grid member a widget declares — `x` and `y`, the position of its
//! top-left corner, and `width` and `height`, its size — is a whole count of grid units inside
//! the bounds the dashboard body structure publishes for it, and a body declaring one outside
//! them is refused with `DashboardInvalidInputError` naming that member's own data path and the
//! bound it broke, storing nothing.** The dashboard grid is 24 columns wide, so a widget's
//! column and its width live inside those 24 columns; a widget's own height is published with a
//! maximum of its own; and how far down the grid a widget sits is bounded by nothing the grid
//! states.
//!
//! The bounds come from the "Dashboard Body Structure and Syntax" reference
//! `PutDashboardInput$DashboardBody` points at. Every row below differs along what the rule
//! generalises over: WHICH member is at fault, whether the value is under the member's minimum
//! or over its maximum, each published bound and one step past it, a value that is no whole
//! number of grid units at all, which widget KIND carries it, and how a widget at fault beside
//! a sound one is located.

use crate::harness::{build_router, call, error_code};
use serde_json::{json, Value};

/// One row: the case, the widget the document declares, and the problems the schema must report
/// for it in order — an empty list meaning the grid admits the widget.
type Case = (&'static str, Value, Vec<(&'static str, &'static str)>);

/// A text widget's properties, which satisfy the schema whatever the row's geometry says.
fn markdown() -> Value {
    json!({"markdown": "# Overview"})
}

/// The widget `members` with a text widget's own type and properties filled in, so each row
/// states only the geometry it is about.
fn text_widget(members: Value) -> Value {
    let mut widget = json!({"type": "text", "properties": markdown()});
    if let (Some(widget), Some(members)) = (widget.as_object_mut(), members.as_object()) {
        for (member, value) in members {
            widget.insert(member.clone(), value.clone());
        }
    }
    widget
}

/// Every row of the table, built here so the suite's tests walk the same inputs.
fn cases() -> Vec<Case> {
    vec![
        (
            "a widget declaring no geometry at all, which the service lays out",
            text_widget(json!({})),
            vec![],
        ),
        (
            "a widget at the first column, one unit wide and one unit tall",
            text_widget(json!({"x": 0, "y": 0, "width": 1, "height": 1})),
            vec![],
        ),
        (
            "a widget spanning the whole grid",
            text_widget(json!({"x": 0, "y": 0, "width": 24, "height": 6})),
            vec![],
        ),
        (
            "a widget in the last column of the grid",
            text_widget(json!({"x": 23, "y": 0, "width": 1, "height": 6})),
            vec![],
        ),
        (
            "a widget as tall as a widget may be",
            text_widget(json!({"x": 0, "y": 0, "width": 6, "height": 1000})),
            vec![],
        ),
        (
            "a widget far down a long dashboard, which the grid does not bound",
            text_widget(json!({"x": 0, "y": 5000, "width": 6, "height": 6})),
            vec![],
        ),
        (
            "a widget one column wider than the grid",
            text_widget(json!({"x": 0, "y": 0, "width": 25, "height": 6})),
            vec![("/widgets/0/width", "Should be <= 24")],
        ),
        (
            "a widget many columns wider than the grid",
            text_widget(json!({"width": 100})),
            vec![("/widgets/0/width", "Should be <= 24")],
        ),
        (
            "a widget of no width at all",
            text_widget(json!({"width": 0})),
            vec![("/widgets/0/width", "Should be >= 1")],
        ),
        (
            "a widget of negative width",
            text_widget(json!({"width": -1})),
            vec![("/widgets/0/width", "Should be >= 1")],
        ),
        (
            "a widget one unit taller than a widget may be",
            text_widget(json!({"height": 1001})),
            vec![("/widgets/0/height", "Should be <= 1000")],
        ),
        (
            "a widget of no height at all",
            text_widget(json!({"height": 0})),
            vec![("/widgets/0/height", "Should be >= 1")],
        ),
        (
            "a widget one column past the last one of the grid",
            text_widget(json!({"x": 24})),
            vec![("/widgets/0/x", "Should be <= 23")],
        ),
        (
            "a widget left of the grid",
            text_widget(json!({"x": -1})),
            vec![("/widgets/0/x", "Should be >= 0")],
        ),
        (
            "a widget above the grid",
            text_widget(json!({"y": -1})),
            vec![("/widgets/0/y", "Should be >= 0")],
        ),
        (
            "a widget whose width is no whole number of grid units",
            text_widget(json!({"width": 6.5})),
            vec![("/widgets/0/width", "Should be integer")],
        ),
        (
            "a widget whose width is spelled as text",
            text_widget(json!({"width": "6"})),
            vec![("/widgets/0/width", "Should be integer")],
        ),
        (
            "a widget whose width is a whole number written as a fraction",
            text_widget(json!({"width": 6.0})),
            vec![],
        ),
        (
            "a widget placed and sized off the grid at once, each member reported",
            text_widget(json!({"x": 24, "y": -1, "width": 25, "height": 1001})),
            vec![
                ("/widgets/0/x", "Should be <= 23"),
                ("/widgets/0/y", "Should be >= 0"),
                ("/widgets/0/width", "Should be <= 24"),
                ("/widgets/0/height", "Should be <= 1000"),
            ],
        ),
        (
            "an over-wide widget whose properties are also at fault",
            json!({"type": "text", "width": 25, "properties": {}}),
            vec![
                ("/widgets/0/width", "Should be <= 24"),
                (
                    "/widgets/0/properties",
                    "Should have required property 'markdown'",
                ),
            ],
        ),
        (
            "an over-wide METRIC widget, the grid holding every kind of widget",
            json!({
                "type": "metric",
                "width": 25,
                "properties": {"metrics": [["MyApp", "Latency"]], "region": "us-east-1"},
            }),
            vec![("/widgets/0/width", "Should be <= 24")],
        ),
        (
            "an over-wide ALARM widget",
            json!({
                "type": "alarm",
                "height": 0,
                "properties": {"alarms": [
                    "arn:aws:cloudwatch:us-east-1:000000000000:alarm:latency",
                ]},
            }),
            vec![("/widgets/0/height", "Should be >= 1")],
        ),
        (
            "an over-wide widget whose kind the body structure does not define",
            json!({"type": "explorer", "width": 25, "properties": {"metrics": []}}),
            vec![("/widgets/0/width", "Should be <= 24")],
        ),
    ]
}

/// The document one row submits: its widget, placed after a sound one so a row's problems are
/// reported at the position of the widget they belong to rather than at the first.
fn document(widget: &Value) -> Value {
    json!({"widgets": [text_widget(json!({"x": 0, "y": 0, "width": 6, "height": 6})), widget]})
}

/// The data path of a problem of the SECOND widget, which is where [`document`] puts the row's.
fn at_the_second_widget(data_path: &str) -> String {
    data_path.replacen("/widgets/0", "/widgets/1", 1)
}

/// The refusal message CloudWatch words for `problems`, rendered exactly as the suite over the
/// widget schema renders it: the count, then the problems as the JSON array of
/// `{"dataPath", "message"}` objects, indented two spaces.
fn expected_message(problems: &[(String, String)]) -> String {
    let mut rendered = String::from("[");
    for (index, (data_path, message)) in problems.iter().enumerate() {
        if index > 0 {
            rendered.push(',');
        }
        rendered.push_str("\n  {\n    \"dataPath\": ");
        rendered.push_str(&json!(data_path).to_string());
        rendered.push_str(",\n    \"message\": ");
        rendered.push_str(&json!(message).to_string());
        rendered.push_str("\n  }");
    }
    rendered.push_str("\n]");
    format!(
        "The dashboard body is invalid, there are {} validation errors:\n{rendered}",
        problems.len()
    )
}

/// The problems a refusal carried in its modelled `DashboardValidationMessages`, as
/// (`DataPath`, `Message`) pairs.
fn reported_problems(body: &Value) -> Vec<(String, String)> {
    body.get("dashboardValidationMessages")
        .and_then(Value::as_array)
        .map(|messages| {
            messages
                .iter()
                .map(|message| {
                    (
                        message
                            .get("DataPath")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        message
                            .get("Message")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_widget_is_held_to_the_bounds_of_the_dashboard_grid() {
    for (index, (case, widget, problems)) in cases().into_iter().enumerate() {
        let router = build_router();
        let name = format!("grid-rule-{index}");
        let body = serde_json::to_string(&document(&widget)).expect("the document serializes");
        let (status, response) = call(
            &router,
            "PutDashboard",
            &json!({"DashboardName": name, "DashboardBody": body}),
        )
        .await;

        if problems.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: a widget the grid admits must be stored, got {status} {response}"
            );
            let got = call(&router, "GetDashboard", &json!({"DashboardName": name})).await;
            assert_eq!(
                (got.0, got.1.get("DashboardBody").and_then(Value::as_str)),
                (200, Some(body.as_str())),
                "case {case:?}: the stored document must round-trip verbatim, got {:?}",
                got.1
            );
            continue;
        }

        // "Some part of the dashboard data is invalid." (`DashboardInvalidInputError`, HTTP
        // 400, `awsQueryError` code `InvalidParameterInput`)
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "DashboardInvalidInputError"),
            "case {case:?}: expected a 400 DashboardInvalidInputError, got {status} {response}"
        );
        let expected: Vec<(String, String)> = problems
            .iter()
            .map(|(data_path, message)| {
                (at_the_second_widget(data_path), (*message).to_string())
            })
            .collect();
        assert_eq!(
            reported_problems(&response),
            expected,
            "case {case:?}: expected the problems the grid states, got {response}"
        );
        let message = expected_message(&expected);
        assert_eq!(
            response.get("message").and_then(Value::as_str),
            Some(message.as_str()),
            "case {case:?}: expected the enumerated refusal {message:?}, got {response}"
        );
        // A refused body stores nothing: "The specified dashboard does not exist."
        // (`DashboardNotFoundError`, HTTP 404)
        let (get_status, got) = call(&router, "GetDashboard", &json!({"DashboardName": name})).await;
        assert_eq!(
            (get_status, error_code(&got).as_str()),
            (404, "DashboardNotFoundError"),
            "case {case:?}: a refused body must leave no dashboard, got {get_status} {got}"
        );
    }
}
