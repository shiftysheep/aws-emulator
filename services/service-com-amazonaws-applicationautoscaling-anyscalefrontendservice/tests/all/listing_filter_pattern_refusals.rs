// SPDX-License-Identifier: CC0-1.0

//! A listing's own filters are held to the constraints their modelled shapes declare, and a
//! value outside one is refused as INVALID INPUT before any listing work.
//!
//! The rule: every member of a `Describe` operation's input is held to the `@pattern` and the
//! `@length` the model declares for it, and a value outside either is refused with
//! `ValidationException` and the constraint clause naming that member and quoting the
//! requirement — never carried into the listing and answered with a page, and never reported as
//! a pagination token this service did not issue, which is a different outcome the model
//! declares its own error for.
//!
//! The second half of the rule is the VALUE the clause states, which is the layer that worded
//! it: a refusal reached before any handler ran is rendered from the protocol's own synthetic
//! error shape, whose detail member is the Smithy default spelling, while the error shape this
//! service's model declares carries its text in `Message`. The request validator in front of
//! the service withholds a value it has no sentence form for and names the member alone; the
//! clause the SERVICE words states the value exactly as submitted. Both members carry the
//! refusal, each worded by its own layer.
//!
//! The table spans the class rather than the one request an issue cited: all four `Describe`
//! operations, both patterned scalar filters each declares, four different characters outside
//! the declared class, and a value outside the member's `@length` instead of its `@pattern` —
//! the one such value a clause can quote, which is what separates "no value is ever quoted" from
//! "this value has no sentence form".

use serde_json::{json, Value};

use crate::emulator::{error_code, Emulator};

/// The `@pattern` the model declares on both shapes this service's scalar listing filters
/// target — `ResourceIdMaxLen1600` for a `ResourceId` and `XmlString` for a `NextToken`
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ResourceIdMaxLen1600")`
/// and the same for `…#XmlString`).
///
/// A raw string: the `\uXXXX` escapes are part of the expression's own text, which is what a
/// clause quotes.
const DECLARED_PATTERN: &str = r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// `ResourceIdMaxLen1600`'s declared length maximum (`@length.max`, same source).
const MAX_RESOURCE_ID_CHARS: usize = 1600;

/// The member this SERVICE words a clause about rather than the request validator in front of
/// it: the resource id, the member the service itself parses into the resource a request
/// addresses.
const SERVICE_WORDED_PATH: &str = "resourceId";

/// The expression a clause QUOTES for a declared one: the body inside the `^`/`$` pair the model
/// wraps it in to turn Smithy's find into a whole-value match. Computed from the declared text
/// rather than spelled out again, so a row states the rule.
fn published(declared: &str) -> String {
    assert!(
        declared.starts_with('^') && declared.ends_with('$'),
        "case {declared:?}: expected the model to declare a whole-value expression"
    );
    declared[1..declared.len() - 1].to_string()
}

/// Whether a clause can carry `value` as the value it echoes: a sentence has a form for every
/// character but a control character (bar the tab, carriage return and line feed the declared
/// expressions themselves name) and a code point Unicode permanently reserves as a
/// NON-character.
fn statable(value: &str) -> bool {
    value.chars().all(|character| {
        let code_point = u32::from(character);
        let noncharacter = (0xFDD0..=0xFDEF).contains(&code_point) || code_point & 0xFFFE == 0xFFFE;
        !noncharacter && (!character.is_control() || matches!(character, '\t' | '\r' | '\n'))
    })
}

/// One listing filter carrying a value outside a constraint its member declares.
struct Row {
    case: String,
    operation: &'static str,
    /// The member the value is written into, as the API spells it on the wire.
    member: &'static str,
    /// The member path a constraint clause names, as the framework's walk spells one.
    path: &'static str,
    value: String,
    /// The requirement half of the clause: what the member must satisfy.
    requirement: String,
}

/// Every `Describe` operation of this service, with the scalar filters it declares a `@pattern`
/// for, as the API spells each and as a clause names it.
///
/// `DescribeScalableTargets` takes no single `ResourceId` — it filters by a LIST of them, whose
/// clause belongs to the element shape and is stated at the list member (its own suite) — so its
/// row set is the token alone.
const FILTERS: &[(&str, &[(&str, &str)])] = &[
    (
        "DescribeScalingActivities",
        &[("ResourceId", "resourceId"), ("NextToken", "nextToken")],
    ),
    (
        "DescribeScalingPolicies",
        &[("ResourceId", "resourceId"), ("NextToken", "nextToken")],
    ),
    (
        "DescribeScheduledActions",
        &[("ResourceId", "resourceId"), ("NextToken", "nextToken")],
    ),
    ("DescribeScalableTargets", &[("NextToken", "nextToken")]),
];

/// One value outside the declared class per character it carries: what the case is, and the
/// character itself. Each is written into a value shaped like what the member takes, so what the
/// row varies is the character and not the shape of the value around it.
const OUTSIDE_THE_CLASS: &[(&str, char)] = &[
    ("a C0 control character", '\u{1}'),
    ("a start-of-text character", '\u{2}'),
    ("a vertical tab, the one whitespace control character the class admits none of", '\u{b}'),
    ("a code point one past the top of the class", '\u{ffff}'),
];

