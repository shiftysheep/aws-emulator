// SPDX-License-Identifier: CC0-1.0

//! What a resource-based policy write that has NOT come into force yet does to the next
//! change of the resource carrying it.
//!
//! RULE under test: applying a resource-based policy is asynchronous — "`PutResourcePolicy`
//! is an asynchronous operation", "the policy application is eventually consistent" (the
//! `PutResourcePolicy` doc) — and until it has come into force the resource is PENDING that
//! update: every further policy write against the resource, and the deletion of the table
//! that owns it, is refused 400 `ResourceInUseException` — "you tried to update a resource
//! that was already being updated. When appropriate, wait for the ongoing update to complete
//! and attempt the request again" (the `ResourceInUseException` doc, which
//! `PutResourcePolicy`, `DeleteResourcePolicy` and `DeleteTable` all model). The refused call
//! changes nothing, and the identical call is served once the update has come into force.
//!
//! The rows span what the rule generalises over: WHICH change follows the pending write
//! (remove the policy, re-attach the same document, attach a different one, delete the table),
//! WHICH of the two resources a policy attaches to carries the write ("the resource, which
//! can be a table or stream" — the `PutResourcePolicy` doc), and WHETHER the following call
//! states an `ExpectedRevisionId` at all, including one the stored revision satisfies and one
//! nothing minted: the request's OWN expectation is decided ahead of the resource's
//! availability — "if you specified an ExpectedRevisionId, it's possible that a policy is
//! present for the resource but its revision ID didn't match the expected value" (the
//! `PolicyNotFoundException` doc) is an answer the caller has to reread on, which no waiting
//! makes true — so an unmet expectation is refused on the stored revision whether or not the
//! update is pending, and only a call the stored revision satisfies meets the hold. The
//! control is the one attach that is NOT asynchronous — "when you attach a
//! resource-based policy while creating a table, the policy application is strongly
//! consistent" (`CreateTable$ResourcePolicy`) — which leaves no pending update and so holds
//! nothing.
//!
//! Driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`) through
//! the same `MultiServiceRouter` the emulator's front doors use, and every assertion reads the
//! outcome back through the service's own readers. Nothing sleeps for a span: the waits poll
//! for the CONDITION under a generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, POLL_INTERVAL};

/// How long a poll for a pending policy update to come into force may take before the suite
/// calls it a defect: generously more than the span itself, so a loaded or slow host is not
/// one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The error code every refusal in this suite is answered with, as the model names it.
const IN_USE: &str = "ResourceInUseException";

/// The sentence a further POLICY WRITE against a resource pending its previous policy update
/// is refused with, written out here rather than read off the crate under test: the WORDING is
/// what these rows hold the service to. The only variable part is the table the request's
/// `ResourceArn` addressed.
fn policy_write_held(table: &str) -> String {
    format!(
        "Attempt to change a resource which is still in use: Table is pending previous \
         resource-based policy update: {table}"
    )
}

/// The sentence a `DeleteTable` of a table pending a resource-based policy update is refused
/// with, with the table the request named the only variable part.
fn delete_table_held(table: &str) -> String {
    format!(
        "Attempt to change a resource which is still in use: Table: {table} has a pending \
         resource-based policy update."
    )
}

/// The item every row's table holds, so a `DeleteTable` the hold refused can be told apart
/// from one that destroyed something.
fn kept_item() -> Value {
    json!({"id": {"S": "kept"}, "n": {"N": "7"}})
}

/// One policy document granting `action` to this emulator's account on `resource`.
fn document(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "grant",
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id())},
            "Action": [action],
            "Resource": [resource],
        }],
    })
    .to_string()
}

