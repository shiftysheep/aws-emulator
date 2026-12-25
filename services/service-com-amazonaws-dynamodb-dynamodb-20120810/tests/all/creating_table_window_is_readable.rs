// SPDX-License-Identifier: CC0-1.0

//! What a client READS while a table is still being created, and the sentence each call
//! gated on a settled table is refused with inside that window.
//!
//! The rule pinned here:
//!
//! > a table's status is the one the clock holds when the request arrives, so `DescribeTable`
//! > reports a table `CREATING` for as long as the clock owes it its `CREATING` -> `ACTIVE`
//! > transition ("DynamoDB immediately returns a response with a TableStatus of CREATING.
//! > After the table is created, DynamoDB sets the TableStatus to ACTIVE. You can use the
//! > DescribeTable action to check the table status" — the `CreateTable` doc) and reports a
//! > table `DELETING` until its removal falls due ("the specified table is in the DELETING
//! > state until DynamoDB completes the deletion" — the `DeleteTable` doc). That window is
//! > the contract: every call gated on a settled table is refused inside it, with the error
//! > ITS OWN model declares and the whole sentence AWS words for that refusal.
//!
//! What this adds to the suites beside it:
//! `tests/all/transient_table_status_is_reported_as_it_stands.rs` pins the status the call
//! that OPENS each transition reports, and
//! `tests/all/transient_table_status_gates_the_control_plane.rs` which error CODE each gated
//! call answers; what is asserted here is that the window is READABLE through the operation a
//! client polls — without which none of those refusals is reachable at all — together with
//! the MESSAGE each of them carries.
//!
//! Rules are asserted over a SET of inputs: the shape of the table (on-demand with one
//! partition key, provisioned with a sort key and a global secondary index) crossed with
//! every gated call, and over both transient statuses. Nothing here reads a clock or sleeps
//! for a span: a sequence is asserted on only when the READER still reports the window it
//! was made in, and the terminal state is reached by a bounded poll. Every request goes over
//! the wire through the same `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok,
                      table_when_gone};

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
/// `TableNotFoundException` they model. `UpdateTable` and `DeleteTable` both model
/// `ResourceInUseException` — "You tried to delete a table currently in the CREATING state"
/// — and answer the in-use sentence this service states, naming the table the request
/// addressed.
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
        (
            "DeleteTable",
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

/// The `TableStatus` `DescribeTable` reports for `name`, which must resolve: "You can use
/// the DescribeTable action to check the table status", so a table an accepted create
/// registered is never missing.
async fn reported_status(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = call(router, "DescribeTable", json!({"TableName": name})).await;
    assert_eq!(
        status, 200,
        "case {case}: DescribeTable must resolve the table the create accepted, got {status} \
         with {body}"
    );
    body["Table"]["TableStatus"]
        .as_str()
        .unwrap_or("<no TableStatus>")
        .to_string()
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

            // The window is READABLE: this is the call a client polls, and it reports the
            // status the clock holds rather than one it waited out.
            let opened = reported_status(&router, case, &name).await;
            if opened != "CREATING" {
                continue;
            }

            let mut collected: Vec<Answered> = Vec::new();
            for (operation, code, sentence) in refusals_while_creating(&name) {
                let (status, body) =
                    call(&router, operation, gated_body(operation, &name)).await;
                collected.push((operation, code, sentence, status, body));
            }

            // The whole sequence above was answered inside the window exactly when the
            // reader STILL reports it: no clock is read to decide that, so a host that
            // settled the table around the calls drives the row again instead.
            if reported_status(&router, case, &name).await != "CREATING" {
                continue;
            }
            // ...and the window ends: the clock settles the creation on its own, which the
            // bounded poll a client's waiter runs observes.
            let settled = describe_when_active(&router, case, &name).await;
            assert_eq!(
                settled["TableStatus"],
                json!("ACTIVE"),
                "case {case}: the clock must settle the creation, got {settled}"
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
async fn the_reader_reports_a_table_deleting_until_its_removal_falls_due() {
    // The other end of the lifecycle, over the same shapes: an accepted delete leaves the
    // table reported `DELETING` — which is what makes the second delete's own in-use
    // refusal reachable — and the removal is observed by polling until the table is gone,
    // since `TableStatus` has no terminal deleted value.
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();
        let name = format!("DeletingWindow{position}");
        let mut body = shape.create.clone();
        body["TableName"] = json!(&name);
        ok(&router, "CreateTable", body).await;
        describe_when_active(&router, case, &name).await;

        let accepted = ok(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case}: the accepted delete must report the table DELETING, got {accepted}"
        );
        let reported = reported_status(&router, case, &name).await;
        let (status, refused) = call(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            (
                reported.as_str(),
                status,
                error_code(&refused),
                message(&refused)
            ),
            (
                "DELETING",
                400,
                "ResourceInUseException".to_string(),
                format!(
                    "Attempt to change a resource which is still in use: Table is being \
                     deleted: {name}"
                ),
            ),
            "case {case}: the reader must report the table DELETING and a second delete must \
             conflict, got {reported} and {status} with {refused}"
        );

        // ...and the removal completes on its own: the teardown waiter's poll ends on the
        // not-found a completed delete is observed by.
        let gone = table_when_gone(&router, case, &name).await;
        assert_eq!(
            (error_code(&gone), message(&gone)),
            (
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found"),
            ),
            "case {case}: the completed delete must be observed as the not-found, got {gone}"
        );
    }
}
