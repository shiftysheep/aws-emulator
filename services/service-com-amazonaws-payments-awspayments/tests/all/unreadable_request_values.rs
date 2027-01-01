// SPDX-License-Identifier: CC0-1.0

//! A request body carrying a value the modelled member it is bound to cannot be READ from,
//! end to end.
//!
//! RULE: a JSON value whose class the modelled type of its member cannot be read from never
//! becomes a value, so it breaks no rule this model declares. The awsJson1_0 front end refuses
//! it itself — HTTP 400 under the protocol's own
//! `com.amazon.coral.service#SerializationException`, stating the CLASS of value that arrived
//! and the modelled type it could not become, under the capitalized `Message` the front end
//! carries its own prose in — before any modelled constraint of the operation is checked. A
//! value that IS read and then breaks a constraint stays the modelled `ValidationException`
//! with its `reason` and `fieldList`.
//!
//! The rows span every operation of this service, every member kind its inputs declare (an
//! integer, a string, a list, a timestamp, a structure-valued element) and the JSON classes
//! that can be bound to each — at the body's own top level and NESTED inside a collection or a
//! union, since the rule is about a value and the member it is bound to rather than about where
//! in the body that member is declared.

use serde_json::{json, Value};

use crate::payments_harness::{error_code, text, Emulator};

/// The error code the front end's own deserialization failure carries, fully qualified.
const SERIALIZATION_EXCEPTION: &str = "com.amazon.coral.service#SerializationException";

/// The modelled refusal of a value that WAS read and then broke a constraint.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One case: an operation, the body it is called with, and the sentence the refusal states.
struct Unreadable {
    case: &'static str,
    operation: &'static str,
    body: Value,
    message: &'static str,
}

/// Every operation of this service, with a member of each modelled kind carrying a value that
/// kind cannot be read from.
///
/// The member names and their modelled types are the ones
/// `smithy_query(query="operation",operation="ListPaymentInstruments,GetAccountBalance,\
/// ListFinancialRecords,GetFinancialRecord,BatchGetFinancialRecord,GetPaymentInstrument")`
/// reports: `maxResults` is a `MaxResults` integer, `nextToken` a `PaginationToken` string,
/// `types`/`settlementStatuses`/`keys` lists, `issuedAfter`/`issuedBefore` timestamps, and
/// `identifier`/`invoiceIdentifier`/`balanceType`/`sortBy` strings.
fn unreadable_cases() -> Vec<Unreadable> {
    vec![
        Unreadable {
            case: "a page size sent as a string",
            operation: "ListPaymentInstruments",
            body: json!({ "maxResults": "25" }),
            message: "STRING_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a page size sent as a flag",
            operation: "ListPaymentInstruments",
            body: json!({ "maxResults": true }),
            message: "BOOLEAN_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a page size sent as a list",
            operation: "ListPaymentInstruments",
            body: json!({ "maxResults": [25] }),
            message: "ARRAY_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a page size sent as an object",
            operation: "ListPaymentInstruments",
            body: json!({ "maxResults": { "value": 25 } }),
            message: "OBJECT_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a page size sent as a fraction",
            operation: "ListPaymentInstruments",
            body: json!({ "maxResults": 2.5 }),
            message: "NUMBER_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a pagination token sent as a number",
            operation: "ListPaymentInstruments",
            body: json!({ "nextToken": 6162 }),
            message: "NUMBER_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a balance type sent as a number",
            operation: "GetAccountBalance",
            body: json!({ "balanceType": 1 }),
            message: "NUMBER_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a balance page size sent as a string",
            operation: "GetAccountBalance",
            body: json!({ "balanceType": "INVOICES_DUE", "maxResults": "100" }),
            message: "STRING_VALUE can not be converted to an Integer",
        },
        Unreadable {
            case: "a record type filter sent as a bare string",
            operation: "ListFinancialRecords",
            body: json!({ "types": "INVOICE" }),
            message: "STRING_VALUE can not be converted to a List",
        },
        Unreadable {
            case: "a settlement status filter sent as an object",
            operation: "ListFinancialRecords",
            body: json!({ "types": ["INVOICE"], "settlementStatuses": { "0": "UNSETTLED" } }),
            message: "OBJECT_VALUE can not be converted to a List",
        },
        Unreadable {
            case: "an issued-after bound sent as a list",
            operation: "ListFinancialRecords",
            body: json!({ "types": ["INVOICE"], "issuedAfter": [1_764_288_000] }),
            message: "ARRAY_VALUE can not be converted to a Timestamp",
        },
        Unreadable {
            case: "a sort order sent as a flag",
            operation: "ListFinancialRecords",
            body: json!({ "types": ["INVOICE"], "sortOrder": false }),
            message: "BOOLEAN_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a record identifier sent as an object",
            operation: "GetFinancialRecord",
            body: json!({ "identifier": { "id": "US-2026-1234-5678" } }),
            message: "OBJECT_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "an invoice identifier sent as a number",
            operation: "GetFinancialRecord",
            body: json!({ "invoiceIdentifier": 20_261_234 }),
            message: "NUMBER_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a batch's keys sent as one key",
            operation: "BatchGetFinancialRecord",
            body: json!({ "keys": { "identifier": "US-2026-1234-5678" } }),
            message: "OBJECT_VALUE can not be converted to a List",
        },
        Unreadable {
            case: "a key's identifier sent as a number, inside the list",
            operation: "BatchGetFinancialRecord",
            body: json!({ "keys": [{ "identifier": 17 }] }),
            message: "NUMBER_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a key's invoice identifier sent as a flag",
            operation: "BatchGetFinancialRecord",
            body: json!({ "keys": [{ "invoiceIdentifier": true }] }),
            message: "BOOLEAN_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a key sent as a bare string where the element is the union",
            operation: "BatchGetFinancialRecord",
            body: json!({ "keys": ["US-2026-1234-5678"] }),
            message: "STRING_VALUE can not be converted to a Structure",
        },
        Unreadable {
            case: "an unreadable key behind a readable one",
            operation: "BatchGetFinancialRecord",
            body: json!({
                "keys": [{ "identifier": "US-2026-1234-5678" }, { "identifier": ["IN-0000-0000-0000"] }]
            }),
            message: "ARRAY_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a record type filter whose element is a number",
            operation: "ListFinancialRecords",
            body: json!({ "types": [17] }),
            message: "NUMBER_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a settlement status filter whose element is an object",
            operation: "ListFinancialRecords",
            body: json!({ "types": ["INVOICE"], "settlementStatuses": [{ "status": "UNSETTLED" }] }),
            message: "OBJECT_VALUE can not be converted to a String",
        },
        Unreadable {
            case: "a body that is no JSON object, so the input shape itself cannot be read",
            operation: "ListPaymentInstruments",
            body: json!([{ "maxResults": 25 }]),
            message: "ARRAY_VALUE can not be converted to a Structure",
        },
        Unreadable {
            case: "an instrument identifier sent as a list",
            operation: "GetPaymentInstrument",
            body: json!({ "identifier": ["pi-0a1b2c3d4e5f"] }),
            message: "ARRAY_VALUE can not be converted to a String",
        },
    ]
}

