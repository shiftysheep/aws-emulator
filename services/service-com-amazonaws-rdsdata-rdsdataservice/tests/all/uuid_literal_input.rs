// SPDX-License-Identifier: CC0-1.0

//! What the `uuid` type READS as one of its own values, over the real wire.
//!
//! RULE under test: a value written as TEXT and cast to a type reaches the database through
//! that type's INPUT FUNCTION, which reads it as one of its own values or refuses it — "invalid
//! input syntax for type <type>" at the place the value is written in the submitted statement,
//! under the SQLSTATE of an invalid textual representation — and for an ARRAY type every
//! ELEMENT of the literal is read by the ELEMENT type's own input function, so the diagnostic
//! names the element that failed. Nothing of a refused statement runs, so no row of it is
//! stored.
//!
//! The rows span what the rule generalises over: the type the value is cast to (`uuid`, and an
//! array of it), WHICH element of an array literal is not a value of the element type (the
//! first, a middle one, the last), HOW it is not one (a word, a UUID missing a digit, a quoted
//! element) and the spellings the type DOES read, which are served.

use serde_json::json;

use crate::sql_data_api::{error_code, list, parameter, DataApi};

/// Two UUIDs these cases write, in the standard form the type's own documentation spells.
const ONE: &str = "0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f0";
const ANOTHER: &str = "123e4567-e89b-12d3-a456-426614174000";

/// The diagnostic PostgreSQL words text a type does not read with, as the Data API passes it
/// through: the type whose input function refused it, the text it refused and the place that
/// text is written in the statement.
fn invalid_input_syntax(named: &str, value: &str, position: usize) -> String {
    format!("ERROR: invalid input syntax for type {named}: \"{value}\"; Position: {position}; SQLState: 22P02")
}

/// The 1-based character position of the statement's first string literal, which is where a
/// diagnostic about the value that literal carries points.
fn literal_position(statement: &str) -> usize {
    statement.find('\'').expect("the statement writes a literal") + 1
}

/// RULE: every element of a `uuid[]` literal has to be a UUID, and a literal with one that is
/// not is refused with the database's invalid-input diagnostic naming that element — the row is
/// not stored — while a literal whose elements are all UUIDs is stored and read back as an
/// array of strings.
#[tokio::test]
async fn every_element_of_a_uuid_array_has_to_be_a_uuid() {
    let api = DataApi::new();
    api.run(json!({
        "sql": "CREATE TABLE tagged (k INT PRIMARY KEY, ids UUID[] NOT NULL)",
    }))
    .await;

    // The well-formed row, which is what the refusals below must leave the table holding.
    let stored = format!("INSERT INTO tagged (k, ids) VALUES (1, '{{{ONE},{ANOTHER}}}'::uuid[])");
    api.run(json!({"sql": stored})).await;
    let read = api
        .run(json!({"sql": "SELECT ids FROM tagged ORDER BY k"}))
        .await;
    assert_eq!(
        read["records"],
        json!([[{"arrayValue": {"stringValues": [ONE, ANOTHER]}}]]),
        "case \"a well-formed uuid array\": expected the elements as strings, got {read}"
    );

    // (case, the array literal the insert writes, the element the diagnostic must name)
    let rows: &[(&str, String, &str)] = &[
        (
            "the last element a word",
            format!("{{{ONE},not-a-uuid}}"),
            "not-a-uuid",
        ),
        (
            "the first element a word",
            format!("{{nope,{ONE}}}"),
            "nope",
        ),
        (
            "a middle element missing a digit",
            format!("{{{ONE},0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f,{ANOTHER}}}"),
            "0f1e2d3c-4b5a-4968-8776-a5b4c3d2e1f",
        ),
        (
            "a quoted element that is not a uuid",
            format!("{{\"{ONE}\",\"not a uuid\"}}"),
            "not a uuid",
        ),
        ("the only element a number", "{42}".to_string(), "42"),
    ];
    for (case, literal, element) in rows {
        let statement = format!("INSERT INTO tagged (k, ids) VALUES (2, '{literal}'::uuid[])");
        let expected = invalid_input_syntax("uuid", element, literal_position(&statement));
        let (status, refused) = api.execute(json!({"sql": statement})).await;
        assert_eq!(
            (status, error_code(&refused), refused["message"].clone()),
            (400, "DatabaseErrorException", json!(expected)),
            "case {case:?}: expected {expected:?}, got {status} {refused}"
        );
    }

    // Nothing any of them asked for was carried out: the table holds the one row it held.
    let read = api
        .run(json!({"sql": "SELECT k FROM tagged ORDER BY k"}))
        .await;
    assert_eq!(
        list(&read, "records"),
        vec![json!([{"longValue": 1}])],
        "case \"after every refusal\": expected only the well-formed row, got {read}"
    );
}

