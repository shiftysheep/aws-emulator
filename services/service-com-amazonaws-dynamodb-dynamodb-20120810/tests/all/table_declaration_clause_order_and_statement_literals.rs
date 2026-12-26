// SPDX-License-Identifier: CC0-1.0

//! The ORDER a table declaration states its clauses in, and how a STATEMENT's numeric
//! literal is refused when the decimal it spells is one the statement surface cannot read.
//!
//! Every suite here is a TABLE spanning what its rule generalises over rather than one
//! recorded request, and every assertion names its case and the value it actually read.
//!
//! RULE 1 — a refusal that states several clauses about one table declaration states them in
//! the order the service states that declaration's members in: the GLOBAL secondary-index
//! list, the declaration's own key schema, the attribute definitions those schemas draw
//! their elements from, and the LOCAL secondary-index list — joined with `; ` under the
//! `<N> validation errors detected: ` count, whatever order the walk that found them visited
//! the request in. A clause about one ELEMENT of an index list belongs to that list, so the
//! key schema an index declares is ordered by the list that declares the index and not by
//! the declaration's own key schema. The rows span which two members the clauses are about
//! and which side of the request carries the over-long name.
//!
//! RULE 2 — a numeric LITERAL a statement spells is part of the statement's TEXT, so a
//! literal whose mantissa and exponent together state a decimal place the statement
//! surface's 32-bit decimal reader cannot carry is refused as text that parser could not
//! read: "Statement wasn't well formed, can't be processed: " with the empty phrase the
//! parser reports for a lexeme it never turned into a token. A literal whose decimal place
//! that reader DOES carry is read, and a magnitude outside the documented number range is
//! then refused as the value it is, naming the path the literal sits at. The rows span the
//! sign of the exponent, the mantissa's fractional digits (which is what moves the stated
//! decimal place past the reader's own end) and both ends of the documented range; a last
//! row hands the same text over as a `Parameters` entry, the one position where the
//! direction the reader reports for that shift is visible rather than folded into the parse
//! sentence.

use serde_json::{json, Value};

use crate::emulator::{describe_when_active, emulator, ok};
use crate::probe::{refusal, statement_parse_failure};
use crate::table_items::create_active_table;

/// The two sentences a number outside the documented magnitude range is refused with, whose
/// tail is the path the number sits at inside the item.
const MAGNITUDE_BELOW: &str =
    "Number underflow. Attempting to store a number with magnitude smaller than supported range";
const MAGNITUDE_ABOVE: &str =
    "Number overflow. Attempting to store a number with magnitude larger than supported range";

// ===========================================================================
// RULE 1. A table declaration's clauses follow the order it states its members in
// ===========================================================================

/// The longest an attribute name may be, from the model's own bound on the two members that
/// carry one (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#KeySchemaAttributeName")` gives @length 1..255).
const MAX_ATTRIBUTE_NAME: usize = 255;

/// The clause the walk states for an attribute name past that bound, at `path`.
fn too_long_clause(value: &str, path: &str) -> String {
    format!(
        "Value '{value}' at '{path}' failed to satisfy constraint: Member must have length \
         less than or equal to {MAX_ATTRIBUTE_NAME}"
    )
}

