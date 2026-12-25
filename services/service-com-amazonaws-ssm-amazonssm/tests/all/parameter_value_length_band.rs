// SPDX-License-Identifier: CC0-1.0

//! The LENGTH BAND a parameter value is held to, end to end over the front door.
//!
//! The rule under test: **a `PutParameter` whose `Value` falls outside the length band
//! Parameter Store holds a parameter value to is REFUSED and writes nothing — the floor in the
//! boundary walk's own envelope and clause, because `PSParameterValue` carries no modelled
//! `@length` for the walk to refuse it by, and the ceiling in the service's own sentence about
//! the resolved tier's published content size — while every value INSIDE that band is stored
//! and reads back unchanged.**
//!
//! The rows span what the rule generalises over: the size of the value in characters (empty,
//! one character, the published ceiling, one past it), the kind of characters it is built from
//! (ASCII and non-ASCII, since the band counts characters rather than encoded bytes), and
//! whether the put would CREATE the parameter or OVERWRITE one the store already holds. A
//! refused put of either kind leaves the store exactly as it found it, which each case reads
//! back through `GetParameter`.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// The FEWEST characters a parameter value may carry. `PutParameter$Value` targets
/// `PSParameterValue`, which the model gives no `@length` at all
/// (`smithy_query(query="shape", shape="PSParameterValue")`: a plain sensitive string), so this
/// floor is recorded behaviour of the service rather than a modelled bound.
const VALUE_MIN_LENGTH: usize = 1;

/// The content size a parameter of the standard tier holds, in characters
/// (`smithy_query(query="doc", shape="PutParameterRequest", member="Tier")`: "Standard
/// parameters have a content size limit of 4 KB"), which is the tier a put naming none is
/// served in.
const STANDARD_VALUE_LIMIT: usize = 4 * 1024;

/// How a clause separates the member half from the requirement half, which is what says a
/// refusal is the boundary walk's rather than the service's own sentence.
const CLAUSE_SEPARATOR: &str = "failed to satisfy constraint: ";

/// The envelope a boundary refusal carries around its clauses, as the framework writes it.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [only] => format!("1 validation error detected: {only}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// The clause a value short of a floor is refused with: the member and the requirement and NO
/// value, because `PutParameter$Value` targets a `@sensitive` shape
/// (`smithy_query(query="shape", shape="PSParameterValue")`) and no clause carries such a
/// member's value.
fn floor_clause(bound: usize) -> String {
    format!(
        "Value at 'value' {CLAUSE_SEPARATOR}Member must have length greater than or \
         equal to {bound}"
    )
}

/// A put of `value` under `name`, optionally overwriting what the store already holds.
fn put(name: &str, value: &str, overwrite: bool) -> Value {
    let mut body = json!({ "Name": name, "Type": "String", "Value": value });
    if overwrite {
        body["Overwrite"] = json!(true);
    }
    body
}

/// What the store holds for `name`: the value and the version, or `None` when it holds no
/// parameter of that name at all.
async fn held(router: &MultiServiceRouter, name: &str) -> Option<(String, i64)> {
    let (status, body) = call(router, "GetParameter", &json!({ "Name": name })).await;
    if status != 200 {
        return None;
    }
    let value = body
        .pointer("/Parameter/Value")
        .and_then(Value::as_str)?
        .to_string();
    let version = body.pointer("/Parameter/Version").and_then(Value::as_i64)?;
    Some((value, version))
}

/// What one row expects of the put.
enum Expected {
    /// The put is served and the value reads back as the row sent it.
    Served,
    /// The put is refused `ValidationException` carrying exactly this message — the boundary
    /// walk's envelope over the clause the broken length states.
    RefusedByTheClause(String),
    /// The put is refused `ValidationException` by the TIER's own published content size, which
    /// is the service's own sentence about the tier rather than a clause about the member.
    RefusedByTheTier,
}

/// Assert the refusal a row outside the band expects, whichever end of the band it fell off.
fn assert_refused(case: &str, status: u16, answered: &Value, expected: &Expected) {
    assert_eq!(
        status, 400,
        "case {case:?}: a value outside the band is refused, got {status} {answered}"
    );
    assert_eq!(
        error_code(answered),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {answered}"
    );
    let stated = error_message(answered);
    match expected {
        Expected::RefusedByTheClause(message) => assert_eq!(
            &stated, message,
            "case {case:?}: expected {message:?}, got {stated:?}"
        ),
        Expected::RefusedByTheTier => {
            assert!(
                stated.contains(&STANDARD_VALUE_LIMIT.to_string())
                    && !stated.contains(CLAUSE_SEPARATOR),
                "case {case:?}: the ceiling is the tier's own sentence naming its published \
                 limit {STANDARD_VALUE_LIMIT}, not a clause about the member, got {stated:?}"
            );
        }
        Expected::Served => panic!("case {case:?}: assert_refused asked about a served row"),
    }
}