#[tokio::test]
async fn an_unreadable_value_is_the_protocols_own_refusal() {
    let emulator = Emulator::new();
    for Unreadable {
        case,
        operation,
        body,
        message,
    } in unreadable_cases()
    {
        let (status, payload) = emulator.call(operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for a value {operation} cannot read, got {status} with \
             {payload}"
        );
        assert_eq!(
            text(&payload, "__type"),
            SERIALIZATION_EXCEPTION,
            "case {case:?}: expected the protocol's own error code, got {payload}"
        );
        assert_eq!(
            text(&payload, "Message"),
            message,
            "case {case:?}: expected {message:?} under the capitalized member, got {payload}"
        );
        assert!(
            payload.get("message").is_none(),
            "case {case:?}: the front end states its reason under `Message` alone, got {payload}"
        );
        assert!(
            payload.get("reason").is_none() && payload.get("fieldList").is_none(),
            "case {case:?}: a value that never became a value broke no modelled rule, got \
             {payload}"
        );
    }
}

/// RULE's other side: a value the member CAN be read from, which then breaks a rule the model
/// declares, stays the modelled `ValidationException` — so the two classes are told apart by
/// the error code a client branches on.
///
/// The rows span the constraint kinds this model declares on the members above: a `@range`
/// bound on an integer, a `@length` bound and a `@pattern` on a string, a `@length` bound on a
/// list, an enumerated value set, and an absent `@required` member.
#[tokio::test]
async fn a_readable_value_that_breaks_a_rule_stays_the_modelled_refusal() {
    let emulator = Emulator::new();
    // (case, operation, a body whose values all READ and one of which breaks a modelled rule)
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "a page size above the modelled maximum",
            "ListPaymentInstruments",
            json!({ "maxResults": 9_999 }),
        ),
        (
            "a page size below the modelled minimum",
            "GetAccountBalance",
            json!({ "balanceType": "INVOICES_DUE", "maxResults": 0 }),
        ),
        (
            "a value outside the enumerated set",
            "GetAccountBalance",
            json!({ "balanceType": "INVOICES_OVERDUE" }),
        ),
        (
            "an absent required member",
            "ListFinancialRecords",
            json!({ "sortOrder": "ASCENDING" }),
        ),
        (
            "an empty list where the model declares a minimum length",
            "ListFinancialRecords",
            json!({ "types": [] }),
        ),
        (
            "an identifier outside the modelled pattern",
            "GetPaymentInstrument",
            json!({ "identifier": "NOT A PAYMENT INSTRUMENT" }),
        ),
    ];
    for (case, operation, body) in cases {
        let (status, payload) = emulator.call(operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for a value {operation} refuses, got {status} with \
             {payload}"
        );
        assert_eq!(
            text(&payload, "__type"),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the modelled validation error, got {payload}"
        );
        assert!(
            !text(&payload, "message").is_empty(),
            "case {case:?}: the modelled refusal states its prose under `message`, got {payload}"
        );
        assert_eq!(
            text(&payload, "reason"),
            "FIELD_VALIDATION_FAILED",
            "case {case:?}: a member that failed validation carries the modelled reason, got \
             {payload}"
        );
    }
}

