// SPDX-License-Identifier: CC0-1.0

//! Whether a table's DELETION is admitted while the clock still owes that table its
//! `CREATING` -> `ACTIVE` transition.
//!
//! The rule pinned here:
//!
//! > a `DeleteTable` is admitted for every table that stands under the name: the delete
//! > DISCARDS the table rather than changing it, so the span this emulator holds a freshly
//! > created table `CREATING` in — its stand-in for provisioning the recorded service
//! > finishes inside the create call's own round trip — governs what the table REPORTS and
//! > not whether its removal is admitted. The call answers 200 with a `TableDescription`
//! > whose `TableStatus` is `DELETING`, and the name is released once the removal falls due,
//! > from when `DescribeTable` answers `ResourceNotFoundException`. The refusals a delete
//! > does carry are the ones about the delete itself rather than about the creation: an
//! > unknown name is `ResourceNotFoundException`, a deletion already accepted is
//! > `ResourceInUseException`, and a table whose deletion protection is on is refused
//! > whatever its status.
//!
//! Why it matters: a teardown is unconditional for clients. A test fixture, a
//! CloudFormation/CDK destroy or any resource manager that deletes the tables it created
//! issues the delete straight after the create, and a refusal there leaves the name
//! occupied for good.
//!
//! What this adds to the suites beside it:
//! `tests/all/transient_table_status_gates_the_control_plane.rs` pins which control-plane
//! calls the transient statuses DO gate, and
//! `tests/all/creating_table_window_is_readable.rs` the sentence each of those refusals
//! carries; what is asserted here is that the delete is NOT one of them, and that everything
//! downstream of an accepted delete — the released name, the reusable name, the retained
//! refusals — follows.
//!
//! Rules are asserted over a SET of inputs: the shape of the table the delete is issued
//! against (on-demand with one partition key, the on-demand pair held warm, provisioned with
//! a sort key and a global secondary index, and a local secondary index), each driven
//! through the whole create-delete-recreate cycle. Nothing here sleeps for a span or asserts
//! on elapsed time: a row is asserted on only while the reader still reports the window it
//! was made in, and every terminal state is reached by the harness's bounded poll. Every
//! request goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state::STATUS_TRANSITION;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok,
                      table_when_gone};

/// How many fresh tables a row is driven over before the suite calls the race against the
/// clock lost: the creating window is short, and a host loaded enough to settle it between
/// the create and the delete is not a defect — it only means that row proved the settled
/// case instead of the one it is about.
const ATTEMPTS: usize = 5;

/// One shape of table the rule is driven over.
struct Shape {
    case: &'static str,
    create: Value,
}

