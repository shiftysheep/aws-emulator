// SPDX-License-Identifier: CC0-1.0

//! Which KMS key a repository may be encrypted under, and who may have CodeCommit use
//! it — with KMS mounted beside this service on one shared engine, so the keys, their
//! policies and the IAM principals are the ones those services' own operations wrote,
//! driven as awsJson1_1 requests through the router that serves the real emulator.
//!
//! # The rules under test
//!
//! **A repository's key must be one that can encrypt a repository, at the repository's
//! own endpoint.** CodeCommit encrypts a repository's contents with a data key the key
//! generates and unwraps, so the key has to be a SYMMETRIC ENCRYPTION key — an AES key
//! whose `KeyUsage` is `ENCRYPT_DECRYPT`, the one partition of KMS's key specs
//! (`smithy_query(query="shape",shape="KeySpec")`,
//! `smithy_query(query="shape",shape="KeyUsageType")`) that performs those operations —
//! and it has to live at the endpoint of the repository's own Region, since that is the
//! endpoint CodeCommit reaches it at. Naming any other key is refused with a client 400
//! on both operations that BIND a key to a repository (`CreateRepository`,
//! `UpdateRepositoryEncryptionKey`): `EncryptionKeyInvalidUsageException` for a key that
//! performs no data-key operation and `EncryptionKeyNotFoundException` for a key at
//! another Region's endpoint, with nothing created and no repository re-keyed.
//!
//! **The key's own authorities decide every use of it.** A cryptographic operation on a
//! customer managed key is authorized by the key's policy, by the calling principal's
//! identity-based policies and by the grants on the key, and CodeCommit performs that
//! operation ON THE CALLER'S BEHALF under the repository's id as the encryption context
//! (`aws:codecommit:id`). So: a key whose policy allows no cryptographic action admits
//! nobody; a key whose policy is conditioned on one repository's id admits that
//! repository and no other — for the read of its METADATA exactly as for the reads of its
//! contents, since that metadata is CodeCommit's own record of the repository and is kept
//! under the same key; a caller holding no key permissions is refused on a
//! customer-managed key and served on the Amazon Web Services managed key, whose own
//! policy grants every principal of the account the use of it through this service; and
//! a caller whose identity policy DENIES the key actions is refused even there. Each
//! refusal is the modelled `EncryptionKeyAccessDeniedException` (client 400) and leaves
//! the repository exactly as it was, and the batch form of a read reports that same cause
//! per entry rather than refusing the whole call.
//!
//! The tables span what the rules generalise over — the key spec, the key usage, the
//! Region, which operation binds the key, which document withholds the permission and
//! which repository the policy's encryption-context condition names — rather than one
//! recorded call.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

use crate::repository_lifecycle::{base64, from_base64, string_at, REGION};
use crate::wire::{call_as, call_as_in_region, hold_long_term_key_for, ok_as, refusal_as};

/// The modelled refusal of a key that performs no data-key operation at all.
const INVALID_USAGE: &str = "EncryptionKeyInvalidUsageException";

/// The modelled refusal of a key this endpoint's Region does not hold.
const NOT_FOUND: &str = "EncryptionKeyNotFoundException";

/// The modelled refusal of a key no authority in force admits.
const ACCESS_DENIED: &str = "EncryptionKeyAccessDeniedException";

/// The modelled refusal of a repository this endpoint does not hold, which is what a
/// refused create leaves behind.
const NO_REPOSITORY: &str = "RepositoryDoesNotExistException";

/// Every client error of this `awsJson1_1` service carries this status.
const CLIENT_STATUS: u16 = 400;

/// The access key id the KMS setup calls are signed with: a key no store holds, which
/// speaks for the account's own principal, so the keys and their policies are set up
/// without the setup itself being the subject.
const SETUP_CALLER: &str = "AKIDKEYUSESETUP";

/// The caller that holds this service's actions AND the key permissions CodeCommit's
/// encryption guide gives a caller of a repository under a customer managed key.
const KEY_HOLDING_CALLER: &str = "AKIDKEYHOLDER";

/// The caller that holds this service's actions and NOTHING in KMS.
const NO_KEY_CALLER: &str = "AKIDNOKEYGRANT";

/// The caller that holds this service's actions and DENIES itself every key action.
const KEY_DENYING_CALLER: &str = "AKIDKEYDENIED";

/// This service beside KMS on one shared engine.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codecommit_codecommit_20150413::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    crate::wire::hold_long_term_key(&engine, crate::wire::DEFAULT_ACCESS_KEY_ID);
    (router, engine)
}

/// One KMS call in `region`, the way an SDK sends it: awsJson1_1 under KMS's own target
/// prefix and signing name, with the status asserted.
async fn kms_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={SETUP_CALLER}/20260101/{region}/kms/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "setup: KMS {operation} in {region}: expected 200, got {status} with {payload}"
    );
    payload
}

/// A KMS key of `region`, of the spec and usage the row names, answered as its ARN.
async fn given_key_in(
    router: &MultiServiceRouter,
    region: &str,
    key_spec: &str,
    key_usage: &str,
) -> String {
    let created = kms_in(
        router,
        region,
        "CreateKey",
        &json!({ "KeySpec": key_spec, "KeyUsage": key_usage }),
    )
    .await;
    string_at(&created, "/KeyMetadata/Arn")
}

