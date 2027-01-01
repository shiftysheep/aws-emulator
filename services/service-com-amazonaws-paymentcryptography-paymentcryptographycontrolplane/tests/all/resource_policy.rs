// SPDX-License-Identifier: CC0-1.0

//! A key's resource-based policy, end to end over the wire: `PutResourcePolicy`,
//! `GetResourcePolicy` and `DeleteResourcePolicy`.
//!
//! Every call goes through the real `MultiServiceRouter` (`POST /` with
//! `X-Amz-Target: PaymentCryptographyControlPlane.<Op>`, awsJson1_0) and the
//! modelled-constraint walk, through the same harness `key_lifecycle` uses, so what these
//! tests assert is what a signed SDK request observes.
//!
//! The rules under test:
//!
//! * a key carries ONE resource-based policy, attached to that key's stored record: an
//!   attach replaces whatever document was there, and the read answers exactly the stored
//!   text — in the layout an attached policy is reported in, so the document is
//!   re-serialized rather than echoed and re-attaching what was read changes nothing;
//! * a key no call has attached a policy to reports the empty document rather than
//!   refusing the read: the read refuses only an ARN that names no key;
//! * a removal removes: once `DeleteResourcePolicy` has run, the key carries no policy at
//!   all, so every later read reports that same empty document and a later attach starts
//!   from nothing;
//! * a read taken at any point of a key's policy history reports the document the last
//!   ACCEPTED mutation left — the empty document once that was a removal, and whatever was
//!   attached before a refused attach, since a refused attach writes nothing;
//! * a removal reaches ONE record and only its policy element: every other key still
//!   carries the document it was attached, and the named key's own record — its attributes,
//!   its state, its timestamps, its tags — is what it was before the removal;
//! * a document that would grant access to a principal nobody named is refused with
//!   `PublicPolicyException` and nothing is written — a grant reaches everybody when its
//!   principal element names the wildcard (bare or under any principal type) or excludes a
//!   named set, unless a condition binds the request to a caller something names;
//! * a text that is not a policy document this service attaches is refused with
//!   `ValidationException`, and an ARN naming no key with `ResourceNotFoundException`;
//! * and — the other policy that decides a call, the CALLER's own identity-based one — every
//!   operation is decided at the IAM layer before it reads or writes anything: see
//!   `identity_authorization` at the end of this file, which mounts IAM and STS beside this
//!   service so the documents it reads are the ones those services wrote.
//!
//! Each case is a row of a table spanning what those rules generalise over: the form of the
//! principal element, the effect, how many statements a document carries, the whitespace it
//! was submitted with, which condition narrows a wildcard, and which clause a refused
//! document breaks.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::state::{
    key_arn, NO_POLICY_DOCUMENT, PUBLIC_POLICY_MESSAGE,
};
use service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::ComAmazonawsPaymentcryptographyPaymentcryptographycontrolplaneState as KeyStore;

use crate::key_lifecycle::{call, error_code, ok_call, router_with_engine, string, REGION};

/// One `CreateKey` body: a symmetric data-encryption key. The rules under test are about a
/// key's policy rather than about one algorithm, so every case uses the same key kind.
fn create_key_body() -> Value {
    json!({
        "KeyAttributes": {
            "KeyUsage": "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
            "KeyClass": "SYMMETRIC_KEY",
            "KeyAlgorithm": "AES_128",
            "KeyModesOfUse": {"Encrypt": true, "Decrypt": true},
        },
        "Exportable": true,
    })
}

/// Create one key and answer its `KeyArn`.
async fn create_key(router: &MultiServiceRouter) -> String {
    let created = ok_call(router, "CreateKey", &create_key_body()).await;
    let key = created.get("Key").expect("CreateKey answers a Key");
    string(key, "KeyArn").to_string()
}

/// One `CreateKey` body carrying `tags`, so what a removal leaves of the rest of the same
/// stored record is observable rather than only the policy element being checked.
fn create_key_body_with_tags(tags: &[(&str, &str)]) -> Value {
    let mut body = create_key_body();
    body["Tags"] = Value::Array(
        tags.iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    );
    body
}

/// Create one key carrying `tags` and answer its `KeyArn`.
async fn create_tagged_key(router: &MultiServiceRouter, tags: &[(&str, &str)]) -> String {
    let created = ok_call(router, "CreateKey", &create_key_body_with_tags(tags)).await;
    let key = created.get("Key").expect("CreateKey answers a Key");
    string(key, "KeyArn").to_string()
}

/// Every tag `ListTagsForResource` reports for `arn`, as the set the key holds them as.
async fn tags_of(router: &MultiServiceRouter, case: &str, arn: &str) -> BTreeMap<String, String> {
    let page = ok_call(router, "ListTagsForResource", &json!({"ResourceArn": arn})).await;
    page.get("Tags")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: expected a Tags list, got {page}"))
        .iter()
        .map(|tag| {
            (
                string(tag, "Key").to_string(),
                string(tag, "Value").to_string(),
            )
        })
        .collect()
}

/// A one-statement document carrying `statement`.
fn policy(statement: &str) -> String {
    document(&[statement])
}

/// A document carrying `statements`, in the order given.
fn document(statements: &[&str]) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{}]}}",
        statements.join(",")
    )
}

/// The layout an attached policy is reported in — the one rendering shared by every
/// emulated service that attaches a policy document
/// (`::service_common::iam_policy::canonical_document`), which is what the handler stores.
fn reported(submitted: &str) -> String {
    ::service_common::iam_policy::canonical_document(submitted)
}

/// The policy the engine actually holds for `arn`, so a response is never richer than the
/// record it came from.
fn stored_policy(engine: &Arc<engine::InMemoryEngine>, case: &str, arn: &str) -> Option<String> {
    let store = engine.state::<KeyStore>();
    let guard = store.lock();
    guard
        .keys
        .get(arn)
        .unwrap_or_else(|| panic!("case {case}: no key stored under {arn}"))
        .resource_policy
        .clone()
}

/// A call that must be refused with the modelled error class `code`.
async fn refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    code: &str,
) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert!(
        (400..500).contains(&status),
        "case {case}: expected {operation} to refuse with a client status, got {status} {parsed}"
    );
    assert_eq!(
        error_code(&parsed),
        code,
        "case {case}: expected {code}, got {status} {parsed}"
    );
    parsed
}