/// RULE's envelope side: `ValidationException$reason` is `@required`
/// (`smithy_query(query="shape",shape="ValidationException")`), so no refusal this service
/// answers may carry that code without it. A value the modelled member it is bound to cannot be
/// read from is refused in the protocol's own envelope instead, and every other refused body
/// carries the modelled reason.
///
/// The rows span the ways one body can be malformed at a NESTED position — a value of the wrong
/// class, a union set twice or not at all, a value outside a declared bound, a collection
/// outside its declared length — which are the refusals that reach a caller through these two
/// envelopes.
#[tokio::test]
async fn no_refusal_states_the_modelled_validation_code_without_its_reason() {
    let emulator = Emulator::new();
    // (case, operation, a body that is refused)
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "a wrong-typed value inside a key",
            "BatchGetFinancialRecord",
            json!({ "keys": [{ "identifier": 17 }] }),
        ),
        (
            "a key that sets both arms of the union",
            "BatchGetFinancialRecord",
            json!({ "keys": [{
                "identifier": "US-2026-1234-5678",
                "invoiceIdentifier": "INV-2026-1234"
            }] }),
        ),
        (
            "a key that sets neither arm",
            "BatchGetFinancialRecord",
            json!({ "keys": [{}] }),
        ),
        (
            "a batch of no keys",
            "BatchGetFinancialRecord",
            json!({ "keys": [] }),
        ),
        (
            "a wrong-typed element of a filter",
            "ListFinancialRecords",
            json!({ "types": [17] }),
        ),
        (
            "an element outside the declared value set",
            "ListFinancialRecords",
            json!({ "types": ["RECEIPT"] }),
        ),
    ];
    for (case, operation, body) in cases {
        let (status, payload) = emulator.call(operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to refuse this body, got {status} with {payload}"
        );
        if error_code(&payload) == "ValidationException" {
            assert!(
                !text(&payload, "reason").is_empty(),
                "case {case:?}: the modelled refusal declares its reason required, got {payload}"
            );
        } else {
            assert_eq!(
                text(&payload, "__type"),
                SERIALIZATION_EXCEPTION,
                "case {case:?}: a refusal is either the modelled one or the protocol's own, got \
                 {payload}"
            );
        }
    }
}

/// A body every member of which reads is served, whatever the operation: the layer in front of
/// the operation refuses nothing it should not.
#[tokio::test]
async fn a_body_every_member_reads_from_is_served() {
    let emulator = Emulator::new();
    // (case, operation, a body whose every value reads into its member)
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "a page size and a whole number written as a float",
            "ListPaymentInstruments",
            json!({ "maxResults": 5.0 }),
        ),
        (
            "an enumerated value and a page size",
            "GetAccountBalance",
            json!({ "balanceType": "INVOICES_DUE", "maxResults": 10 }),
        ),
        (
            "a list filter, an epoch bound and a sort",
            "ListFinancialRecords",
            json!({
                "types": ["INVOICE"],
                "issuedAfter": 0,
                "sortBy": "ISSUED_AT",
                "sortOrder": "ASCENDING",
                "maxResults": 10
            }),
        ),
        (
            "an epoch bound written as a float",
            "ListFinancialRecords",
            json!({ "types": ["INVOICE"], "issuedBefore": 1_893_456_000.0 }),
        ),
        (
            "a list of keys",
            "BatchGetFinancialRecord",
            json!({ "keys": [{ "identifier": "US-2026-1234-5678" }] }),
        ),
    ];
    for (case, operation, body) in cases {
        let (status, payload) = emulator.call(operation, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to serve a readable body, got {status} with \
             {payload}"
        );
    }
}
