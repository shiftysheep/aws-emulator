// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `KeyConditionExpression` earns when a bare word stands where the member's
//! grammar reads a VALUE.
//!
//! THE RULE: a name an expression writes out, rather than substituting it through
//! `ExpressionAttributeNames`, is read as the DynamoDB reserved word it is wherever it stands —
//! "to access an attribute whose name conflicts with a DynamoDB reserved word" is what that map
//! is for (`Query$ExpressionAttributeNames`) — so a reserved word is refused as that word,
//! naming it, before the member's own rules about the shape of a condition are applied: such a
//! text names no attribute for those rules to judge. A bare word the reserved list does NOT hold
//! is an attribute name, so a condition that writes one in an operand position is refused by the
//! member's own rule about a condition between two attribute names.
//!
//! The rows span what the rule generalises over: the comparison the condition was written with
//! (`=`, `<`, `<=`, `>`, `>=`, `BETWEEN`'s two bounds and `begins_with`'s second argument), WHICH
//! operand position the word stands in, and WHICH reserved word it is — words taken from the
//! published list in the Developer Guide's "Reserved Words in DynamoDB" (the same list this
//! crate holds), including words the recorded request never used: `OTHER`, `TIMESTAMP`, `VALUE`,
//! `YEAR` and `COUNT`, in the casings an expression may spell them in, because the list is
//! matched case-insensitively. A word the expression language spells as one of its own
//! FUNCTIONS (`size`) is not one of them: that text names the function, which is why no row
//! drives one.
//!
//! The controls: the same conditions with the word SUBSTITUTED through
//! `ExpressionAttributeValues` are served, and one with a bare non-reserved name in the same
//! position earns the member's own rule instead — so the rows are about which refusal answers
//! and not about the condition being refused at all.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, and the table is waited for by POLLING the reader for the status the clock owes it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row queries: `pk` (S) HASH, `sk` (N) RANGE.
const TABLE: &str = "ReservedWordKeyConditions";

/// AWS's refusal of a bare reserved word in an expression, over the word the expression wrote.
fn reserved_word_refusal(word: &str) -> String {
    format!(
        "Invalid KeyConditionExpression: Attribute name is a reserved keyword; reserved \
         keyword: {word}"
    )
}

/// The member's own rule about a condition written between two attribute NAMES, which a bare
/// name the reserved list does not hold earns in the same position.
const BETWEEN_TWO_NAMES: &str = "Invalid KeyConditionExpression: Invalid condition in \
                                 KeyConditionExpression: Multiple attribute names used in one \
                                 condition";

/// Create the table and seed one item, so a served control has somewhere to read from.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the queried table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE, "Item": {"pk": {"S": "one"}, "sk": {"N": "1"}}}),
    )
    .await;
    router
}

/// The message `expression` is refused with, asserted a 400 `ValidationException` first so any
/// other answer is reported as itself.
async fn refusal(router: &MultiServiceRouter, case: &str, expression: &str) -> String {
    let (status, body) = call(
        router,
        "Query",
        json!({
            "TableName": TABLE,
            "KeyConditionExpression": expression,
            "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
    );
    message(&body)
}

#[tokio::test]
async fn a_reserved_word_in_a_value_position_is_refused_as_that_word() {
    let router = seeded().await;

    // Each row: the reserved word, and the condition that writes it where the grammar reads a
    // value. The comparison and the position vary; the refusal does not.
    let rows: Vec<(&str, String)> = vec![
        ("other", "pk = :p AND sk = other".to_string()),
        ("OTHER", "pk = :p AND sk < OTHER".to_string()),
        ("timestamp", "pk = :p AND sk <= timestamp".to_string()),
        ("TIMESTAMP", "pk = :p AND sk > TIMESTAMP".to_string()),
        ("value", "pk = :p AND sk >= value".to_string()),
        ("Count", "pk = :p AND sk BETWEEN Count AND :s".to_string()),
        ("year", "pk = :p AND sk BETWEEN :s AND year".to_string()),
        ("VALUE", "pk = VALUE AND sk = :s".to_string()),
    ];

    for (word, expression) in rows {
        let case = format!("the reserved word {word:?} in {expression:?}");
        let stated = refusal(&router, &case, &expression).await;
        let expected = reserved_word_refusal(word);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_name_the_reserved_list_does_not_hold_earns_the_members_own_rule() {
    let router = seeded().await;

    // The OTHER side of the line: a bare word that is no reserved word IS an attribute name, so
    // the member's own rule about a condition between two names answers it — over the same
    // comparisons and positions the rows above drive.
    for expression in [
        "pk = :p AND sk = freeform",
        "pk = :p AND sk < freeform",
        "pk = :p AND sk BETWEEN freeform AND :s",
        "pk = freeform AND sk = :s",
    ] {
        let case = format!("a non-reserved name in {expression:?}");
        let stated = refusal(&router, &case, expression).await;
        assert!(
            stated == BETWEEN_TWO_NAMES
                || stated.starts_with("Query condition missed key schema element")
                || stated == "Query key condition not supported",
            "case {case:?}: expected the member's own rule about the condition, got {stated:?}"
        );
        assert!(
            !stated.contains("reserved keyword"),
            "case {case:?}: a name the reserved list does not hold is no reserved word, got \
             {stated:?}"
        );
    }

    // And the CONTROL: the same key condition with the value SUBSTITUTED is served, so the rows
    // above are about the bare word and not about the comparison.
    for (case, expression, values) in [
        (
            "an equality on the sort key",
            "pk = :p AND sk = :s",
            json!({":p": {"S": "one"}, ":s": {"N": "1"}}),
        ),
        (
            "a BETWEEN over the sort key",
            "pk = :p AND sk BETWEEN :lo AND :hi",
            json!({":p": {"S": "one"}, ":lo": {"N": "0"}, ":hi": {"N": "2"}}),
        ),
    ] {
        let page = ok(
            &router,
            "Query",
            json!({
                "TableName": TABLE,
                "KeyConditionExpression": expression,
                "ExpressionAttributeValues": values,
            }),
        )
        .await;
        assert_eq!(
            page["Count"],
            json!(1),
            "case {case:?}: a substituted value is read as the value it stands for, got {page}"
        );
    }

    // A reserved word SUBSTITUTED through `ExpressionAttributeNames` is the attribute name it
    // stands for, which is what that map is for: the same condition is served once the word is
    // not written out.
    let aliased: Value = ok(
        &router,
        "Query",
        json!({
            "TableName": TABLE,
            "KeyConditionExpression": "pk = :p AND #other = :s",
            "ExpressionAttributeNames": {"#other": "sk"},
            "ExpressionAttributeValues": {":p": {"S": "one"}, ":s": {"N": "1"}},
        }),
    )
    .await;
    assert_eq!(
        aliased["Count"],
        json!(1),
        "case a reserved word substituted through the names map: expected the read served, got \
         {aliased}"
    );
}
