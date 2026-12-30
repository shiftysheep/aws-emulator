// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a transactional action list past the `@length` maximum the model declares
//! for it is refused 400 `ValidationException` whose message is the constraint envelope over
//! ONE clause that names the member by the spelling the API puts on the wire and states the
//! bound it broke — and states NOTHING of the request beside it: not an element of the
//! rejected list, not the item or key an action addressed, not the table it named. Nothing the
//! emulator computed about the request reaches the clause either: not the element count, not a
//! summary of the collection, no byte total and not the operation that refused it.
//!
//! It is the form the transactional surfaces state every bound of their own input in
//! (`src/service.rs`'s "Which form a constraint clause takes"), so the MAXIMUM of that bound
//! and its MINIMUM — the empty list, where there is no element to state anyway — are one
//! sentence apart (`tests/all/collection_cap_constraint_reports.rs` pins both ends, and
//! `tests/all/capped_list_refusal_forms.rs` stands this list beside the one capped list of
//! this service whose refusal DOES quote what it rejected, the PartiQL transaction's statement
//! list).
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both state the same member and the same bound.
//!
//! The rows differ along what the rule generalises over: the operation (the transactional
//! read and the transactional write), the ACTION its elements state (`Get`, `Put`, `Delete`,
//! `Update`, `ConditionCheck`, and a list mixing two of them), how far past the bound the
//! list went (one past it and half again as many), how many tables the actions name, and what
//! the items carry (a bare key, attributes of several datatypes, substitution tables). The
//! bound itself is driven AT the bound, where the call is served, and one past it.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables is refused the same way.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
const CAP: usize = 100;

/// The member the clause names, as the API spells it on the wire — the spelling the
/// transactional surfaces state their bounds under.
const MEMBER: &str = "TransactItems";

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause naming that member and the bound it broke, with
/// nothing of the request stated beside it.
///
/// Shared with the sibling suites that drive the same refusal from their own tables, so the
/// wording is stated once. It takes no part of the request, which is the rule: one message
/// whatever the rejected list held.
pub fn expected_cap_message() -> String {
    format!(
        "1 validation error detected: Value at '{MEMBER}' failed to satisfy constraint: \
         Member must have length less than or equal to {CAP}"
    )
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is driven too.
fn table_of(index: usize) -> &'static str {
    if index.is_multiple_of(3) {
        OTHER
    } else {
        TABLE
    }
}

/// An item carrying the key of `index` and one further attribute.
fn item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "tally": {"N": index.to_string()},
    })
}

/// An item carrying attributes of several datatypes, so the refusal is driven over every
/// shape a value comes in rather than over one string.
fn wide_item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "note": {"S": format!("note {index}")},
        "tally": {"N": index.to_string()},
        "flag": {"BOOL": index.is_multiple_of(2)},
        "tags": {"SS": ["a", "b"]},
        "scores": {"NS": ["1", "2"]},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "listed": {"L": [{"S": "one"}, {"N": "2"}]},
        "nothing": {"NULL": true},
    })
}

/// The action kinds a row's elements state, each as it builds element `index`.
#[derive(Clone, Copy)]
enum Action {
    Get,
    Put,
    WidePut,
    Delete,
    Update,
    ConditionCheck,
    /// A `Put` at an even position and a `Delete` at an odd one.
    PutAndDelete,
}

impl Action {
    /// Element `index` of a list of this kind.
    fn element(self, index: usize) -> Value {
        let table = table_of(index);
        match self {
            Self::Get => json!({"Get": {"TableName": table, "Key": key(index)}}),
            Self::Put => json!({"Put": {"TableName": table, "Item": item(index)}}),
            Self::WidePut => json!({"Put": {"TableName": table, "Item": wide_item(index)}}),
            Self::Delete => json!({"Delete": {"TableName": table, "Key": key(index)}}),
            Self::Update => json!({"Update": {
                "TableName": table,
                "Key": key(index),
                "UpdateExpression": "SET tally = :n",
                "ExpressionAttributeValues": {":n": {"N": index.to_string()}},
            }}),
            Self::ConditionCheck => json!({"ConditionCheck": {
                "TableName": table,
                "Key": key(index),
                "ConditionExpression": "attribute_not_exists(#n)",
                "ExpressionAttributeNames": {"#n": "note"},
            }}),
            Self::PutAndDelete => {
                if index.is_multiple_of(2) {
                    Self::Put.element(index)
                } else {
                    Self::Delete.element(index)
                }
            }
        }
    }

