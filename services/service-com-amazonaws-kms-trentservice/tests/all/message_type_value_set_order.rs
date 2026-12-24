// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal of a message type lists that type's value set in.
//!
//! The rule under test: the bracketed list of a `Member must satisfy enum value set:
//! [<values>]` requirement is FIXED text of that requirement — the set the front door
//! publishes for the member's enumerated type, listed in the one order that layer states for
//! the TYPE, with nothing taken from the request. For the message-type enum that order is the
//! order the model declares its values in (`smithy_query(query="shape", shape="MessageType")`
//! — `RAW`, `DIGEST`, `EXTERNAL_MU`, `PRE_HASH`) WITHOUT `PRE_HASH`, the one value the
//! published set lags the shape by; that order is neither the values sorted nor the
//! order the service's own set of them holds, so the listing cannot be read off an unordered
//! collection. Only the LISTING lags: a request naming `PRE_HASH` is still admitted and
//! signed, which `tests/all/ed25519_prehash.rs` drives end to end.
//!
//! The table differs along what the rule generalises over: the operation and member the type
//! is carried by (both operations that declare one), the rejected value (its case, its
//! separators, its length and whether it is a modelled value of another type's set), the
//! other members beside it (the signing algorithm, the message's size, a key identifier that
//! resolves to no key), and whether the refusal states one clause or several. The listing is
//! the same in every row.
//!
//! What the clause says AROUND the list — the count, the echoed value, the member path, the
//! requirement's wording — is `tests/all/enum_value_set_listing.rs`'s and
//! `tests/all/refusal_clause_text.rs`'s subject; this suite is about the list.

use serde_json::{json, Value};
use service_com_amazonaws_kms_trentservice::ops::types::shared_types;

use super::enum_value_set_listing::{outside_the_value_set, stated_listing, MESSAGE_TYPE_LISTING};
use super::harness::{b64, call, create_key, error_code, error_message, text, REGION};

// The values the message-type enum declares, in declaration order
// (`smithy_query(query="shape", shape="MessageType")`) — the order every refusal of a member
// targeting it lists them in — are `MESSAGE_TYPE_LISTING`, written once in the suite
// imported above and used by name below.

/// One request carrying a value outside the message-type set, and the value it carried.
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The operation called.
    operation: &'static str,
    /// The request body, whose `MessageType` is the only member outside its value set.
    request: Value,
    /// The value that member carried.
    value: &'static str,
}

/// Every row this suite drives through the wire, over the two operations that declare a
/// message type.
fn rows(key_id: &str) -> Vec<Row> {
    let signature = b64(b"a signature");
    vec![
        Row {
            case: "a signing call's message type",
            operation: "Sign",
            request: json!({"KeyId": key_id, "Message": b64(b"a message"),
                            "MessageType": "HASHED",
                            "SigningAlgorithm": "RSASSA_PKCS1_V1_5_SHA_256"}),
            value: "HASHED",
        },
        Row {
            // A modelled value of the set, spelled in lower case: the list is the
            // requirement's own text, so it does not move with what was submitted.
            case: "a message type spelled in lower case",
            operation: "Sign",
            request: json!({"KeyId": key_id, "Message": b64(b"m"),
                            "MessageType": "raw",
                            "SigningAlgorithm": "ECDSA_SHA_384"}),
            value: "raw",
        },
        Row {
            // A value whose separators are not the set's.
            case: "a message type hyphenated instead of underscored",
            operation: "Sign",
            request: json!({"KeyId": key_id, "Message": b64(&[7u8; 1024]),
                            "MessageType": "EXTERNAL-MU",
                            "SigningAlgorithm": "ED25519_SHA_512"}),
            value: "EXTERNAL-MU",
        },
        Row {
            // A key identifier that resolves to no key: the list is stated before any
            // handler runs, so it does not depend on what the request names.
            case: "a message type beside a key identifier that resolves to no key",
            operation: "Sign",
            request: json!({"KeyId": "00000000-1111-4222-8333-444444444444",
                            "Message": b64(b"a message"), "MessageType": "DIGESTED",
                            "SigningAlgorithm": "ML_DSA_SHAKE_256"}),
            value: "DIGESTED",
        },
        Row {
            // The same TYPE on the verifying half: one type is listed alike wherever it is
            // carried.
            case: "a message type on the verifying half",
            operation: "Verify",
            request: json!({"KeyId": key_id, "Message": b64(b"a message"),
                            "Signature": signature.clone(), "MessageType": "PLAINTEXT",
                            "SigningAlgorithm": "RSASSA_PSS_SHA_512"}),
            value: "PLAINTEXT",
        },
        Row {
            case: "a long message type on the verifying half",
            operation: "Verify",
            request: json!({"KeyId": key_id, "Message": b64(&[3u8; 4096]),
                            "Signature": signature, "MessageType": "EXTERNAL_MU_PREHASHED",
                            "SigningAlgorithm": "SM2DSA"}),
            value: "EXTERNAL_MU_PREHASHED",
        },
    ]
}