/// Documents this service attaches: the rows differ in the form of the principal element
/// (a named account, a list of them, a service principal, a wildcard narrowed by a
/// condition), the effect, how many statements the document carries and the whitespace it
/// was submitted with.
fn attachable_documents() -> Vec<(&'static str, String)> {
    vec![
        (
            "one named account",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"},\"Resource\":\"*\"}",
            ),
        ),
        (
            "two named accounts and every action of this service",
            policy(
                "{\"Sid\":\"cross-account\",\"Effect\":\"Allow\",\
                 \"Action\":\"payment-cryptography:*\",\
                 \"Principal\":{\"AWS\":[\"arn:aws:iam::000000000000:root\",\
                 \"arn:aws:iam::000000000001:root\"]},\"Resource\":\"*\"}",
            ),
        ),
        (
            "a service principal and a list of actions",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":[\"payment-cryptography:GenerateMac\",\
                 \"payment-cryptography:VerifyMac\"],\
                 \"Principal\":{\"Service\":\"events.amazonaws.com\"}}",
            ),
        ),
        (
            "an allow beside an explicit deny",
            document(&[
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:*\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}",
                "{\"Effect\":\"Deny\",\"Action\":\"payment-cryptography:DeleteKey\",\
                 \"Principal\":\"*\"}",
            ]),
        ),
        (
            "a wildcard principal narrowed to one organization",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"*\",\"Condition\":{\"StringEquals\":\
                 {\"aws:PrincipalOrgID\":\"o-abc123\"}}}",
            ),
        ),
        (
            "a wildcard principal narrowed to one account",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":{\"AWS\":\"*\"},\"Condition\":{\"StringEquals\":\
                 {\"aws:PrincipalAccount\":\"000000000000\"}}}",
            ),
        ),
        (
            "the legacy policy language version, with one statement object",
            "{\"Version\":\"2008-10-17\",\"Id\":\"one\",\"Statement\":\
             {\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
             \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}}"
                .to_string(),
        ),
        (
            "the same document submitted with newlines and indentation",
            "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \
             \"Effect\": \"Allow\",\n      \"Action\": \"payment-cryptography:DecryptData\",\n      \
             \"Principal\": { \"AWS\": \"arn:aws:iam::000000000000:root\" }\n    }\n  ]\n}"
                .to_string(),
        ),
    ]
}

#[tokio::test]
async fn an_attached_policy_is_the_one_document_every_read_reports() {
    let (router, engine) = router_with_engine();
    let arn = create_key(&router).await;

    // Before any attach the key carries no policy of its own, and the read says so with
    // the empty document rather than refusing.
    let empty = ok_call(&router, "GetResourcePolicy", &json!({"ResourceArn": arn})).await;
    assert_eq!(
        string(&empty, "Policy"),
        NO_POLICY_DOCUMENT,
        "a key no call has attached a policy to reports the empty document, got {empty}"
    );
    assert_eq!(
        stored_policy(&engine, "a key with no attached policy", &arn),
        None,
        "a read attaches nothing"
    );

    for (case, document) in attachable_documents() {
        let expected = reported(&document);
        let put = ok_call(
            &router,
            "PutResourcePolicy",
            &json!({"ResourceArn": arn, "Policy": document}),
        )
        .await;
        assert_eq!(
            string(&put, "ResourceArn"),
            arn,
            "case {case}: the attach names the key it wrote to, got {put}"
        );
        assert_eq!(
            string(&put, "Policy"),
            expected,
            "case {case}: expected the attached document, got {put}"
        );

        // The read answers the one stored document, and the store holds exactly that: a
        // replace leaves no trace of the policy the key carried before.
        let got = ok_call(
            &router,
            "GetResourcePolicy",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            string(&got, "Policy"),
            expected,
            "case {case}: expected the read to answer the attached document, got {got}"
        );
        assert_eq!(
            string(&got, "ResourceArn"),
            arn,
            "case {case}: the read names the key, got {got}"
        );
        assert_eq!(
            stored_policy(&engine, case, &arn).as_deref(),
            Some(expected.as_str()),
            "case {case}: the response must come from the stored record"
        );

        // Re-attaching what the read answered changes nothing: the reported layout is the
        // layout a document is stored in, so the round trip is idempotent.
        let again = ok_call(
            &router,
            "PutResourcePolicy",
            &json!({"ResourceArn": arn, "Policy": expected}),
        )
        .await;
        assert_eq!(
            string(&again, "Policy"),
            expected,
            "case {case}: re-attaching the reported document answers it unchanged, got {again}"
        );
    }

    // The empty document is what "no policy" is REPORTED as, not a document a caller may
    // attach: it declares no statement, so attaching it is refused and the policy the key
    // carries is left alone.
    let held = reported(
        &attachable_documents()
            .into_iter()
            .next()
            .expect("the table is not empty")
            .1,
    );
    ok_call(
        &router,
        "PutResourcePolicy",
        &json!({"ResourceArn": arn, "Policy": held}),
    )
    .await;
    refused(
        &router,
        "the empty document",
        "PutResourcePolicy",
        &json!({"ResourceArn": arn, "Policy": NO_POLICY_DOCUMENT}),
        "ValidationException",
    )
    .await;
    assert_eq!(
        stored_policy(&engine, "the empty document", &arn).as_deref(),
        Some(held.as_str()),
        "a refused attach leaves the policy the key had"
    );
}

/// Documents that would open the key to a principal nobody named: the rows differ in the
/// form the wildcard takes, whether it is reached through the negated principal element,
/// which statement of the document is the public one, and which condition fails to narrow
/// it to a named caller.
fn public_documents() -> Vec<(&'static str, String)> {
    vec![
        (
            "a bare wildcard principal",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"*\",\"Resource\":\"*\"}",
            ),
        ),
        (
            "the wildcard under a principal type",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:*\",\
                 \"Principal\":{\"AWS\":\"*\"}}",
            ),
        ),
        (
            "the wildcard among a type's identifiers",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":{\"AWS\":[\"arn:aws:iam::000000000000:root\",\"*\"]}}",
            ),
        ),
        (
            "everyone outside a named set",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"NotPrincipal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}",
            ),
        ),
        (
            "a public second statement beside a narrow first one",
            document(&[
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}",
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:EncryptData\",\
                 \"Principal\":\"*\"}",
            ]),
        ),
        (
            "a condition on something that is not the caller",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"*\",\"Condition\":{\"StringEquals\":\
                 {\"aws:ResourceAccount\":\"000000000000\"}}}",
            ),
        ),
        (
            "a condition that says only what the caller is NOT",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"*\",\"Condition\":{\"StringNotEquals\":\
                 {\"aws:PrincipalAccount\":\"000000000001\"}}}",
            ),
        ),
        (
            "a caller condition accepting every value",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"*\",\"Condition\":{\"StringLike\":\
                 {\"aws:PrincipalArn\":\"*\"}}}",
            ),
        ),
        (
            "a condition naming an address range rather than a caller",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"*\",\"Condition\":{\"IpAddress\":\
                 {\"aws:SourceIp\":\"198.51.100.0/24\"}}}",
            ),
        ),
    ]
}

