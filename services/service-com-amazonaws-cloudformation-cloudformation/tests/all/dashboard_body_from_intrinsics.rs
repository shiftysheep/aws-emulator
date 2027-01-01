// SPDX-License-Identifier: CC0-1.0

//! The `DashboardBody` an `AWS::CloudWatch::Dashboard` declares, however the template SPELLS
//! it, and what CloudWatch does with a body it will not render.
//!
//! RULE under test: **a resource property a template spells as an intrinsic expression reaches
//! the service that owns the type as the value that expression RESOLVES to, whole — the
//! resolved text is what the owning call carries, with no ceiling of CloudFormation's own
//! between the two — and a value that service refuses fails the RESOURCE with that service's
//! own diagnosis, rolling the stack back and leaving nothing behind.**
//!
//! The reported case deployed a dashboard whose body an `Fn::Join` assembled out of chunks and
//! whose sibling deployment carried an `Fn::Sub` over `${AWS::Region}`; the rows below differ
//! along what the rule generalises over rather than restating that one template:
//!
//! * the SPELLING of the body — a literal string, an inline document, an `Fn::Join` over
//!   chunks, an `Fn::Sub` carrying a pseudo parameter, and an `Fn::Join` whose own elements are
//!   expressions;
//! * its SIZE — a handful of bytes, 8,193 and 20,000 — and the widget count that makes it up;
//! * whether the template names the dashboard or leaves the name to CloudFormation.
//!
//! One further row is the body CloudWatch REFUSES: a widget wider than the dashboard grid,
//! which fails the resource with the validation errors that service enumerates and rolls the
//! stack back. What the grid admits of every widget member is the owning service's own suite
//! (`dashboard_body_validation.rs` in that crate); this suite asserts what a STACK carrying
//! such a body ends as.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::cloudwatch;
use crate::harness::{
    assert_sdk_diagnostic, create_stack, envelope_parts, failed_resource_reason, is_a_request_id,
    router, settled_stack, settled_stack_status, stack_event_reasons, REGION,
};
use crate::stack_lifecycle::output_value;

/// The type under test, the logical id every row declares it under, and the output key each
/// row publishes `Ref` of it in ("Ref returns the dashboard name").
const DASHBOARD_TYPE: &str = "AWS::CloudWatch::Dashboard";
const DASHBOARD_ID: &str = "Board";
const NAME_OUTPUT: &str = "DashboardName";

/// The name the SDK client of this type's provider reports Amazon CloudWatch under, and the
/// status that service answers a body it will not render with.
const CLOUDWATCH_SDK_NAME: &str = "CloudWatch";
const INVALID_BODY_STATUS: u16 = 400;

/// The class a provider files the owning service's refusal of the REQUEST under.
const INVALID_REQUEST: &str = "InvalidRequest";

/// A dashboard document of `count` text widgets, each `width` grid units wide, whose serialized
/// length is exactly `bytes`: the last widget's markdown is padded to reach it, so the document
/// is a well-formed dashboard at any size a row asks for.
fn text_widget_body(bytes: usize, count: usize, width: u64, marker: &str) -> String {
    let render = |texts: &[String]| {
        let widgets: Vec<Value> = texts
            .iter()
            .enumerate()
            .map(|(index, markdown)| {
                json!({
                    "type": "text",
                    "x": 0,
                    "y": index * 6,
                    "width": width,
                    "height": 6,
                    "properties": {"markdown": markdown},
                })
            })
            .collect();
        serde_json::to_string(&json!({"widgets": widgets})).expect("the document serializes")
    };
    let mut texts = vec![marker.to_string(); count];
    let base = render(&texts);
    let fill = bytes.saturating_sub(base.len());
    let last = texts.len() - 1;
    // Every padding byte is one ASCII character of markdown, which JSON carries unescaped, so
    // the padded document is exactly `fill` bytes longer than the base one.
    texts[last] = format!("{marker}{}", "#".repeat(fill));
    render(&texts)
}

/// `body` split into `size`-byte chunks, as the `Fn::Join` list a template assembles it from.
fn chunks(body: &str, size: usize) -> Vec<String> {
    body.as_bytes()
        .chunks(size)
        .map(|chunk| String::from_utf8(chunk.to_vec()).expect("the document is ASCII"))
        .collect()
}