    /// `count` elements of this kind.
    fn elements(self, count: usize) -> Vec<Value> {
        (0..count).map(|index| self.element(index)).collect()
    }

    /// The operation a list of actions of this kind belongs to.
    fn operation(self) -> &'static str {
        match self {
            Self::Get => "TransactGetItems",
            _ => "TransactWriteItems",
        }
    }
}

/// The rows: the case, the action its elements state, and the element count.
fn rows() -> Vec<(String, Action, usize)> {
    let actions: [(&str, Action); 7] = [
        ("gets", Action::Get),
        ("puts", Action::Put),
        ("wide puts", Action::WidePut),
        ("deletes", Action::Delete),
        ("updates", Action::Update),
        ("condition checks", Action::ConditionCheck),
        ("puts and deletes", Action::PutAndDelete),
    ];
    let counts = [CAP + 1, CAP + CAP / 2];
    actions
        .into_iter()
        .flat_map(|(named, action)| {
            counts
                .into_iter()
                .map(move |count| (format!("{count} {named}"), action, count))
        })
        .collect()
}

#[tokio::test]
async fn a_transaction_past_the_action_cap_states_its_member_and_the_bound_it_broke() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    for (case, action, count) in rows() {
        let operation = action.operation();
        let (status, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let expected = expected_cap_message();
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_clause_states_nothing_of_the_request_or_of_what_the_emulator_counted() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // Neither half of the request reaches the clause: not what it CARRIED — an element of
    // the rejected list, in any frame the service renders a structure value in, the table an
    // action named or an attribute it addressed — and not what the emulator COUNTED about it:
    // no element count, no summary of the collection, no byte total and not the operation
    // that refused it.
    let withheld = [
        "TransactGetItem(",
        "TransactWriteItem(",
        "AttributeValue",
        "tally",
        "note",
        TABLE,
        OTHER,
        " items",
        " entries",
        " bytes",
        "emulator",
        "TransactGetItems",
        "TransactWriteItems",
    ];
    for (case, action, count) in rows() {
        let operation = action.operation();
        let (_, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        let stated = message(&answered);
        for leaked in withheld {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
        assert_eq!(
            stated,
            expected_cap_message(),
            "case {case:?} ({operation}): expected the member and the bound alone, got \
             {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_transaction_writes_nothing_and_the_list_at_the_cap_is_applied() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // One past the cap: refused, and no item of either table was written.
    let (status, answered) = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP + 1))}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a list past the cap is refused, got {status} with {answered}"
    );
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            scanned["Count"], json!(0),
            "the refused transaction must write nothing to {table}, got {scanned}"
        );
    }

    // AT the cap the transaction is served and applied in full, which is what makes the
    // rows above about the bound and not an off-by-one.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP))}),
    )
    .await;
    let mut written = 0_i64;
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        written += scanned["Count"].as_i64().unwrap_or_default();
    }
    assert_eq!(
        written,
        i64::try_from(CAP).unwrap_or_default(),
        "a transaction at the cap must apply every one of its actions, got {written} items"
    );

    // And the transactional READ at the cap is served too, over the items just written.
    let read = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": Value::Array(Action::Get.elements(CAP))}),
    )
    .await;
    assert_eq!(
        read["Responses"].as_array().map(Vec::len),
        Some(CAP),
        "a read transaction at the cap reports one ItemResponse per element, got {read}"
    );
}
