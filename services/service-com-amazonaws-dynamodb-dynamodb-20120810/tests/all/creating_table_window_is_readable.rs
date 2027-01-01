// SPDX-License-Identifier: CC0-1.0

//! What a client MEETS while a table is still being created, and the sentence each call
//! gated on a settled table is refused with inside that window.
//!
//! The rules pinned here:
//!
//! > 1. the creating window is in force from the call that opens it — "DynamoDB immediately
//! >    returns a response with a TableStatus of CREATING" (the `CreateTable` doc) — and
//! >    every call that CHANGES the table is refused inside it, with the error ITS OWN model
//! >    declares and the whole sentence AWS words for that refusal; the same holds at the
//! >    other end of the lifecycle, where a second `DeleteTable` conflicts with the delete
//! >    already accepted ("the specified table is in the DELETING state until DynamoDB
//! >    completes the deletion" — the `DeleteTable` doc);
//! > 2. the operation a client POLLS to learn the transition has finished answers once it
//! >    has fallen due: the first `DescribeTable` after the sequence above reports the table
//! >    `ACTIVE`, and the first one after an accepted delete reports the
//! >    `ResourceNotFoundException` a completed delete is observed by, since `TableStatus`
//! >    has no terminal deleted value.
//!
//! What this adds to the suites beside it:
//! `tests/all/transient_table_status_is_reported_as_it_stands.rs` pins the status the call
//! that OPENS each transition reports, and
//! `tests/all/transient_table_status_gates_the_control_plane.rs` which error CODE each gated
//! call answers; what is asserted here is the MESSAGE each of them carries, and that the
//! reader a waiter polls converges on the terminal state in one answer.
//!
//! Rules are asserted over a SET of inputs: the shape of the table (on-demand with one
//! partition key, provisioned with a sort key and a global secondary index) crossed with
//! every gated call, and over both transient statuses. Nothing here reads a clock or sleeps
//! for a span: a sequence is asserted on only when every gated call of it was REFUSED, which
//! is what says the window still held when they were answered, and a host that settled the
//! table around them drives the row again instead. Every request goes over the wire through
//! the same `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok};

/// How many fresh tables a row is driven over before the suite calls the race against the
/// clock lost: the window is short, and a host loaded enough to settle it between the create
/// and the last call of the sequence is not a defect.
const ATTEMPTS: usize = 5;

/// One shape of table the rules are driven over.
struct Shape {
    case: &'static str,
    create: Value,
}