#[tokio::test]
async fn a_policy_that_would_grant_public_access_is_refused_and_stores_nothing() {
    let (router, engine) = router_with_engine();
    let arn = create_key(&router).await;

    // A policy the key really carries, so a refused attach is observably a no-op rather
    // than a write onto an empty slot.
    let (held_case, held) = attachable_documents()
        .into_iter()
        .next()
        .expect("the table is not empty");
    ok_call(
        &router,
        "PutResourcePolicy",
        &json!({"ResourceArn": arn, "Policy": held}),
    )
    .await;
    let held = reported(&held);

    for (case, document) in public_documents() {
        let parsed = refused(
            &router,
            case,
            "PutResourcePolicy",
            &json!({"ResourceArn": arn, "Policy": document}),
            "PublicPolicyException",
        )
        .await;
        assert_eq!(
            parsed.get("Message").and_then(Value::as_str),
            Some(PUBLIC_POLICY_MESSAGE),
            "case {case}: expected the public-policy sentence, got {parsed}"
        );
        assert_eq!(
            stored_policy(&engine, case, &arn).as_deref(),
            Some(held.as_str()),
            "case {case}: a refused attach leaves the policy the key had"
        );
        let got = ok_call(
            &router,
            "GetResourcePolicy",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            string(&got, "Policy"),
            held,
            "case {case}: the read still answers the policy that was attached, got {got}"
        );
    }

    // The same holds for a key no call has attached a policy to: a refused attach does not
    // write one, so the read still reports the empty document.
    let fresh = create_key(&router).await;
    for (case, document) in public_documents() {
        refused(
            &router,
            case,
            "PutResourcePolicy",
            &json!({"ResourceArn": fresh, "Policy": document}),
            "PublicPolicyException",
        )
        .await;
        assert_eq!(
            stored_policy(&engine, case, &fresh),
            None,
            "case {case}: a refused attach stores no policy"
        );
        let got = ok_call(
            &router,
            "GetResourcePolicy",
            &json!({"ResourceArn": fresh}),
        )
        .await;
        assert_eq!(
            string(&got, "Policy"),
            NO_POLICY_DOCUMENT,
            "case {case}: the key still carries no policy, got {got}"
        );
    }

    assert_eq!(
        held_case, "one named account",
        "the held document is the first row of the attachable table"
    );
}

#[tokio::test]
async fn a_text_that_is_not_a_policy_this_service_attaches_is_refused() {
    let (router, engine) = router_with_engine();
    let arn = create_key(&router).await;

    // The rows differ in the clause the document breaks: it is not a JSON object, it
    // carries a member the policy language does not define, it declares no statement or no
    // version the language defines, it names an action the language cannot read, or a
    // statement names no principal — which is the element a resource policy exists to
    // state.
    let documents: Vec<(&str, String)> = vec![
        ("not JSON at all", "this is not a policy".to_string()),
        (
            "a JSON array rather than an object",
            "[{\"Effect\":\"Allow\"}]".to_string(),
        ),
        (
            "a member the language does not define",
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statements\":[\
                 {{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":\"{}\"}}]}}",
                "arn:aws:iam::000000000000:root"
            ),
        ),
        (
            "no statement element",
            "{\"Version\":\"2012-10-17\"}".to_string(),
        ),
        (
            "an empty statement list",
            "{\"Version\":\"2012-10-17\",\"Statement\":[]}".to_string(),
        ),
        (
            "no version string",
            "{\"Statement\":[{\"Effect\":\"Allow\",\
             \"Action\":\"payment-cryptography:DecryptData\",\
             \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}]}"
                .to_string(),
        ),
        (
            "a policy language version that does not exist",
            "{\"Version\":\"2525-01-01\",\"Statement\":[{\"Effect\":\"Allow\",\
             \"Action\":\"payment-cryptography:DecryptData\",\
             \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}]}"
                .to_string(),
        ),
        (
            "an action the language cannot read",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"decrypt some data\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}",
            ),
        ),
        (
            "a statement naming no principal",
            policy(
                "{\"Effect\":\"Allow\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Resource\":\"*\"}",
            ),
        ),
        (
            "a statement with no effect the language defines",
            policy(
                "{\"Effect\":\"Maybe\",\"Action\":\"payment-cryptography:DecryptData\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}",
            ),
        ),
        (
            "a statement naming no action",
            policy(
                "{\"Effect\":\"Allow\",\
                 \"Principal\":{\"AWS\":\"arn:aws:iam::000000000000:root\"}}",
            ),
        ),
    ];

    for (case, document) in documents {
        let parsed = refused(
            &router,
            case,
            "PutResourcePolicy",
            &json!({"ResourceArn": arn, "Policy": document}),
            "ValidationException",
        )
        .await;
        assert!(
            parsed
                .get("message")
                .or_else(|| parsed.get("Message"))
                .and_then(Value::as_str)
                .is_some_and(|message| !message.is_empty()),
            "case {case}: the refusal says what the document failed to be, got {parsed}"
        );
        assert_eq!(
            stored_policy(&engine, case, &arn),
            None,
            "case {case}: a refused attach stores no policy"
        );
    }
}

#[tokio::test]
async fn a_removed_policy_leaves_the_key_with_the_empty_document() {
    let (router, engine) = router_with_engine();

    // The rows differ along what the removal rule generalises over: which document was
    // attached before it (every form the attachable table spans), and whether anything
    // was attached at all — the last row removes from a key no call has attached a policy
    // to, which is the same end state reached from a different start.
    let mut rows: Vec<(&str, Option<String>)> = attachable_documents()
        .into_iter()
        .map(|(case, document)| (case, Some(document)))
        .collect();
    rows.push(("no policy attached at all", None));

    for (case, document) in rows {
        let arn = create_key(&router).await;
        if let Some(document) = &document {
            ok_call(
                &router,
                "PutResourcePolicy",
                &json!({"ResourceArn": arn, "Policy": document}),
            )
            .await;
        }

        let removed = ok_call(
            &router,
            "DeleteResourcePolicy",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            removed,
            json!({}),
            "case {case}: the removal is acknowledged with an empty body, got {removed}"
        );

        // The key really carries no policy afterwards: the record holds none, and the
        // read reports the document a key with no policy is reported with rather than the
        // one that was attached.
        assert_eq!(
            stored_policy(&engine, case, &arn),
            None,
            "case {case}: the removal must clear the stored document"
        );
        let got = ok_call(&router, "GetResourcePolicy", &json!({"ResourceArn": arn})).await;
        assert_eq!(
            string(&got, "Policy"),
            NO_POLICY_DOCUMENT,
            "case {case}: a key whose policy was removed reports the empty document, got {got}"
        );

        // Removing again changes nothing, and a later attach is attached to a key that
        // carries nothing — so the removal is a removal rather than a flag.
        ok_call(
            &router,
            "DeleteResourcePolicy",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            stored_policy(&engine, case, &arn),
            None,
            "case {case}: a second removal leaves the key with no policy"
        );
        let attachable = attachable_documents()
            .into_iter()
            .next()
            .expect("the table is not empty")
            .1;
        let reattached = ok_call(
            &router,
            "PutResourcePolicy",
            &json!({"ResourceArn": arn, "Policy": attachable}),
        )
        .await;
        assert_eq!(
            string(&reattached, "Policy"),
            reported(&attachable),
            "case {case}: a key whose policy was removed takes a new one, got {reattached}"
        );
    }

    // A well-formed `KeyArn` that names no key is the not-found class, naming the ARN the
    // request carried — the one refusal this operation models for an ARN it cannot
    // resolve.
    let unknown = key_arn(REGION, "zzzzzzzzzzzzzzzz");
    let parsed = refused(
        &router,
        "an ARN naming no key",
        "DeleteResourcePolicy",
        &json!({"ResourceArn": unknown}),
        "ResourceNotFoundException",
    )
    .await;
    assert_eq!(
        parsed.get("ResourceId").and_then(Value::as_str),
        Some(unknown.as_str()),
        "DeleteResourcePolicy: the refusal names the resource that was not found, got {parsed}"
    );
}

