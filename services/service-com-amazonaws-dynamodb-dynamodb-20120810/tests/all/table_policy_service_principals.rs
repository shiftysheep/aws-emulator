// SPDX-License-Identifier: CC0-1.0

//! WHICH service a table's resource-based policy may be granted to, decided before the document
//! is stored.
//!
//! RULE pinned here: **a resource-based policy of this service names an Amazon Web Services
//! account, an IAM user or role, a session of one, or an AWS SERVICE this resource is granted
//! to through such a policy — Amazon Redshift's `redshift.amazonaws.com`, the source
//! authorization an integration that reads a table requires — and a statement whose `Principal`
//! names ANY OTHER service is refused HTTP 400 `ValidationException` worded `One or more
//! parameter values were invalid: Invalid policy document: Policy contains invalid service
//! principal` before anything is written, so the revision the resource carries and the document
//! it reports are left exactly as they were. A document naming a service this resource is
//! granted to is admitted and read back as it was attached, as is every other principal type the
//! IAM grammar writes under its own key, and both calls that attach a document —
//! `PutResourcePolicy` and `CreateTable$ResourcePolicy` — are held to the same rule.**
//!
//! The rows differ along what the rule generalises over: WHICH service the statement names, the
//! form the type's value takes (one string, a list mixing a granted service with another), the
//! case the type key is written in, the effect the statement states, whether the statement is
//! conditioned, which statement of a document carries the principal, and which of the two attach
//! paths the document arrives through.
//!
//! The harness is the one the sibling resource-policy suites own
//! (`tests/all/resource_policy_principal_admission.rs`), so a table is made, a document
//! attached and a revision awaited exactly one way.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, REGION};
use crate::resource_policy_principal_admission::{
    create_table, read_when_revised, reported_document,
};

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// The action every document here names: a table read, and none of the policy-management
/// actions, so no document takes this caller's own ability to change the policy away.
const ACTION: &str = "dynamodb:GetItem";

/// The service a table's resource-based policy is granted to: the source authorization an
/// Amazon Redshift integration over a DynamoDB table requires, which names this principal over
/// the table's export and describe actions.
const GRANTED_SERVICE: &str = "redshift.amazonaws.com";

/// AWS's sentence for a document naming a service this resource is not granted to: FIXED text
/// in its entirety — it reports that the document carries a service principal the service's
/// policies do not take and names nothing of the request, so every refused row expects this one
/// text.
const INVALID_SERVICE_PRINCIPAL: &str = "One or more parameter values were invalid: Invalid \
                                         policy document: Policy contains invalid service \
                                         principal";

/// The account this emulator serves, whose root is the principal every admitted identity row
/// names.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID)
}

/// A one-statement document of `effect` with `principal` written under `element`.
fn document(resource_arn: &str, effect: &str, element: &str, principal: Value) -> Value {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": effect,
            element: principal,
            "Action": ACTION,
            "Resource": resource_arn,
        }],
    })
}

/// One row: the document it offers, and whether the service refuses it.
struct Row {
    case: &'static str,
    document: fn(&str) -> Value,
    /// Whether the document names a service this resource's policies do not grant to.
    refused: bool,
}

