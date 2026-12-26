// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SENTENCES a malformed data protection policy document is refused
//! with.
//!
//! RULE: `PutDataProtectionPolicy$policyDocument` states the shape of a data protection policy —
//! the one policy version it is written in, the two blocks its `Statement` array holds (one
//! `Audit` action, one `Deidentify` action), each with a `DataIdentifier` array that lists
//! something, and entries naming identifiers the document can resolve (the ARN of a managed one,
//! or a custom one the document itself declares) — and a document breaking one of them is
//! refused with HTTP 400, `InvalidParameterException` and the sentence the service words for
//! that rule, storing nothing: the group still holds no policy.
//!
//! The rows span what the rules generalise over: which rule the document breaks, and, for each,
//! the forms of breaking it — a version stated wrongly and one not stated at all, a statement
//! array holding one block and one holding three, two masking configurations, an identifier
//! array that is empty and one that is absent, and an entry written as a bare identifier NAME
//! rather than an ARN, which the sentence names verbatim.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a sentence a
//! handler does not actually compute cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The code a document breaking a documented rule is refused with. Source:
/// `PutDataProtectionPolicy`'s `InvalidParameterException`, errorKind client, httpError 400.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The prefix every AWS-managed data identifier ARN carries. Source: the identifier ARNs listed
/// in "Types of data that you can mask", which `PutDataProtectionPolicy$policyDocument` links to.
const DATA_IDENTIFIER_PREFIX: &str = "arn:aws:dataprotection::aws:data-identifier/";

/// The version a data protection policy document states. Source: the documents
/// `PutDataProtectionPolicy$policyDocument` writes, which carry `"Version": "2021-06-01"`.
const POLICY_VERSION: &str = "2021-06-01";

/// The log group every case puts against.
const GROUP: &str = "/dpp/document-sentences";

/// One managed data identifier's ARN.
fn arn_of(name: &str) -> String {
    format!("{DATA_IDENTIFIER_PREFIX}{name}")
}

/// The Audit block over `identifiers`.
fn audit(identifiers: &Value) -> Value {
    json!({
        "Sid": "audit",
        "DataIdentifier": identifiers,
        "Operation": {"Audit": {"FindingsDestination": {}}},
    })
}

/// The Deidentify block over `identifiers`.
fn deidentify(identifiers: &Value) -> Value {
    json!({
        "Sid": "mask",
        "DataIdentifier": identifiers,
        "Operation": {"Deidentify": {"MaskConfig": {}}},
    })
}

/// A whole document: the version it states and the statements it holds.
fn document(version: Option<&str>, statements: Value) -> String {
    let mut body = json!({"Name": "sentences", "Statement": statements});
    if let Some(version) = version {
        body["Version"] = json!(version);
    }
    body.to_string()
}