/// RULE: a value written in the array INPUT FORMAT is held as the ARRAY it names and not as the
/// text it was spelled with, so the array functions of the engine read it: a literal and an
/// array constructor holding the same elements answer the same count and come back in the same
/// `Field`.
#[tokio::test]
async fn an_array_literal_is_held_as_the_array_it_names() {
    let api = DataApi::new();
    api.run(json!({
        "sql": "CREATE TABLE held (k INT PRIMARY KEY, ids UUID[] NOT NULL)",
    }))
    .await;
    // The same two elements, written both ways a statement can write an array.
    api.run(json!({
        "sql": format!("INSERT INTO held (k, ids) VALUES (1, '{{{ONE},{ANOTHER}}}'::uuid[])"),
    }))
    .await;
    api.run(json!({
        "sql": format!(
            "INSERT INTO held (k, ids) VALUES (2, ARRAY['{ONE}'::uuid, '{ANOTHER}'::uuid])"
        ),
    }))
    .await;

    let read = api
        .run(json!({
            "sql": "SELECT ids, cardinality(ids), array_length(ids, 1) FROM held ORDER BY k",
        }))
        .await;
    let elements = json!({"arrayValue": {"stringValues": [ONE, ANOTHER]}});
    assert_eq!(
        read["records"],
        json!([
            [elements, {"longValue": 2}, {"longValue": 2}],
            [elements, {"longValue": 2}, {"longValue": 2}],
        ]),
        "case \"a literal beside a constructor\": expected both held as the same array, got {read}"
    );
}

/// RULE's other half: the same reading holds for the SCALAR type and for the spellings its own
/// documentation names — the standard hyphenated form, the braced form and the form with the
/// hyphens left out are all read, and text that is no UUID is refused wherever it is written.
#[tokio::test]
async fn a_uuid_reads_the_spellings_its_type_documents() {
    let api = DataApi::new();

    // (case, the text cast to `uuid`, whether the type reads it)
    let rows: &[(&str, String, bool)] = &[
        ("the standard hyphenated form", ONE.to_string(), true),
        (
            "the form with the hyphens left out",
            ONE.replace('-', ""),
            true,
        ),
        ("the braced form", format!("{{{ONE}}}"), true),
        ("a word", "not-a-uuid".to_string(), false),
        ("empty text", String::new(), false),
        (
            "a uuid with one digit too many",
            format!("{ONE}0"),
            false,
        ),
    ];
    for (case, written, reads) in rows {
        let statement = format!("SELECT '{written}'::uuid AS value");
        let (status, answered) = api.execute(json!({"sql": statement.clone()})).await;
        match reads {
            true => assert_eq!(
                status, 200,
                "case {case:?}: expected the cast served, got {status} {answered}"
            ),
            false => {
                let expected =
                    invalid_input_syntax("uuid", written, literal_position(&statement));
                assert_eq!(
                    (status, error_code(&answered), answered["message"].clone()),
                    (400, "DatabaseErrorException", json!(expected)),
                    "case {case:?}: expected {expected:?}, got {status} {answered}"
                );
            }
        }
    }

    // And a value only the request's PARAMETERS carry is held to the same reading — with no
    // place in the statement to point at, the value not being written in it.
    let (status, refused) = api
        .execute(json!({
            "sql": "SELECT CAST(:value AS uuid) AS value",
            "parameters": [parameter(
                "value",
                json!({"stringValue": "not-a-uuid"}),
            )],
        }))
        .await;
    assert_eq!(
        (status, error_code(&refused), refused["message"].clone()),
        (
            400,
            "DatabaseErrorException",
            json!("ERROR: invalid input syntax for type uuid: \"not-a-uuid\"; SQLState: 22P02")
        ),
        "case \"a uuid a parameter carries\": expected the invalid-input diagnostic, got \
         {status} {refused}"
    );
}
