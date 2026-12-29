// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH SENTENCE a `CreateKey` or `PutKeyPolicy` refusal carries,
//! driven over the wire through the shared [`super::harness`].
//!
//! The rule under test: a refusal carries the sentence of the class the request's defect
//! belongs to — KMS's own words for the classes it explains, and no `message` member at
//! all for a key policy document KMS could not read. So the policy-lockout safety check's
//! sentence, which states a verdict about a document KMS DID read, is answered for a
//! locking-out document alone, and never stands in for another refusal.
//!
//! The suites assert it over TABLES whose rows differ along what the rule generalises
//! over: which clause a statement holds its grant under (every family of condition
//! operator the policy language defines, each in the spelling it defines and in spellings
//! it does not), which operation attaches the document (`CreateKey`, `PutKeyPolicy`),
//! which key spec a request names without a `KeyUsage`, and how large a document a request
//! carries.

use serde_json::{json, Map, Value};

use super::harness::{
    assert_empty, create_key, error_code, error_message, ok, refused, reported_policy, router,
    text, REGION,
};

/// The sentence KMS refuses a locking-out key policy with: the safety check's own, which
/// is entirely FIXED text naming neither the principal nor the key.
const LOCKOUT_MESSAGE: &str =
    "The new key policy will not allow you to update the key policy in the future.";

