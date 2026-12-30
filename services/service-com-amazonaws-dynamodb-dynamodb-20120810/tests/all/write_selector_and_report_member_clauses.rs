// SPDX-License-Identifier: CC0-1.0

//! How a single-item write states the clauses of a request whose TABLE NAME breaks the form a
//! name takes beside another member it got wrong, driven end to end.
//!
//! THE RULES UNDER TEST:
//!
//! 1. The name is the whole selector the write addresses its table by, so a refusal about the
//!    name states every rule of the form the submitted name breaks — a refusal stating one of
//!    them would send the caller back for the other. WHICH ORDER they are stated in follows the
//!    layer that answered: a refusal about the name ALONE is the handler's own resolution of it
//!    and states the expression before the floor, while a refusal raised AHEAD of the handler,
//!    beside another member's clause, states them in the form's own order — the floor, then the
//!    expression. The form
//!    is the one the handler holds a submitted name to (`@length` 3..255 and
//!    `^[a-zA-Z0-9_.-]+$`, the bounds the model declares on `smithy_query(query="shape",
//!    shape="com.amazonaws.dynamodb#TableName")`), because the member itself admits an ARN as
//!    well as a name.
//! 2. The clauses are stated in the order the operation states its members, with the member
//!    that NAMES the table before the members the write names the report it wants under.
//! 3. A refusal reporting nothing but findings of the SERVICE's own reading of the request —
//!    the name form, and a member whose value set the service checks itself — states that
//!    check's own words for such a member (the requirement alone, with neither the member path
//!    nor the rejected value); a refusal that also reports a finding of the validating WALK
//!    states every clause in the validator's own form.
//!
//! The rows differ along what the rules generalise over: WHICH rules of the form the submitted
//! name breaks (the floor, the expression, and both at once), WHICH other member the same
//! request gets wrong (one the validator reports, one the service checks itself, and both), and
//! the operation that carried it. The controls are the same requests with a name that takes the
//! form, which are not refused about the name at all.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, validation_envelope};
use crate::table_items::create_active_table;

/// The table a well-formed row addresses.
const TABLE: &str = "WriteSelectorClauses";

/// The shortest name the form admits, as the model declares it
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableName")`).
const MIN_TABLE_NAME: usize = 3;

/// The expression a name's characters must satisfy, as a refusal of this service publishes it:
/// the model's own `^[a-zA-Z0-9_.-]+$` without the anchors that make the match total.
const NAME_EXPRESSION: &str = "[a-zA-Z0-9_.-]+";

/// The clause the submitted `name` earns for the form's FLOOR, stated for every name shorter
/// than it.
fn name_floor_clause(name: &str) -> String {
    format!(
        "Value '{name}' at 'tableName' failed to satisfy constraint: Member must have length \
         greater than or equal to {MIN_TABLE_NAME}"
    )
}

/// Every clause the submitted `name` earns, in the order a refusal raised AHEAD of the handler
/// states the form's rules: the floor where the name is shorter than it, then the expression
/// where its characters are outside that.
fn name_clauses(name: &str) -> Vec<String> {
    let mut clauses = Vec::new();
    if name.chars().count() < MIN_TABLE_NAME {
        clauses.push(name_floor_clause(name));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        || name.is_empty()
    {
        clauses.push(name_expression_clause(name));
    }
    clauses
}

/// The clause the submitted `name` earns for the EXPRESSION rule, which a refusal about the
/// name alone states ahead of the floor.
fn name_expression_clause(name: &str) -> String {
    format!(
        "Value '{name}' at 'tableName' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {NAME_EXPRESSION}"
    )
}

/// The clause a capacity member outside its value set earns: the validator's own form, over the
/// set the model declares for it.
fn capacity_clause(value: &str) -> String {
    format!(
        "Value '{value}' at 'returnConsumedCapacity' failed to satisfy constraint: Member must \
         satisfy enum value set: [INDEXES, TOTAL, NONE]"
    )
}

/// The clause the returned-values member earns from the check the SERVICE makes of it: the
/// requirement alone, over the set that check states.
const RETURN_VALUES_CLAUSE: &str = "Failed to satisfy constraint: Member must satisfy enum value \
                                    set: [ALL_OLD, UPDATED_OLD, ALL_NEW, UPDATE_NEW, NONE]";

/// A `PutItem` request for `name`, carrying whatever extra members a row states.
fn put(name: &str, extra: &Value) -> Value {
    let mut request = json!({"TableName": name, "Item": {"pk": {"S": "one"}}});
    for (member, value) in extra.as_object().cloned().unwrap_or_default() {
        request[member.as_str()] = value;
    }
    request
}

/// RULE 1 and 2: the form's clauses for the name, stated before the report members.
#[tokio::test]
async fn a_malformed_table_name_earns_the_forms_clauses_before_the_report_members() {
    let router = emulator();

    // (case, the submitted name, the other members the request states, the clauses in the order
    // the refusal states them).
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a name breaking both rules of the form, with nothing else wrong",
            "a;",
            json!({}),
            vec![name_expression_clause("a;"), name_floor_clause("a;")],
        ),
        (
            "a name whose characters the expression does not admit",
            "ab$cd",
            json!({}),
            vec![name_expression_clause("ab$cd")],
        ),
        (
            "a name breaking both rules beside a capacity member outside its set",
            "a;",
            json!({"ReturnConsumedCapacity": "Y"}),
            name_clauses("a;")
                .into_iter()
                .chain([capacity_clause("Y")])
                .collect(),
        ),
        (
            "a name outside the expression beside a capacity member outside its set",
            "ab$cd",
            json!({"ReturnConsumedCapacity": "Y"}),
            name_clauses("ab$cd")
                .into_iter()
                .chain([capacity_clause("Y")])
                .collect(),
        ),
    ];

    for (case, name, extra, clauses) in rows {
        let expected = validation_envelope(&clauses);
        let (status, body) = call(&router, "PutItem", put(name, &extra)).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
    }
}

/// RULE 3: the form and a member the service checks ITSELF are both that service's own
/// findings, so such a refusal states that check's own words for the member.
#[tokio::test]
async fn a_refusal_of_the_services_own_findings_states_its_own_words() {
    let router = emulator();

    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "the name form beside the returned-values member",
            "a;",
            json!({"ReturnValues": "BOGUS_RV"}),
            name_clauses("a;")
                .into_iter()
                .chain([RETURN_VALUES_CLAUSE.to_string()])
                .collect(),
        ),
        (
            "the returned-values member on its own",
            TABLE,
            json!({"ReturnValues": "BOGUS_RV"}),
            vec![RETURN_VALUES_CLAUSE.to_string()],
        ),
    ];

    for (case, name, extra, clauses) in rows {
        let expected = validation_envelope(&clauses);
        let (status, body) = call(&router, "PutItem", put(name, &extra)).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {body}"
        );
    }
}

/// The CONTROL: a name that takes the form is not refused about the name at all — the write is
/// served — so the rows above are about the form and not about the request's shape.
#[tokio::test]
async fn a_name_that_takes_the_form_is_served() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;

    let (status, body) = call(&router, "PutItem", put(TABLE, &json!({}))).await;
    assert_eq!(
        status, 200,
        "case a well-formed name: the write is served, got {status} with {body}"
    );
}