/// The one value the front door's published listing LAGS the model's `MessageType` by, so a
/// client that retries with a type the clause offered is not refused a second time for one the
/// endpoint never advertised for the member. The CHECK still admits it: membership stays the
/// model's own.
const LAGGED_BY: &str = "PRE_HASH";

/// `values` sorted, for comparing two listings as SETS.
fn as_a_set(values: &[String]) -> Vec<String> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted
}

/// Every message-type refusal states the declared value set in declaration order, whatever
/// the operation, the rejected value or the rest of the request.
#[tokio::test]
async fn a_message_type_refusal_lists_the_declared_values_in_declaration_order() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "message type value sets"})).await;
    let key_id = text("setup", &key, "KeyId");

    let modelled: Vec<String> = shared_types::MESSAGE_TYPE_VALUES
        .iter()
        .filter(|value| **value != LAGGED_BY)
        .map(|value| (*value).to_string())
        .collect();

    for row in rows(&key_id) {
        let case = row.case;
        let (status, payload) = call(&router, REGION, row.operation, &row.request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} with {payload}"
        );

        let message = error_message(&payload);
        let expected = outside_the_value_set("messageType", row.value, MESSAGE_TYPE_LISTING);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );

        let listed = stated_listing(&message)
            .unwrap_or_else(|| panic!("case {case:?}: expected a value set, got {message:?}"));

        // The listing holds exactly the values the model declares on the member, bar the one
        // the published set lags the shape by …
        assert_eq!(
            as_a_set(&listed),
            as_a_set(&modelled),
            "case {case:?}: expected exactly the published values {modelled:?}, got {listed:?}"
        );
        // … in exactly the order the enum DECLARES them, which is neither the by-value order
        // the service's own set of them is written in (`shared_types::MESSAGE_TYPE_VALUES`,
        // sorted) nor any other arrangement of the same values. Source of the order:
        // `smithy_query(query="shape", shape="MessageType")`, written once as
        // `MESSAGE_TYPE_LISTING`.
        assert_eq!(
            listed,
            MESSAGE_TYPE_LISTING
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the declared order {MESSAGE_TYPE_LISTING:?}, got \
             {listed:?}"
        );
    }
}

/// A refusal that states SEVERAL clauses lists the message-type set the same way: the list
/// belongs to the type, not to how many requirements the request broke.
#[tokio::test]
async fn the_listing_is_the_same_beside_another_clause() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "several clauses"})).await;
    let key_id = text("setup", &key, "KeyId");

    // `MessageType` outside its set AND `SigningAlgorithm` outside its own: the ORDER the
    // two clauses are stated in is `tests/all/refusal_clause_text.rs`'s subject, so this case
    // checks that both are stated and reads the message-type clause out of the message.
    let (status, payload) = call(
        &router,
        REGION,
        "Sign",
        &json!({"KeyId": key_id, "Message": b64(b"a message"), "MessageType": "HASHED",
                "SigningAlgorithm": "RSASSA_PSS_SHA_1"}),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, "ValidationException"),
        "expected HTTP 400 ValidationException, got {status} with {payload}"
    );

    let case = "two clauses, one of them a message type";
    let message = error_message(&payload);
    // The premise of the case: BOTH members were refused, so the refusal counts two clauses
    // and states the signing algorithm's beside the message type's.
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected a refusal counting two clauses, got {message:?}"
    );
    assert!(
        message.contains("at 'signingAlgorithm' failed to satisfy constraint:"),
        "case {case:?}: expected the signing algorithm's clause beside the message type's, got \
         {message:?}"
    );
    let clause = format!(
        "Value 'HASHED' at 'messageType' failed to satisfy constraint: Member must satisfy \
         enum value set: [{}]",
        MESSAGE_TYPE_LISTING.join(", ")
    );
    assert!(
        message.contains(&clause),
        "case {case:?}: expected the message to state {clause:?}, got {message:?}"
    );
}
