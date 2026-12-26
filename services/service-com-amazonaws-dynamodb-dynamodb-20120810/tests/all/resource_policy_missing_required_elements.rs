// SPDX-License-Identifier: CC0-1.0

//! A resource-based policy document that leaves OUT an element the IAM JSON policy language
//! requires of it.
//!
//! RULE pinned here: **a resource-policy write refuses a document that omits an element the
//! policy language requires with `400 ValidationException` and the policy validator's sentence
//! for an omitted element — "One or more parameter values were invalid: Invalid policy
//! document: Missing required field " and the element as the LANGUAGE spells it — and stores
//! nothing. The elements are the document's own `Statement`, and a statement's `Effect`, the
//! `Principal` a resource-based statement states who it is about in, and the `Action` it
//! states what it covers in; a statement leaving out more than one is told about the first of
//! them the language enumerates. Nothing of the request beyond that element's name is in the
//! sentence, and a document that states every required element — in either spelling the
//! language admits for the principal and the action — is attached.**
//!
//! The rows span what the rule generalises over: WHICH element the document omits, where in
//! the document the omission sits (the only statement, the second of two, a statement written
//! as one object rather than a list), which `Effect` the statement states when the omission is
//! elsewhere, how many required elements one statement omits, and WHICH write carries the
//! document — `PutResourcePolicy` and `CreateTable$ResourcePolicy`, the two calls that attach
//! one. The controls are the same documents with the omitted element written back in.
//!
//! Driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`) through
//! the same `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, ok, POLICY_VERSION, REGION};

/// The sentence a document omitting a required element is refused with, over the element the
/// language spells it as — the clause from
/// `::service_common::iam_policy::AttachedPolicyDefect::MissingElement`, behind this service's
/// own parameter-validation preamble.
fn missing_field(element: &str) -> String {
    format!(
        "One or more parameter values were invalid: Invalid policy document: Missing required \
         field {element}"
    )
}

/// An identity of another account, named wherever a statement needs a principal that is
/// neither public nor this caller.
const ELSEWHERE: &str = "arn:aws:iam::210987654321:role/elsewhere";

/// An action this service's policies can decide, named wherever a statement needs one.
const ACTION: &str = "dynamodb:GetItem";

/// One row: a document that omits `element`, and the same document with that element written
/// back in, so the refusal is about the omission and not about the document around it.
struct Row {
    case: &'static str,
    /// The element the refusal must name.
    element: &'static str,
    /// The document as submitted, omitting that element.
    omitted: Value,
    /// The same document with the element present, which the write serves.
    complete: Value,
}

/// A statement carrying every required element, over `effect`.
fn complete_statement(effect: &str) -> Value {
    json!({
        "Effect": effect,
        "Principal": {"AWS": ELSEWHERE},
        "Action": ACTION,
        "Resource": "*",
    })
}

/// The same statement with `element` taken out.
fn without(element: &str, effect: &str) -> Value {
    let mut statement = complete_statement(effect);
    statement
        .as_object_mut()
        .expect("the statement is a JSON object")
        .remove(element);
    statement
}

/// A document whose `Statement` is `statement`, over the policy-language version every row
/// states.
fn document(statement: Value) -> Value {
    json!({"Version": POLICY_VERSION, "Statement": statement})
}

/// The rows: one per omission the rule covers, each beside its control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a statement with no Effect, the recorded shape of the defect",
            element: "Effect",
            omitted: document(json!([without("Effect", "Allow")])),
            complete: document(json!([complete_statement("Allow")])),
        },
        Row {
            case: "a Deny statement with no Effect element to state it",
            element: "Effect",
            omitted: document(json!([without("Effect", "Deny")])),
            complete: document(json!([complete_statement("Deny")])),
        },
        Row {
            case: "a statement with no Principal",
            element: "Principal",
            omitted: document(json!([without("Principal", "Deny")])),
            complete: document(json!([complete_statement("Deny")])),
        },
        Row {
            case: "a statement with no Action",
            element: "Action",
            omitted: document(json!([without("Action", "Deny")])),
            complete: document(json!([complete_statement("Deny")])),
        },
        Row {
            case: "a statement written as one object rather than a list, with no Effect",
            element: "Effect",
            omitted: document(without("Effect", "Deny")),
            complete: document(complete_statement("Deny")),
        },
        Row {
            case: "the SECOND statement of a document whose first is complete",
            element: "Action",
            omitted: document(json!([
                complete_statement("Deny"),
                without("Action", "Deny"),
            ])),
            complete: document(json!([
                complete_statement("Deny"),
                complete_statement("Deny"),
            ])),
        },
        Row {
            // Two elements omitted, and the refusal names the first one the language
            // enumerates — Effect comes before Principal in a statement's members.
            case: "a statement with neither Effect nor Principal",
            element: "Effect",
            omitted: document(json!([{"Action": ACTION, "Resource": "*"}])),
            complete: document(json!([complete_statement("Deny")])),
        },
        Row {
            // The action clause is satisfied by either spelling the language admits, so the
            // control names the complement and the omission is of both.
            case: "a statement naming neither Action nor NotAction",
            element: "Action",
            omitted: document(json!([{
                "Effect": "Deny",
                "Principal": {"AWS": ELSEWHERE},
                "Resource": "*",
            }])),
            complete: document(json!([{
                "Effect": "Deny",
                "Principal": {"AWS": ELSEWHERE},
                "NotAction": ACTION,
                "Resource": "*",
            }])),
        },
        Row {
            case: "a document carrying no Statement element at all",
            element: "Statement",
            omitted: json!({"Version": POLICY_VERSION}),
            complete: document(json!([complete_statement("Deny")])),
        },
        Row {
            case: "a document of nothing but an Id, which carries no Statement either",
            element: "Statement",
            omitted: json!({"Id": "no-statements"}),
            complete: json!({
                "Id": "no-statements",
                "Statement": [complete_statement("Deny")],
            }),
        },
    ]
}