/// Every row, written against the ARN of the table it is attached to.
fn rows() -> Vec<Row> {
    vec![
    // REFUSED: a service this resource is not granted to, however it is written.
    Row {
        case: "a service this resource is not granted to, alone",
        document: |arn| document(arn, "Allow", "Principal", json!({"Service": "lambda.amazonaws.com"})),
        refused: true,
    },
    Row {
        case: "such a service beside an account root",
        document: |arn| {
            document(
                arn,
                "Allow",
                "Principal",
                json!({"AWS": account_root(), "Service": "lambda.amazonaws.com"}),
            )
        },
        refused: true,
    },
    Row {
        case: "a list of two services this resource is not granted to",
        document: |arn| {
            document(
                arn,
                "Allow",
                "Principal",
                json!({"Service": ["lambda.amazonaws.com", "events.amazonaws.com"]}),
            )
        },
        refused: true,
    },
    Row {
        case: "a list mixing the granted service with one that is not",
        document: |arn| {
            document(
                arn,
                "Allow",
                "Principal",
                json!({"Service": [GRANTED_SERVICE, "lambda.amazonaws.com"]}),
            )
        },
        refused: true,
    },
    Row {
        case: "this resource's own service, which is granted nothing by a policy",
        document: |arn| document(arn, "Allow", "Principal", json!({"Service": "dynamodb.amazonaws.com"})),
        refused: true,
    },
    Row {
        case: "such a service under a type key in another case",
        document: |arn| document(arn, "Allow", "Principal", json!({"service": "lambda.amazonaws.com"})),
        refused: true,
    },
    Row {
        case: "such a service a Deny names",
        document: |arn| document(arn, "Deny", "Principal", json!({"Service": "lambda.amazonaws.com"})),
        refused: true,
    },
    Row {
        case: "such a service in the second statement of a document",
        document: |arn| {
            json!({
                "Version": POLICY_VERSION,
                "Statement": [
                    {"Effect": "Allow", "Principal": {"AWS": account_root()},
                     "Action": ACTION, "Resource": arn},
                    {"Effect": "Allow", "Principal": {"Service": "lambda.amazonaws.com"},
                     "Action": "dynamodb:DescribeTable", "Resource": arn},
                ],
            })
        },
        refused: true,
    },
    // ADMITTED: the service this resource IS granted to, however it is written.
    Row {
        case: "the granted service alone",
        document: |arn| document(arn, "Allow", "Principal", json!({"Service": GRANTED_SERVICE})),
        refused: false,
    },
    Row {
        case: "the granted service under a type key in another case",
        document: |arn| document(arn, "Allow", "Principal", json!({"service": GRANTED_SERVICE})),
        refused: false,
    },
    Row {
        case: "the granted service beside an account root",
        document: |arn| {
            document(
                arn,
                "Allow",
                "Principal",
                json!({"AWS": account_root(), "Service": GRANTED_SERVICE}),
            )
        },
        refused: false,
    },
    Row {
        case: "the granted service a Deny names",
        document: |arn| document(arn, "Deny", "Principal", json!({"Service": GRANTED_SERVICE})),
        refused: false,
    },
    Row {
        case: "the source authorization an integration over this table requires",
        document: |arn| {
            let account = engine::EMULATOR_ACCOUNT_ID;
            let condition = json!({
                "StringEquals": {"aws:SourceAccount": account},
                "ArnEquals": {
                    "aws:SourceArn": format!("arn:aws:redshift:{REGION}:{account}:integration:*"),
                },
            });
            json!({
                "Version": POLICY_VERSION,
                "Statement": [
                    {
                        "Sid": "ReadsAndExportsTable",
                        "Effect": "Allow",
                        "Principal": {"Service": GRANTED_SERVICE},
                        "Action": ["dynamodb:ExportTableToPointInTime", "dynamodb:DescribeTable"],
                        "Resource": arn,
                        "Condition": condition.clone(),
                    },
                    {
                        "Sid": "FollowsExports",
                        "Effect": "Allow",
                        "Principal": {"Service": GRANTED_SERVICE},
                        "Action": "dynamodb:DescribeExport",
                        "Resource": format!("{arn}/export/*"),
                        "Condition": condition,
                    },
                ],
            })
        },
        refused: false,
    },
    // ADMITTED: the principal types a table's policy takes beside a service, and the two other
    // types the grammar writes under their own key, which name no IAM identity and match no
    // caller.
    Row {
        case: "the account's own root",
        document: |arn| document(arn, "Allow", "Principal", json!({"AWS": account_root()})),
        refused: false,
    },
    Row {
        case: "an identity of another account",
        document: |arn| {
            document(
                arn,
                "Allow",
                "Principal",
                json!({"AWS": "arn:aws:iam::210987654321:role/elsewhere"}),
            )
        },
        refused: false,
    },
    Row {
        case: "a federated principal",
        document: |arn| document(arn, "Allow", "Principal", json!({"Federated": "accounts.google.com"})),
        refused: false,
    },
    Row {
        case: "a canonical user",
        document: |arn| {
            document(
                arn,
                "Allow",
                "Principal",
                json!({"CanonicalUser": "79a59df900b949e55d96a1e698fbacedfd6e09d98eacf8f8d5218e7cd47ef2be"}),
            )
        },
        refused: false,
    },
    Row {
        case: "a Deny of everyone",
        document: |arn| document(arn, "Deny", "Principal", json!({"AWS": "*"})),
        refused: false,
    },
    ]
}

