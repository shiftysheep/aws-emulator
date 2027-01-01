// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the refusal of a request a document explicitly denied, over the
//! awsJson1_1 wire.
//!
//! RULE: an `AccessDeniedException` this service raises because a document in force states an
//! explicit `Deny` carries the sentence naming the calling principal, the `kms:` action asked
//! and the ARN of the resource addressed, CLOSED by the clause naming the kind of document
//! that denied it — and the sentence ENDS on that clause, with no sentence-terminating stop
//! after it, exactly as every sibling refusal of its family ends on its own closing clause
//! ("because no identity-based policy allows the … action" and its siblings). A client that
//! matches, de-duplicates or logs the sentence compares it byte for byte, so one extra
//! character is a different message.
//!
//! The rows differ along what the rule generalises over: WHICH document carried the `Deny`
//! (the resource-based key policy, the principal's own identity-based documents, the session
//! policy the credential was minted with), which `kms:` action it withheld (`Decrypt`,
//! `Encrypt`, `GenerateDataKey`, `CreateGrant` — the recorded cases are two of these), which
//! kind of credential asked (an IAM user's long-term key, an assumed-role session, a
//! federated-user session) and what the request addressed (one key, and an operation that
//! names no key at all, which is judged against the service wildcard).
//!
//! The decision is the real one: the principals, their documents and the scopes below are
//! made with IAM's and STS's OWN operations over the same engine, through the harness
//! `tests/all/grant_authorization.rs` holds.

use serde_json::{json, Value};

use super::grant_authorization::{
    account_root_statement, assert_denied, identity_allow, policy, Emulator, ACCOUNT_KEY,
};
use super::harness::{b64, error_message, text, REGION};
use super::key_policy_deny_scope::deny_to;
use super::session_scope_authorization::{federated_session, scope, service_wildcard};

/// The plaintext a row seals before it asks for it back.
const PAYLOAD: &[u8] = b"explicit deny sentence";

/// The version every policy document below declares.
const POLICY_VERSION: &str = "2012-10-17";

/// Which authority carries the `Deny` the refusal is about — the only thing that varies
/// between the three refusals, and what the closing clause names.
#[derive(Clone, Copy, Debug)]
enum Document {
    /// The key's own key policy, the resource-based document it carries.
    Key,
    /// The calling principal's own identity-based documents.
    Identity,
    /// The session policies the credential was minted with.
    Scope,
}

impl Document {
    /// The clause the refusal closes with, which is the tree's one spelling of it
    /// (`service_common::iam_authorization`'s `RESOURCE_POLICY_EXPLICIT_DENY`,
    /// `IDENTITY_POLICY_EXPLICIT_DENY` and `SESSION_POLICY_EXPLICIT_DENY`).
    fn clause(self) -> &'static str {
        match self {
            Self::Key => "with an explicit deny in a resource-based policy",
            Self::Identity => "with an explicit deny in an identity-based policy",
            Self::Scope => "with an explicit deny in a session policy",
        }
    }
}

/// An identity policy allowing every KMS action and denying `action` — the position the
/// identity-based half of the rule is about: an `Allow` wide enough to serve the call, beaten
/// by the explicit `Deny` beside it.
fn identity_allow_all_but(action: &str) -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [
            {"Effect": "Allow", "Action": "kms:*", "Resource": "*"},
            {"Effect": "Deny", "Action": action, "Resource": "*"},
        ],
    })
    .to_string()
}

/// A request body that is valid for `operation` against the key `key_id`, with `ciphertext`
/// the envelope that key sealed — all a `Decrypt` needs, since the envelope names the key
/// that sealed it.
fn request(case: &str, operation: &str, key_id: &str, ciphertext: &str) -> Value {
    match operation {
        "Decrypt" => json!({"CiphertextBlob": ciphertext}),
        "Encrypt" => json!({"KeyId": key_id, "Plaintext": b64(PAYLOAD)}),
        "GenerateDataKey" => json!({"KeyId": key_id, "KeySpec": "AES_256"}),
        "CreateGrant" => {
            let account = engine::emulator_account_id();
            json!({
                "KeyId": key_id,
                "GranteePrincipal": format!("arn:aws:iam::{account}:role/Grantee"),
                "Operations": ["Decrypt"],
            })
        }
        other => panic!("case {case:?}: {other} is not an operation this suite drives"),
    }
}

/// Seal [`PAYLOAD`] under `key_id` as the account's own credential — the administrator's
/// call, made before any deny is written — and answer the ciphertext it produced.
async fn seal(emulator: &Emulator, case: &str, key_id: &str) -> String {
    let sealed = emulator
        .ok(
            ACCOUNT_KEY,
            "Encrypt",
            &json!({"KeyId": key_id, "Plaintext": b64(PAYLOAD)}),
        )
        .await;
    text(case, &sealed, "CiphertextBlob")
}

/// Assert `payload`'s message is `expected` and that the sentence ends where AWS ends it: on
/// the clause naming the document, with nothing after it.
fn assert_sentence(case: &str, status: u16, payload: &Value, expected: &str) {
    assert_denied(case, status, payload, expected);
    let message = error_message(payload);
    assert!(
        !message.ends_with('.'),
        "case {case:?}: the refusal ends on the clause naming the document, with no \
         terminating stop, got {message:?}"
    );
}

