// SPDX-License-Identifier: CC0-1.0

//! WHICH rules of the table-NAME form a refusal states for a name that is too SHORT.
//!
//! RULE: a refusal raised AHEAD of the handler reports the table-naming member ONCE, by the
//! FIRST rule of the table-NAME form the value it carried breaks, in the order the form states
//! its rules — the length bounds, then the characters. A name below the length floor is therefore
//! reported by the floor whether or not the expression excludes its characters too, and a name
//! the floor admits by the expression; the envelope counts exactly as many violations as the
//! message states sentences, beside one for every other member the same request broke.
//!
//! The one value reported by BOTH rules is the name of NO characters
//! ([`the_name_of_no_characters_earns_the_floor_and_the_expression`]): it is the one value the
//! MEMBER's own declared bound turns down as well (`@length` min 1 on the shape that member
//! targets), so what the refusal restates there is the walk's own finding about the member —
//! the whole form the value should have taken.
//!
//! The handler's OWN resolution of a KEYED read's name states the FIRST rule of the form too
//! ([`the_keyed_read_states_the_first_rule_of_the_form_and_nothing_else`]): one value, one bound,
//! the length bounds before the characters.
//!
//! The form is the one a table name takes — at least 3 and at most 255 characters, all of them
//! admitted by `[a-zA-Z0-9_.-]` (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TableName")` gives `@length` 3..255 and
//! `@pattern ^[a-zA-Z0-9_.-]+$`; the member that carries a name admits a table's ARN as well,
//! so the bound it declares itself is the wider `@length` 1..1024 of
//! `com.amazonaws.dynamodb#TableArn`).
//!
//! The rows span what the rule generalises over: WHICH character the expression excludes and
//! where in the name it sits, how far below the floor the name is (one and two characters
//! short), a short name spelled only with admitted characters, the empty name, a name AT the
//! floor and one well past it, and the operation served — the refusal raised AHEAD of the
//! handler, where the name's clause is counted beside another member's, and the keyed read's
//! own resolution of the name, where the name is all that is wrong with the request.
//!
//! WHICH rules are stated is this suite's subject; the FORM each clause takes is not — an
//! operation either quotes the refused value beside the lowerCamel member path or names the
//! member by its wire spelling alone (`src/service.rs`, "Which form a constraint clause
//! takes", and `tests/all/table_name_form_clause_count_by_operation.rs` drives the counts per
//! operation), so the rows that span the operations read the REQUIREMENT each clause states
//! and how many violations the envelope counts.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, validation_envelope};
use crate::table_items::create_active_table;

/// The table the control row addresses, so a request naming it is answered about something
/// other than the table's existence.
const TABLE: &str = "FloorMasksCharacters";

/// The requirement phrase the form's floor states — 3 characters.
const BELOW_THE_FLOOR: &str = "Member must have length greater than or equal to 3";

/// The requirement phrase its expression states, unanchored as this service's refusals quote
/// one.
const OUTSIDE_THE_PATTERN: &str = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";

/// The clause one broken rule earns about the table-naming member, over the name the request
/// sent.
fn clause(name: &str, requirement: &str) -> String {
    format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
}

/// A value outside an enumerated member's set, carried BESIDE the name so the request is
/// refused by the validating walk rather than by the handler that resolves the name — the
/// layer that reports the name's clause counted beside another member's.
const OUTSIDE_THE_SET: &str = "BOGUS_RCC";

/// The clause that value earns, which every row of the aggregated table below carries.
fn capacity_clause() -> String {
    format!(
        "Value '{OUTSIDE_THE_SET}' at 'returnConsumedCapacity' failed to satisfy constraint: \
         Member must satisfy enum value set: [INDEXES, TOTAL, NONE]"
    )
}