/// RULE: see the module docs — `PutResourcePolicy` refuses a document naming a service this
/// resource is not granted to with AWS's fixed sentence for that defect, and admits the service
/// it is granted to beside every other principal type.
#[tokio::test]
async fn put_resource_policy_decides_a_service_principal_by_the_service_it_names() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let table = format!("svc-principal-{index}");
        let table_arn = create_table(&router, case, &table).await;
        let offered = (row.document)(&table_arn);
        let (status, body) = call(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": &table_arn, "Policy": offered.to_string()}),
        )
        .await;
        if !row.refused {
            assert_eq!(
                status, 200,
                "case {case:?}: the document names a principal a table's policy takes, so the \
                 attach must be admitted, got {status} with {body}"
            );
            let revision = body["RevisionId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no RevisionId in {body}"))
                .to_string();
            let read = read_when_revised(&router, case, &table_arn, &revision).await;
            assert_eq!(
                reported_document(case, &read),
                offered,
                "case {case:?}: the admitted document must read back as it was attached, got \
                 {read}"
            );
            continue;
        }
        assert_refused(case, status, &body);
        // Nothing was stored: the resource carries no policy at all, which is what the reader
        // words for a resource without one.
        let (status, read) = call(
            &router,
            "GetResourcePolicy",
            json!({"ResourceArn": &table_arn}),
        )
        .await;
        assert_eq!(
            (status, error_code(&read).as_str()),
            (400, "PolicyNotFoundException"),
            "case {case:?}: a refused attach must store nothing, got {status} with {read}"
        );
    }
}

/// RULE: see the module docs — the refused write leaves the revision the resource already
/// carried in force, so a client that read a revision before it still reads that revision and
/// that document afterwards.
#[tokio::test]
async fn a_refused_service_principal_leaves_the_current_revision_in_place() {
    let router = emulator();
    let case = "a revision guarded against a refused attach";
    let table_arn = create_table(&router, case, "svc-principal-revision").await;

    let held = document(&table_arn, "Allow", "Principal", json!({"AWS": account_root()}));
    let (status, attached) = call(
        &router,
        "PutResourcePolicy",
        json!({"ResourceArn": &table_arn, "Policy": held.to_string()}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the baseline document must be attached, got {status} with {attached}"
    );
    let revision = attached["RevisionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RevisionId in {attached}"))
        .to_string();
    let before = read_when_revised(&router, case, &table_arn, &revision).await;

    // The same statement PLUS one naming a service this resource is not granted to, which is the
    // shape a caller reaches for when it wants to let some other service read the table.
    let mut offered = held.clone();
    offered["Statement"].as_array_mut().expect("a statement list").push(json!({
        "Effect": "Allow",
        "Principal": {"Service": "lambda.amazonaws.com"},
        "Action": "dynamodb:DescribeTable",
        "Resource": &table_arn,
        "Condition": {"StringEquals": {"aws:SourceAccount": engine::EMULATOR_ACCOUNT_ID}},
    }));
    let (status, body) = call(
        &router,
        "PutResourcePolicy",
        json!({"ResourceArn": &table_arn, "Policy": offered.to_string()}),
    )
    .await;
    assert_refused(case, status, &body);

    let (status, after) = call(
        &router,
        "GetResourcePolicy",
        json!({"ResourceArn": &table_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the resource keeps the policy it carried, got {status} with {after}"
    );
    assert_eq!(
        after, before,
        "case {case:?}: a refused attach must move neither the document nor its revision, got \
         {after} after {before}"
    );
}

/// RULE: see the module docs — `CreateTable$ResourcePolicy` is the other call that attaches a
/// document, so it decides the same documents the same way, and a refused create leaves no table
/// behind.
#[tokio::test]
async fn create_table_decides_the_same_service_principals() {
    let router = emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let table = format!("svc-principal-created-{index}");
        // The document is written about the ARN the table WOULD carry, which is the ARN this
        // service mints every table of this account in.
        let table_arn = format!(
            "arn:aws:dynamodb:{REGION}:{}:table/{table}",
            engine::EMULATOR_ACCOUNT_ID
        );
        let offered = (row.document)(&table_arn);
        let (status, body) = call(
            &router,
            "CreateTable",
            json!({
                "TableName": &table,
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "BillingMode": "PAY_PER_REQUEST",
                "ResourcePolicy": offered.to_string(),
            }),
        )
        .await;
        if !row.refused {
            assert_eq!(
                status, 200,
                "case {case:?}: the create carries a document naming a principal a table's \
                 policy takes, got {status} with {body}"
            );
            continue;
        }
        assert_refused(case, status, &body);
        let (status, described) =
            call(&router, "DescribeTable", json!({"TableName": &table})).await;
        assert_eq!(
            (status, error_code(&described).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: a refused create must leave no table, got {status} with {described}"
        );
    }
}

/// Every refusal of a service principal: the status, the error class and AWS's own sentence.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} with {body}"
    );
    assert_eq!(
        message(body),
        INVALID_SERVICE_PRINCIPAL,
        "case {case:?}: expected AWS's invalid-service-principal sentence, got {:?}",
        message(body)
    );
}
