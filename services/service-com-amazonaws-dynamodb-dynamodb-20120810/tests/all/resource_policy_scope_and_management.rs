// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a table's resource-based policy decides, and which CALLS it decides.
//!
//! RULE 1 — a statement's `Resource` names the ARNs it covers, and a secondary index is a
//! resource of its own in this service's IAM namespace (its ARN is the table's followed by
//! `/index/<index-name>`, the form `GlobalSecondaryIndexDescription$IndexArn` carries). So a
//! `Deny` written over the table's ARN alone leaves a read THROUGH one of its indexes to the
//! statements that DO name that index, and one written over an index covers no read of the
//! table itself: the ARN a call is decided against is the one it addressed, with no implicit
//! prefix match between the two.
//!
//! RULE 2 — that document decides the calls that MANAGE it as well as the calls that read the
//! table: `dynamodb:PutResourcePolicy`, `dynamodb:GetResourcePolicy` and
//! `dynamodb:DeleteResourcePolicy` are actions a statement names like any other. That is what
//! `ConfirmRemoveSelfResourceAccess` exists for — "set this parameter to true to confirm that
//! you want to remove your permissions to change the policy of this resource in the future"
//! — so a caller that attached such a document with the confirmation is held to it: its next
//! call of the denied action is refused, the attached document and its revision id are
//! unchanged, and only the management actions the document leaves alone still answer.
//!
//! The rows span what each rule generalises over: which ARN of the table a statement names
//! (the table, one index, both, the index wildcard) and which call it is read for (a read of
//! the base table, a read through the index), and which policy-management action a document
//! denies the caller.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, ACCOUNT, ACTIVE_DEADLINE,
    POLICY_VERSION, POLL_INTERVAL, REGION,
};

/// The index every table here carries.
const INDEX: &str = "bySize";

/// The principal every document below names: the identity this emulator's caller speaks for.
fn caller_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:user/emulator")
}

/// The ARN of one table of this account in the Region the suite drives.
fn table_arn(table: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}"))
}

/// The ARN of one secondary index of that table.
fn index_arn(table: &str, index: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}/index/{index}"))
}

/// A document denying `actions` to this caller over `resources`.
fn deny(actions: Value, resources: Value) -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Deny",
            "Principal": {"AWS": caller_arn()},
            "Action": actions,
            "Resource": resources,
        }],
    })
    .to_string()
}

/// Create one on-demand table keyed `pk`, carrying `INDEX` over `size`, and seed two items.
async fn seeded_table(router: &MultiServiceRouter, table: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": table,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "size", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [{"AttributeName": "size", "KeyType": "HASH"}],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, "the seeded table", table).await;
    for key in ["box-1", "box-2"] {
        ok(
            router,
            "PutItem",
            json!({"TableName": table,
                   "Item": {"pk": {"S": key}, "size": {"S": "large"}}}),
        )
        .await;
    }
}

/// A `Query` of the base table's one partition, or of the index when `index` names one.
fn query_of(table: &str, index: Option<&str>) -> Value {
    let mut request = match index {
        Some(_) => json!({
            "TableName": table,
            "KeyConditionExpression": "size = :s",
            "ExpressionAttributeValues": {":s": {"S": "large"}},
        }),
        None => json!({
            "TableName": table,
            "KeyConditionExpression": "pk = :p",
            "ExpressionAttributeValues": {":p": {"S": "box-1"}},
        }),
    };
    if let Some(index) = index {
        request["IndexName"] = json!(index);
    }
    request
}