/// One operation that carries a request-level table name and an enumerated capacity member:
/// its name, and how a request of it carrying one table name is built.
type Resolver = (&'static str, fn(&str) -> Value);

/// The operations that carry a request-level table name and an enumerated capacity member,
/// each with the rest of a request of its own so the only things wrong with it are the name
/// and that member.
fn operations() -> Vec<Resolver> {
    vec![
        ("GetItem", |name| {
            json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                   "ReturnConsumedCapacity": OUTSIDE_THE_SET})
        }),
        ("PutItem", |name| {
            json!({"TableName": name, "Item": {"pk": {"S": "one"}},
                   "ReturnConsumedCapacity": OUTSIDE_THE_SET})
        }),
        ("DeleteItem", |name| {
            json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                   "ReturnConsumedCapacity": OUTSIDE_THE_SET})
        }),
        ("UpdateItem", |name| {
            json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                   "UpdateExpression": "SET v = :v",
                   "ExpressionAttributeValues": {":v": {"S": "x"}},
                   "ReturnConsumedCapacity": OUTSIDE_THE_SET})
        }),
        ("Query", |name| {
            json!({"TableName": name, "KeyConditionExpression": "pk = :p",
                   "ExpressionAttributeValues": {":p": {"S": "one"}},
                   "ReturnConsumedCapacity": OUTSIDE_THE_SET})
        }),
        ("Scan", |name| {
            json!({"TableName": name, "ReturnConsumedCapacity": OUTSIDE_THE_SET})
        }),
    ]
}

/// Names BELOW the floor that carry characters: the case and the name. Which of them the
/// expression excludes too no longer parts the rows: a refusal raised ahead of the handler
/// reports the member by the first rule of the form either way.
fn names_below_the_floor() -> Vec<(&'static str, &'static str)> {
    vec![
        ("two characters, the excluded one last", "a;"),
        ("two characters, the excluded one first", "!x"),
        ("two characters, the excluded one a trailing space", "a "),
        ("one character, excluded", "!"),
        ("one character the expression admits", "."),
        ("two characters the expression admits", "ab"),
    ]
}

/// Names the floor ADMITS that the expression does not: the case and the name.
fn names_outside_the_expression() -> Vec<(&'static str, String)> {
    vec![
        ("three characters with a space in the middle", "q q".to_string()),
        ("a name of words", "bad name!".to_string()),
        (
            "a name at the form's ceiling with one excluded character",
            format!("{}!", "x".repeat(254)),
        ),
    ]
}

/// An emulator holding one ACTIVE table.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    router
}

/// How many violations the envelope counts, read off the count clause the message leads with.
fn counted(stated: &str) -> usize {
    stated
        .split_once(" validation error")
        .and_then(|(count, _)| count.parse::<usize>().ok())
        .unwrap_or_else(|| panic!("a constraint refusal leads with its count, got {stated:?}"))
}

/// How many sentences the message carries: the clauses the envelope joined.
fn sentences(stated: &str) -> usize {
    stated
        .split_once(": ")
        .map_or(0, |(_, clauses)| clauses.split("; ").count())
}