/// A table name made from the row index, so each row drives a resource of its own.
fn table_name(prefix: &str, row: usize) -> String {
    format!("{prefix}{row}")
}

/// The ARN of `table` in this account and Region, as the policy operations address it.
fn table_arn(table: &str) -> String {
    format!(
        "arn:aws:dynamodb:{REGION}:{}:table/{table}",
        engine::emulator_account_id()
    )
}

/// Create one table with no policy, so an attach row has a resource to attach to.
async fn plain_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
}

/// A `CreateTable` body naming `name`, carrying `policy` as its `ResourcePolicy`.
fn create_with_policy(name: &str, policy: &Value) -> Value {
    json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "ResourcePolicy": policy.to_string(),
    })
}

#[tokio::test]
async fn an_attach_of_a_document_omitting_a_required_element_names_that_element() {
    let router = emulator();
    for (row, Row { case, element, omitted, .. }) in rows().into_iter().enumerate() {
        let name = table_name("policy-missing-attach-", row);
        plain_table(&router, &name).await;
        let arn = table_arn(&name);
        let (status, refused) = call(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": arn, "Policy": omitted.to_string()}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException".to_string(),
                missing_field(element)
            ),
            "case {case:?}: expected the missing-element refusal naming {element}, got {status} \
             with {refused}"
        );

        // The refused attach stored nothing, so the table still carries no policy.
        let (status, read) = call(&router, "GetResourcePolicy", json!({"ResourceArn": arn})).await;
        assert_eq!(
            (status, error_code(&read)),
            (400, "PolicyNotFoundException".to_string()),
            "case {case:?}: expected the resource to carry no policy, got {status} with {read}"
        );
    }
}

#[tokio::test]
async fn a_create_carrying_a_document_omitting_a_required_element_stores_no_table() {
    let router = emulator();
    for (row, Row { case, element, omitted, .. }) in rows().into_iter().enumerate() {
        let name = table_name("policy-missing-create-", row);
        let (status, refused) = call(
            &router,
            "CreateTable",
            create_with_policy(&name, &omitted),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException".to_string(),
                missing_field(element)
            ),
            "case {case:?}: expected the missing-element refusal naming {element}, got {status} \
             with {refused}"
        );

        // The refusal stored nothing, so the table the create would have made is not there.
        let (status, described) = call(&router, "DescribeTable", json!({"TableName": name})).await;
        assert_eq!(
            (status, error_code(&described), message(&described)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found")
            ),
            "case {case:?}: expected no table to have been created, got {status} with {described}"
        );
    }
}

#[tokio::test]
async fn the_same_documents_stating_every_required_element_are_served() {
    // The CONTROL: every row again with the omitted element written back in, so the refusals
    // above are about that element and not about the documents around it.
    let router = emulator();
    for (row, Row { case, complete, .. }) in rows().into_iter().enumerate() {
        let name = table_name("policy-complete-attach-", row);
        plain_table(&router, &name).await;
        let answered = ok(
            &router,
            "PutResourcePolicy",
            json!({"ResourceArn": table_arn(&name), "Policy": complete.to_string()}),
        )
        .await;
        assert!(
            answered["RevisionId"]
                .as_str()
                .is_some_and(|id| !id.is_empty()),
            "case {case:?}: the attach of a complete document reports its revision, got \
             {answered}"
        );

        let created = table_name("policy-complete-create-", row);
        let answered = ok(
            &router,
            "CreateTable",
            create_with_policy(&created, &complete),
        )
        .await;
        assert_eq!(
            answered["TableDescription"]["TableName"],
            json!(created),
            "case {case:?}: the create carrying a complete document is served, got {answered}"
        );
    }
}

#[tokio::test]
async fn an_attached_complete_document_reads_back_through_the_create_that_carried_it() {
    // A `CreateTable` attach is applied at once — "when you attach a resource-based policy
    // while creating a table, the policy application is strongly consistent"
    // (`CreateTable$ResourcePolicy`) — so the document the create carried reads back without a
    // wait, which is what makes the refusals above refusals of a document the service would
    // otherwise have stored.
    let router = emulator();
    let complete = document(json!([complete_statement("Deny")]));
    let name = "policy-missing-elements-round-trip";
    ok(&router, "CreateTable", create_with_policy(name, &complete)).await;
    let read = ok(
        &router,
        "GetResourcePolicy",
        json!({"ResourceArn": table_arn(name)}),
    )
    .await;
    let reported: Value = serde_json::from_str(
        read["Policy"]
            .as_str()
            .unwrap_or_else(|| panic!("case round trip: the read reports a document, got {read}")),
    )
    .unwrap_or_else(|error| panic!("case round trip: the document must be JSON, got {error}"));
    assert_eq!(
        reported, complete,
        "case round trip: the attached document must read back as it was attached, got {reported}"
    );
}