/// RULE: a value INSIDE the band is stored and reads back; one outside either end is refused
/// `ValidationException`, the floor in the walk's words and the ceiling in the service's.
#[tokio::test]
async fn a_put_is_held_to_the_length_band_a_parameter_value_carries() {
    // (case, the value the put carries, what the put must answer)
    let rows: Vec<(&str, String, Expected)> = vec![
        (
            "an empty value, which is the one value under the floor",
            String::new(),
            Expected::RefusedByTheClause(envelope(&[floor_clause(VALUE_MIN_LENGTH)])),
        ),
        (
            "a single ASCII character, which is the floor itself",
            "x".to_string(),
            Expected::Served,
        ),
        (
            "a single NON-ASCII character, which the band counts as one character",
            "é".to_string(),
            Expected::Served,
        ),
        (
            "a single ASCII space, which is a character like any other",
            " ".to_string(),
            Expected::Served,
        ),
        (
            "a value at the standard tier's published ceiling",
            "v".repeat(STANDARD_VALUE_LIMIT),
            Expected::Served,
        ),
        (
            "a value of non-ASCII characters at that same ceiling",
            "é".repeat(STANDARD_VALUE_LIMIT),
            Expected::Served,
        ),
        (
            "a value one character past the ceiling",
            "v".repeat(STANDARD_VALUE_LIMIT + 1),
            Expected::RefusedByTheTier,
        ),
    ];

    for (index, (case, value, expected)) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("/band/row-{index}");
        let (status, answered) = call(&router, "PutParameter", &put(&name, &value, false)).await;
        if matches!(expected, Expected::Served) {
            assert_eq!(
                status, 200,
                "case {case:?}: a value inside the band is stored, got {status} {answered}"
            );
            let stored = held(&router, &name).await;
            assert_eq!(
                stored,
                Some((value.clone(), 1)),
                "case {case:?}: expected the value to read back as version 1, got {stored:?}"
            );
            continue;
        }
        assert_refused(case, status, &answered, &expected);
        // Nothing was written: a refused create mints no parameter.
        let stored = held(&router, &name).await;
        assert_eq!(
            stored, None,
            "case {case:?}: a refused put mints no parameter, got {stored:?}"
        );
    }
}

/// RULE, on the OTHER kind of put: an overwrite whose value is outside the band is refused the
/// same way, and the parameter keeps the value and the version it already had — so a client
/// that reads it back after the refusal still sees what the last accepted put stored.
#[tokio::test]
async fn an_overwrite_outside_the_band_leaves_the_parameter_as_it_was() {
    let router = router();
    let name = "/band/overwritten";
    let accepted = "the-last-accepted-value";

    let (status, answered) = call(&router, "PutParameter", &put(name, accepted, false)).await;
    assert_eq!(
        status, 200,
        "the first put must be served, got {status} {answered}"
    );

    // The rows differ along the value the overwrite carries: one off each end of the band, and
    // one the band admits, which must still be applied as a new version.
    let rows: Vec<(&str, String, Expected)> = vec![
        (
            "an overwrite to the empty value",
            String::new(),
            Expected::RefusedByTheClause(envelope(&[floor_clause(VALUE_MIN_LENGTH)])),
        ),
        (
            "an overwrite to a value one character past the ceiling",
            "v".repeat(STANDARD_VALUE_LIMIT + 1),
            Expected::RefusedByTheTier,
        ),
        (
            "an overwrite to a value the band admits",
            "a".to_string(),
            Expected::Served,
        ),
    ];

    for (case, value, expected) in rows {
        let (status, answered) = call(&router, "PutParameter", &put(name, &value, true)).await;
        if matches!(expected, Expected::Served) {
            assert_eq!(
                status, 200,
                "case {case:?}: the overwrite is served, got {status} {answered}"
            );
            let stored = held(&router, name).await;
            assert_eq!(
                stored,
                Some((value.clone(), 2)),
                "case {case:?}: expected the overwrite to append a version, got {stored:?}"
            );
            continue;
        }
        assert_refused(case, status, &answered, &expected);
        let stored = held(&router, name).await;
        assert_eq!(
            stored,
            Some((accepted.to_string(), 1)),
            "case {case:?}: the refused overwrite leaves the parameter as it was, got {stored:?}"
        );
    }
}