#[tokio::test]
async fn a_short_name_is_reported_by_the_floor_alone_ahead_of_the_handler() {
    let router = seeded().await;

    for (case, name) in names_below_the_floor() {
        for (operation, request) in operations() {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, request(name)).await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {stated:?}"
            );
            let floor = clause(name, BELOW_THE_FLOOR);
            assert!(
                stated.contains(BELOW_THE_FLOOR),
                "case {case:?}: expected the floor's requirement {BELOW_THE_FLOOR:?}, got \
                 {stated:?}"
            );
            // The FIRST rule of the form and no more: a name the expression excludes as well as
            // the floor is reported by the floor alone, the member being reported once.
            assert!(
                !stated.contains(OUTSIDE_THE_PATTERN),
                "case {case:?}: the member is reported by the first rule of the form alone, got \
                 {stated:?}"
            );
            // The name's clause and the enumerated member's, counted together — except on the
            // keyed UPDATE, which reads that member AFTER the name it addresses, so a request
            // addressing no table carries no clause about it (`src/service.rs`'s
            // `SELECTOR_READ_BEFORE_VALUE_SETS`).
            let counts_the_capacity_member = operation != "UpdateItem";
            assert_eq!(
                stated.contains(&capacity_clause()),
                counts_the_capacity_member,
                "case {case:?}: expected the other member's clause counted beside the name's: \
                 {counts_the_capacity_member}, got {stated:?}"
            );
            let expected_count = 1 + usize::from(counts_the_capacity_member);
            assert_eq!(
                counted(&stated),
                expected_count,
                "case {case:?}: expected {expected_count} violation(s), got {stated:?}"
            );
            assert_eq!(
                counted(&stated),
                sentences(&stated),
                "case {case:?}: the count clause must agree with the sentences, got {stated:?}"
            );
            // The operations that QUOTE the refused value in that clause state the whole
            // clause over the submitted name; the ones that name the member alone state the
            // requirement without it (`src/service.rs`, "Which form a constraint clause
            // takes"), which is the form the row above holds every operation to.
            assert!(
                stated.contains(&floor) || stated.contains("Value at 'TableName'"),
                "case {case:?}: expected the floor stated about the table-naming member, got \
                 {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_the_floor_admits_keeps_the_clause_its_characters_earn() {
    let router = seeded().await;

    for (case, name) in names_outside_the_expression() {
        for (operation, request) in operations() {
            let case = format!("{case} on {operation}");
            let (status, body) = call(&router, operation, request(&name)).await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {stated:?}"
            );
            let pattern = clause(&name, OUTSIDE_THE_PATTERN);
            assert!(
                stated.contains(OUTSIDE_THE_PATTERN),
                "case {case:?}: expected the expression's requirement, got {stated:?}"
            );
            assert!(
                stated.contains(&pattern) || stated.contains("Value at 'TableName'"),
                "case {case:?}: expected the expression stated about the table-naming member, \
                 got {stated:?}"
            );
            assert!(
                !stated.contains(BELOW_THE_FLOOR),
                "case {case:?}: a name the floor admits states nothing of its length, got \
                 {stated:?}"
            );
            assert_eq!(
                counted(&stated),
                sentences(&stated),
                "case {case:?}: the count clause must agree with the sentences, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_name_of_no_characters_earns_the_floor_and_the_expression() {
    let router = seeded().await;

    // The empty name: the expression admits one or more characters, so it is outside the
    // expression as well as below the floor, and a refusal raised ahead of the handler states
    // both rules. The request states no value for the member the input requires beside the
    // name, which is the refusal that reports the form over a value the member's own minimum
    // turns down (`tests/all/empty_table_name_names_no_table.rs` pins that whole message);
    // what is read back here is WHICH of the form's rules are stated and that the envelope
    // counts them.
    let (status, body) = call(
        &router,
        "GetItem",
        json!({"TableName": "", "ReturnConsumedCapacity": OUTSIDE_THE_SET}),
    )
    .await;
    let stated = message(&body);
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case \"the empty name\": expected 400 ValidationException, got {status} with {stated:?}"
    );
    assert!(
        stated.contains(&clause("", BELOW_THE_FLOOR)),
        "case \"the empty name\": expected the floor stated over the submitted name, got \
         {stated:?}"
    );
    assert!(
        stated.contains(&clause("", OUTSIDE_THE_PATTERN)),
        "case \"the empty name\": the expression admits one or more characters, so its clause \
         is stated beside the floor's, got {stated:?}"
    );
    assert!(
        stated.contains(&capacity_clause()),
        "case \"the empty name\": expected the other member's clause counted beside it, got \
         {stated:?}"
    );
    assert_eq!(
        counted(&stated),
        sentences(&stated),
        "case \"the empty name\": the count clause must agree with the sentences, got {stated:?}"
    );
}

#[tokio::test]
async fn the_keyed_read_states_the_first_rule_of_the_form_and_nothing_else() {
    let router = seeded().await;

    // The handler's OWN resolution of the name, where the name is all that is wrong with the
    // request: one clause, for the first rule of the form the name broke — the length bounds
    // before the characters.
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "below the floor, with the excluded character last",
            "a;".to_string(),
            vec![BELOW_THE_FLOOR.to_string()],
        ),
        (
            "below the floor, spelled only with admitted characters",
            "ab".to_string(),
            vec![BELOW_THE_FLOOR.to_string()],
        ),
        (
            "at the floor, with a character the expression excludes",
            "q q".to_string(),
            vec![OUTSIDE_THE_PATTERN.to_string()],
        ),
        (
            "past the ceiling the form declares",
            "x".repeat(256),
            vec!["Member must have length less than or equal to 255".to_string()],
        ),
    ];

    for (case, name, requirements) in rows {
        let clauses: Vec<String> = requirements
            .iter()
            .map(|requirement| clause(&name, requirement))
            .collect();
        let expected = validation_envelope(&clauses);
        let (status, body) = call(
            &router,
            "GetItem",
            json!({"TableName": name, "Key": {"pk": {"S": "one"}}}),
        )
        .await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} with {stated:?}"
        );
    }

    // The CONTROL: a name INSIDE the form breaks no rule of it, so the read is answered about
    // the table it names rather than about the member.
    let (_, body) = call(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "one"}}}),
    )
    .await;
    let stated = message(&body);
    assert!(
        !stated.contains("at 'tableName' failed to satisfy constraint"),
        "case \"a name inside the form\": expected no clause about the member, got {stated:?}"
    );
}