/// The shapes: the capacity modes, the warm-throughput pair an on-demand table is held to,
/// and the secondary indexes a table can carry, since the rule is about the table's own
/// lifecycle and not about what the table holds.
///
/// The warm pair named below is the on-demand initial throughput a request may not go under
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#WarmThroughput")` carries the
/// two members; the floor itself is the Developer Guide's on-demand initial throughput),
/// which is the smallest pair such a table can be created with.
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
            case: "an on-demand table holding the initial on-demand pair warm",
            create: json!({
                "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
                "WarmThroughput": {
                    "ReadUnitsPerSecond": 12000,
                    "WriteUnitsPerSecond": 4000,
                },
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
        Shape {
            case: "a provisioned table with a local secondary index",
            create: json!({
                "KeySchema": [
                    {"AttributeName": "Part", "KeyType": "HASH"},
                    {"AttributeName": "Sort", "KeyType": "RANGE"},
                ],
                "AttributeDefinitions": [
                    {"AttributeName": "Part", "AttributeType": "S"},
                    {"AttributeName": "Sort", "AttributeType": "N"},
                    {"AttributeName": "Shade", "AttributeType": "S"},
                ],
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": {"ReadCapacityUnits": 2, "WriteCapacityUnits": 2},
                "LocalSecondaryIndexes": [{
                    "IndexName": "ByShade",
                    "KeySchema": [
                        {"AttributeName": "Part", "KeyType": "HASH"},
                        {"AttributeName": "Shade", "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                }],
            }),
        },
    ]
}

/// The body a `CreateTable` of `shape` named `table` is sent with.
fn create_body(shape: &Shape, table: &str) -> Value {
    let mut body = shape.create.clone();
    body["TableName"] = json!(table);
    body
}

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
async fn a_table_still_being_created_is_deleted_rather_than_refused() {
    for shape in shapes() {
        let case = shape.case;
        let mut accepted: Option<(String, Value)> = None;
        for attempt in 1..=ATTEMPTS {
            let router = emulator();
            let name = format!("DeletedWhileCreating{attempt}");
            let created = ok(&router, "CreateTable", create_body(&shape, &name)).await
                ["TableDescription"]
                .clone();
            let span_opened = std::time::Instant::now();
            assert_eq!(
                created["TableStatus"],
                json!("CREATING"),
                "case {case}: the create must report the table CREATING, got {created}"
            );
            // The window the delete below is issued in, read through the call a client
            // polls rather than off a clock.
            if reported_status(&router, case, &name).await != "CREATING" {
                continue;
            }

            let (status, answered) =
                call(&router, "DeleteTable", json!({"TableName": &name})).await;
            // The row is asserted on only where the clock had not settled the creation by
            // the time the delete was answered: a settled table's delete is served too, so
            // such a row would prove the other case.
            if span_opened.elapsed() >= STATUS_TRANSITION {
                continue;
            }
            assert_eq!(
                (status, answered["TableDescription"]["TableStatus"].clone()),
                (200, json!("DELETING")),
                "case {case}: the delete of the table {name} still being created must be \
                 accepted with TableStatus DELETING, got {status} with {answered}"
            );
            accepted = Some((name, answered));
            break;
        }

        let (name, answered) = accepted.unwrap_or_else(|| {
            panic!(
                "case {case}: the creating window never held for the delete in {ATTEMPTS} \
                 fresh tables"
            )
        });
        assert_eq!(
            answered["TableDescription"]["TableName"],
            json!(&name),
            "case {case}: the accepted delete describes the table it was issued against, got \
             {answered}"
        );
    }
}

#[tokio::test]
async fn the_name_a_delete_inside_the_creating_window_took_is_released_and_reusable() {
    // What follows an accepted delete, whichever window it landed in: the removal falls due
    // on its own, the reader then answers the not-found AWS words for a name nothing stands
    // under, and the name is free for a table with a different schema.
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();
        let name = format!("ReleasedName{position}");
        ok(&router, "CreateTable", create_body(&shape, &name)).await;
        let accepted = ok(&router, "DeleteTable", json!({"TableName": &name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case}: the delete must be accepted, got {accepted}"
        );

        let gone = table_when_gone(&router, case, &name).await;
        assert_eq!(
            (error_code(&gone), message(&gone)),
            (
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found"),
            ),
            "case {case}: the released name must answer the not-found, got {gone}"
        );

        // ...and the name is simply free: a table with a schema of its own takes it, and it
        // holds none of the gone table's items.
        let recreated = ok(
            &router,
            "CreateTable",
            json!({
                "TableName": &name,
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "Fresh", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "Fresh", "AttributeType": "S"}],
            }),
        )
        .await;
        assert_eq!(
            recreated["TableDescription"]["KeySchema"],
            json!([{"AttributeName": "Fresh", "KeyType": "HASH"}]),
            "case {case}: the freed name takes the new schema, got {recreated}"
        );
        let settled = describe_when_active(&router, case, &name).await;
        assert_eq!(
            (settled["ItemCount"].clone(), settled["TableStatus"].clone()),
            (json!(0), json!("ACTIVE")),
            "case {case}: the recreated table is empty, got {settled}"
        );
    }
}

#[tokio::test]
async fn the_refusals_a_delete_does_carry_are_unchanged_by_the_window() {
    // The negative controls: what admitting the delete of a table being created does NOT
    // admit. Each row is driven while a table of that shape is still being created, so the
    // window is never what decided the answer.
    for (position, shape) in shapes().into_iter().enumerate() {
        let case = shape.case;
        let router = emulator();

        // A name nothing stands under is the not-found the model declares, whether or not
        // some other table is being created beside it.
        let beside = format!("Beside{position}");
        ok(&router, "CreateTable", create_body(&shape, &beside)).await;
        let unknown = format!("NeverCreated{position}");
        let (status, missing) =
            call(&router, "DeleteTable", json!({"TableName": &unknown})).await;
        assert_eq!(
            (status, error_code(&missing), message(&missing)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {unknown} not found"),
            ),
            "case {case}: a delete of an unknown name must be refused, got {status} with \
             {missing}"
        );

        // Deletion protection stands in the way whatever the table's status is: the flag is
        // set at creation, so the refusal below is answered for a table being created too.
        let protected = format!("Protected{position}");
        let mut body = create_body(&shape, &protected);
        body["DeletionProtectionEnabled"] = json!(true);
        ok(&router, "CreateTable", body).await;
        let (status, refused) =
            call(&router, "DeleteTable", json!({"TableName": &protected})).await;
        assert_eq!(
            (status, message(&refused)),
            (
                400,
                "Resource cannot be deleted as it is currently protected against deletion. \
                 Disable deletion protection first."
                    .to_string(),
            ),
            "case {case}: a protected table must be refused, got {status} with {refused}"
        );

        // A delete already accepted is not accepted again: the second one conflicts with the
        // first, which is the in-use class a client serialises on.
        let twice = format!("DeletedTwice{position}");
        ok(&router, "CreateTable", create_body(&shape, &twice)).await;
        ok(&router, "DeleteTable", json!({"TableName": &twice})).await;
        let (status, again) = call(&router, "DeleteTable", json!({"TableName": &twice})).await;
        assert_eq!(
            (status, error_code(&again), message(&again)),
            (
                400,
                "ResourceInUseException".to_string(),
                format!(
                    "Attempt to change a resource which is still in use: Table is being \
                     deleted: {twice}"
                ),
            ),
            "case {case}: a second delete must conflict, got {status} with {again}"
        );
    }
}
