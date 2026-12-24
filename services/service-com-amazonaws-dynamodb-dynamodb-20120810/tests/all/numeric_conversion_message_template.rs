// SPDX-License-Identifier: CC0-1.0

//! The TEMPLATE the numeric-conversion refusal is stated through, over the surfaces a malformed
//! `N` reaches this service on.
//!
//! The rule, one level above the recorded case (one `GetItem` key and one condition value, each
//! carrying one malformed text):
//!
//! > A text an `N` carries that denotes no number at all is refused `ValidationException` (400)
//! > with the fixed sentence "The parameter cannot be converted to a numeric value", the `: `
//! > separator that belongs to it, and the text the request sent behind that separator. The
//! > sentence with its separator is the FIXED half of the template and the text the VARIABLE one,
//! > so a request that carried no characters at all is answered that half with nothing behind it
//! > rather than a second sentence. Which ENVELOPE the clause is stated in is the surface's own:
//! > a request that states its intent through a written member carries the
//! > `<N> validation error(s) detected: ` envelope, and a read of a value it was handed states
//! > the clause alone.
//!
//! The rows span what the rule generalises over: the FORM of the text (no characters at all, a
//! space, a word, a sign with no digits, two decimal points, a hexadecimal spelling, an exponent
//! with no mantissa, a not-a-number word), and the SURFACE it arrives on — the key of a read, the
//! substituted value of a condition expression, and the operand of a key condition — which is
//! also what decides the envelope.
//!
//! Every call goes over the wire through the same router the emulator's front doors use, and the
//! control — a text that IS a number — is served on each surface, so nothing here passes by
//! refusing everything.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};
use crate::table_items::create_active_table;

/// The table every row addresses: a string partition key and a NUMBER sort key, so a malformed
/// `N` can arrive as a key as well as as a substituted value.
const TABLE: &str = "NumericConversionTemplate";

/// The fixed half of the template, the separator included.
const NOT_NUMERIC: &str = "The parameter cannot be converted to a numeric value: ";

/// The envelope a surface that states its intent through a written member carries.
const ENVELOPE: &str = "1 validation error detected: ";

/// RULE: the message is the fixed sentence, its separator and the text the request sent, on every
/// surface a malformed `N` arrives on and for every form that text takes.
#[tokio::test]
async fn the_numeric_conversion_message_states_the_text_the_request_sent() {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S"), ("sk", "RANGE", "N")]).await;

    for text in ["", " ", "abc", "-", "1.2.3", "0x10", "e2", "NaN"] {
        // (the surface, the operation, the request, whether that surface's clause is enveloped)
        let surfaces: Vec<(&str, &str, Value, bool)> = vec![
            (
                "the key of a read",
                "GetItem",
                json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": text}}}),
                false,
            ),
            (
                "the substituted value of a condition expression",
                "PutItem",
                json!({"TableName": TABLE,
                       "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                       "ConditionExpression": "v < :cond",
                       "ExpressionAttributeValues": {":cond": {"N": text}}}),
                true,
            ),
            (
                "the operand of a key condition",
                "Query",
                json!({"TableName": TABLE,
                       "KeyConditionExpression": "pk = :p AND sk = :s",
                       "ExpressionAttributeValues": {":p": {"S": "a"}, ":s": {"N": text}}}),
                false,
            ),
        ];

        for (surface, operation, request, enveloped) in surfaces {
            let case = format!("the text {text:?} as {surface}");
            let expected = if enveloped {
                format!("{ENVELOPE}{NOT_NUMERIC}{text}")
            } else {
                format!("{NOT_NUMERIC}{text}")
            };
            let (status, body) = call(&router, operation, request).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected 400 ValidationException, got {status} with {body}"
            );
            let stated = message(&body);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The control: a text that IS a number is served on every one of those surfaces, so the
    // refusals above are about the text and not about the request around it.
    for (surface, operation, request) in [
        (
            "the key of a read",
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "a"}, "sk": {"N": "1"}}}),
        ),
        (
            "the substituted value of a condition expression",
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": "a"}, "sk": {"N": "1"}},
                   "ConditionExpression": "attribute_not_exists(v) OR v < :cond",
                   "ExpressionAttributeValues": {":cond": {"N": "2"}}}),
        ),
        (
            "the operand of a key condition",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditionExpression": "pk = :p AND sk = :s",
                   "ExpressionAttributeValues": {":p": {"S": "a"}, ":s": {"N": "1"}}}),
        ),
    ] {
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 200,
            "case a number as {surface} ({operation}): it is served, got {status} with {body}"
        );
    }
}