/// The `policyDocument` the group reports, or `None` while it holds none.
async fn stored_policy(logs: &Logs) -> Option<String> {
    let got = logs
        .ok(
            "GetDataProtectionPolicy",
            &json!({"logGroupIdentifier": GROUP}),
        )
        .await;
    got.get("policyDocument")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// RULE: each documented rule of the policy document has its own sentence, and a document
/// breaking it is refused with that sentence and stores nothing.
#[tokio::test]
async fn a_malformed_document_is_refused_with_the_sentence_of_the_rule_it_breaks() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    let email = json!([arn_of("EmailAddress")]);
    // The document the group holds before any of the rows runs: a refused put must leave it
    // exactly as it is.
    let held = document(
        Some(POLICY_VERSION),
        json!([audit(&email), deidentify(&email)]),
    );
    logs.ok(
        "PutDataProtectionPolicy",
        &json!({"logGroupIdentifier": GROUP, "policyDocument": &held}),
    )
    .await;

    // (case, the document, the sentence the service refuses it with)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a version the policy language does not have",
            document(Some("2012-10-17"), json!([audit(&email), deidentify(&email)])),
            format!("Policy Version must be {POLICY_VERSION}"),
        ),
        (
            "no version at all",
            document(None, json!([audit(&email), deidentify(&email)])),
            format!("Policy Version must be {POLICY_VERSION}"),
        ),
        (
            "one statement where the policy holds two",
            document(Some(POLICY_VERSION), json!([audit(&email)])),
            "Policy can only have two statements. One for Audit Operation and one for Deidentify \
             Operation"
                .to_string(),
        ),
        (
            "three statements where the policy holds two",
            document(
                Some(POLICY_VERSION),
                json!([audit(&email), deidentify(&email), audit(&email)]),
            ),
            "Policy can only have two statements. One for Audit Operation and one for Deidentify \
             Operation"
                .to_string(),
        ),
        (
            "no statements at all",
            document(Some(POLICY_VERSION), json!([])),
            "Policy can only have two statements. One for Audit Operation and one for Deidentify \
             Operation"
                .to_string(),
        ),
        (
            "two masking configurations where the policy acts through one",
            document(
                Some(POLICY_VERSION),
                json!([deidentify(&email), deidentify(&email)]),
            ),
            "Only one de-identify config is allowed".to_string(),
        ),
        (
            "an identifier array that lists nothing",
            document(
                Some(POLICY_VERSION),
                json!([audit(&json!([])), deidentify(&json!([]))]),
            ),
            "Statement DataIdentifier cannot be empty".to_string(),
        ),
        (
            "a block carrying no identifier array at all",
            document(
                Some(POLICY_VERSION),
                json!([
                    {"Sid": "audit", "Operation": {"Audit": {"FindingsDestination": {}}}},
                    deidentify(&email),
                ]),
            ),
            "Statement DataIdentifier cannot be empty".to_string(),
        ),
        (
            "an identifier written as a bare name rather than an ARN",
            document(
                Some(POLICY_VERSION),
                json!([
                    audit(&json!(["EmailAddress"])),
                    deidentify(&json!(["EmailAddress"])),
                ]),
            ),
            "EmailAddress is not a valid Data Identifier".to_string(),
        ),
        (
            "another bare name, beside one written as an ARN",
            document(
                Some(POLICY_VERSION),
                json!([
                    audit(&json!([arn_of("EmailAddress"), "CreditCardNumber"])),
                    deidentify(&json!([arn_of("EmailAddress"), "CreditCardNumber"])),
                ]),
            ),
            "CreditCardNumber is not a valid Data Identifier".to_string(),
        ),
    ];

    for (case, body, expected) in rows {
        let (code, message) = logs
            .refusal(
                "PutDataProtectionPolicy",
                &json!({"logGroupIdentifier": GROUP, "policyDocument": body}),
            )
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} ({message})"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // A refused put stores nothing: the group still reports the policy it held.
        let stored = stored_policy(&logs).await;
        assert_eq!(
            stored.as_deref(),
            Some(held.as_str()),
            "case {case:?}: a refused put leaves the stored policy untouched, got {stored:?}"
        );
    }
}

/// RULE: the other half — a document stating the version, holding the two blocks and naming its
/// identifiers by their ARNs is stored and read back byte for byte, whichever order the blocks
/// are written in and however many identifiers they list.
#[tokio::test]
async fn a_well_formed_document_is_stored_as_it_was_written() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // (case, the identifiers both blocks list, whether the Audit block is written first)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("one identifier, the documented order", json!([arn_of("EmailAddress")]), true),
        (
            "two identifiers, the blocks written the other way round",
            json!([arn_of("CreditCardNumber"), arn_of("IpAddress")]),
            false,
        ),
    ];

    for (case, identifiers, audit_first) in rows {
        let statements = if audit_first {
            json!([audit(&identifiers), deidentify(&identifiers)])
        } else {
            json!([deidentify(&identifiers), audit(&identifiers)])
        };
        let body = document(Some(POLICY_VERSION), statements);
        logs.ok(
            "PutDataProtectionPolicy",
            &json!({"logGroupIdentifier": GROUP, "policyDocument": &body}),
        )
        .await;
        let stored = stored_policy(&logs).await;
        assert_eq!(
            stored.as_deref(),
            Some(body.as_str()),
            "case {case:?}: the accepted document reads back as it was written, got {stored:?}"
        );
    }
}