/// The ARN of the account's root user, the principal the default key policy names.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// The statement that keeps the caller's path to a later `PutKeyPolicy` open, so every
/// document below is judged on the clause under test rather than on the safety check.
fn root_administers() -> Value {
    json!({
        "Sid": "RootAdministers",
        "Effect": "Allow",
        "Principal": {"AWS": account_root()},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A key policy whose second statement holds its grant under `clause`, so two documents of
/// this family differ in the clause's SPELLING alone.
fn held_under(clause: &str) -> String {
    let mut condition = Map::new();
    condition.insert(clause.to_string(), json!({"aws:SecureTransport": "true"}));
    json!({
        "Version": "2012-10-17",
        "Statement": [
            root_administers(),
            {
                "Sid": "HeldUnderACondition",
                "Effect": "Allow",
                "Principal": {"AWS": account_root()},
                "Action": "kms:DescribeKey",
                "Resource": "*",
                "Condition": Value::Object(condition),
            },
        ],
    })
    .to_string()
}

/// The clauses under test, each paired with whether KMS reads the document holding it.
///
/// The operators, their set qualifiers and the "if exists" suffix are the policy
/// language's own (`::service_common::iam_policy::CONDITION_OPERATORS`,
/// `CONDITION_SET_QUALIFIERS` and `CONDITION_IF_EXISTS_SUFFIX`), and the rows span the
/// families its reference groups them in rather than the one clause a recording named.
const CLAUSES: [(&str, &str, bool); 14] = [
    ("a string comparison", "StringEquals", true),
    ("its negation", "StringNotEquals", true),
    ("a pattern comparison", "StringLike", true),
    ("a numeric comparison", "NumericGreaterThanEquals", true),
    ("a date comparison", "DateLessThan", true),
    ("the boolean comparison", "Bool", true),
    ("an address comparison", "IpAddress", true),
    ("an ARN comparison", "ArnNotLike", true),
    ("the existence comparison", "Null", true),
    ("a comparison over any value of a key", "ForAnyValue:StringEquals", true),
    ("a comparison that holds without a value", "BoolIfExists", true),
    // Spellings the language does not define: the same comparisons, written in another
    // case, and a name and a combination the language has none of.
    ("an operator written in another case", "stringequals", false),
    ("a name the language does not define", "StringMatches", false),
    ("the one combination it leaves undefined", "NullIfExists", false),
];

/// A document KMS reads is attached and served back; one whose clause names no comparison
/// the policy language defines is refused as the malformed document it is — with the
/// error class of a policy refusal and NO message, not the safety check's sentence.
#[tokio::test]
async fn a_clause_naming_no_comparison_is_refused_with_no_message() {
    let router = router();
    let under_test = create_key(&router, &json!({"Description": "condition clauses"})).await;
    let key_id = text("setup", &under_test, "KeyId");

    for (case, clause, read) in CLAUSES {
        let document = held_under(clause);
        if read {
            // `PutKeyPolicy` attaches it, and `GetKeyPolicy` serves it back.
            let answer = ok(
                &router,
                "PutKeyPolicy",
                &json!({"KeyId": &key_id, "Policy": &document}),
            )
            .await;
            assert_empty(case, "PutKeyPolicy", &answer);
            let served = ok(&router, "GetKeyPolicy", &json!({"KeyId": &key_id})).await;
            assert_eq!(
                text(case, &served, "Policy"),
                reported_policy(&document),
                "case {case:?}: the attached document must be the one served back"
            );
            // `CreateKey` reads the same document, and the key it mints serves it.
            let minted = create_key(
                &router,
                &json!({"Description": case, "Policy": &document}),
            )
            .await;
            let minted_id = text(case, &minted, "KeyId");
            let minted_policy = ok(&router, "GetKeyPolicy", &json!({"KeyId": &minted_id})).await;
            assert_eq!(
                text(case, &minted_policy, "Policy"),
                reported_policy(&document),
                "case {case:?}: the minted key must serve the document it was given"
            );
            continue;
        }

        for (operation, request) in [
            (
                "PutKeyPolicy",
                json!({"KeyId": &key_id, "Policy": &document}),
            ),
            (
                "CreateKey",
                json!({"Description": case, "Policy": &document}),
            ),
        ] {
            let (status, code, message) = refused(&router, REGION, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} ({code})"
            );
            assert_eq!(
                code, "MalformedPolicyDocumentException",
                "case {case:?} on {operation}: expected MalformedPolicyDocumentException, got \
                 {code:?}"
            );
            assert!(
                message.is_empty(),
                "case {case:?} on {operation}: a document KMS cannot read is refused with no \
                 message, got {message:?}"
            );
        }
    }
}

/// The two verdicts are told apart by the document, not by the operation: one and the same
/// document, written once with a clause the language defines and once with the same clause
/// in another case, earns the safety check's sentence and no sentence at all.
#[tokio::test]
async fn the_lockout_sentence_answers_a_document_kms_read() {
    let router = router();

    // Both documents leave the caller no path to a later `PutKeyPolicy` — the root is
    // granted one cryptographic action and nothing else — and differ only in how the
    // clause the second statement is held under is spelled.
    let locking_out = |clause: &str| {
        let mut condition = Map::new();
        condition.insert(clause.to_string(), json!({"aws:SecureTransport": "true"}));
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "RootDecryptsOnly",
                "Effect": "Allow",
                "Principal": {"AWS": account_root()},
                "Action": "kms:Decrypt",
                "Resource": "*",
                "Condition": Value::Object(condition),
            }],
        })
        .to_string()
    };

    // (case, the document, the sentence the refusal carries)
    let cases: [(&str, String, &str); 2] = [
        (
            "a document KMS read, which locks the caller out",
            locking_out("StringEquals"),
            LOCKOUT_MESSAGE,
        ),
        (
            "the same document under a clause naming no comparison",
            locking_out("stringequals"),
            "",
        ),
    ];

    for (case, document, sentence) in cases {
        let (status, code, message) = refused(
            &router,
            REGION,
            "CreateKey",
            &json!({"Description": case, "Policy": &document}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({code})"
        );
        assert_eq!(
            code, "MalformedPolicyDocumentException",
            "case {case:?}: both classes carry one code, got {code:?}"
        );
        assert_eq!(
            message, sentence,
            "case {case:?}: expected {sentence:?}, got {message:?}"
        );
    }
}