/// How one row's template spells the `DashboardBody` that resolves to `body`.
#[derive(Debug, Clone, Copy)]
enum Spelling {
    /// The text itself, which every other spelling resolves to.
    Literal,
    /// The document as an inline object, which CloudFormation renders to the text the member
    /// takes.
    Inline,
    /// `{"Fn::Join": ["", [<chunks of the text>]]}`, the chunk size stated.
    Join(usize),
    /// `{"Fn::Sub": "<the text, with ${AWS::Region} in place of the Region>"}`.
    Sub,
    /// `{"Fn::Join": ["", [<a chunk>, {"Fn::Sub": "${AWS::Region}"}, <the rest>]]}`: a join
    /// whose own elements are expressions.
    JoinOfSub,
}

/// The pseudo parameter the substituting rows carry, and the text it resolves to.
const REGION_VARIABLE: &str = "${AWS::Region}";

impl Spelling {
    /// The property value a template carries for `body`, and the text it resolves to.
    fn declared(self, body: &str) -> (Value, String) {
        match self {
            Self::Literal => (json!(body), body.to_string()),
            Self::Inline => {
                let document: Value =
                    serde_json::from_str(body).expect("the row's body is a document");
                let rendered =
                    serde_json::to_string(&document).expect("the document serializes");
                (document, rendered)
            }
            Self::Join(size) => (
                json!({"Fn::Join": ["", chunks(body, size)]}),
                body.to_string(),
            ),
            Self::Sub => {
                let templated = body.replace(REGION, REGION_VARIABLE);
                (json!({"Fn::Sub": templated}), body.to_string())
            }
            Self::JoinOfSub => {
                let templated = body.replace(REGION, REGION_VARIABLE);
                let mut elements: Vec<Value> = Vec::new();
                for chunk in chunks(&templated, 1_000) {
                    let mut parts = chunk.split(REGION_VARIABLE).peekable();
                    while let Some(part) = parts.next() {
                        elements.push(json!(part));
                        if parts.peek().is_some() {
                            elements.push(json!({"Fn::Sub": REGION_VARIABLE}));
                        }
                    }
                }
                (json!({"Fn::Join": ["", elements]}), body.to_string())
            }
        }
    }
}

/// One row of the table.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// The stack the row deploys, which is also the prefix of its dashboard's name.
    stack: &'static str,
    /// The name the template declares for the dashboard, or `None` to leave it to
    /// CloudFormation.
    declared_name: Option<&'static str>,
    spelling: Spelling,
    /// The document the row's body resolves to.
    body: String,
}

/// The rows a deployment must carry through: every spelling of a body the dashboard grid
/// admits, at the sizes the reported case named and at one a template writes out by hand.
fn served_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a body written out as a string",
            stack: "dashboard-literal",
            declared_name: Some("dashboard-literal-board"),
            spelling: Spelling::Literal,
            body: text_widget_body(200, 1, 24, "literal "),
        },
        Row {
            case: "a body declared as an inline document",
            stack: "dashboard-inline",
            declared_name: Some("dashboard-inline-board"),
            spelling: Spelling::Inline,
            body: text_widget_body(300, 2, 12, "inline "),
        },
        Row {
            case: "a body an Fn::Join assembles from 1000-byte chunks",
            stack: "dashboard-join",
            declared_name: None,
            spelling: Spelling::Join(1_000),
            body: text_widget_body(8_193, 7, 24, "join "),
        },
        Row {
            case: "a body an Fn::Join assembles from one chunk per widget",
            stack: "dashboard-join-wide-chunks",
            declared_name: Some("dashboard-join-wide-board"),
            spelling: Spelling::Join(4_000),
            body: text_widget_body(20_000, 3, 6, "wide chunks "),
        },
        Row {
            case: "a body an Fn::Sub interpolates the Region into",
            stack: "dashboard-sub",
            declared_name: None,
            spelling: Spelling::Sub,
            body: text_widget_body(20_000, 11, 12, &format!("sub {REGION} ")),
        },
        Row {
            case: "a body whose Fn::Join elements are themselves expressions",
            stack: "dashboard-join-of-sub",
            declared_name: Some("dashboard-join-of-sub-board"),
            spelling: Spelling::JoinOfSub,
            body: text_widget_body(8_193, 2, 24, &format!("join of sub {REGION} ")),
        },
    ]
}

/// The template one row deploys: the dashboard under the spelling the row states, publishing
/// the name the stack holds it under.
fn template(row: &Row) -> String {
    let (declared, _) = row.spelling.declared(&row.body);
    let mut properties = json!({"DashboardBody": declared});
    if let Some(name) = row.declared_name {
        properties["DashboardName"] = json!(name);
    }
    json!({
        "Resources": {DASHBOARD_ID: {"Type": DASHBOARD_TYPE, "Properties": properties}},
        "Outputs": {NAME_OUTPUT: {"Value": {"Ref": DASHBOARD_ID}}},
    })
    .to_string()
}