/// Attach `policy` to the key `key_arn` through KMS's own `PutKeyPolicy`.
async fn put_key_policy(router: &MultiServiceRouter, key_arn: &str, policy: &Value) {
    kms_in(
        router,
        REGION,
        "PutKeyPolicy",
        &json!({
            "KeyId": key_arn,
            "PolicyName": "default",
            "Policy": policy.to_string(),
        }),
    )
    .await;
}

/// The account's own root principal, which a key policy statement names the ACCOUNT by.
fn account_root() -> String {
    format!("arn:aws:iam::{}:root", engine::emulator_account_id())
}

/// The statement that leaves the account able to ADMINISTER the key — to read it and to
/// replace its policy — and allows no cryptographic action at all.
///
/// Every policy below carries it, because KMS refuses a policy that leaves no principal a
/// subsequent `kms:PutKeyPolicy`
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`), and it is
/// what makes the cryptographic half of each policy the whole of what the row states.
fn administers_without_cryptography() -> Value {
    json!({
        "Sid": "AccountAdministersTheKey",
        "Effect": "Allow",
        "Principal": {"AWS": account_root()},
        "Action": ["kms:Describe*", "kms:Get*", "kms:List*", "kms:PutKeyPolicy"],
        "Resource": "*",
    })
}

/// The cryptographic operations CodeCommit performs on a repository's key.
fn cryptographic_actions() -> Value {
    json!([
        "kms:Encrypt",
        "kms:Decrypt",
        "kms:ReEncrypt*",
        "kms:GenerateDataKey*",
        "kms:DescribeKey",
    ])
}

/// A key policy whose cryptographic half is allowed only for the repositories whose ids are
/// `repository_ids`: the condition a customer writes against the encryption context
/// CodeCommit passes for a repository.
fn policy_scoped_to_repositories(repository_ids: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            administers_without_cryptography(),
            {
                "Sid": "NamedRepositoriesOnly",
                "Effect": "Allow",
                "Principal": {"AWS": "*"},
                "Action": cryptographic_actions(),
                "Resource": "*",
                "Condition": {"StringEquals": {
                    "kms:CallerAccount": engine::emulator_account_id(),
                    "kms:EncryptionContext:aws:codecommit:id": repository_ids,
                }},
            },
        ],
    })
}

/// [`policy_scoped_to_repositories`] for one repository.
fn policy_scoped_to_repository(repository_id: &str) -> Value {
    policy_scoped_to_repositories(&[repository_id])
}

/// A key policy whose cryptographic grant to the ACCOUNT is conditioned on the repository
/// ids `repository_ids`, or carries no condition at all where that is `None`.
///
/// The two forms differ in nothing but the `Condition` block, so a table built from this
/// builder varies only what the rule is about: which encryption contexts the grant covers.
fn policy_conditioned_on_repository_ids(repository_ids: Option<&[String]>) -> Value {
    let mut cryptographic = json!({
        "Sid": "CryptoForTheseRepositories",
        "Effect": "Allow",
        "Principal": {"AWS": account_root()},
        "Action": cryptographic_actions(),
        "Resource": "*",
    });
    if let Some(repository_ids) = repository_ids {
        cryptographic["Condition"] = json!({"StringEquals": {
            "kms:EncryptionContext:aws:codecommit:id": repository_ids,
        }});
    }
    json!({
        "Version": "2012-10-17",
        "Statement": [administers_without_cryptography(), cryptographic],
    })
}

/// Hold `access_key_id` for an IAM user of the account whose inline policy is exactly
/// `statements`, so the row's caller carries the permissions the row states and nothing
/// else.
fn hold_caller(engine: &engine::InMemoryEngine, access_key_id: &str, statements: Value) {
    hold_long_term_key_for(engine, access_key_id, access_key_id);
    let state = iam::service_state(engine).expect("the in-memory engine carries the IAM store");
    let mut store = state.lock();
    let mut granted = std::collections::BTreeMap::new();
    granted.insert(
        iam::name_key("row-policy"),
        iam::InlinePolicy {
            policy_name: "row-policy".to_string(),
            policy_document: json!({"Version": "2012-10-17", "Statement": statements}).to_string(),
        },
    );
    store
        .user_inline_policies
        .insert(iam::name_key(access_key_id), granted);
}

/// The statement every caller below needs to CALL this service at all.
fn may_call_codecommit() -> Value {
    json!({"Effect": "Allow", "Action": "codecommit:*", "Resource": "*"})
}

/// One row of the key-usability table.
struct KeyRow {
    /// What the row is a case of.
    case: &'static str,
    /// The `KeySpec` the key is created with.
    key_spec: &'static str,
    /// The `KeyUsage` the key is created with.
    key_usage: &'static str,
    /// The Region whose endpoint holds the key.
    region: &'static str,
    /// The code both binding operations refuse it with, or `None` where the key is one a
    /// repository may be encrypted under.
    refusal: Option<&'static str>,
}

/// RULE: a repository is encrypted under a symmetric encryption key of its own Region, so
/// both operations that bind a key refuse any other key with a client 400 and change
/// nothing. The rows span the key specs and usages KMS mints
/// (`smithy_query(query="shape",shape="KeySpec")`) and the Region the key is held at; a
/// multi-Region key's replica is the Region case, since a replica is a key of the Region
/// holding it.
#[tokio::test]
async fn only_a_symmetric_encryption_key_of_the_repositorys_own_region_may_encrypt_it() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );

    let rows: Vec<KeyRow> = vec![
        KeyRow {
            case: "a symmetric encryption key of this Region",
            key_spec: "SYMMETRIC_DEFAULT",
            key_usage: "ENCRYPT_DECRYPT",
            region: REGION,
            refusal: None,
        },
        KeyRow {
            case: "an RSA key that encrypts and decrypts",
            key_spec: "RSA_2048",
            key_usage: "ENCRYPT_DECRYPT",
            region: REGION,
            refusal: Some(INVALID_USAGE),
        },
        KeyRow {
            case: "a larger RSA key",
            key_spec: "RSA_4096",
            key_usage: "ENCRYPT_DECRYPT",
            region: REGION,
            refusal: Some(INVALID_USAGE),
        },
        KeyRow {
            case: "an elliptic-curve signing key",
            key_spec: "ECC_NIST_P384",
            key_usage: "SIGN_VERIFY",
            region: REGION,
            refusal: Some(INVALID_USAGE),
        },
        KeyRow {
            case: "an HMAC key",
            key_spec: "HMAC_256",
            key_usage: "GENERATE_VERIFY_MAC",
            region: REGION,
            refusal: Some(INVALID_USAGE),
        },
        KeyRow {
            case: "a longer HMAC key",
            key_spec: "HMAC_512",
            key_usage: "GENERATE_VERIFY_MAC",
            region: REGION,
            refusal: Some(INVALID_USAGE),
        },
        KeyRow {
            case: "a symmetric encryption key at another Region's endpoint",
            key_spec: "SYMMETRIC_DEFAULT",
            key_usage: "ENCRYPT_DECRYPT",
            region: "eu-west-1",
            refusal: Some(NOT_FOUND),
        },
        KeyRow {
            case: "a symmetric encryption key at a third Region's endpoint",
            key_spec: "SYMMETRIC_DEFAULT",
            key_usage: "ENCRYPT_DECRYPT",
            region: "ap-southeast-4",
            refusal: Some(NOT_FOUND),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let key_arn = given_key_in(&router, row.region, row.key_spec, row.key_usage).await;
        let created_name = format!("key-usability-create-{index}");
        let rotated_name = format!("key-usability-rotate-{index}");

        // The repository the rotation is tried on: created under the service's managed
        // key, so it already holds a key of its own to keep.
        let rotated = ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "CreateRepository",
            &json!({ "repositoryName": rotated_name }),
        )
        .await;
        let held_key = string_at(&rotated, "/repositoryMetadata/kmsKeyId");

        let (status, created) = call_as(
            &router,
            KEY_HOLDING_CALLER,
            "CreateRepository",
            &json!({ "repositoryName": created_name, "kmsKeyId": key_arn }),
        )
        .await;
        let (rotate_status, rotation) = call_as(
            &router,
            KEY_HOLDING_CALLER,
            "UpdateRepositoryEncryptionKey",
            &json!({ "repositoryName": rotated_name, "kmsKeyId": key_arn }),
        )
        .await;

        match row.refusal {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: CreateRepository must be served, got {status} with {created}"
                );
                assert_eq!(
                    created
                        .pointer("/repositoryMetadata/kmsKeyId")
                        .and_then(Value::as_str),
                    Some(key_arn.as_str()),
                    "case {case:?}: the repository must report the key it was created under, got \
                     {created}"
                );
                assert_eq!(
                    rotate_status, 200,
                    "case {case:?}: UpdateRepositoryEncryptionKey must be served, got \
                     {rotate_status} with {rotation}"
                );
                assert_eq!(
                    rotation.get("kmsKeyId").and_then(Value::as_str),
                    Some(key_arn.as_str()),
                    "case {case:?}: the rotation must report the key asked for, got {rotation}"
                );
            }
            Some(expected) => {
                let code = |payload: &Value| {
                    payload
                        .get("__type")
                        .and_then(Value::as_str)
                        .map(|shape| shape.rsplit('#').next().unwrap_or(shape).to_string())
                        .unwrap_or_else(|| panic!("case {case:?}: no __type in {payload}"))
                };
                assert_eq!(
                    (status, code(&created).as_str()),
                    (CLIENT_STATUS, expected),
                    "case {case:?}: CreateRepository must be refused with {expected}, got {status} \
                     with {created}"
                );
                assert_eq!(
                    (rotate_status, code(&rotation).as_str()),
                    (CLIENT_STATUS, expected),
                    "case {case:?}: UpdateRepositoryEncryptionKey must be refused with \
                     {expected}, got {rotate_status} with {rotation}"
                );
                // A refused create mints no repository, and a refused rotation leaves the
                // repository on the key it already had.
                let absent = refusal_as(
                    &router,
                    KEY_HOLDING_CALLER,
                    "GetRepository",
                    &json!({ "repositoryName": created_name }),
                    CLIENT_STATUS,
                )
                .await;
                assert_eq!(
                    absent.0, NO_REPOSITORY,
                    "case {case:?}: a refused create must mint no repository, got {absent:?}"
                );
                let kept = ok_as(
                    &router,
                    KEY_HOLDING_CALLER,
                    "GetRepository",
                    &json!({ "repositoryName": rotated_name }),
                )
                .await;
                assert_eq!(
                    kept.pointer("/repositoryMetadata/kmsKeyId")
                        .and_then(Value::as_str),
                    Some(held_key.as_str()),
                    "case {case:?}: a refused rotation must leave the repository on its key, got \
                     {kept}"
                );
            }
        }
    }
}

/// RULE: a key whose policy allows no cryptographic action admits nobody, whatever the
/// caller's own identity policies say — a key policy that grants nothing cannot be widened
/// by an identity policy — so both binding operations answer
/// `EncryptionKeyAccessDeniedException` and change nothing, while the same key with the
/// cryptographic actions allowed serves the same calls.
#[tokio::test]
async fn a_key_whose_policy_allows_no_cryptographic_action_encrypts_no_repository() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );
    let key_arn = given_key_in(&router, REGION, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT").await;
    put_key_policy(
        &router,
        &key_arn,
        &json!({
            "Version": "2012-10-17",
            "Statement": [administers_without_cryptography()],
        }),
    )
    .await;

    for (case, name) in [
        ("a create under a key that allows no cryptographic action", "no-crypto-create"),
        ("a second create under the same key", "no-crypto-create-again"),
    ] {
        let refused = refusal_as(
            &router,
            KEY_HOLDING_CALLER,
            "CreateRepository",
            &json!({ "repositoryName": name, "kmsKeyId": key_arn }),
            CLIENT_STATUS,
        )
        .await;
        assert_eq!(
            refused.0, ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {refused:?}"
        );
        let absent = refusal_as(
            &router,
            KEY_HOLDING_CALLER,
            "GetRepository",
            &json!({ "repositoryName": name }),
            CLIENT_STATUS,
        )
        .await;
        assert_eq!(
            absent.0, NO_REPOSITORY,
            "case {case:?}: a refused create must mint no repository, got {absent:?}"
        );
    }

    // The same key, once its policy allows the account the cryptographic actions: the very
    // same create is served and the repository is bound to it.
    put_key_policy(
        &router,
        &key_arn,
        &json!({
            "Version": "2012-10-17",
            "Statement": [
                administers_without_cryptography(),
                {
                    "Sid": "AccountMayUseTheKey",
                    "Effect": "Allow",
                    "Principal": {"AWS": account_root()},
                    "Action": cryptographic_actions(),
                    "Resource": "*",
                },
            ],
        }),
    )
    .await;
    let created = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "CreateRepository",
        &json!({ "repositoryName": "no-crypto-create", "kmsKeyId": key_arn }),
    )
    .await;
    assert_eq!(
        created
            .pointer("/repositoryMetadata/kmsKeyId")
            .and_then(Value::as_str),
        Some(key_arn.as_str()),
        "case \"the policy allowing the cryptographic actions\": the create must bind the key, \
         got {created}"
    );
}

/// RULE: CodeCommit passes the repository's id as the encryption context
/// (`aws:codecommit:id`), so a key policy conditioned on one repository's id admits that
/// repository's calls and refuses every other repository's — the rotation that would point
/// another repository at the key, and the read of a repository whose id the policy no
/// longer names.
#[tokio::test]
async fn a_key_policy_scoped_to_one_repository_id_admits_only_that_repository() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );
    let key_arn = given_key_in(&router, REGION, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT").await;

    // Two repositories under the service's managed key, each with an id of its own.
    let mut ids = Vec::new();
    for name in ["scoped-allowed", "scoped-other"] {
        let created = ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "CreateRepository",
            &json!({ "repositoryName": name }),
        )
        .await;
        ids.push(string_at(&created, "/repositoryMetadata/repositoryId"));
    }
    let (allowed_id, other_id) = (ids[0].clone(), ids[1].clone());

    // The key admits the first repository's id alone.
    put_key_policy(&router, &key_arn, &policy_scoped_to_repository(&allowed_id)).await;

    let refused = refusal_as(
        &router,
        KEY_HOLDING_CALLER,
        "UpdateRepositoryEncryptionKey",
        &json!({ "repositoryName": "scoped-other", "kmsKeyId": key_arn }),
        CLIENT_STATUS,
    )
    .await;
    assert_eq!(
        refused.0, ACCESS_DENIED,
        "case \"re-keying the repository the policy does not name\": expected {ACCESS_DENIED}, \
         got {refused:?}"
    );
    let untouched = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "GetRepository",
        &json!({ "repositoryName": "scoped-other" }),
    )
    .await;
    assert_ne!(
        untouched
            .pointer("/repositoryMetadata/kmsKeyId")
            .and_then(Value::as_str),
        Some(key_arn.as_str()),
        "case \"re-keying the repository the policy does not name\": the repository must keep its \
         key, got {untouched}"
    );

    // The repository the policy DOES name takes the key, and serves its contents under it.
    let rotated = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "UpdateRepositoryEncryptionKey",
        &json!({ "repositoryName": "scoped-allowed", "kmsKeyId": key_arn }),
    )
    .await;
    assert_eq!(
        rotated.get("kmsKeyId").and_then(Value::as_str),
        Some(key_arn.as_str()),
        "case \"re-keying the repository the policy names\": expected the key asked for, got \
         {rotated}"
    );
    ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "PutFile",
        &json!({
            "repositoryName": "scoped-allowed",
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"under a scoped key"),
        }),
    )
    .await;
    let served = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "GetFile",
        &json!({ "repositoryName": "scoped-allowed", "filePath": "README.md" }),
    )
    .await;
    assert_eq!(
        served.get("fileSize").and_then(Value::as_i64),
        Some("under a scoped key".len() as i64),
        "case \"a read under the repository's own id\": expected the stored bytes, got {served}"
    );

    // Narrowed to ANOTHER repository's id, the same key no longer opens this repository's
    // contents: the read is refused and the write with it.
    put_key_policy(&router, &key_arn, &policy_scoped_to_repository(&other_id)).await;
    for (case, operation, body) in [
        (
            "a read whose repository id the policy no longer names",
            "GetFile",
            json!({ "repositoryName": "scoped-allowed", "filePath": "README.md" }),
        ),
        (
            "a write whose repository id the policy no longer names",
            "PutFile",
            json!({
                "repositoryName": "scoped-allowed",
                "branchName": "main",
                "filePath": "second.md",
                "fileContent": base64(b"refused"),
            }),
        ),
    ] {
        let refused = refusal_as(
            &router,
            KEY_HOLDING_CALLER,
            operation,
            &body,
            CLIENT_STATUS,
        )
        .await;
        assert_eq!(
            refused.0, ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {refused:?}"
        );
    }

    // And once that repository's id is ADDED to the policy, the very same read is served
    // again: the gate is the policy's current condition and nothing is cached.
    put_key_policy(
        &router,
        &key_arn,
        &policy_scoped_to_repositories(&[&other_id, &allowed_id]),
    )
    .await;
    let served_again = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "GetFile",
        &json!({ "repositoryName": "scoped-allowed", "filePath": "README.md" }),
    )
    .await;
    assert_eq!(
        served_again.get("fileSize").and_then(Value::as_i64),
        Some("under a scoped key".len() as i64),
        "case \"the repository's id added back to the policy\": expected the stored bytes, got \
         {served_again}"
    );
}

/// RULE: the CALLER's own key permissions decide a call on a repository under a CUSTOMER
/// managed key — a principal holding this service's actions and nothing in KMS is refused,
/// and the same principal holding the key actions is served — while the Amazon Web Services
/// managed key needs no such grant, because its own policy grants every principal of the
/// account the use of it through this service; an identity policy that DENIES the key
/// actions is refused even there.
#[tokio::test]
async fn the_callers_own_key_permissions_decide_a_read_and_a_write() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );
    hold_caller(&engine, NO_KEY_CALLER, json!([may_call_codecommit()]));
    hold_caller(
        &engine,
        KEY_DENYING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Deny", "Action": "kms:*", "Resource": "*"},
        ]),
    );

    let key_arn = given_key_in(&router, REGION, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT").await;
    // One repository under the customer managed key, one under the service's managed key,
    // each holding a file the reads below ask for.
    for (name, key) in [
        ("caller-grant-customer-key", Some(key_arn.as_str())),
        ("caller-grant-managed-key", None),
    ] {
        let mut body = json!({ "repositoryName": name });
        if let Some(key) = key {
            body["kmsKeyId"] = json!(key);
        }
        ok_as(&router, KEY_HOLDING_CALLER, "CreateRepository", &body).await;
        ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "PutFile",
            &json!({
                "repositoryName": name,
                "branchName": "main",
                "filePath": "README.md",
                "fileContent": base64(b"the stored bytes"),
            }),
        )
        .await;
    }

    // (case, the caller, the repository, whether the call is served)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        (
            "a caller holding the key actions, on the customer managed key",
            KEY_HOLDING_CALLER,
            "caller-grant-customer-key",
            true,
        ),
        (
            "a caller holding nothing in KMS, on the customer managed key",
            NO_KEY_CALLER,
            "caller-grant-customer-key",
            false,
        ),
        (
            "a caller denying itself every key action, on the customer managed key",
            KEY_DENYING_CALLER,
            "caller-grant-customer-key",
            false,
        ),
        (
            "a caller holding nothing in KMS, on the service's managed key",
            NO_KEY_CALLER,
            "caller-grant-managed-key",
            true,
        ),
        (
            "a caller denying itself every key action, on the service's managed key",
            KEY_DENYING_CALLER,
            "caller-grant-managed-key",
            false,
        ),
        (
            "a caller holding the key actions, on the service's managed key",
            KEY_HOLDING_CALLER,
            "caller-grant-managed-key",
            true,
        ),
    ];

    for (index, (case, caller, repository, served)) in rows.iter().enumerate() {
        // The branch tip each row's write is made on top of: a served write moves it, so
        // it is read again per row, through the caller that may read the repository.
        let tip = ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "GetBranch",
            &json!({ "repositoryName": repository, "branchName": "main" }),
        )
        .await;
        let parent = string_at(&tip, "/branch/commitId");
        let read = json!({ "repositoryName": repository, "filePath": "README.md" });
        let written = json!({
            "repositoryName": repository,
            "branchName": "main",
            "filePath": format!("added-{index}.md"),
            "fileContent": base64(b"a write by this caller"),
            "parentCommitId": parent,
        });
        let (read_status, read_answer) = call_as(&router, caller, "GetFile", &read).await;
        let (write_status, write_answer) = call_as(&router, caller, "PutFile", &written).await;
        if *served {
            assert_eq!(
                read_status, 200,
                "case {case:?}: GetFile must be served, got {read_status} with {read_answer}"
            );
            assert_eq!(
                write_status, 200,
                "case {case:?}: PutFile must be served, got {write_status} with {write_answer}"
            );
            continue;
        }
        for (operation, status, answer) in [
            ("GetFile", read_status, &read_answer),
            ("PutFile", write_status, &write_answer),
        ] {
            let code = answer
                .get("__type")
                .and_then(Value::as_str)
                .map(|shape| shape.rsplit('#').next().unwrap_or(shape).to_string())
                .unwrap_or_else(|| panic!("case {case:?}: no __type in {answer}"));
            assert_eq!(
                (status, code.as_str()),
                (CLIENT_STATUS, ACCESS_DENIED),
                "case {case:?}: {operation} must be refused with {ACCESS_DENIED}, got {status} \
                 with {answer}"
            );
        }
        // The refused write moved nothing: the file it would have added is not there for
        // the caller that CAN read the repository.
        let absent = refusal_as(
            &router,
            KEY_HOLDING_CALLER,
            "GetFile",
            &json!({
                "repositoryName": repository,
                "filePath": format!("added-{index}.md"),
            }),
            CLIENT_STATUS,
        )
        .await;
        assert_eq!(
            absent.0, "FileDoesNotExistException",
            "case {case:?}: the refused write must store nothing, got {absent:?}"
        );
    }
}

/// RULE: the same authority decides an approval recorded on a pull request, which lives in
/// the repository and is stored under its key: a reviewer holding no key permissions is
/// refused on a repository under a customer managed key and the approval is not recorded,
/// while the reviewer holding them records it.
#[tokio::test]
async fn a_reviewer_without_the_key_actions_records_no_approval() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );
    hold_caller(&engine, NO_KEY_CALLER, json!([may_call_codecommit()]));

    let key_arn = given_key_in(&router, REGION, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT").await;
    let repository = "reviewer-key-grant";
    ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "CreateRepository",
        &json!({ "repositoryName": repository, "kmsKeyId": key_arn }),
    )
    .await;
    ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": "main",
            "filePath": "README.md",
            "fileContent": base64(b"the first commit"),
        }),
    )
    .await;
    let tip = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "GetBranch",
        &json!({ "repositoryName": repository, "branchName": "main" }),
    )
    .await;
    let base = string_at(&tip, "/branch/commitId");
    ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "CreateBranch",
        &json!({
            "repositoryName": repository,
            "branchName": "feature",
            "commitId": base,
        }),
    )
    .await;
    ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "PutFile",
        &json!({
            "repositoryName": repository,
            "branchName": "feature",
            "filePath": "README.md",
            "fileContent": base64(b"the proposed change"),
            "parentCommitId": base,
        }),
    )
    .await;
    let pull_request = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "CreatePullRequest",
        &json!({
            "title": "a change to review",
            "clientRequestToken": crate::wire::fresh_client_request_token(),
            "targets": [{
                "repositoryName": repository,
                "sourceReference": "feature",
                "destinationReference": "main",
            }],
        }),
    )
    .await;
    let pull_request_id = string_at(&pull_request, "/pullRequest/pullRequestId");
    let revision_id = string_at(&pull_request, "/pullRequest/revisionId");

    let refused = refusal_as(
        &router,
        NO_KEY_CALLER,
        "UpdatePullRequestApprovalState",
        &json!({
            "pullRequestId": pull_request_id,
            "revisionId": revision_id,
            "approvalState": "APPROVE",
        }),
        CLIENT_STATUS,
    )
    .await;
    assert_eq!(
        refused.0, ACCESS_DENIED,
        "case \"a reviewer holding nothing in KMS\": expected {ACCESS_DENIED}, got {refused:?}"
    );
    let unrecorded = ok_as(
        &router,
        KEY_HOLDING_CALLER,
        "GetPullRequestApprovalStates",
        &json!({ "pullRequestId": pull_request_id, "revisionId": revision_id }),
    )
    .await;
    assert_eq!(
        unrecorded
            .get("approvals")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case \"a reviewer holding nothing in KMS\": no approval must be recorded, got \
         {unrecorded}"
    );
}

/// RULE: the Region a repository is read in is the Region holding it, and so is the Region
/// its key is looked for in — a key of another Region cannot encrypt it
/// ([`only_a_symmetric_encryption_key_of_the_repositorys_own_region_may_encrypt_it`]), and
/// a repository created in one Region is reported by that Region's endpoint alone.
#[tokio::test]
async fn a_repository_and_its_key_belong_to_one_region() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );
    let home = "eu-west-1";
    let key_arn = given_key_in(&router, home, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT").await;
    let created = crate::wire::ok_as_in_region(
        &router,
        KEY_HOLDING_CALLER,
        home,
        "CreateRepository",
        &json!({ "repositoryName": "regional-key", "kmsKeyId": key_arn }),
    )
    .await;
    assert_eq!(
        created
            .pointer("/repositoryMetadata/kmsKeyId")
            .and_then(Value::as_str),
        Some(key_arn.as_str()),
        "case \"a key of the repository's own Region\": the create must bind it, got {created}"
    );

    // Another Region's endpoint holds neither the repository nor its key.
    let (status, elsewhere) = call_as_in_region(
        &router,
        KEY_HOLDING_CALLER,
        REGION,
        "GetRepository",
        &json!({ "repositoryName": "regional-key" }),
    )
    .await;
    assert_eq!(
        (
            status,
            elsewhere
                .get("__type")
                .and_then(Value::as_str)
                .map(|shape| shape.rsplit('#').next().unwrap_or(shape).to_string())
                .unwrap_or_default()
                .as_str()
        ),
        (CLIENT_STATUS, NO_REPOSITORY),
        "case \"another Region's endpoint\": expected {NO_REPOSITORY}, got {status} with \
         {elsewhere}"
    );
}

/// How this service words the refusal of a key no authority in force admits: the fixed
/// sentence around the key the refused call would have used, which is its one variable
/// part — the ARN of the key the repository holds, read out of the service's own state.
fn access_denied_message(key_arn: &str) -> String {
    format!("AWS CodeCommit is not authorized to access the KMS key {key_arn}")
}

/// One row of the encryption-context table: which repository ids the key policy's
/// condition names, and which repositories that leaves readable.
struct ContextRow {
    /// What the row is a case of.
    case: &'static str,
    /// The repository ids the condition names, or `None` where the cryptographic grant
    /// carries no condition at all.
    names: Option<Vec<String>>,
    /// Whether each repository's reads are served, in the order they were created.
    served: [bool; 2],
}

/// One repository of the encryption-context table, with everything the reads of it ask
/// for.
struct ReadableRepository {
    /// The name it was created under.
    name: &'static str,
    /// The id CodeCommit minted for it, which is the value of the encryption context a key
    /// policy's condition is written against.
    id: String,
    /// The blob its file was stored as, which `GetBlob` asks for the bytes by.
    blob_id: String,
    /// The bytes that file holds, which a served read answers unchanged.
    content: &'static [u8],
}

/// Assert every read that opens `repository` under its key is served — answering the very
/// bytes it holds, and the key it is encrypted under — or that every one of them is
/// refused with `EncryptionKeyAccessDeniedException` naming that key.
///
/// The reads span what a read of a repository can ask for: a file of a commit's tree, a
/// bare object of the store, and the repository's own metadata.
async fn reads_of_the_repository(
    router: &MultiServiceRouter,
    case: &str,
    repository: &ReadableRepository,
    key_arn: &str,
    served: bool,
) {
    let name = repository.name;
    let reads: Vec<(&str, Value)> = vec![
        (
            "GetFile",
            json!({ "repositoryName": name, "filePath": "README.md" }),
        ),
        (
            "GetBlob",
            json!({ "repositoryName": name, "blobId": repository.blob_id }),
        ),
        ("GetRepository", json!({ "repositoryName": name })),
    ];
    for (operation, body) in reads {
        if !served {
            let expected = access_denied_message(key_arn);
            let (code, message) =
                refusal_as(router, KEY_HOLDING_CALLER, operation, &body, CLIENT_STATUS).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (ACCESS_DENIED, expected.as_str()),
                "case {case:?}: {operation} on {name} must be refused naming the key the \
                 repository holds, got {code:?}: {message:?}"
            );
            continue;
        }
        let answer = ok_as(router, KEY_HOLDING_CALLER, operation, &body).await;
        let served_bytes = match operation {
            "GetFile" => from_base64(&string_at(&answer, "/fileContent")),
            "GetBlob" => from_base64(&string_at(&answer, "/content")),
            _ => {
                let reported = string_at(&answer, "/repositoryMetadata/kmsKeyId");
                assert_eq!(
                    reported, key_arn,
                    "case {case:?}: {operation} on {name} must report the key it is encrypted \
                     under, got {reported:?}"
                );
                continue;
            }
        };
        assert_eq!(
            served_bytes,
            repository.content,
            "case {case:?}: {operation} on {name} must answer the stored bytes, got \
             {served_bytes:?}"
        );
    }
}

/// Assert the batch form of the metadata read reports `repository` the same way: a
/// readable repository is among `repositories` with the key it holds and carries no error
/// entry, and one the key's authorities do not admit is reported in `errors` under the
/// code and the words the single read is refused with, naming the repository it could not
/// open — and is never claimed absent, because the account holds it.
fn batch_reports(
    batch: &Value,
    case: &str,
    repository: &ReadableRepository,
    key_arn: &str,
    served: bool,
) {
    let name = repository.name;
    let entry_for = |member: &str| -> Option<Value> {
        batch
            .get(member)
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: the batch read answers no {member}: {batch}"))
            .iter()
            .find(|entry| entry.get("repositoryName").and_then(Value::as_str) == Some(name))
            .cloned()
    };
    let reported = entry_for("repositories");
    let error = entry_for("errors");
    let claimed_absent = batch
        .get("repositoriesNotFound")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the batch read answers no repositoriesNotFound: {batch}")
        })
        .iter()
        .any(|entry| entry.as_str() == Some(name));
    assert!(
        !claimed_absent,
        "case {case:?}: the account holds {name}, so the batch read must not report it absent, \
         got {batch}"
    );
    if served {
        let reported = reported
            .unwrap_or_else(|| panic!("case {case:?}: the batch read must report {name}: {batch}"));
        assert_eq!(
            reported.get("kmsKeyId").and_then(Value::as_str),
            Some(key_arn),
            "case {case:?}: the entry for {name} must report the key it is encrypted under, got \
             {reported}"
        );
        assert!(
            error.is_none(),
            "case {case:?}: a repository the batch read served carries no error entry, got \
             {error:?}"
        );
        return;
    }
    assert!(
        reported.is_none(),
        "case {case:?}: the batch read must report no metadata for {name}, got {reported:?}"
    );
    let error = error.unwrap_or_else(|| {
        panic!("case {case:?}: the batch read must say why {name} could not be read: {batch}")
    });
    let expected = access_denied_message(key_arn);
    assert_eq!(
        (
            error.get("errorCode").and_then(Value::as_str),
            error.get("errorMessage").and_then(Value::as_str),
            error.get("repositoryId").and_then(Value::as_str),
        ),
        (
            Some(ACCESS_DENIED),
            Some(expected.as_str()),
            Some(repository.id.as_str()),
        ),
        "case {case:?}: the entry for {name} must carry the refusal of its key, got {error}"
    );
}

/// RULE: every read that opens a repository under its KMS key — the reads of its contents
/// and the read of its own metadata alike — is authorized against that key's authorities
/// under the repository's id as the encryption context, so the `StringEquals` condition a
/// key policy writes on `kms:EncryptionContext:aws:codecommit:id` decides each of those
/// reads alike: a repository whose id the condition names is served the bytes it holds,
/// and one it does not name is refused with `EncryptionKeyAccessDeniedException` naming
/// the key the repository holds, with the batch form of the metadata read reporting that
/// same cause per entry.
///
/// The rows span what the condition generalises over — which ids it names, how many, and
/// whether the repository's own is among them — and the gate is the policy IN FORCE, so a
/// later row widening the condition serves the very reads an earlier one refused.
#[tokio::test]
async fn a_key_policys_encryption_context_condition_decides_every_read_of_a_repository() {
    let (router, engine) = emulator();
    hold_caller(
        &engine,
        KEY_HOLDING_CALLER,
        json!([
            may_call_codecommit(),
            {"Effect": "Allow", "Action": cryptographic_actions(), "Resource": "*"},
        ]),
    );
    let key_arn = given_key_in(&router, REGION, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT").await;
    // The grant the repositories are created and written under: unconditioned, so the
    // table starts from two repositories whose bytes are readable.
    put_key_policy(
        &router,
        &key_arn,
        &policy_conditioned_on_repository_ids(None),
    )
    .await;

    let mut repositories: Vec<ReadableRepository> = Vec::new();
    for (name, content) in [
        (
            "context-condition-first",
            &b"the first repository's bytes"[..],
        ),
        (
            "context-condition-second",
            &b"the second repository's bytes"[..],
        ),
    ] {
        let created = ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "CreateRepository",
            &json!({ "repositoryName": name, "kmsKeyId": key_arn }),
        )
        .await;
        let written = ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "PutFile",
            &json!({
                "repositoryName": name,
                "branchName": "main",
                "filePath": "README.md",
                "fileContent": base64(content),
            }),
        )
        .await;
        repositories.push(ReadableRepository {
            name,
            id: string_at(&created, "/repositoryMetadata/repositoryId"),
            blob_id: string_at(&written, "/blobId"),
            content,
        });
    }

    /// A value of the form this service mints a repository id in that is no repository's
    /// id here, so a condition naming it names a stranger rather than a malformed value.
    const STRANGER_ID: &str = "7b1f5c0a-2d34-4e56-8a90-bcdef0123456";

    let first = repositories[0].id.clone();
    let second = repositories[1].id.clone();
    let stranger = STRANGER_ID.to_string();
    let rows: Vec<ContextRow> = vec![
        ContextRow {
            case: "the cryptographic grant unconditioned",
            names: None,
            served: [true, true],
        },
        ContextRow {
            case: "conditioned on the first repository's id",
            names: Some(vec![first.clone()]),
            served: [true, false],
        },
        ContextRow {
            case: "conditioned on the second repository's id",
            names: Some(vec![second.clone()]),
            served: [false, true],
        },
        ContextRow {
            case: "conditioned on an id no repository of the account has",
            names: Some(vec![stranger.clone()]),
            served: [false, false],
        },
        ContextRow {
            case: "conditioned on a stranger id beside the first repository's",
            names: Some(vec![stranger, first]),
            served: [true, false],
        },
        ContextRow {
            case: "conditioned on both repository ids",
            names: Some(vec![repositories[0].id.clone(), second]),
            served: [true, true],
        },
    ];

    for row in &rows {
        let case = row.case;
        put_key_policy(
            &router,
            &key_arn,
            &policy_conditioned_on_repository_ids(row.names.as_deref()),
        )
        .await;
        let batch = ok_as(
            &router,
            KEY_HOLDING_CALLER,
            "BatchGetRepositories",
            &json!({
                "repositoryNames": repositories
                    .iter()
                    .map(|repository| repository.name)
                    .collect::<Vec<&str>>(),
            }),
        )
        .await;
        for (repository, served) in repositories.iter().zip(row.served) {
            reads_of_the_repository(&router, case, repository, &key_arn, served).await;
            batch_reports(&batch, case, repository, &key_arn, served);
        }
    }
}