/// Attach `policy` to `table` and LOOK AGAIN until the call `refused_when_applied` names is
/// turned down, which is the application of the document coming into force ("the policy
/// application is eventually consistent", the `PutResourcePolicy` doc). Nothing here waits for
/// a fixed time: the condition is the refusal, and the deadline is generous.
async fn applied(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    policy: &str,
    refused_when_applied: (&str, Value),
) {
    ok(
        router,
        "PutResourcePolicy",
        json!({"ResourceArn": table_arn(table), "Policy": policy,
               "ConfirmRemoveSelfResourceAccess": true}),
    )
    .await;
    let (operation, request) = refused_when_applied;
    let deadline = std::time::Instant::now() + ACTIVE_DEADLINE;
    loop {
        let (status, body) = call(router, operation, request.clone()).await;
        if status == 400 && error_code(&body) == "AccessDeniedException" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the attached policy must come into force, {operation} still \
             answering {status} with {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the ARN-scoping table: the ARNs the statement names, built from the row's own
/// table, and which of the two reads the document then refuses.
struct ScopeRow {
    case: &'static str,
    resources: fn(&str) -> Value,
    table_denied: bool,
    index_denied: bool,
}

#[tokio::test]
async fn a_statement_decides_the_exact_arn_it_names_and_no_other_resource_of_the_table() {
    let router = emulator();

    // Rows differ along what the rule generalises over: which of the table's ARNs the
    // statement names.
    let rows: [ScopeRow; 4] = [
        ScopeRow {
            case: "a Deny naming the table's own ARN",
            resources: |table| json!(table_arn(table)),
            table_denied: true,
            index_denied: false,
        },
        ScopeRow {
            case: "a Deny naming one index's ARN",
            resources: |table| json!(index_arn(table, INDEX)),
            table_denied: false,
            index_denied: true,
        },
        ScopeRow {
            case: "a Deny naming both ARNs",
            resources: |table| json!([table_arn(table), index_arn(table, INDEX)]),
            table_denied: true,
            index_denied: true,
        },
        ScopeRow {
            case: "a Deny naming every index of the table",
            resources: |table| json!(format!("{}/index/*", table_arn(table))),
            table_denied: false,
            index_denied: true,
        },
    ];

    for (
        row,
        ScopeRow {
            case,
            resources,
            table_denied,
            index_denied,
        },
    ) in rows.into_iter().enumerate()
    {
        let table = format!("ScopedQuery{row}");
        seeded_table(&router, &table).await;
        let policy = deny(json!("dynamodb:Query"), resources(&table));
        // The condition polled for is the refusal of whichever read the row denies, which is
        // the document coming into force.
        let denied_read = if table_denied {
            query_of(&table, None)
        } else {
            query_of(&table, Some(INDEX))
        };
        applied(&router, case, &table, &policy, ("Query", denied_read)).await;

        for (reader, index, denied, items) in [
            ("the base table", None, table_denied, 1),
            ("the index", Some(INDEX), index_denied, 2),
        ] {
            let (status, answered) = call(&router, "Query", query_of(&table, index)).await;
            if denied {
                let addressed = match index {
                    Some(index) => index_arn(&table, index),
                    None => table_arn(&table),
                };
                assert_eq!(
                    (status, error_code(&answered), message(&answered)),
                    (
                        400,
                        "AccessDeniedException".to_string(),
                        format!(
                            "User: {} is not authorized to perform: dynamodb:Query on resource: \
                             {addressed} with an explicit deny in a resource-based policy",
                            caller_arn()
                        )
                    ),
                    "case {case:?}, reading {reader}: expected the refusal naming {addressed}, \
                     got {status} with {answered}"
                );
            } else {
                assert_eq!(
                    (status, answered["Count"].clone()),
                    (200, json!(items)),
                    "case {case:?}, reading {reader}: an ARN the Deny does not name is still \
                     served, got {status} with {answered}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_confirmed_self_lockout_refuses_the_callers_next_call_of_the_denied_action() {
    // Rows differ along which policy-management action the document denies the caller; each
    // document denies `dynamodb:GetItem` beside it, which is the read-only condition the
    // attach's application is polled for. `still_served` are the management calls the document
    // leaves alone.
    let rows: [(&str, &str, [&str; 2]); 3] = [
        (
            "a confirmed deny of the policy write",
            "dynamodb:PutResourcePolicy",
            ["GetResourcePolicy", "DeleteResourcePolicy"],
        ),
        (
            "a confirmed deny of the policy read",
            "dynamodb:GetResourcePolicy",
            ["PutResourcePolicy", "DeleteResourcePolicy"],
        ),
        (
            "a confirmed deny of the policy removal",
            "dynamodb:DeleteResourcePolicy",
            ["GetResourcePolicy", "PutResourcePolicy"],
        ),
    ];

    for (row, (case, denied_action, still_served)) in rows.into_iter().enumerate() {
        // ONE EMULATOR PER ROW: a document that denies a policy-management action is one the
        // service holds the caller to, so the table it is attached to takes no further call of
        // that kind.
        let router = emulator();
        let table = format!("LockedOut{row}");
        seeded_table(&router, &table).await;
        let policy = deny(
            json!([denied_action, "dynamodb:GetItem"]),
            json!(table_arn(&table)),
        );
        applied(
            &router,
            case,
            &table,
            &policy,
            (
                "GetItem",
                json!({"TableName": table, "Key": {"pk": {"S": "box-1"}}}),
            ),
        )
        .await;

        // The denied management call is refused, in AWS's own words, and changes nothing.
        let denied_request = management_request(denied_action, &table);
        let (status, refused) = call(&router, operation_of(denied_action), denied_request).await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "AccessDeniedException".to_string(),
                format!(
                    "User: {} is not authorized to perform: {denied_action} on resource: {} with \
                     an explicit deny in a resource-based policy",
                    caller_arn(),
                    table_arn(&table)
                )
            ),
            "case {case:?}: the caller is held to the document it confirmed, got {status} with \
             {refused}"
        );

        // ...while the management calls it does NOT name still answer, which is how the caller
        // gets out of the lockout where the document leaves a way out.
        for operation in still_served {
            if operation == "PutResourcePolicy" && denied_action == "dynamodb:GetResourcePolicy" {
                // Attaching here would replace the document under test before the row's own
                // removal below, so this row asserts the read and the removal only.
                continue;
            }
            let (status, answered) = call(
                &router,
                operation,
                management_request(action_of(operation), &table),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} is no action the document denies, got {status} with \
                 {answered}"
            );
        }
    }
}

/// The IAM action one policy-management operation performs.
fn action_of(operation: &str) -> &'static str {
    match operation {
        "GetResourcePolicy" => "dynamodb:GetResourcePolicy",
        "DeleteResourcePolicy" => "dynamodb:DeleteResourcePolicy",
        _ => "dynamodb:PutResourcePolicy",
    }
}

/// The request that performs `action` against `table`.
fn management_request(action: &str, table: &str) -> Value {
    let arn = table_arn(table);
    match action {
        "dynamodb:GetResourcePolicy" | "dynamodb:DeleteResourcePolicy" => {
            json!({"ResourceArn": arn})
        }
        // A replacement document, which denies nothing: what is under test is whether the call
        // is admitted at all.
        _ => json!({
            "ResourceArn": arn,
            "Policy": deny(json!("dynamodb:Scan"), json!(arn)),
            "ConfirmRemoveSelfResourceAccess": true,
        }),
    }
}

/// The operation that performs `action`.
fn operation_of(action: &str) -> &'static str {
    match action {
        "dynamodb:GetResourcePolicy" => "GetResourcePolicy",
        "dynamodb:DeleteResourcePolicy" => "DeleteResourcePolicy",
        _ => "PutResourcePolicy",
    }
}