/// RULE: a request an explicit `Deny` in any of the documents in force on a KMS key refuses is
/// answered with the sentence naming the principal, the action and the key, closed by the
/// clause naming that document and ending there.
#[tokio::test]
async fn an_explicit_deny_is_refused_in_the_sentence_aws_closes_on_the_document_clause() {
    let emulator = Emulator::new();

    // (case, the document carrying the deny, the operation it withholds)
    let rows = [
        (
            "a key policy denying the read of an encrypted object's data key",
            Document::Key,
            "Decrypt",
        ),
        (
            "a key policy denying the data key an encrypted write mints",
            Document::Key,
            "GenerateDataKey",
        ),
        (
            "a key policy denying the direct encrypt",
            Document::Key,
            "Encrypt",
        ),
        (
            "a key policy denying an action that performs no cryptography",
            Document::Key,
            "CreateGrant",
        ),
        (
            "an identity policy denying the decrypt its own allow would serve",
            Document::Identity,
            "Decrypt",
        ),
        (
            "an identity policy denying the data key its own allow would serve",
            Document::Identity,
            "GenerateDataKey",
        ),
        (
            "a session policy denying the decrypt the key and the identity both allow",
            Document::Scope,
            "Decrypt",
        ),
        (
            "a session policy denying the encrypt the key and the identity both allow",
            Document::Scope,
            "Encrypt",
        ),
    ];

    for (index, (case, document, operation)) in rows.iter().enumerate() {
        let (case, document, operation) = (*case, *document, *operation);
        let action = format!("kms:{operation}");
        // A key whose policy delegates to the account root, so the account's own credential
        // can seal the payload the row asks for back before any deny is written.
        let (key_id, key_arn) = emulator
            .key(Some(&policy(json!([account_root_statement()]))))
            .await;
        let ciphertext = seal(&emulator, case, &key_id).await;

        let (credential, principal_arn) = match document {
            Document::Key => {
                // An IAM user whose identity policy allows every KMS action: only the key's
                // own policy can refuse it, and it is the key's policy that carries the deny.
                let (credential, arn) = emulator
                    .iam_user(
                        &format!("DeniedByTheKeyPolicy{index}"),
                        Some(&identity_allow(json!("kms:*"), "*")),
                    )
                    .await;
                emulator
                    .ok(
                        ACCOUNT_KEY,
                        "PutKeyPolicy",
                        &json!({
                            "KeyId": key_id,
                            "Policy": policy(json!([
                                account_root_statement(),
                                deny_to(&arn, json!(action.as_str()), "*"),
                            ])),
                        }),
                    )
                    .await;
                (credential, arn)
            }
            Document::Identity => {
                // An assumed-role session whose role's own document states the deny, beside an
                // allow of every KMS action; the key policy delegates to the account, so that
                // document is the one in force.
                emulator
                    .assumed_role(
                        &format!("DeniedByItsIdentityPolicy{index}"),
                        Some(&identity_allow_all_but(&action)),
                    )
                    .await
            }
            Document::Scope => {
                // A federated-user session the account's own credential minted, scoped by a
                // session policy that denies the action: the key policy and the identity's
                // documents both leave the call to it.
                federated_session(
                    &emulator,
                    &format!("denied-by-its-scope-{index}"),
                    Some(&scope("Deny", &action, "*")),
                )
                .await
            }
        };

        let body = request(case, operation, &key_id, &ciphertext);
        let (status, payload) = emulator.call(&credential, operation, &body).await;
        let expected = format!(
            "User: {principal_arn} is not authorized to perform: {action} on resource: \
             {key_arn} {}",
            document.clause()
        );
        assert_sentence(case, status, &payload, &expected);
    }
}

/// The same sentence for a request that names NO key: the resource it closes on is the
/// service wildcard of the Region that decided it, and it ends on the document clause just as
/// a key-scoped refusal does.
#[tokio::test]
async fn an_account_level_explicit_deny_closes_on_the_same_clause() {
    let emulator = Emulator::new();
    let wildcard = service_wildcard(REGION);

    // (case, the account-level operation, its request)
    let rows = [
        (
            "the listing of the account's aliases",
            "ListAliases",
            json!({"Limit": 1}),
        ),
        ("the listing of the account's keys", "ListKeys", json!({})),
        (
            "the random-bytes generator",
            "GenerateRandom",
            json!({"NumberOfBytes": 16}),
        ),
    ];

    for (index, (case, operation, body)) in rows.iter().enumerate() {
        let action = format!("kms:{operation}");
        let (credential, principal_arn) = emulator
            .iam_user(
                &format!("DeniedAccountAction{index}"),
                Some(&identity_allow_all_but(&action)),
            )
            .await;
        let (status, payload) = emulator.call(&credential, operation, body).await;
        let expected = format!(
            "User: {principal_arn} is not authorized to perform: {action} on resource: \
             {wildcard} {}",
            Document::Identity.clause()
        );
        assert_sentence(case, status, &payload, &expected);
    }
}