#[tokio::test]
async fn the_policy_operations_name_the_resource_that_was_not_found() {
    let (router, engine) = router_with_engine();
    let arn = create_key(&router).await;

    // A well-formed `KeyArn` (its pattern and 70..150 length are modelled) that names no
    // key: both operations of this slice answer the not-found class for it, naming the ARN
    // the request carried.
    let unknown = key_arn(REGION, "zzzzzzzzzzzzzzzz");
    let attachable = attachable_documents()
        .into_iter()
        .next()
        .expect("the table is not empty")
        .1;
    for (operation, body) in [
        (
            "PutResourcePolicy",
            json!({"ResourceArn": unknown, "Policy": attachable}),
        ),
        ("GetResourcePolicy", json!({"ResourceArn": unknown})),
    ] {
        let parsed = refused(
            &router,
            "an ARN naming no key",
            operation,
            &body,
            "ResourceNotFoundException",
        )
        .await;
        assert_eq!(
            parsed.get("ResourceId").and_then(Value::as_str),
            Some(unknown.as_str()),
            "{operation}: the refusal names the resource that was not found, got {parsed}"
        );
    }

    // A key that exists and that no call has attached a policy to: the read answers the
    // empty document rather than refusing, and reading it writes nothing.
    let got = ok_call(&router, "GetResourcePolicy", &json!({"ResourceArn": arn})).await;
    assert_eq!(
        string(&got, "Policy"),
        NO_POLICY_DOCUMENT,
        "a key with no attached policy reports the empty document, got {got}"
    );
    assert_eq!(
        stored_policy(&engine, "a key carrying no attached policy", &arn),
        None,
        "a read attaches nothing"
    );
}

/// The tag every key below carries, so the removal can be checked against the rest of the
/// record it wrote to.
const OWNER_TAG: &str = "owner";

#[tokio::test]
async fn a_removal_clears_only_the_policy_of_the_key_it_names() {
    let (router, engine) = router_with_engine();

    // One key per row: the rows differ along what the removal rule generalises over — the
    // form of the document each key carries (every form the attachable table spans) and,
    // in the last row, a key no call has attached a policy to. Each key is tagged with its
    // own value, so what the removal left of the rest of that key's record is observable.
    let mut rows: Vec<(&str, Option<String>)> = attachable_documents()
        .into_iter()
        .map(|(case, document)| (case, Some(document)))
        .collect();
    rows.push(("no policy attached at all", None));

    // (case, key ARN, the tag value that key carries, the document it holds now).
    let mut keys: Vec<(&str, String, String, Option<String>)> = Vec::new();
    for (index, (case, document)) in rows.into_iter().enumerate() {
        let tag_value = format!("key-{index:03}");
        let arn = create_tagged_key(&router, &[(OWNER_TAG, tag_value.as_str())]).await;
        let held = match &document {
            Some(document) => {
                ok_call(
                    &router,
                    "PutResourcePolicy",
                    &json!({"ResourceArn": arn, "Policy": document}),
                )
                .await;
                Some(reported(document))
            }
            None => None,
        };
        keys.push((case, arn, tag_value, held));
    }

    let arns: Vec<String> = keys.iter().map(|(_, arn, _, _)| arn.clone()).collect();
    for (index, arn) in arns.iter().enumerate() {
        let (case, _, tag_value, _) = keys[index].clone();

        // The key's record as it stands before the removal, read back through the one
        // reader of a key: every member of it but the policy must survive the removal.
        let before = ok_call(&router, "GetKey", &json!({"KeyIdentifier": arn})).await;

        ok_call(
            &router,
            "DeleteResourcePolicy",
            &json!({"ResourceArn": arn}),
        )
        .await;
        keys[index].3 = None;

        // Every key answers the document it is holding now: the removal reached exactly
        // the record it named, so a key it did not name still carries what was attached to
        // it — and a key whose policy an earlier round removed still carries none.
        for (other_case, other_arn, _, held) in &keys {
            let stored = stored_policy(&engine, other_case, other_arn);
            assert_eq!(
                stored.as_deref(),
                held.as_deref(),
                "case {case:?} removing {arn}: expected {other_case:?} to hold \
                 {held:?}, got {stored:?}"
            );
            let got = ok_call(
                &router,
                "GetResourcePolicy",
                &json!({"ResourceArn": other_arn}),
            )
            .await;
            assert_eq!(
                string(&got, "Policy"),
                held.as_deref().unwrap_or(NO_POLICY_DOCUMENT),
                "case {case:?} removing {arn}: expected {other_case:?} to report \
                 {held:?}, got {got}"
            );
        }

        // The removal removes the policy and nothing else of the key it wrote to: the key
        // record reads back unchanged and the tags it held are still held.
        let after = ok_call(&router, "GetKey", &json!({"KeyIdentifier": arn})).await;
        assert_eq!(
            after.get("Key"),
            before.get("Key"),
            "case {case:?}: expected the key record unchanged by the removal, got {after}"
        );
        let tags = tags_of(&router, case, arn).await;
        let expected: BTreeMap<String, String> =
            BTreeMap::from([(OWNER_TAG.to_string(), tag_value.clone())]);
        assert_eq!(
            tags, expected,
            "case {case:?}: expected the tags {expected:?} to survive the removal, got {tags:?}"
        );
    }
}

/// One step of a policy script: what a call asks of one key's resource-based policy.
#[derive(Debug, Clone, Copy)]
enum PolicyStep {
    /// Attach the document at this position of [`attachable_documents`].
    Attach(usize),
    /// Attach a document this service refuses, with the modelled error class it earns —
    /// nothing is written, so this is not a mutation.
    RefusedAttach(&'static str, &'static str),
    /// Remove whatever document the key carries.
    Remove,
}

/// A document whose grant reaches every principal: refused, so it never becomes the
/// document a read reports.
const PUBLIC_DOCUMENT: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Action\":\"payment-cryptography:DecryptData\",\"Principal\":\"*\",\"Resource\":\"*\"}]}";

/// A text that is not a policy document at all: refused for a different clause than
/// [`PUBLIC_DOCUMENT`], and equally not a mutation.
const UNPARSEABLE_DOCUMENT: &str = "this is not a policy";