/// `GetDashboard` as a client of CloudWatch makes it.
async fn get_dashboard(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    cloudwatch(router, "GetDashboard", &json!({"DashboardName": name})).await
}

#[tokio::test]
async fn a_declared_body_reaches_cloudwatch_at_its_full_resolved_length() {
    for row in served_rows() {
        let case = row.case;
        let router = router();
        let (_, resolved) = row.spelling.declared(&row.body);
        let (code, created) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {created}"
        );
        let status = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            status,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to deploy, got {status} with {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // "Ref returns the dashboard name", which is the name CloudWatch really holds it under.
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let name = output_value(&described, NAME_OUTPUT).unwrap_or_default();
        if let Some(declared) = row.declared_name {
            assert_eq!(
                name, declared,
                "case {case:?}: expected the declared name to be the stack's handle, got {name:?}"
            );
        } else {
            assert!(
                !name.is_empty(),
                "case {case:?}: expected a generated name, got {described}"
            );
        }
        let (get_code, got) = get_dashboard(&router, &name).await;
        assert_eq!(
            get_code, 200,
            "case {case:?}: expected GetDashboard({name}) to answer, got {get_code} {got}"
        );
        let served = got.get("DashboardBody").and_then(Value::as_str);
        assert_eq!(
            served.map(str::len),
            Some(resolved.len()),
            "case {case:?}: expected the whole {} bytes the expression resolves to, got {:?} \
             bytes",
            resolved.len(),
            served.map(str::len)
        );
        assert_eq!(
            served,
            Some(resolved.as_str()),
            "case {case:?}: expected the resolved body served byte for byte"
        );
    }
}

/// The refusal message CloudWatch words for `problems`: the count, then the problems as the
/// JSON array of `{"dataPath", "message"}` objects the widget schema produced, indented two
/// spaces — rendered by hand so what is asserted is the layout a caller reads.
fn invalid_body_message(problems: &[(&str, &str)]) -> String {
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

#[tokio::test]
async fn a_body_cloudwatch_refuses_fails_the_resource_and_rolls_the_stack_back() {
    // The dashboard grid is 24 columns wide, so a widget 25 of them wide is one CloudWatch
    // will not render; the rows differ in how the template spells that body, since what the
    // owning service judges is the value it resolves to.
    for (case, stack, name, spelling) in [
        (
            "an over-wide widget written out as a string",
            "dashboard-wide-literal",
            "dashboard-wide-literal-board",
            Spelling::Literal,
        ),
        (
            "an over-wide widget an Fn::Sub interpolates the Region into",
            "dashboard-wide-sub",
            "dashboard-wide-sub-board",
            Spelling::Sub,
        ),
    ] {
        let router = router();
        let body = text_widget_body(400, 1, 25, &format!("over wide {REGION} "));
        let (declared, _) = spelling.declared(&body);
        let template = json!({
            "Resources": {DASHBOARD_ID: {
                "Type": DASHBOARD_TYPE,
                "Properties": {"DashboardName": name, "DashboardBody": declared},
            }},
        })
        .to_string();
        let (code, created) = create_stack(&router, stack, &template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {created}"
        );
        let status = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            status,
            "ROLLBACK_COMPLETE",
            "case {case:?}: expected the stack to roll back, got {status} with {:?}",
            stack_event_reasons(&router, REGION, stack).await
        );

        // The resource records the owning service's own diagnosis: the validation errors the
        // widget schema enumerated, at the data path of the member at fault, inside the
        // envelope every handler refusal is quoted in.
        let reason =
            failed_resource_reason(case, &router, REGION, stack, DASHBOARD_ID, "CREATE_FAILED")
                .await;
        let (quoted, token, class) = envelope_parts(case, &reason);
        assert!(
            is_a_request_id(&token),
            "case {case:?}: expected the request token this service mints, got {token:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the refused-request class, got {class:?} in {reason:?}"
        );
        let expected = invalid_body_message(&[("/widgets/0/width", "Should be <= 24")]);
        assert!(
            quoted.starts_with(&expected),
            "case {case:?}: expected the refusal to open with {expected:?}, got {quoted:?}"
        );
        assert_sdk_diagnostic(case, &quoted, CLOUDWATCH_SDK_NAME, INVALID_BODY_STATUS);

        // And nothing was left behind: the rollback removed the resource, and the name the
        // declaration asked for resolves to no dashboard at all.
        let (get_code, got) = get_dashboard(&router, name).await;
        assert_eq!(
            (get_code, got.get("message").and_then(Value::as_str)),
            (404, Some(format!("Dashboard {name} does not exist").as_str())),
            "case {case:?}: expected the name to hold no dashboard, got {get_code} {got}"
        );
    }
}