/// The shapes: the capacity modes and the secondary indexes a table can carry, since the
/// rule is about the table's own lifecycle and not about what the table holds.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            case: "an on-demand table with one partition key",
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        },
        Shape {
            case: "a provisioned table with a sort key and a global secondary index",
            create: json!({
                "KeySchema": [
                    {"AttributeName": "Part", "KeyType": "HASH"},
                    {"AttributeName": "Sort", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "Part", "AttributeType": "S"},
                    {"AttributeName": "Sort", "AttributeType": "N"},
                    {"AttributeName": "Colour", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 2, "WriteCapacityUnits": 2},
                "GlobalSecondaryIndexes": [{
                    "IndexName": "ByColour",
                    "KeySchema": [{"AttributeName": "Colour", "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "ALL"},
                    "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1},
                }],
            }),
        },
    ]
}

/// The body `operation` is sent with against the table `name`.
fn gated_body(operation: &str, name: &str) -> Value {
    match operation {
        "CreateBackup" => json!({"TableName": name, "BackupName": "TakenWhileCreating"}),
        "UpdateContinuousBackups" => json!({
            "TableName": name,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
        "UpdateTable" => json!({"TableName": name, "DeletionProtectionEnabled": true}),
        _ => json!({"TableName": name}),
    }
}

/// The calls gated on a table whose creation has FINISHED, with the error code and the whole
/// sentence each one is refused with while the table is still being created.
///
/// `CreateBackup` and `UpdateContinuousBackups` reach the table through the backup path,
/// which holds nothing under a name whose table is still being created, so both report the
/// `TableNotFoundException` they model. `UpdateTable` models `ResourceInUseException` — "You
/// tried to update a resource that was already being updated" — and answers the in-use
/// sentence this service states, naming the table the request addressed. `DeleteTable` is not
/// among them: it discards the table rather than changing it, so a creation still in flight is
/// no conflict for it and it is SERVED
/// (`tests/all/delete_table_admits_a_table_being_created.rs` holds that rule).
fn refusals_while_creating(name: &str) -> Vec<(&'static str, &'static str, String)> {
    vec![
        (
            "CreateBackup",
            "TableNotFoundException",
            format!("Table not found: {name}"),
        ),
        (
            "UpdateContinuousBackups",
            "TableNotFoundException",
            format!("Table not found: {name}"),
        ),
        (
            "UpdateTable",
            "ResourceInUseException",
            format!(
                "Attempt to change a resource which is still in use: Table is being created: \
                 {name}"
            ),
        ),
    ]
}

/// One answered gated call: the operation, the error code and the whole sentence its own
/// model declares for the creating window, and the status and body it actually answered.
type Answered = (&'static str, &'static str, String, u16, Value);

/// The answer `DescribeTable` gives for `name` — the poll a client's waiter sends, which
/// answers once the transition the clock owes the table has fallen due.
async fn polled(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "DescribeTable", json!({"TableName": name})).await
}

#[tokio::test]
async fn every_call_gated_on_a_settled_table_is_refused_inside_the_creating_window() {
    for shape in shapes() {
        let case = shape.case;
        let mut answered: Option<Vec<Answered>> = None;
        let mut table_name = String::new();
        for attempt in 1..=ATTEMPTS {
            let router = emulator();
            let name = format!("CreatingWindow{attempt}");
            let mut body = shape.create.clone();
            body["TableName"] = json!(&name);
            let created = ok(&router, "CreateTable", body).await["TableDescription"].clone();
            assert_eq!(
                created["TableStatus"],
                json!("CREATING"),
                "case {case}: the create must report the table CREATING, got {created}"
            );

            // The window the sequence below is answered in is the one the create opened: no
            // clock is read and no reader is polled for it, because polling the reader is
            // itself what waits the window out.
            let mut collected: Vec<Answered> = Vec::new();
            for (operation, code, sentence) in refusals_while_creating(&name) {
                let (status, body) =
                    call(&router, operation, gated_body(operation, &name)).await;
                collected.push((operation, code, sentence, status, body));
            }

            // The whole sequence was answered inside the window exactly when every one of
            // its calls was REFUSED: a settled table serves them, so a host that settled the
            // creation around them drives the row again instead of asserting on it.
            if collected.iter().any(|(_, _, _, status, _)| *status == 200) {
                continue;
            }
            // ...and the window ends: the clock settles the creation on its own, which the
            // first poll of a client's waiter is answered once it has.
            let (status, settled) = polled(&router, &name).await;
            assert_eq!(
                (status, settled["Table"]["TableStatus"].clone()),
                (200, json!("ACTIVE")),
                "case {case}: the first poll after the window must report the creation \
                 settled, got {status} with {settled}"
            );
            answered = Some(collected);
            table_name = name;
            break;
        }

        let answered = answered.unwrap_or_else(|| {
            panic!(
                "case {case}: the creating window never held for the whole sequence in \
                 {ATTEMPTS} fresh tables"
            )
        });
        for (operation, code, sentence, status, body) in answered {
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (400, code.to_string(), sentence.clone()),
                "case {case}: {operation} on the table {table_name} being created must be \
                 refused 400 {code} {sentence:?}, got {status} with {body}"
            );
        }
    }
}

#[tokio::test]
async fn an_accepted_delete_conflicts_with_a_second_one_and_then_frees_the_name() {
    // The other end of the lifecycle, over the same shapes: an accepted delete reports the
    // table `DELETING` and holds the table against a second delete — which is what makes that
    // in-use refusal reachable — and the removal is observed through the reader, which
    // answers the not-found a completed delete is seen as, since `TableStatus` has no
    // terminal deleted value.
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();
        let name = format!("DeletingWindow{position}");
        let mut body = shape.create.clone();
        body["TableName"] = json!(&name);
        ok(&router, "CreateTable", body).await;
        let (status, settled) = polled(&router, &name).await;
        assert_eq!(
            (status, settled["Table"]["TableStatus"].clone()),
            (200, json!("ACTIVE")),
            "case {case}: the first poll after the create must report the table settled, got \
             {status} with {settled}"
        );

        let accepted = ok(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case}: the accepted delete must report the table DELETING, got {accepted}"
        );
        let (status, refused) = call(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ResourceInUseException".to_string(),
                format!(
                    "Attempt to change a resource which is still in use: Table is being \
                     deleted: {name}"
                ),
            ),
            "case {case}: a second delete must conflict with the one already accepted, got \
             {status} with {refused}"
        );

        // ...and the removal completes on its own: the teardown waiter's poll is answered
        // with the not-found a completed delete is observed by.
        let (status, gone) = polled(&router, &name).await;
        assert_eq!(
            (status, error_code(&gone), message(&gone)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found"),
            ),
            "case {case}: the completed delete must be observed as the not-found, got \
             {status} with {gone}"
        );
    }
}