#[tokio::test]
async fn the_read_reports_the_document_the_last_accepted_mutation_left() {
    let (router, engine) = router_with_engine();
    let documents = attachable_documents();

    // The rows differ along what the rule generalises over: how many mutations one key has
    // seen, in which order, and whether a call was accepted at all — so a read taken at
    // any point of a key's policy history is checked against the document the last
    // ACCEPTED mutation left it, which is the empty document once a removal was the last.
    let scripts: [(&str, &[PolicyStep]); 9] = [
        ("a removal before anything was attached", &[PolicyStep::Remove]),
        (
            "one attach then its removal",
            &[PolicyStep::Attach(0), PolicyStep::Remove],
        ),
        (
            "an attach replaced by another, then removed",
            &[
                PolicyStep::Attach(1),
                PolicyStep::Attach(3),
                PolicyStep::Remove,
            ],
        ),
        (
            "a removal followed by a fresh attach",
            &[
                PolicyStep::Attach(2),
                PolicyStep::Remove,
                PolicyStep::Attach(4),
            ],
        ),
        (
            "a public document refused after a removal",
            &[
                PolicyStep::Attach(5),
                PolicyStep::Remove,
                PolicyStep::RefusedAttach(PUBLIC_DOCUMENT, "PublicPolicyException"),
            ],
        ),
        (
            "an unparseable document refused after a removal",
            &[
                PolicyStep::Attach(6),
                PolicyStep::Remove,
                PolicyStep::RefusedAttach(UNPARSEABLE_DOCUMENT, "ValidationException"),
            ],
        ),
        (
            "a refused attach while a document is attached",
            &[
                PolicyStep::Attach(7),
                PolicyStep::RefusedAttach(PUBLIC_DOCUMENT, "PublicPolicyException"),
                PolicyStep::Remove,
            ],
        ),
        (
            "three rounds of attach and removal",
            &[
                PolicyStep::Attach(0),
                PolicyStep::Remove,
                PolicyStep::Attach(1),
                PolicyStep::Remove,
                PolicyStep::Attach(2),
                PolicyStep::Remove,
            ],
        ),
        (
            "two removals before the first attach",
            &[
                PolicyStep::Remove,
                PolicyStep::Remove,
                PolicyStep::Attach(3),
                PolicyStep::Remove,
                PolicyStep::Attach(0),
            ],
        ),
    ];

    for (case, script) in scripts {
        let arn = create_key(&router).await;
        // What the last accepted mutation left: `None` is a key carrying no policy at all.
        let mut held: Option<String> = None;

        for (position, step) in script.iter().enumerate() {
            match step {
                PolicyStep::Attach(index) => {
                    let (_, document) = &documents[*index];
                    ok_call(
                        &router,
                        "PutResourcePolicy",
                        &json!({"ResourceArn": arn, "Policy": document}),
                    )
                    .await;
                    held = Some(reported(document));
                }
                PolicyStep::RefusedAttach(document, code) => {
                    refused(
                        &router,
                        case,
                        "PutResourcePolicy",
                        &json!({"ResourceArn": arn, "Policy": document}),
                        code,
                    )
                    .await;
                }
                PolicyStep::Remove => {
                    ok_call(
                        &router,
                        "DeleteResourcePolicy",
                        &json!({"ResourceArn": arn}),
                    )
                    .await;
                    held = None;
                }
            }

            // The record holds exactly what the last accepted mutation left it, and the
            // read reports that — the empty document for a key carrying none, never a
            // document an earlier attach put there.
            let stored = stored_policy(&engine, case, &arn);
            assert_eq!(
                stored.as_deref(),
                held.as_deref(),
                "case {case:?} after step {position} {step:?}: expected the key to hold \
                 {held:?}, got {stored:?}"
            );
            let got = ok_call(&router, "GetResourcePolicy", &json!({"ResourceArn": arn})).await;
            assert_eq!(
                string(&got, "Policy"),
                held.as_deref().unwrap_or(NO_POLICY_DOCUMENT),
                "case {case:?} after step {position} {step:?}: expected the read to report \
                 {held:?}, got {got}"
            );
            assert_eq!(
                string(&got, "ResourceArn"),
                arn,
                "case {case:?} after step {position} {step:?}: expected the read to echo \
                 {arn}, got {got}"
            );
        }
    }
}

/// WHO may call this control plane, decided from the CALLER's own identity-based policies.
///
/// RULE: AWS decides a request at the IAM layer, ahead of the service, so a call is served only
/// where the policies in force on the principal its SigV4 credential names allow
/// `payment-cryptography:<OperationName>` on the resource the request addresses — a key's ARN,
/// an alias's ARN, or the collection ARN for a call that addresses no single one — and a
/// request that WRITES tags is decided with those tags in the condition context and performs
/// this service's tagging action besides its own. Every other call is refused
/// `AccessDeniedException`, naming the principal, the action, that resource and which of IAM's
/// rules withheld the grant, and performs nothing.
///
/// The principals are the real ones: each is made with IAM's and STS's OWN operations over the
/// same engine (`CreateRole` + `PutRolePolicy` + `AssumeRole`), so the documents this service
/// reads are the ones those services wrote.
mod identity_authorization {
    use std::sync::Arc;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::EmulatedService;

    use crate::key_lifecycle::{error_code, REGION, TARGET_PREFIX};

    /// The account this emulator serves, which every ARN and every session ARN carries.
    const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

    /// This service's SigV4 signing name, which routes a request to it, and its IAM action
    /// namespace (`smithy_query(query="service_info")` -> `sigv4Name` / `arnNamespace`).
    const PAYMENT_CRYPTOGRAPHY: &str = "payment-cryptography";

    /// The wire code a request IAM does not permit is refused with, and the status this
    /// service's front door answers every client error of this protocol with.
    const ACCESS_DENIED: &str = "AccessDeniedException";
    const CLIENT_ERROR_STATUS: u16 = 400;

    /// An access key id neither STS nor IAM holds a record of, so it resolves to the account's
    /// own published credential, which no identity policy governs — used for the setup calls
    /// and to read the store back, never as the caller under test.
    const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

    /// The session name every role of these cases is assumed under.
    const SESSION: &str = "pc-gate-probe";

    /// The tag key the request-tag rows condition on, and the two values they pass.
    const TEAM_TAG: &str = "Team";
    const ADMITTED_TEAM: &str = "payments";
    const OTHER_TEAM: &str = "treasury";