/// `CreateKey` refuses a key spec that does not default a `KeyUsage` with ONE fixed
/// sentence, whichever spec the request named — and mints a symmetric encryption key,
/// whose usage the member does default, from a request that names none.
#[tokio::test]
async fn a_spec_that_needs_a_key_usage_is_refused_with_one_fixed_sentence() {
    let router = router();

    /// How KMS words the refusal: entirely fixed text, naming neither the spec nor the
    /// usages that spec accepts.
    const KEY_USAGE_REQUIRED: &str =
        "You must specify a KeyUsage value for all KMS keys except for symmetric encryption \
         keys.";

    // Specs that do not default a usage, one of each family the key spec reference groups
    // (`smithy_query(query="doc",shape="CreateKeyRequest",member="KeySpec")`): an HMAC
    // spec, an RSA pair, a NIST curve, a SECG curve and an Edwards curve.
    for spec in [
        "HMAC_256",
        "HMAC_512",
        "RSA_2048",
        "ECC_NIST_P384",
        "ECC_SECG_P256K1",
    ] {
        let (status, code, message) = refused(
            &router,
            REGION,
            "CreateKey",
            &json!({"Description": spec, "KeySpec": spec}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {spec:?}: expected HTTP 400, got {status} ({code})"
        );
        assert_eq!(
            code, "ValidationException",
            "case {spec:?}: expected ValidationException, got {code:?}"
        );
        assert_eq!(
            message, KEY_USAGE_REQUIRED,
            "case {spec:?}: expected KMS's own sentence, got {message:?}"
        );
    }

    // The one spec the member defaults a usage for, named and omitted.
    for (case, request) in [
        ("the symmetric spec named", json!({"KeySpec": "SYMMETRIC_DEFAULT"})),
        ("no spec at all", json!({})),
    ] {
        let metadata = create_key(&router, &request).await;
        assert_eq!(
            text(case, &metadata, "KeyUsage"),
            "ENCRYPT_DECRYPT",
            "case {case:?}: a symmetric encryption key defaults its usage"
        );
    }
}

/// A key policy past KMS's key policy quota is refused with KMS's own sentence, which
/// names the bound and the COUNTED size of the policy the request carried; a document
/// whose counted size sits at the bound is attached.
#[tokio::test]
async fn a_policy_past_the_quota_is_refused_with_the_quotas_own_sentence() {
    let router = router();
    let quota = service_com_amazonaws_kms_trentservice::state::MAX_KEY_POLICY_CHARACTERS;

    // One document per row, padded in the statement id so the size COUNTED is the row's
    // own: at the bound, and one and 4096 characters past it. The padding is measured the
    // way the quota counts a document (`measured_key_policy_characters`, whose own rule is
    // unit-tested beside it), so what this suite asserts is the refusal, not the counting.
    let padded = |counted: usize| {
        let empty = json!({
            "Version": "2012-10-17",
            "Statement": [root_administers(), {
                "Sid": "",
                "Effect": "Allow",
                "Principal": {"AWS": account_root()},
                "Action": "kms:DescribeKey",
                "Resource": "*",
            }],
        })
        .to_string();
        let padding = counted.saturating_sub(
            service_com_amazonaws_kms_trentservice::state::measured_key_policy_characters(&empty),
        );
        empty.replace("\"Sid\":\"\"", &format!("\"Sid\":\"{}\"", "p".repeat(padding)))
    };

    for (case, content) in [
        ("content at the quota", quota),
        ("content one character past it", quota + 1),
        ("content well past it", quota + 4_096),
    ] {
        let document = padded(content);
        let measured =
            service_com_amazonaws_kms_trentservice::state::measured_key_policy_characters(
                &document,
            );
        assert_eq!(
            measured, content,
            "case {case:?}: expected a document measuring {content}, got {measured}"
        );
        let (status, payload) = super::harness::call(
            &router,
            REGION,
            "CreateKey",
            &json!({"Description": case, "Policy": &document}),
        )
        .await;
        if content <= quota {
            assert_eq!(
                status, 200,
                "case {case:?}: a document within the quota is attached, got {payload}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} ({payload})"
        );
        assert_eq!(
            error_code(&payload),
            "LimitExceededException",
            "case {case:?}: expected LimitExceededException, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            format!(
                "Keys support only policies up to {quota} characters long in this region. The \
                 supplied policy was {content} characters long."
            ),
            "case {case:?}: expected the quota's own sentence naming the bound and the size \
             carried"
        );
    }
}