/// Create one table with a stream, hold one item in it, and report its ARN and its stream's.
async fn policy_table(router: &MultiServiceRouter, name: &str) -> (String, String) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
            "StreamSpecification": {"StreamEnabled": true, "StreamViewType": "NEW_IMAGE"},
        }),
    )
    .await;
    let described = describe_when_active(router, name, name).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": name, "Item": kept_item()}),
    )
    .await;
    (
        described["TableArn"].as_str().unwrap_or_default().to_string(),
        described["LatestStreamArn"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// The ARN of the resource a row writes its policy against — the table, or that table's
/// stream — asserting the table reports the stream ARN a policy attaches to.
fn policy_resource(case: &str, on_stream: bool, table_arn: String, stream_arn: String) -> String {
    if on_stream {
        assert!(
            !stream_arn.is_empty(),
            "case {case:?}: the table reports the stream ARN a policy attaches to"
        );
        stream_arn
    } else {
        table_arn
    }
}

/// The actions the one statement of a read document states, in either spelling the IAM
/// grammar admits for a single-valued element: the store holds such an element in its
/// canonical form, so one action reads back as the value itself rather than as a list of one.
fn stated_actions(case: &str, read: &Value) -> Vec<String> {
    let text = read["Policy"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the read reports a policy document, got {read}"));
    let document: Value = serde_json::from_str(text).unwrap_or_else(|error| {
        panic!("case {case:?}: the reported document must be JSON, got {error} for {text}")
    });
    match &document["Statement"][0]["Action"] {
        Value::String(one) => vec![one.clone()],
        Value::Array(values) => values
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_string())
            .collect(),
        other => panic!("case {case:?}: a statement states the actions it grants, got {other}"),
    }
}

/// The `RevisionId` a policy write reported, held to the form the member takes.
fn revision_id(case: &str, body: &Value) -> String {
    let reported = body["RevisionId"].as_str().unwrap_or_default().to_string();
    assert!(
        !reported.is_empty()
            && reported.len() <= 255
            && reported.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: a revision id is 1..255 decimal digits, got {reported:?}"
    );
    reported
}

/// Hold one answer to the refusal the pending update owes: the status, the modelled code and
/// the sentence, all three.
fn assert_held(case: &str, what: &str, status: u16, body: &Value, expected_message: &str) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, IN_USE),
        "case {case:?}: expected {what} to be refused 400 {IN_USE} while the policy update is \
         pending, got {status} with {body}"
    );
    assert_eq!(
        message(body),
        expected_message,
        "case {case:?}: expected the message {expected_message:?}, got {:?}",
        message(body)
    );
}

/// Send `operation` with `body` until the pending update has come into force and it is
/// SERVED, and report what it answered then.
///
/// A call the hold refuses changes nothing, so repeating it is the poll: every answer before
/// the one that is served has to be that same refusal, which is what tells "the hold lapsed"
/// from "the call failed for another reason". Polled for the CONDITION, never slept out, so a
/// slow host only makes the loop go round again.
async fn served_once_the_hold_lapses(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
    held_message: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, answered) = call(router, operation, body.clone()).await;
        if status == 200 {
            return answered;
        }
        assert_held(case, operation, status, &answered, held_message);
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {operation} to be served once the policy update has come \
             into force, last {status} with {answered}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait for the write that left `revision` to come into force, which is the instant an