/// A value of the shape `member` takes, carrying `character`.
fn carrying(member: &str, character: char) -> String {
    if member == "NextToken" {
        format!("6e6f742d612d746f6b656e{character}")
    } else {
        format!("table/orders{character}log")
    }
}

/// The catalog: every filter crossed with every character outside its declared class, plus the
/// one constraint of these members a value can be outside of while still being quotable.
fn rows() -> Vec<Row> {
    let pattern = format!(
        "Member must satisfy regular expression pattern: {}",
        published(DECLARED_PATTERN)
    );
    let mut rows = Vec::new();
    for (operation, filters) in FILTERS {
        for (member, path) in *filters {
            for (case, character) in OUTSIDE_THE_CLASS {
                rows.push(Row {
                    case: format!("{case} in {operation}.{member}"),
                    operation,
                    member,
                    path,
                    value: carrying(member, *character),
                    requirement: pattern.clone(),
                });
            }
            if *member == "ResourceId" {
                rows.push(Row {
                    case: format!("a resource id one character past its maximum in {operation}"),
                    operation,
                    member,
                    path,
                    value: "r".repeat(MAX_RESOURCE_ID_CHARS + 1),
                    requirement: format!(
                        "Member must have length less than or equal to {MAX_RESOURCE_ID_CHARS}"
                    ),
                });
            }
        }
    }
    rows
}

/// The clause a refusal of `row` states, as the layer that owns `member` of the error body words
/// it: the value is quoted when a sentence has a form for it, and for the member this SERVICE
/// words a clause about whatever it carries.
fn clause(row: &Row, body_member: &str) -> String {
    let quoted =
        statable(&row.value) || (body_member == "Message" && row.path == SERVICE_WORDED_PATH);
    let echo = if quoted {
        format!("Value '{}' at '{}'", row.value, row.path)
    } else {
        format!("Value at '{}'", row.path)
    };
    format!(
        "1 validation error detected: {echo} failed to satisfy constraint: {}",
        row.requirement
    )
}

/// The text an error body carries under `member`.
fn detail(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_listing_filter_outside_its_declared_constraint_is_refused_as_invalid_input() {
    let emulator = Emulator::empty();

    for row in rows() {
        let case = &row.case;
        let mut request = json!({"ServiceNamespace": "dynamodb"});
        request[row.member] = json!(row.value);
        let (status, body) = emulator.call(row.operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request to be refused as invalid input, got {body:?}"
        );
        for body_member in ["message", "Message"] {
            let expected = clause(&row, body_member);
            let actual = detail(&body, body_member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the clause under {body_member:?} to be {expected:?}, \
                 got {actual:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_outside_its_pattern_is_invalid_input_rather_than_an_invalid_token() {
    // Both outcomes are HTTP 400 and both are modelled, so a paginating client branches on the
    // code: it restarts pagination on a token this service did not issue, and surfaces a value
    // outside the member's declared class as its own bug. The pattern is therefore applied
    // BEFORE the token is decoded.
    let emulator = Emulator::empty();

    for (operation, _) in FILTERS {
        // A token of exactly the form this service issues — hex text — carrying nothing it
        // ever encoded.
        let unissued = "6e6f742d612d746f6b656e";
        let (status, body) = emulator
            .call(
                operation,
                json!({"ServiceNamespace": "dynamodb", "NextToken": unissued}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case \"an unissued token in {operation}\": expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidNextTokenException",
            "case \"an unissued token in {operation}\": expected the token itself to be \
             reported invalid, got {body:?}"
        );

        let (status, body) = emulator
            .call(
                operation,
                json!({"ServiceNamespace": "dynamodb", "NextToken": format!("{unissued}\u{1}")}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case \"a token outside the class in {operation}\": expected HTTP 400, got {status} \
             {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case \"a token outside the class in {operation}\": expected the value to be refused \
             as invalid input ahead of the token decoding, got {body:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_inside_its_declared_class_is_served() {
    // What the rows above pin is the constraint and not a request nothing accepts: the same
    // filters, carrying the characters the class DOES admit and a length inside the bound, are
    // listed over rather than refused.
    let emulator = Emulator::empty();

    for (case, value) in [
        ("plain text", "table/orders".to_string()),
        ("the whitespace the class names", "table/orders\t\r\n".to_string()),
        ("the top of the class's first range", "table/orders\u{d7ff}".to_string()),
        ("the top of its second range", "table/orders\u{fffd}".to_string()),
        ("a character above the Basic Multilingual Plane", "table/orders\u{1f600}".to_string()),
        ("a resource id at its length maximum", "r".repeat(MAX_RESOURCE_ID_CHARS)),
    ] {
        for (operation, filters) in FILTERS {
            if !filters.iter().any(|(member, _)| *member == "ResourceId") {
                continue;
            }
            let case = format!("{case} as a resource id in {operation}");
            let (status, body) = emulator
                .call(
                    operation,
                    json!({"ServiceNamespace": "dynamodb", "ResourceId": value}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the listing to be served, got {status} {body:?}"
            );
        }
    }
}