    /// This service beside the IAM and STS services the principals are made with, all on ONE
    /// shared engine — the same set `core/router`'s `build_router` assembles, narrowed to what
    /// this rule touches.
    fn emulator() -> MultiServiceRouter {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are the emulator core's business, not this service's: the credential
        // scope routes the request and the access key id names the caller.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                engine,
            ),
        );
        router
    }

    /// A SigV4 `Authorization` header presenting `access_key_id`, scoped to `signing_name`.
    fn authorization(access_key_id: &str, signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=0000"
        )
    }

    /// What one control-plane call answered: the status, the wire error code and the body.
    #[derive(Debug)]
    struct Answer {
        status: u16,
        code: String,
        body: Value,
    }

    impl Answer {
        /// The `Message` the answer carries, or the empty string.
        fn message(&self) -> &str {
            self.body["Message"].as_str().unwrap_or_default()
        }

        /// Whether this answer is the modelled authorization refusal at this service's
        /// client-error status.
        fn refused(&self) -> bool {
            self.code == ACCESS_DENIED && self.status == CLIENT_ERROR_STATUS
        }
    }

    /// One control-plane call over its `awsJson1_0` wire, signed as `access_key_id`.
    async fn control(
        router: &MultiServiceRouter,
        access_key_id: &str,
        operation: &str,
        body: &Value,
    ) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "host",
                format!("controlplane.{PAYMENT_CRYPTOGRAPHY}.{REGION}.amazonaws.com"),
            )
            .header("content-type", "application/x-amz-json-1.0")
            .header(
                "authorization",
                authorization(access_key_id, PAYMENT_CRYPTOGRAPHY),
            )
            .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let body: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
        };
        let code = error_code(&body);
        Answer { status, code, body }
    }

    /// One `awsQuery` call of IAM or STS, made as the account's own credential: the status and
    /// the XML body.
    async fn query(
        router: &MultiServiceRouter,
        service: &str,
        version: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{service}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization(ACCOUNT_KEY, service))
            .body(Bytes::from(body))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).to_string())
    }

    /// Percent-encode a form value the way an awsQuery client does, so a policy document's
    /// braces and quotes survive the round trip.
    fn form_encode(value: &str) -> String {
        let mut encoded = String::with_capacity(value.len());
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
                encoded.push(char::from(byte));
            } else {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
        encoded
    }

    /// The text of the first `<name>…</name>` element of an awsQuery response.
    fn element(body: &str, name: &str) -> String {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = body
            .find(&open)
            .unwrap_or_else(|| panic!("expected a <{name}> element in {body}"))
            + open.len();
        let end = body[start..]
            .find(&close)
            .unwrap_or_else(|| panic!("expected a </{name}> element in {body}"))
            + start;
        body[start..end].to_string()
    }

    /// A `CreateKey` body for one symmetric data-encryption key, optionally carrying `tags`.
    ///
    /// The attribute set is one the service accepts: `TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY`
    /// names a function a block cipher keys, and `AES_128` is a block cipher
    /// (`smithy_query(query="shape",shape="KeyUsage,KeyAlgorithm")`).
    fn create_key_body(tags: &[(&str, &str)]) -> Value {
        let mut body = json!({
            "KeyAttributes": {
                "KeyUsage": "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY",
                "KeyClass": "SYMMETRIC_KEY",
                "KeyAlgorithm": "AES_128",
                "KeyModesOfUse": {"Encrypt": true, "Decrypt": true},
            },
            "Exportable": true,
        });
        if !tags.is_empty() {
            body["Tags"] = Value::Array(
                tags.iter()
                    .map(|(key, value)| json!({"Key": key, "Value": value}))
                    .collect(),
            );
        }
        body
    }

    /// Mint one key as the ACCOUNT's own credential and answer its ARN.
    async fn account_key(router: &MultiServiceRouter) -> String {
        let answer = control(router, ACCOUNT_KEY, "CreateKey", &create_key_body(&[])).await;
        assert_eq!(
            answer.status, 200,
            "setup: CreateKey as the account must succeed, got {answer:?}"
        );
        answer.body["Key"]["KeyArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateKey must answer a KeyArn, got {answer:?}"))
            .to_string()
    }

    /// How many keys the account holds, read as the account's own credential: what shows a
    /// refused create minted nothing.
    async fn key_count(router: &MultiServiceRouter) -> usize {
        let answer = control(router, ACCOUNT_KEY, "ListKeys", &json!({})).await;
        assert_eq!(
            answer.status, 200,
            "setup: ListKeys as the account must succeed, got {answer:?}"
        );
        answer.body["Keys"].as_array().map_or(0, Vec::len)
    }

    /// The tags the account holds for `key_arn`, read as the account's own credential.
    async fn key_tags(router: &MultiServiceRouter, key_arn: &str) -> Vec<(String, String)> {
        let answer = control(
            router,
            ACCOUNT_KEY,
            "ListTagsForResource",
            &json!({"ResourceArn": key_arn}),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "setup: ListTagsForResource as the account must succeed, got {answer:?}"
        );
        answer.body["Tags"]
            .as_array()
            .map(|tags| {
                tags.iter()
                    .map(|tag| {
                        (
                            tag["Key"].as_str().unwrap_or_default().to_string(),
                            tag["Value"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The ARN of the alias `alias_name` in this account and Region, which is the resource an
    /// IAM statement names an alias by.
    fn alias_arn(alias_name: &str) -> String {
        format!("arn:aws:{PAYMENT_CRYPTOGRAPHY}:{REGION}:{ACCOUNT}:{alias_name}")
    }

    /// Create a role carrying `statements` as its inline policy, assume it, and answer the
    /// session access key id with the session ARN STS reports — the principal a refusal names.
    async fn assumed_role(
        router: &MultiServiceRouter,
        role_name: &str,
        statements: Vec<Value>,
    ) -> (String, String) {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let (status, created) = query(
            router,
            "iam",
            "2010-05-08",
            "CreateRole",
            &[("RoleName", role_name), ("AssumeRolePolicyDocument", &trust)],
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreateRole({role_name:?}) must succeed, got {status} with {created}"
        );
        let document = json!({"Version": "2012-10-17", "Statement": statements}).to_string();
        let (status, embedded) = query(
            router,
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", "inline"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: PutRolePolicy({role_name:?}) must succeed, got {status} with {embedded}"
        );
        let (status, assumed) = query(
            router,
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", &format!("arn:aws:iam::{ACCOUNT}:role/{role_name}")),
                ("RoleSessionName", SESSION),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: AssumeRole({role_name:?}) must succeed, got {status} with {assumed}"
        );
        (element(&assumed, "AccessKeyId"), element(&assumed, "Arn"))
    }

    /// One statement allowing `actions` on `resource`.
    fn allow(actions: &[&str], resource: &str) -> Value {
        json!({"Effect": "Allow", "Action": actions, "Resource": resource})
    }

    /// A deny of every action of this service for a request that passes the OTHER team's tag:
    /// the clause tag-on-create governance is written with, decided on the value the request
    /// carries for `aws:RequestTag/<key>`.
    fn deny_of_the_other_teams_tag() -> Value {
        json!({
            "Effect": "Deny",
            "Action": "payment-cryptography:*",
            "Resource": "*",
            "Condition": {"StringEquals": {format!("aws:RequestTag/{TEAM_TAG}"): OTHER_TEAM}},
        })
    }

    /// The action spelling a refusal names.
    fn action(operation: &str) -> String {
        format!("{PAYMENT_CRYPTOGRAPHY}:{operation}")
    }

    /// One row of the tag-on-create table.
    struct TagRow {
        /// What the role this row assumes is granted, in words.
        case: &'static str,
        /// The statements its inline policy carries.
        statements: Vec<Value>,
        /// The tags the create passes.
        tags: Vec<(&'static str, &'static str)>,
        /// The action a refusal must name, or `None` when the create is served.
        refused_action: Option<String>,
    }

    /// RULE: a create that carries tags performs the TAGGING action besides its own, and both
    /// are decided with the tags it passes in the condition context — so a caller granted the
    /// create alone may create an untagged key and nothing else, and a deny conditioned on a
    /// tag value refuses exactly the create that passes it.
    #[tokio::test]
    async fn tag_on_create_is_decided_as_the_tagging_action_too() {
        let router = emulator();
        let tag_action = action("TagResource");
        let create_action = action("CreateKey");

        let rows: Vec<TagRow> = vec![
            TagRow {
                case: "granted nothing of this service",
                statements: vec![allow(&["logs:PutLogEvents"], "*")],
                tags: vec![],
                refused_action: Some(create_action.clone()),
            },
            TagRow {
                case: "granted the create alone, creating no tag",
                statements: vec![allow(&["payment-cryptography:CreateKey"], "*")],
                tags: vec![],
                refused_action: None,
            },
            TagRow {
                case: "granted the create alone, passing a tag",
                statements: vec![allow(&["payment-cryptography:CreateKey"], "*")],
                tags: vec![(TEAM_TAG, ADMITTED_TEAM)],
                refused_action: Some(tag_action.clone()),
            },
            TagRow {
                case: "granted the tagging action alone",
                statements: vec![allow(&["payment-cryptography:TagResource"], "*")],
                tags: vec![(TEAM_TAG, ADMITTED_TEAM)],
                refused_action: Some(create_action.clone()),
            },
            TagRow {
                case: "granted both, passing a tag",
                statements: vec![allow(
                    &[
                        "payment-cryptography:CreateKey",
                        "payment-cryptography:TagResource",
                    ],
                    "*",
                )],
                tags: vec![(TEAM_TAG, ADMITTED_TEAM)],
                refused_action: None,
            },
            TagRow {
                case: "granted both under a deny of another team's tag, passing its own",
                statements: vec![
                    allow(&["payment-cryptography:*"], "*"),
                    deny_of_the_other_teams_tag(),
                ],
                tags: vec![(TEAM_TAG, ADMITTED_TEAM)],
                refused_action: None,
            },
            TagRow {
                case: "granted both under a deny of another team's tag, passing that tag",
                statements: vec![
                    allow(&["payment-cryptography:*"], "*"),
                    deny_of_the_other_teams_tag(),
                ],
                tags: vec![(TEAM_TAG, OTHER_TEAM)],
                refused_action: Some(create_action.clone()),
            },
        ];

        for (index, row) in rows.into_iter().enumerate() {
            let TagRow {
                case,
                statements,
                tags,
                refused_action,
            } = row;
            let (session_key, session_arn) =
                assumed_role(&router, &format!("pc-tag-gate-{index}"), statements).await;
            let before = key_count(&router).await;
            let answer = control(&router, &session_key, "CreateKey", &create_key_body(&tags)).await;

            let Some(expected_action) = refused_action else {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the policies allow the call, expected 200, got {answer:?}"
                );
                let key_arn = answer.body["Key"]["KeyArn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no KeyArn in {answer:?}"))
                    .to_string();
                let expected: Vec<(String, String)> = tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect();
                assert_eq!(
                    key_tags(&router, &key_arn).await,
                    expected,
                    "case {case:?}: the served create must have written the tags it passed"
                );
                assert_eq!(
                    key_count(&router).await,
                    before + 1,
                    "case {case:?}: the served create must have minted exactly one key"
                );
                continue;
            };

            assert!(
                answer.refused(),
                "case {case:?}: expected {ACCESS_DENIED} at {CLIENT_ERROR_STATUS}, got {answer:?}"
            );
            assert!(
                answer.message().contains(&expected_action),
                "case {case:?}: the refusal must name {expected_action}, got {:?}",
                answer.message()
            );
            // The resource a create is judged and reported against is every key of the account
            // and Region, since the key it would mint has no ARN of its own yet.
            assert!(
                answer
                    .message()
                    .contains(&format!("{PAYMENT_CRYPTOGRAPHY}:{REGION}:{ACCOUNT}:key/*")),
                "case {case:?}: the refusal must name the key collection, got {:?}",
                answer.message()
            );
            assert!(
                answer.message().contains(&session_arn),
                "case {case:?}: the refusal must name the principal {session_arn}, got {:?}",
                answer.message()
            );
            assert_eq!(
                key_count(&router).await,
                before,
                "case {case:?}: a refused create must mint no key"
            );
        }
    }

    /// RULE: an alias operation is decided against the ARN of the NAME it asks for, so a grant
    /// scoped to a prefix of names covers the names under it and no others — and a refused
    /// create leaves its name unused, which a later read reports as no alias at all.
    #[tokio::test]
    async fn an_alias_grant_covers_the_names_it_spells_and_no_others() {
        let router = emulator();
        let key_arn = account_key(&router).await;
        let (session_key, session_arn) = assumed_role(
            &router,
            "pc-alias-prefix",
            vec![allow(
                &[
                    "payment-cryptography:CreateAlias",
                    "payment-cryptography:GetAlias",
                ],
                &alias_arn("alias/pc-in-*"),
            )],
        )
        .await;

        // The rows differ along where the name sits relative to the prefix the grant spells.
        let rows: &[(&str, &str, bool)] = &[
            ("a name under the prefix", "alias/pc-in-1", true),
            ("another name under it", "alias/pc-in-team/2", true),
            ("the prefix itself", "alias/pc-in-", true),
            ("a name outside it", "alias/pc-out-1", false),
            ("a name of another family", "alias/other-1", false),
        ];
        for (case, alias_name, granted) in rows {
            let answer = control(
                &router,
                &session_key,
                "CreateAlias",
                &json!({"AliasName": alias_name, "KeyArn": key_arn}),
            )
            .await;
            if *granted {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the grant covers {alias_name}, expected 200, got {answer:?}"
                );
                // Read back through the implemented reader, as the caller the grant covers.
                let read = control(
                    &router,
                    &session_key,
                    "GetAlias",
                    &json!({"AliasName": alias_name}),
                )
                .await;
                assert_eq!(
                    read.body["Alias"]["KeyArn"].as_str(),
                    Some(key_arn.as_str()),
                    "case {case:?}: the stored alias must bind the key it was created with, \
                     got {read:?}"
                );
                continue;
            }

            assert!(
                answer.refused(),
                "case {case:?}: expected {ACCESS_DENIED} at {CLIENT_ERROR_STATUS}, got {answer:?}"
            );
            // The refusal names the resource the way this service reports an alias — the name
            // the request asked for — while the statement it was judged against is written
            // over the alias's whole ARN.
            assert!(
                answer.message().contains(alias_name)
                    && !answer.message().contains(&alias_arn(alias_name))
                    && answer.message().contains(&action("CreateAlias"))
                    && answer.message().contains(&session_arn),
                "case {case:?}: the refusal must name the principal, the action and \
                 {alias_name}, got {:?}",
                answer.message()
            );
            // The refused create took nothing: the name is still free, which the account's own
            // credential sees as no alias at all.
            let read = control(
                &router,
                ACCOUNT_KEY,
                "GetAlias",
                &json!({"AliasName": alias_name}),
            )
            .await;
            assert_eq!(
                read.code, "ResourceNotFoundException",
                "case {case:?}: a refused create must leave the name unused, got {read:?}"
            );
        }
    }

    /// RULE: an explicit `Deny` wins over any `Allow`, and it covers exactly the resource it
    /// names — so a deny scoped to one alias refuses the calls addressed to that alias while
    /// the same caller's calls about every other alias are served.
    #[tokio::test]
    async fn an_explicit_deny_on_one_alias_leaves_the_other_aliases_served() {
        let router = emulator();
        let key_arn = account_key(&router).await;
        let denied_name = "alias/pc-denied";
        let other_name = "alias/pc-allowed";
        let (session_key, _) = assumed_role(
            &router,
            "pc-alias-deny",
            vec![
                allow(&["payment-cryptography:*"], "*"),
                json!({
                    "Effect": "Deny",
                    "Action": "payment-cryptography:DeleteAlias",
                    "Resource": alias_arn(denied_name),
                }),
            ],
        )
        .await;
        for name in [denied_name, other_name] {
            let created = control(
                &router,
                &session_key,
                "CreateAlias",
                &json!({"AliasName": name, "KeyArn": key_arn}),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "setup: creating {name} must succeed, got {created:?}"
            );
        }

        let refused = control(
            &router,
            &session_key,
            "DeleteAlias",
            &json!({"AliasName": denied_name}),
        )
        .await;
        assert!(
            refused.refused(),
            "case the denied alias: expected {ACCESS_DENIED}, got {refused:?}"
        );
        assert!(
            refused.message().contains(denied_name)
                && refused.message().contains(&action("DeleteAlias")),
            "case the denied alias: the refusal must name the action and the alias, got {:?}",
            refused.message()
        );
        // The refused delete removed nothing.
        let still_there = control(
            &router,
            ACCOUNT_KEY,
            "GetAlias",
            &json!({"AliasName": denied_name}),
        )
        .await;
        assert_eq!(
            still_there.status, 200,
            "case the denied alias: a refused delete must leave the alias in place, got \
             {still_there:?}"
        );

        let served = control(
            &router,
            &session_key,
            "DeleteAlias",
            &json!({"AliasName": other_name}),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case another alias: the deny names another resource, expected 200, got {served:?}"
        );
    }

    /// RULE: a call addressed to a key is decided against that KEY's ARN, before the service
    /// resolves it — so a grant scoped to one key covers that key alone, and a caller the
    /// policies do not cover learns nothing about whether the key it named exists.
    #[tokio::test]
    async fn a_key_call_is_decided_against_the_keys_arn_before_it_is_resolved() {
        let router = emulator();
        let granted_key = account_key(&router).await;
        let other_key = account_key(&router).await;
        let never_minted =
            format!("arn:aws:{PAYMENT_CRYPTOGRAPHY}:{REGION}:{ACCOUNT}:key/neverminted00000");
        let (session_key, _) = assumed_role(
            &router,
            "pc-key-scope",
            vec![allow(&["payment-cryptography:GetKey"], &granted_key)],
        )
        .await;

        // The rows differ along which key the request addresses: the one the grant names,
        // another the account holds, and one nobody minted.
        let rows: &[(&str, &str, bool)] = &[
            ("the key the grant names", granted_key.as_str(), true),
            ("another key of the account", other_key.as_str(), false),
            ("a key nobody minted", never_minted.as_str(), false),
        ];
        for (case, identifier, granted) in rows {
            let answer = control(
                &router,
                &session_key,
                "GetKey",
                &json!({"KeyIdentifier": identifier}),
            )
            .await;
            if *granted {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the grant covers this key, expected 200, got {answer:?}"
                );
                assert_eq!(
                    answer.body["Key"]["KeyArn"].as_str(),
                    Some(*identifier),
                    "case {case:?}: the answer must report the key addressed, got {answer:?}"
                );
                continue;
            }
            assert!(
                answer.refused(),
                "case {case:?}: expected {ACCESS_DENIED} at {CLIENT_ERROR_STATUS}, got {answer:?}"
            );
            assert!(
                answer.message().contains(identifier),
                "case {case:?}: the refusal must name the resource it was taken against, got \
                 {:?}",
                answer.message()
            );
            // The refusal says nothing about the key itself, which is what keeps a missing
            // grant from reporting whether the key exists.
            assert!(
                !answer.message().contains("KeyState") && answer.body.get("Key").is_none(),
                "case {case:?}: a refused read must report nothing of the key, got {answer:?}"
            );
        }
    }

    /// RULE: the resource a refusal NAMES is the one the REQUEST addressed, in the
    /// `<type>/<id>` resource-portion form this service reports a resource in — never the
    /// pattern the decision happened to be taken over, which is a policy's shape and not the
    /// subject of the call. An operator reading the denial can then tell WHICH resource was
    /// denied.
    ///
    /// The rows span the mechanisms of `ImportKey`'s key-material union that name a key: each
    /// names its key through a different member, and the refusal names that member's own
    /// resource.
    #[tokio::test]
    async fn an_import_refusal_names_the_key_the_request_addressed() {
        let router = emulator();
        let wrapping = account_key(&router).await;
        let authority = account_key(&router).await;
        // The resource portion of each: what the service reports for a key, the way it
        // reports `alias/<name>` for an alias.
        let wrapping_resource = wrapping
            .rsplit(':')
            .next()
            .expect("a KeyArn carries a resource portion")
            .to_string();
        let authority_resource = authority
            .rsplit(':')
            .next()
            .expect("a KeyArn carries a resource portion")
            .to_string();
        // A role that may call this service and may NOT import a key.
        let (session_key, session_arn) = assumed_role(
            &router,
            "pc-import-scope",
            vec![allow(&["payment-cryptography:CreateAlias"], "*")],
        )
        .await;
        // A block of the form the modelled `Tr31WrappedKeyBlock` admits: the call is refused
        // at the permission check, ahead of any material being read.
        let block = format!("D0144D0AB00E0000{}", "FEDCBA9876543210".repeat(8));
        let certificate = "-----BEGIN CERTIFICATE-----\nMA==\n-----END CERTIFICATE-----";

        // (case, the key material the request carries, the resource the refusal must name)
        let rows: Vec<(&str, Value, &str)> = vec![
            (
                "a TR-31 key block naming its wrapping key",
                json!({"Tr31KeyBlock": {
                    "WrappingKeyIdentifier": wrapping,
                    "WrappedKeyBlock": block,
                }}),
                wrapping_resource.as_str(),
            ),
            (
                "an AS 2805 key cryptogram naming its wrapping key",
                json!({"As2805KeyCryptogram": {
                    "As2805KeyVariant": "TERMINAL_MAJOR_KEY_VARIANT_00",
                    "KeyModesOfUse": {"Wrap": true, "Unwrap": true},
                    "KeyAlgorithm": "TDES_3KEY",
                    "Exportable": false,
                    "WrappingKeyIdentifier": wrapping,
                    "WrappedKeyCryptogram": "0123456789ABCDEF",
                }}),
                wrapping_resource.as_str(),
            ),
            (
                "a trusted certificate naming its certificate authority",
                json!({"TrustedCertificatePublicKey": {
                    "KeyAttributes": {
                        "KeyUsage": "TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE",
                        "KeyClass": "PUBLIC_KEY",
                        "KeyAlgorithm": "RSA_2048",
                        "KeyModesOfUse": {"Verify": true},
                    },
                    "PublicKeyCertificate": certificate,
                    "CertificateAuthorityPublicKeyIdentifier": authority,
                }}),
                authority_resource.as_str(),
            ),
        ];

        for (case, key_material, named) in &rows {
            let answer = control(
                &router,
                &session_key,
                "ImportKey",
                &json!({"KeyMaterial": key_material}),
            )
            .await;
            assert!(
                answer.refused(),
                "case {case:?}: expected {ACCESS_DENIED} at {CLIENT_ERROR_STATUS}, got {answer:?}"
            );
            assert_eq!(
                answer.message(),
                format!(
                    "User: {session_arn} is not authorized to perform: \
                     {PAYMENT_CRYPTOGRAPHY}:ImportKey on resource: {named} because no \
                     identity-based policy allows the {PAYMENT_CRYPTOGRAPHY}:ImportKey action"
                ),
                "case {case:?}: the refusal must name the resource the request addressed, got \
                 {answer:?}"
            );
        }

        // Nothing was imported: the account still holds the two setup keys alone.
        assert_eq!(
            key_count(&router).await,
            2,
            "a refused import must store no key"
        );
    }
}