#[tokio::test]
async fn a_table_declaration_states_its_clauses_in_its_own_member_order() {
    let router = emulator();
    let over_long = "y".repeat(MAX_ATTRIBUTE_NAME + 1);
    let definitions = |extra: &str| {
        json!([
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "S"},
            {"AttributeName": extra, "AttributeType": "S"},
        ])
    };
    let table_key = json!([
        {"AttributeName": "pk", "KeyType": "HASH"},
        {"AttributeName": "sk", "KeyType": "RANGE"},
    ]);
    // An index whose own key schema names the over-long attribute, which is a clause about
    // the LIST the index belongs to.
    let index_key = json!([
        {"AttributeName": "pk", "KeyType": "HASH"},
        {"AttributeName": over_long, "KeyType": "RANGE"},
    ]);

    // Each row: the case, the declaration, and the clauses in the order the refusal must
    // state them.
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            // The definitions precede the LOCAL list.
            "an over-long name in the definitions and in a local index's key schema",
            json!({
                "TableName": "LocalOrder",
                "KeySchema": table_key,
                "AttributeDefinitions": definitions(&over_long),
                "LocalSecondaryIndexes": [{
                    "IndexName": "lsi",
                    "KeySchema": index_key,
                    "Projection": {"ProjectionType": "ALL"}}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            vec![
                too_long_clause(&over_long, "attributeDefinitions.3.member.attributeName"),
                too_long_clause(
                    &over_long,
                    "localSecondaryIndexes.1.member.keySchema.2.member.attributeName",
                ),
            ],
        ),
        (
            // The GLOBAL list precedes them.
            "an over-long name in the definitions and in a global index's key schema",
            json!({
                "TableName": "GlobalOrder",
                "KeySchema": table_key,
                "AttributeDefinitions": definitions(&over_long),
                "GlobalSecondaryIndexes": [{
                    "IndexName": "gsi",
                    "KeySchema": index_key,
                    "Projection": {"ProjectionType": "ALL"}}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            vec![
                too_long_clause(
                    &over_long,
                    "globalSecondaryIndexes.1.member.keySchema.2.member.attributeName",
                ),
                too_long_clause(&over_long, "attributeDefinitions.3.member.attributeName"),
            ],
        ),
        (
            // The declaration's OWN key schema precedes the definitions, and both precede
            // the local list.
            "an over-long name in the declaration's own key schema and in a local index's",
            json!({
                "TableName": "SchemaOrder",
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": over_long, "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": definitions(&over_long),
                "LocalSecondaryIndexes": [{
                    "IndexName": "lsi",
                    "KeySchema": index_key,
                    "Projection": {"ProjectionType": "ALL"}}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
            vec![
                too_long_clause(&over_long, "keySchema.2.member.attributeName"),
                too_long_clause(&over_long, "attributeDefinitions.3.member.attributeName"),
                too_long_clause(
                    &over_long,
                    "localSecondaryIndexes.1.member.keySchema.2.member.attributeName",
                ),
            ],
        ),
    ];

    for (case, declaration, clauses) in rows {
        let stated = refusal(&router, case, "CreateTable", declaration).await;
        let expected = format!(
            "{} validation errors detected: {}",
            clauses.len(),
            clauses.join("; ")
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // A declaration whose names are all inside the bound is accepted, so the rows above are
    // about the clause order and not about the declaration's shape.
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": "Accepted",
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": definitions("gpk"),
            "GlobalSecondaryIndexes": [{
                "IndexName": "gsi",
                "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"}}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "an accepted declaration", "Accepted").await;
}

// ===========================================================================
// RULE 2. A literal stating a decimal place the reader cannot carry is text
// ===========================================================================

/// The widest decimal place the statement surface's reader carries, which is the magnitude
/// of the 32-bit integer it reads an exponent into.
const READER_PLACES: i64 = i32::MAX as i64;

#[tokio::test]
async fn a_literal_past_the_readers_decimal_place_is_refused_as_text() {
    let router = emulator();
    create_active_table(&router, "Literals", &[("pk", "HASH", "S")]).await;

    // Each row: the case, the literal the statement spells, and the whole message. The rows
    // span the sign of the exponent, the mantissa's fractional digits, the two ends of the
    // reader's own decimal place and the two ends of the documented magnitude range.
    let rows: Vec<(&str, String, String)> = vec![
        (
            // The fractional digit pushes the stated decimal place one past the reader's
            // own end, so the literal is text the parser could not read.
            "a fractional mantissa shifted to the bottom of the reader's range",
            format!("1.5e-{READER_PLACES}"),
            statement_parse_failure(""),
        ),
        (
            "a longer fractional mantissa at the same exponent",
            format!("1.25e-{READER_PLACES}"),
            statement_parse_failure(""),
        ),
        (
            // The same shift from the other end: the integral digit pushes the place one
            // past the top.
            "a mantissa shifted past the top of the reader's range",
            format!("1e{READER_PLACES}"),
            statement_parse_failure(""),
        ),
        (
            // An exponent the reader's integer cannot state at all.
            "an exponent wider than the reader's integer",
            format!("1e-{}", u64::from(u32::MAX) + 7),
            statement_parse_failure(""),
        ),
        (
            // At the reader's own end with no fractional digit the place IS carried, so the
            // literal is read and refused for the magnitude it denotes.
            "a whole mantissa at the bottom of the reader's range",
            format!("1e-{READER_PLACES}"),
            format!("{MAGNITUDE_BELOW} under root"),
        ),
        (
            "a magnitude below the documented range",
            "1e-200".to_string(),
            format!("{MAGNITUDE_BELOW} under root"),
        ),
        (
            "a magnitude above the documented range",
            "1e200".to_string(),
            format!("{MAGNITUDE_ABOVE} under root"),
        ),
    ];

    for (case, literal, expected) in rows {
        let statement = format!("INSERT INTO Literals VALUE {{'pk': 'k', 'v': {literal}}}");
        let stated = refusal(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The same text handed over as a PARAMETER is a value the request carried rather than
    // text the statement spells, so what the reader found in it is reported as the rule that
    // value broke — which is where the DIRECTION the shift wraps to is observable at all.
    let stated = refusal(
        &router,
        "the same shift carried as a parameter",
        "ExecuteStatement",
        json!({"Statement": "INSERT INTO Literals VALUE {'pk': 'k', 'v': ?}",
               "Parameters": [{"N": format!("1.5e-{READER_PLACES}")}]}),
    )
    .await;
    assert_eq!(
        stated, MAGNITUDE_ABOVE,
        "case the same shift carried as a parameter: expected {MAGNITUDE_ABOVE:?}, got {stated:?}"
    );

    // A literal inside the documented range is stored, so the rows above are about the
    // numbers they spell and not about the statement.
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": "INSERT INTO Literals VALUE {'pk': 'k', 'v': 1.5}"}),
    )
    .await;
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": "Literals", "Key": {"pk": {"S": "k"}}}),
    )
    .await;
    assert_eq!(
        read["Item"]["v"],
        json!({"N": "1.5"}),
        "case a literal inside the range: expected the stored number back, got {read}"
    );
}