/// eventually consistent read starts reporting it.
async fn applied(router: &MultiServiceRouter, case: &str, arn: &str, revision: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (_, read) = call(router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        if read["RevisionId"].as_str() == Some(revision) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the write to come into force as revision {revision}, last \
             {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait for the resource `arn` to report no policy at all, which is what a served removal
/// leaves behind once its own application has fallen due.
async fn policy_gone(router: &MultiServiceRouter, case: &str, arn: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        if (status, error_code(&body).as_str()) == (400, "PolicyNotFoundException") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the removal to leave the resource without a policy, last \
             {status} with {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait for the table `name` to be gone, which is what a served `DeleteTable` leaves behind.
async fn table_gone(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call(router, "DescribeTable", json!({"TableName": name})).await;
        if (status, error_code(&body).as_str()) == (400, "ResourceNotFoundException") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the accepted delete to destroy the table, last {status} with \
             {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Which change one row makes while the resource's newest policy write is still pending.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Remove the policy the resource carries.
    Remove,
    /// Attach the document it already carries.
    Reattach,
    /// Attach a different document.
    Replace,
    /// Delete the table the written resource belongs to.
    DeleteTable,
}

impl Change {
    /// The operation this change is made with.
    fn operation(self) -> &'static str {
        match self {
            Self::Remove => "DeleteResourcePolicy",
            Self::Reattach | Self::Replace => "PutResourcePolicy",
            Self::DeleteTable => "DeleteTable",
        }
    }

    /// The request body it is made with, against the resource `arn` of table `table`.
    fn body(self, table: &str, arn: &str, attached: &str, other: &str) -> Value {
        match self {
            Self::Remove => json!({"ResourceArn": arn}),
            Self::Reattach => json!({"ResourceArn": arn, "Policy": attached}),
            Self::Replace => json!({"ResourceArn": arn, "Policy": other}),
            Self::DeleteTable => json!({"TableName": table}),
        }
    }

    /// The sentence the hold refuses it with: a policy write is told the resource is pending
    /// its previous policy update, a table deletion that the table has one pending.
    fn held_message(self, table: &str) -> String {
        match self {
            Self::DeleteTable => delete_table_held(table),
            _ => policy_write_held(table),
        }
    }
}

/// One row of the first table: the resource whose policy write is pending, and the change
/// made while it is.
struct Row {
    case: &'static str,
    /// The table the row works on, one per row so the rows cannot interfere.
    table: &'static str,
    /// Whether the pending write was made against the table's stream rather than the table.
    on_stream: bool,
    /// The change made while that write is pending.
    change: Change,
}

#[tokio::test]
async fn a_pending_policy_update_holds_the_next_change() {
    let router = emulator();

    let rows: [Row; 6] = [
        Row {
            case: "the policy removed while the attach is pending",
            table: "PolicyHoldRemove",
            on_stream: false,
            change: Change::Remove,
        },
        Row {
            case: "the same document re-attached while the attach is pending",
            table: "PolicyHoldReattach",
            on_stream: false,
            change: Change::Reattach,
        },
        Row {
            case: "a different document attached while the attach is pending",
            table: "PolicyHoldReplace",
            on_stream: false,
            change: Change::Replace,
        },
        Row {
            case: "the table deleted while its own policy attach is pending",
            table: "PolicyHoldDeleteTable",
            on_stream: false,
            change: Change::DeleteTable,
        },
        Row {
            case: "the stream's own policy replaced while its attach is pending",
            table: "PolicyHoldStream",
            on_stream: true,
            change: Change::Replace,
        },
        Row {
            case: "the table deleted while its stream's policy attach is pending",
            table: "PolicyHoldStreamDeleteTable",
            on_stream: true,
            change: Change::DeleteTable,
        },
    ];

    for row in rows {
        let case = row.case;
        let (table_arn, stream_arn) = policy_table(&router, row.table).await;
        let arn = policy_resource(case, row.on_stream, table_arn, stream_arn);
        let attached_action = if row.on_stream {
            "dynamodb:GetRecords"
        } else {
            "dynamodb:GetItem"
        };
        let other_action = if row.on_stream {
            "dynamodb:DescribeStream"
        } else {
            "dynamodb:Query"
        };
        let attached = document(attached_action, &arn);
        let other = document(other_action, &arn);

        // The write whose application is still outstanding: accepted, and reporting the
        // revision it left on the resource.
        let written = ok(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": &arn, "Policy": &attached}),
        )
        .await;
        let revision = revision_id(case, &written);

        // While it is pending, the change is REFUSED — the resource is in use.
        let held_message = row.change.held_message(row.table);
        let (status, refused) = call(
            &router,
            row.change.operation(),
            row.change.body(row.table, &arn, &attached, &other),
        )
        .await;
        assert_held(
            case,
            row.change.operation(),
            status,
            &refused,
            &held_message,
        );

        // ...and it changed nothing: the table is still there, still serving the item it
        // holds, which is what a `DeleteTable` the hold refused would have destroyed.
        let described = ok(&router, "DescribeTable", json!({"TableName": row.table})).await;
        assert_eq!(
            described["Table"]["TableStatus"],
            json!("ACTIVE"),
            "case {case:?}: a refused change leaves the table ACTIVE, got {described}"
        );
        let read_item = ok(
            &router,
            "GetItem",
            json!({"TableName": row.table, "Key": {"id": {"S": "kept"}}}),
        )
        .await;
        assert_eq!(
            read_item["Item"],
            kept_item(),
            "case {case:?}: a refused change destroys no item, got {read_item}"
        );

        // The identical call is SERVED once that write has come into force, and what it
        // asked for really happens, read back through this service's own readers.
        let served = served_once_the_hold_lapses(
            &router,
            case,
            row.change.operation(),
            row.change.body(row.table, &arn, &attached, &other),
            &held_message,
        )
        .await;
        match row.change {
            Change::Remove => {
                assert_eq!(
                    revision_id(case, &served),
                    revision,
                    "case {case:?}: a removal reports the revision it removed, got {served}"
                );
                policy_gone(&router, case, &arn).await;
            }
            Change::Reattach => {
                assert_eq!(
                    revision_id(case, &served),
                    revision,
                    "case {case:?}: re-attaching the stored document reports the revision the \
                     resource already carries, got {served}"
                );
                applied(&router, case, &arn, &revision).await;
            }
            Change::Replace => {
                let replaced = revision_id(case, &served);
                assert_ne!(
                    replaced, revision,
                    "case {case:?}: a different document is a new revision, got {served}"
                );
                applied(&router, case, &arn, &replaced).await;
                let read = ok(&router, "GetResourcePolicy", json!({"ResourceArn": &arn})).await;
                assert_eq!(
                    stated_actions(case, &read),
                    vec![other_action.to_string()],
                    "case {case:?}: the document the served attach left is the one in force, got \
                     {read}"
                );
            }
            Change::DeleteTable => {
                assert_eq!(
                    served["TableDescription"]["TableStatus"],
                    json!("DELETING"),
                    "case {case:?}: the served delete reports the table going, got {served}"
                );
                table_gone(&router, case, row.table).await;
            }
        }
    }
}

/// What a conditional call states as its `ExpectedRevisionId`.
#[derive(Clone, Copy)]
enum Expectation {
    /// The revision the pending write left, which the stored policy satisfies.
    Stored,
    /// A revision id of the right form that no write on this resource ever minted.
    Unminted,
}

/// One row of the conditional table: the call made against the resource carrying the pending
/// write, and the expectation that call states.
struct Conditioned {
    case: &'static str,
    table: &'static str,
    on_stream: bool,
    /// The conditional call: a further attach, or the removal of the policy.
    operation: &'static str,
    expectation: Expectation,
}

#[tokio::test]
async fn the_requests_own_expectation_is_decided_ahead_of_the_hold() {
    let router = emulator();

    let rows: [Conditioned; 3] = [
        Conditioned {
            case: "an attach naming the revision the pending write left",
            table: "PolicyRevisionAttach",
            on_stream: false,
            operation: "PutResourcePolicy",
            expectation: Expectation::Stored,
        },
        Conditioned {
            case: "an attach naming a revision nothing minted",
            table: "PolicyRevisionUnminted",
            on_stream: false,
            operation: "PutResourcePolicy",
            expectation: Expectation::Unminted,
        },
        Conditioned {
            case: "a removal naming a revision nothing minted, on the stream's own policy",
            table: "PolicyRevisionStream",
            on_stream: true,
            operation: "DeleteResourcePolicy",
            expectation: Expectation::Unminted,
        },
    ];

    for row in rows {
        let case = row.case;
        let (table_arn, stream_arn) = policy_table(&router, row.table).await;
        let arn = policy_resource(case, row.on_stream, table_arn, stream_arn);
        let attached = document(
            if row.on_stream {
                "dynamodb:GetRecords"
            } else {
                "dynamodb:GetItem"
            },
            &arn,
        );
        let written = ok(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": &arn, "Policy": &attached}),
        )
        .await;
        let revision = revision_id(case, &written);

        // An unminted revision id of the modelled form: the stored one with a digit
        // appended, so it is never the revision the resource actually carries.
        let expected_revision = match row.expectation {
            Expectation::Stored => revision.clone(),
            Expectation::Unminted => format!("{revision}0"),
        };
        let mut request = json!({
            "ResourceArn": &arn,
            "ExpectedRevisionId": &expected_revision,
        });
        if row.operation == "PutResourcePolicy" {
            request["Policy"] = json!(&attached);
        }

        // While the write is pending, the call's own EXPECTATION is what decides: an
        // expectation the stored revision does not meet is refused on that revision, because
        // no waiting could make the caller's view true, while one the stored revision meets
        // reaches the hold and is told the resource is in use.
        let held_message = policy_write_held(row.table);
        let (status, refused) = call(&router, row.operation, request.clone()).await;
        match row.expectation {
            Expectation::Stored => assert_held(case, row.operation, status, &refused, &held_message),
            Expectation::Unminted => {
                assert_eq!(
                    (status, error_code(&refused).as_str()),
                    (400, "PolicyNotFoundException"),
                    "case {case:?}: expected the unmet expectation to be refused on the stored \
                     revision while the update is pending, got {status} with {refused}"
                );
                let stated = message(&refused);
                assert!(
                    stated.contains(&expected_revision) && stated.contains(&revision),
                    "case {case:?}: the refusal names the revision asked for and the one \
                     attached, got {stated:?}"
                );
            }
        }

        // Once it has come into force the same call is decided on the stored revision alone:
        // the satisfied expectation is served, and the unminted one keeps the modelled
        // not-found refusal naming both revisions.
        applied(&router, case, &arn, &revision).await;
        let (settled_status, settled) = call(&router, row.operation, request).await;
        match row.expectation {
            Expectation::Stored => {
                assert_eq!(
                    settled_status, 200,
                    "case {case:?}: expected the satisfied expectation to be served once the \
                     update has come into force, got {settled_status} with {settled}"
                );
                assert_eq!(
                    revision_id(case, &settled),
                    revision,
                    "case {case:?}: re-attaching the stored document keeps its revision, got \
                     {settled}"
                );
            }
            Expectation::Unminted => {
                assert_eq!(
                    (settled_status, error_code(&settled).as_str()),
                    (400, "PolicyNotFoundException"),
                    "case {case:?}: expected the unmet expectation to be refused on the stored \
                     revision, got {settled_status} with {settled}"
                );
                let stated = message(&settled);
                assert!(
                    stated.contains(&expected_revision) && stated.contains(&revision),
                    "case {case:?}: the refusal names the revision asked for and the one \
                     attached, got {stated:?}"
                );
            }
        }

        // Nothing of either refused call was applied: the revision the accepted write left is
        // still the one the resource carries.
        let read = ok(&router, "GetResourcePolicy", json!({"ResourceArn": &arn})).await;
        assert_eq!(
            revision_id(case, &read),
            revision,
            "case {case:?}: a refused call changes no revision, got {read}"
        );
    }
}

#[tokio::test]
async fn a_policy_a_create_table_arrives_with_leaves_no_hold() {
    let router = emulator();
    let case = "a policy attached by the create itself";
    // The ARN shape of this endpoint, read off a table of its own: the document below has to
    // name the table its own create is about, which has answered no ARN yet.
    let (reference, _) = policy_table(&router, "PolicyCreateReference").await;
    let table = "PolicyCreatedWith";
    let arn = reference.replace("PolicyCreateReference", table);

    // "When you attach a resource-based policy while creating a table, the policy application
    // is strongly consistent" (`CreateTable$ResourcePolicy`): the create leaves no pending
    // update, so the next policy write is served straight away rather than held.
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": table,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "id", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "id", "AttributeType": "S"}],
            "ResourcePolicy": document("dynamodb:GetItem", &arn),
        }),
    )
    .await;
    describe_when_active(&router, case, table).await;

    let (status, served) = call(
        &router,
        "DeleteResourcePolicy",
        json!({"ResourceArn": &arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the removal to be served, got {status} with {served}"
    );
    assert!(
        !revision_id(case, &served).is_empty(),
        "case {case:?}: the removal reports the revision it removed, got {served}"
    );
    policy_gone(&router, case, &arn).await;
}
