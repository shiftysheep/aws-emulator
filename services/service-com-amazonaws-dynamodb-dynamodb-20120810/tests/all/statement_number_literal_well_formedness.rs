// SPDX-License-Identifier: CC0-1.0

//! What a statement SPELLING a number its exponent cannot be read from is refused with, driven
//! end to end.
//!
//! RULE under test: a numeric LITERAL is part of the statement's text, so one whose exponent the
//! statement surface's own number reader cannot state — a magnitude outside the signed 32-bit
//! integer that reader holds an exponent in, or a decimal shift that integer cannot carry — is
//! no number the scanner could read at all, and the statement is refused as text that is not well
//! formed. A literal the reader DOES state and the documented exponent range excludes ("Number:
//! ... can have up to 38 digits of precision. Exponent range is 10^-130 to 10^125" — "Service,
//! Account, and Table Quotas" in the Amazon DynamoDB Developer Guide) is read and refused as the
//! stored-value rule it breaks, with the path of the number inside the item it would have been
//! written under.
//!
//! The rows differ along what the rule generalises over: the WIDTH the exponent is written at
//! (at each limit of that reader, one past each of them, far past them either way, and wider
//! than any integer), its SIGN, the shape of the mantissa in front of it, and the POSITION in
//! the statement the literal stands at (the value of an inserted attribute, the operand of a
//! `WHERE` comparison, and the value a `SET` clause assigns). The controls are the other side of
//! each boundary: a magnitude the reader states and the documented range excludes, at both ends,
//! and a literal inside that range, which is served.
//!
//! Everything is driven over the wire, so nothing is asserted that a client could not observe.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::probe::{refusal, statement_parse_failure};
use crate::table_items::create_active_table;

/// The table the statements below address.
const TABLE: &str = "StatementNumberLiterals";

/// The limits of the signed 32-bit integer the statement surface reads a decimal exponent into,
/// and the published bounds of the documented exponent range, as a literal spells them.
const MAX_SIGNED_32: i64 = 2_147_483_647;
const MIN_SIGNED_32: i64 = -2_147_483_648;
const MAX_EXPONENT: i32 = 125;
const MIN_EXPONENT: i32 = -130;

/// The two sentences a magnitude that reader states and the documented range excludes earns,
/// with the path of the number inside the attribute's own value named after it.
const OVERFLOW: &str = "Number overflow. Attempting to store a number with magnitude larger than \
                        supported range under root";
const UNDERFLOW: &str = "Number underflow. Attempting to store a number with magnitude smaller \
                         than supported range under root";

/// An emulator holding [`TABLE`] with one item, so an `UPDATE` and a `SELECT` have something to
/// address.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'k1', 'v': 1}}")}),
    )
    .await;
    router
}

/// Every position a row's literal is spelled at, as the statement that carries it.
fn positions(literal: &str) -> Vec<(String, String)> {
    vec![
        (
            "the value of an inserted attribute".to_string(),
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'k2', 'n': {literal}}}"),
        ),
        (
            "the operand of a WHERE comparison".to_string(),
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = {literal}"),
        ),
        (
            "the value a SET clause assigns".to_string(),
            format!("UPDATE \"{TABLE}\" SET v = {literal} WHERE pk = 'k1'"),
        ),
    ]
}

#[tokio::test]
async fn a_literal_whose_exponent_the_reader_cannot_state_is_not_well_formed() {
    let router = seeded().await;

    // The literals whose exponent that reader cannot state, spanning both of its limits, both
    // signs, the widths past them, and the mantissa shapes a literal spells.
    let literals: Vec<(String, String)> = vec![
        (
            "at the top of the reader, whose shift it cannot carry".to_string(),
            format!("1e{MAX_SIGNED_32}"),
        ),
        (
            "one past the top of the reader".to_string(),
            format!("1e{}", MAX_SIGNED_32 + 1),
        ),
        (
            "at the bottom of the integer, past the magnitude its digits state".to_string(),
            format!("1e{MIN_SIGNED_32}"),
        ),
        (
            "one past the bottom of the reader".to_string(),
            format!("1e{}", MIN_SIGNED_32 - 1),
        ),
        (
            "far past the top of the reader".to_string(),
            "1e99999999999".to_string(),
        ),
        (
            "far past the bottom of the reader".to_string(),
            "1e-99999999999".to_string(),
        ),
        (
            "an exponent wider than any integer".to_string(),
            "1E99999999999999999999999999999999999999999".to_string(),
        ),
        (
            "a fractional mantissa under an exponent past that width".to_string(),
            "1.5e99999999999".to_string(),
        ),
        (
            "a multi-digit mantissa whose shift the integer cannot carry".to_string(),
            format!("1234.5e{}", MAX_SIGNED_32 - 2),
        ),
    ];

    // A defect the parser reports no phrase for leaves the sentence's tail empty: the lead-in,
    // its colon and the space that separates the two are the whole of what it states.
    let expected = statement_parse_failure("");
    for (case, literal) in literals {
        for (position, statement) in positions(&literal) {
            let case = format!("{case} ({literal}) as {position}");
            let stated = refusal(
                &router,
                &case,
                "ExecuteStatement",
                json!({"Statement": statement}),
            )
            .await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_magnitude_the_reader_states_is_refused_as_the_stored_value_rule_it_breaks() {
    let router = seeded().await;

    // THE OTHER SIDE of the boundary: an exponent the reader states is held to the documented
    // range and refused as the direction it left that range in, at both ends and well past them.
    let rows: Vec<(String, String, &str)> = vec![
        (
            "one past the documented maximum".to_string(),
            format!("1e{}", MAX_EXPONENT + 1),
            OVERFLOW,
        ),
        (
            "one past the documented minimum".to_string(),
            format!("1e{}", MIN_EXPONENT - 1),
            UNDERFLOW,
        ),
        (
            "far past the documented maximum, inside the reader".to_string(),
            "1e2000000000".to_string(),
            OVERFLOW,
        ),
        (
            "far past the documented minimum, inside the reader".to_string(),
            "1e-2000000000".to_string(),
            UNDERFLOW,
        ),
    ];

    for (case, literal, expected) in rows {
        // The INSERT position, whose refusal names the path of the number inside the item the
        // statement spells; the other positions state the same rule for the value they carry.
        let statement = format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'k2', 'n': {literal}}}");
        let case = format!("{case} ({literal})");
        let stated = refusal(
            &router,
            &case,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // THE CONTROL: a literal at each published bound of the documented range is served, so the
    // rows above are bounds being crossed and not a refusal of every exponent.
    for (case, literal) in [
        ("the documented maximum exponent", format!("1e{MAX_EXPONENT}")),
        ("the documented minimum exponent", format!("1e{MIN_EXPONENT}")),
        ("an exponent well inside the range", "15e2".to_string()),
    ] {
        ok(
            &router,
            "ExecuteStatement",
            json!({"Statement": format!(
                "INSERT INTO \"{TABLE}\" VALUE {{'pk': '{case}', 'n': {literal}}}"
            )}),
        )
        .await;
    }
    let read = ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
            "SELECT n FROM \"{TABLE}\" WHERE pk = 'an exponent well inside the range'"
        )}),
    )
    .await;
    assert_eq!(
        read["Items"][0]["n"]["N"].as_str(),
        Some("1500"),
        "case \"an exponent well inside the range\": expected the stored number read back, got \
         {read}"
    );
}
