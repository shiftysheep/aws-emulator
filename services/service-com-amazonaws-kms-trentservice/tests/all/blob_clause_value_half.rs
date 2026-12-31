// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service quotes as the value when the member it refuses
//! is a BLOB, whatever size that blob was.
//!
//! The rule under test (`crate::service::stated_value_half`): a clause about a value the
//! validating walk has no text rendering for states NO value at all — `Value at '<member>'
//! failed to satisfy constraint: <requirement>` — and a blob's bytes are such a value, so the
//! walk's own summary of its size (`<n> bytes`) never reaches the wire, whatever count it
//! names. A caller's own STRING that merely reads like such a summary is a submitted value and
//! is quoted: the value a clause is about broke the bound the clause states, so text
//! satisfying that bound is the walk's summary and text breaking it could be the caller's.
//!
//! The rows differ along what the rule generalises over: the size of the blob (empty, one
//! byte past a ceiling), which bound of the member it broke (the floor, the ceiling), the
//! member and the operation it sits in (a MAC, a signature, an import's two blobs, a
//! ciphertext), and — for the contrast — a string whose text is exactly one of those
//! summaries, at a member whose own bound its width breaks.

use serde_json::{json, Value};

use super::harness::{b64, call, create_key, error_code, error_message, one_violation, text, REGION};

/// A custom key store id of a legal length naming no store this account holds: the contrast
/// row below is refused by the boundary, so what the id resolves to never comes into it.
const STORE_ID: &str = "cks-1234567890abcdef0";

/// One row: a request breaking one member's `@length`, and the whole message it is refused
/// with.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The clauses the message states, in the order it states them.
    clauses: Vec<String>,
}

/// A clause with no value half at all — what a blob's clause states.
fn valueless(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// A clause quoting the value the request carried — what a string's clause states.
fn quoting(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement a `@length` floor of `min` states, as the framework words it.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement a `@length` ceiling of `max` states, as the framework words it.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// Every row, built against `key_id` — the key the cryptographic rows name.
///
/// The bounds come from the model: `CiphertextType` is `@length(1..6144)`, which `Mac`,
/// `Signature`, `ImportToken`, `EncryptedKeyMaterial` and `CiphertextBlob` all target
/// (`smithy_query(query="shape",shape="CiphertextType")`).
fn rows(key_id: &str) -> Vec<Row> {
    // A blob one byte past that ceiling, and a legal one for the member a row is not about.
    let past_the_ceiling = b64(&vec![7; 6145]);
    let legal_blob = b64(b"a legal blob");
    vec![
        Row {
            // The EMPTY blob: the walk summarises it as `0 bytes`, a text no longer than
            // itself, which is the size the recorded refusals of this member show stated
            // with no value at all.
            case: "an empty mac, below its floor",
            operation: "VerifyMac",
            request: json!({"KeyId": key_id, "Message": &legal_blob,
                            "MacAlgorithm": "HMAC_SHA_256", "Mac": ""}),
            clauses: vec![valueless("mac", &at_least(1))],
        },
        Row {
            // The same member past the other bound: a size the walk summarises in a text
            // far shorter than the count it names.
            case: "a mac past its ceiling",
            operation: "VerifyMac",
            request: json!({"KeyId": key_id, "Message": &legal_blob,
                            "MacAlgorithm": "HMAC_SHA_256", "Mac": &past_the_ceiling}),
            clauses: vec![valueless("mac", &at_most(6144))],
        },
        Row {
            case: "an empty signature, below its floor",
            operation: "Verify",
            request: json!({"KeyId": key_id, "Message": &legal_blob,
                            "SigningAlgorithm": "RSASSA_PSS_SHA_256", "Signature": ""}),
            clauses: vec![valueless("signature", &at_least(1))],
        },
        Row {
            case: "a signature past its ceiling",
            operation: "Verify",
            request: json!({"KeyId": key_id, "Message": &legal_blob,
                            "SigningAlgorithm": "RSASSA_PSS_SHA_256",
                            "Signature": &past_the_ceiling}),
            clauses: vec![valueless("signature", &at_most(6144))],
        },
        Row {
            case: "an empty import token, below its floor",
            operation: "ImportKeyMaterial",
            request: json!({"KeyId": key_id, "ImportToken": "",
                            "EncryptedKeyMaterial": &legal_blob}),
            clauses: vec![valueless("importToken", &at_least(1))],
        },
        Row {
            // The OTHER blob of the same operation, so the rule is shown to belong to the
            // member's shape and not to one member.
            case: "empty key material, below its floor",
            operation: "ImportKeyMaterial",
            request: json!({"KeyId": key_id, "ImportToken": &legal_blob,
                            "EncryptedKeyMaterial": ""}),
            clauses: vec![valueless("encryptedKeyMaterial", &at_least(1))],
        },
        Row {
            // A third operation, whose only required member is a blob.
            case: "an empty ciphertext, below its floor",
            operation: "Decrypt",
            request: json!({"CiphertextBlob": ""}),
            clauses: vec![valueless("ciphertextBlob", &at_least(1))],
        },
        Row {
            // THE CONTRAST: a caller's own string whose text is exactly the summary an empty
            // blob earns, at a member whose floor its seven characters break. It is a value
            // the request carried, so the clause quotes it — ahead of the expression clause
            // that member's shape also earns ([`crate::service::stated_clause_order`]).
            case: "a cluster id whose text reads like an empty blob's summary",
            operation: "UpdateCustomKeyStore",
            request: json!({"CustomKeyStoreId": STORE_ID, "CloudHsmClusterId": "0 bytes"}),
            clauses: vec![
                quoting("0 bytes", "cloudHsmClusterId", &at_least(19)),
                quoting(
                    "0 bytes",
                    "cloudHsmClusterId",
                    "Member must satisfy regular expression pattern: \
                     cluster-[2-7a-zA-Z]{11,16}",
                ),
            ],
        },
    ]
}

/// The envelope a refusal of `clauses` states them in: the counted prefix and the `; `
/// separator, which is the framework's own text.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [one] => one_violation(one),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// Every row is refused `400 ValidationException` with exactly the message the rule states —
/// and no row's message carries the walk's own `<n> bytes` summary of a blob.
#[tokio::test]
async fn a_blobs_clause_states_no_value_whatever_size_it_held() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "blob clause value half"})).await;
    let key_id = text("setup", &key, "KeyId");

    for row in rows(&key_id) {
        let case = row.case;
        let (status, payload) = call(&router, REGION, row.operation, &row.request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status} with {payload}"
        );
        let expected = envelope(&row.clauses);
        let stated = error_message(&payload);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // A row about a blob states no value at all, so nothing of the walk's summary of
        // its size can appear between quotes.
        if row.clauses.iter().all(|clause| clause.starts_with("Value at")) {
            assert!(
                !stated.contains(" bytes'"),
                "case {case:?}: expected no size summary quoted as a value, got {stated:?}"
            );
        }
    }
}
