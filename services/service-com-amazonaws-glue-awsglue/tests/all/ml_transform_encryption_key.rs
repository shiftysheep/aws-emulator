// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the customer KMS key a machine learning transform's user data is
//! encrypted under: whether `CreateMLTransform` resolves it, and whether the transform's own
//! role may read it.
//!
//! The rule under test: "machine learning transforms can access user data encrypted in Amazon S3
//! using KMS" (`TransformEncryption`) under "the ID for the customer-provided KMS key"
//! (`MLUserDataEncryption$KmsKeyId`), so a create naming a key is naming the one every task run
//! of that transform would encrypt and decrypt its user data with. The create RESOLVES that
//! identifier through KMS before it registers anything and reads the key as a session of the
//! transform's `Role`:
//!
//! * an identifier KMS resolves to no key of this account and Region — a well-formed key ARN or
//!   key id nothing holds, an alias nothing holds — and one that is no key identifier at all are
//!   refused with the operation's modelled `InvalidInputException` (HTTP 400) and the service's
//!   fixed sentence for this check, persisting nothing;
//! * a key KMS DOES resolve, whose read the records in force withhold from the transform's role,
//!   is refused with the operation's modelled `AccessDeniedException` (HTTP 400) carrying the key
//!   service's own answer relayed whole — the session that was refused, the action, the key's ARN
//!   and which of IAM's rules withheld it, then the envelope naming the call — and persists
//!   nothing;
//! * a key that resolves and that the role may read is registered, and a read of the transform
//!   reports the encryption settings the create carried.
//!
//! A refusal has to be grounded in a definite negative: an emulator with no KMS mounted answers
//! nothing about an identifier KMS could hold a key under, which is why every other transform
//! suite in this crate creates transforms naming keys no KMS holds, and a role this account's
//! IAM can show nothing about withholds nothing. A value in NO key form at all is answered
//! without a lookup — there was never anything to resolve — so it is refused whatever is mounted.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the FORM of the
//! identifier (a bare key id, a key ARN, an alias, a value in no key form at all), whether the
//! key is one KMS holds, and — for the authorization — what the role's own documents say
//! (nothing, a grant of the action, a wildcard grant, a grant of another action, a grant on
//! another key, an explicit deny) and what the key's own policy says.
//!
//! Glue, KMS and IAM are mounted on ONE shared engine and driven over the wire, so the key the
//! decision is made about is the one `kms:CreateKey` minted and the documents it is made against
//! are the records `iam:CreateRole` and `iam:PutRolePolicy` wrote.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_encryption::{create_key, kms_ok};
use crate::catalog_identity_authorization::{query, xml_element};
use crate::ml_transforms::create_body;
use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// The whole `Message` a create naming a key nothing resolves to is refused with — the service's
/// fixed sentence for this check, written out here rather than read from the crate's own constant
/// so this suite pins the wording.
const KEY_UNRESOLVED: &str = "KmsKeyId does not exist or user does not have access to it.";

/// The IAM action the key read asks for, as the key service publishes it.
const DESCRIBE_KEY: &str = "kms:DescribeKey";

/// The name of the session Glue reads a transform's encryption key under, which is what the
/// relayed refusal names the refused principal by. Pinned here for the same reason.
const SESSION_NAME: &str = "GlueMLTransformRunnerSession";

/// The clause the key service's refusal carries when nothing granted the read, and the one it
/// carries when an identity document denied it outright.
const NO_GRANT: &str = "because no identity-based policy allows the kms:DescribeKey action";
const IDENTITY_DENY: &str = "with an explicit deny in an identity-based policy";

/// The API version IAM's own awsQuery surface is addressed at.
const IAM_API_VERSION: &str = "2010-05-08";

/// An emulator with Glue, KMS and IAM mounted on ONE shared engine: the create resolves its key
/// against that KMS and reads the role's documents out of that IAM.
fn emulator_with_kms_and_iam() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// Create, through IAM's own API, the role `name` trusting the Glue service principal and
/// carrying `grant` as its one inline policy (none for a role that carries no document at all),
/// and answer the ARN IAM minted for it.
async fn given_role(router: &MultiServiceRouter, name: &str, grant: Option<Value>) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "glue.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = query(
        router,
        "iam",
        IAM_API_VERSION,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    if let Some(document) = grant {
        query(
            router,
            "iam",
            IAM_API_VERSION,
            "PutRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyName", "reads-the-key".to_string()),
                ("PolicyDocument", document.to_string()),
            ],
        )
        .await;
    }
    xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateRole must answer the role's Arn, got {created}"))
}

/// One identity-based statement, as a whole policy document.
fn policy(effect: &str, action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": action, "Resource": resource }],
    })
}

/// A document granting the key read on every key, which is the grant a role that may resolve the
/// key it is handed carries.
fn may_describe_every_key() -> Value {
    policy("Allow", DESCRIBE_KEY, "*")
}

/// The `TransformEncryption` a create carries for `key` under the SSE-KMS mode — "SSE-KMS: user
/// data is encrypted using a key managed between Glue and KMS"
/// (`MLUserDataEncryption$MlUserDataEncryptionMode`).
fn encryption_naming(key: &str) -> Value {
    json!({
        "TransformEncryption": {
            "MlUserDataEncryption": {
                "MlUserDataEncryptionMode": "SSE-KMS",
                "KmsKeyId": key,
            },
        },
    })
}

/// The body of a create of `name` naming `role`, carrying whatever `extra` adds.
fn body(name: &str, role: &str, extra: Value) -> Value {
    let mut sent = create_body(name, extra);
    sent["Role"] = json!(role);
    sent
}

/// Whether this account holds a transform named `name`.
async fn is_stored(router: &MultiServiceRouter, name: &str) -> bool {
    let listed = ok(router, "GetMLTransforms", &json!({})).await;
    listed
        .get("Transforms")
        .and_then(Value::as_array)
        .is_some_and(|transforms| {
            transforms
                .iter()
                .any(|transform| transform.get("Name") == Some(&json!(name)))
        })
}

/// The ARN of the session Glue reads the key under for a transform whose role is `role_name`.
fn session_principal(role_name: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT_ID}:assumed-role/{role_name}/{SESSION_NAME}")
}

/// Hold one `AccessDeniedException` `Message` to the whole answer the key service gave: that
/// service's own sentence — the session refused, the action, the key and the rule that withheld
/// it — then the envelope naming the call it came from.
///
/// The envelope's fixed text is the form an SDK renders a caught service exception in; the
/// request id belongs to that one answer, so it is held only to being an identifier the envelope
/// states rather than to any particular value.
fn assert_relays_the_key_services_denial(
    case: &str,
    message: &str,
    role_name: &str,
    key_arn: &str,
    clause: &str,
) {
    let head = format!(
        "User: {} is not authorized to perform: {DESCRIBE_KEY} on resource: {key_arn} {clause} \
         (Service: AWSKMS; Status Code: 400; Error Code: AccessDeniedException; Request ID: ",
        session_principal(role_name)
    );
    let tail = "; Proxy: null)";
    assert!(
        message.starts_with(&head),
        "case {case:?}: expected the refusal to start {head:?}, got {message:?}"
    );
    assert!(
        message.ends_with(tail),
        "case {case:?}: expected the refusal to end {tail:?}, got {message:?}"
    );
    let request_id = message
        .strip_prefix(&head)
        .and_then(|rest| rest.strip_suffix(tail))
        .unwrap_or_default();
    assert!(
        service_common::query_error_envelope::is_request_id(request_id),
        "case {case:?}: expected the envelope to state a request id, got {request_id:?}"
    );
}

/// One row of the resolution table: the case, the identifier the create names its key by and
/// whether the transform must be registered.
struct ResolutionRow {
    case: &'static str,
    /// The name the create registers the transform under.
    name: &'static str,
    /// The `KmsKeyId` the create sends, built from the key this suite minted.
    key: String,
    /// Whether the create must be served.
    created: bool,
}

#[tokio::test]
async fn a_transform_is_registered_only_under_a_key_kms_resolves() {
    let router = emulator_with_kms_and_iam();
    let role_name = "glue-ml-key-reader";
    let role = given_role(&router, role_name, Some(may_describe_every_key())).await;
    let (key_id, key_arn) = create_key(&router, "the transform's user data key").await;
    let alias = "alias/ml-user-data";
    kms_ok(
        &router,
        "CreateAlias",
        &json!({ "AliasName": alias, "TargetKeyId": &key_id }),
    )
    .await;

    let rows = vec![
        ResolutionRow {
            case: "the key id of a key this account holds",
            name: "by-key-id",
            key: key_id.clone(),
            created: true,
        },
        ResolutionRow {
            case: "the key ARN of that same key",
            name: "by-key-arn",
            key: key_arn.clone(),
            created: true,
        },
        ResolutionRow {
            case: "an alias of that same key",
            name: "by-alias",
            key: alias.to_string(),
            created: true,
        },
        ResolutionRow {
            case: "a well-formed key ARN this account holds no key for",
            name: "unheld-arn",
            key: format!(
                "arn:aws:kms:{REGION}:{ACCOUNT_ID}:key/9f1c2b3a-4d5e-4f60-8a9b-0c1d2e3f4a5b"
            ),
            created: false,
        },
        ResolutionRow {
            case: "a bare key id this account holds no key for",
            name: "unheld-id",
            key: "9f1c2b3a-4d5e-4f60-8a9b-0c1d2e3f4a5b".to_string(),
            created: false,
        },
        ResolutionRow {
            case: "a multi-Region key id this account holds no key for",
            name: "unheld-multi-region",
            key: "mrk-9f1c2b3a4d5e4f608a9b0c1d2e3f4a5b".to_string(),
            created: false,
        },
        ResolutionRow {
            case: "an alias this account holds nothing under",
            name: "unheld-alias",
            key: "alias/never-created".to_string(),
            created: false,
        },
        ResolutionRow {
            case: "a string that is no key identifier at all",
            name: "not-an-identifier",
            key: "the-teams-key".to_string(),
            created: false,
        },
        ResolutionRow {
            case: "a key ARN whose resource is no key id",
            name: "malformed-arn",
            key: format!("arn:aws:kms:{REGION}:{ACCOUNT_ID}:key/the-teams-key"),
            created: false,
        },
        ResolutionRow {
            case: "an ARN of another service entirely",
            name: "not-a-key-arn",
            key: format!("arn:aws:s3:::{ACCOUNT_ID}-bucket"),
            created: false,
        },
    ];

    for row in rows {
        let (status, answered) = call(
            &router,
            "CreateMLTransform",
            &body(row.name, &role, encryption_naming(&row.key)),
        )
        .await;
        if row.created {
            assert_eq!(
                status, 200,
                "case {:?}: a key KMS resolves must be admitted, got {status} with {answered}",
                row.case
            );
            let id = answered["TransformId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the create must answer a TransformId, got {answered}",
                        row.case
                    )
                })
                .to_string();
            // Read it back through the reader that addresses one transform: what the create
            // stored is what a later read reports.
            let read = ok(&router, "GetMLTransform", &json!({ "TransformId": &id })).await;
            assert_eq!(
                read["TransformEncryption"]["MlUserDataEncryption"]["KmsKeyId"].as_str(),
                Some(row.key.as_str()),
                "case {:?}: expected the stored key {:?}, got {read}",
                row.case,
                row.key
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {:?}: a key KMS resolves nothing for must be refused, got {status} with \
             {answered}",
            row.case
        );
        assert!(
            error_code(&answered).ends_with("InvalidInputException"),
            "case {:?}: expected InvalidInputException, got {answered}",
            row.case
        );
        let message = error_message(&answered);
        assert_eq!(
            message, KEY_UNRESOLVED,
            "case {:?}: expected Message {KEY_UNRESOLVED:?}, got {message:?}",
            row.case
        );
        assert!(
            !is_stored(&router, row.name).await,
            "case {:?}: a refused create must store no transform, but {} is listed",
            row.case,
            row.name
        );
    }
}

#[tokio::test]
async fn a_key_the_transform_could_not_be_encrypted_under_is_refused() {
    let router = emulator_with_kms_and_iam();
    let role_name = "glue-ml-key-states";
    let role = given_role(&router, role_name, Some(may_describe_every_key())).await;

    // (case, the name the create registers, the key the row stands up)
    let disabled = create_key(&router, "a key its owner turned off").await.0;
    kms_ok(&router, "DisableKey", &json!({ "KeyId": &disabled })).await;
    let deleting = create_key(&router, "a key whose deletion is scheduled").await.0;
    kms_ok(
        &router,
        "ScheduleKeyDeletion",
        &json!({ "KeyId": &deleting, "PendingWindowInDays": 7 }),
    )
    .await;
    // "SIGN_VERIFY" over an asymmetric spec: a key whose material is a key PAIR, so no data key
    // is ever generated under it (source: `smithy_query shape=KeySpec` of the key service's
    // model, whose `RSA_2048` is one of the asymmetric specs).
    let asymmetric = kms_ok(
        &router,
        "CreateKey",
        &json!({
            "Description": "a key that signs rather than encrypts",
            "KeySpec": "RSA_2048",
            "KeyUsage": "SIGN_VERIFY",
        }),
    )
    .await["KeyMetadata"]["KeyId"]
        .as_str()
        .expect("CreateKey reports a KeyId")
        .to_string();

    let rows = [
        ("a key its owner turned off", "under-a-disabled-key", disabled),
        (
            "a key whose deletion is scheduled",
            "under-a-deleting-key",
            deleting,
        ),
        (
            "a key no data key can be generated under",
            "under-an-asymmetric-key",
            asymmetric,
        ),
    ];
    for (case, name, key) in rows {
        let (status, answered) = call(
            &router,
            "CreateMLTransform",
            &body(name, &role, encryption_naming(&key)),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a key the transform could not be encrypted under must be refused, \
             got {status} with {answered}"
        );
        assert!(
            error_code(&answered).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {answered}"
        );
        assert_eq!(
            error_message(&answered),
            KEY_UNRESOLVED,
            "case {case:?}: expected Message {KEY_UNRESOLVED:?}, got {answered}"
        );
        assert!(
            !is_stored(&router, name).await,
            "case {case:?}: a refused create must store no transform, but {name} is listed"
        );
    }
}

#[tokio::test]
async fn a_key_whose_own_policy_grants_the_role_is_admitted() {
    let router = emulator_with_kms_and_iam();
    let role_name = "ml-key-granted-by-the-key";
    // The role carries NO identity document of its own: the key's own policy is the half that
    // admits the read.
    let role = given_role(&router, role_name, None).await;
    let (key_id, key_arn) = create_key(&router, "a key whose policy grants the role").await;
    // The statement naming the account's root user is the one every key policy carries, so the
    // caller that attaches this one can still manage the key; the second grants the transform's
    // role the key read, scoped to the requests that arrive THROUGH this service — the path the
    // read is made over ("kms:ViaService … limits use of a KMS key to requests from specified
    // Amazon Web Services services", the key service's own condition keys).
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root") },
                "Action": "kms:*",
                "Resource": "*",
            },
            {
                "Effect": "Allow",
                "Principal": { "AWS": &role },
                "Action": DESCRIBE_KEY,
                "Resource": "*",
                "Condition": {
                    "StringEquals": { "kms:ViaService": format!("glue.{REGION}.amazonaws.com") },
                },
            },
        ],
    });
    kms_ok(
        &router,
        "PutKeyPolicy",
        &json!({ "KeyId": &key_arn, "PolicyName": "default", "Policy": policy.to_string() }),
    )
    .await;

    let (status, answered) = call(
        &router,
        "CreateMLTransform",
        &body(role_name, &role, encryption_naming(&key_id)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a key whose own policy grants the role\": expected the create to be served, got \
         {status} with {answered}"
    );
    assert!(
        is_stored(&router, role_name).await,
        "case \"a key whose own policy grants the role\": the transform must be stored"
    );
}

/// One row of the authorization table: what the row's role carries and what the create must
/// answer.
struct GrantRow {
    case: &'static str,
    /// The role the row stands up, which is also the transform's name.
    role: &'static str,
    /// The inline policy that role carries, if any.
    identity: Option<Value>,
    /// The clause the relayed refusal must carry, or `None` for a row that must be admitted.
    clause: Option<&'static str>,
}

#[tokio::test]
async fn a_transform_is_registered_only_under_a_key_its_role_may_read() {
    let router = emulator_with_kms_and_iam();
    let (key_id, key_arn) = create_key(&router, "the transform's user data key").await;
    let other_key = format!("arn:aws:kms:{REGION}:{ACCOUNT_ID}:key/11111111-2222-4333-8444-555555555555");

    let rows = vec![
        GrantRow {
            case: "a role the account holds with no document at all",
            role: "ml-key-no-document",
            identity: None,
            clause: Some(NO_GRANT),
        },
        GrantRow {
            case: "a role granted another action of the key service",
            role: "ml-key-decrypt-only",
            identity: Some(policy("Allow", "kms:Decrypt", &key_arn)),
            clause: Some(NO_GRANT),
        },
        GrantRow {
            case: "a role granted the key read on another key",
            role: "ml-key-other-key",
            identity: Some(policy("Allow", DESCRIBE_KEY, &other_key)),
            clause: Some(NO_GRANT),
        },
        GrantRow {
            case: "a role explicitly denied the key read",
            role: "ml-key-denied",
            identity: Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "kms:*", "Resource": "*" },
                    { "Effect": "Deny", "Action": DESCRIBE_KEY, "Resource": &key_arn },
                ],
            })),
            clause: Some(IDENTITY_DENY),
        },
        GrantRow {
            case: "a role granted the key read on that key",
            role: "ml-key-granted",
            identity: Some(policy("Allow", DESCRIBE_KEY, &key_arn)),
            clause: None,
        },
        GrantRow {
            case: "a role granted every key action by wildcard",
            role: "ml-key-wildcard",
            identity: Some(policy("Allow", "kms:*", "*")),
            clause: None,
        },
    ];

    for row in rows {
        let role = given_role(&router, row.role, row.identity.clone()).await;
        let (status, answered) = call(
            &router,
            "CreateMLTransform",
            &body(row.role, &role, encryption_naming(&key_id)),
        )
        .await;
        let Some(clause) = row.clause else {
            assert_eq!(
                status, 200,
                "case {:?}: a role that may read the key must be admitted, got {status} with \
                 {answered}",
                row.case
            );
            continue;
        };
        assert_eq!(
            status, 400,
            "case {:?}: a role that may not read the key must be refused, got {status} with \
             {answered}",
            row.case
        );
        assert!(
            error_code(&answered).ends_with("AccessDeniedException"),
            "case {:?}: expected AccessDeniedException, got {answered}",
            row.case
        );
        assert_relays_the_key_services_denial(
            row.case,
            &error_message(&answered),
            row.role,
            &key_arn,
            clause,
        );
        assert!(
            !is_stored(&router, row.role).await,
            "case {:?}: a refused create must store no transform, but {} is listed",
            row.case,
            row.role
        );
    }
}

#[tokio::test]
async fn nothing_definite_about_a_key_refuses_nothing() {
    let unheld = format!("arn:aws:kms:{REGION}:{ACCOUNT_ID}:key/9f1c2b3a-4d5e-4f60-8a9b-0c1d2e3f4a5b");
    // (case, the emulator the create is served by, the members the create carries, the name)
    let keyed = emulator_with_kms_and_iam();
    let role_name = "ml-key-nothing-shown";
    let role = given_role(&keyed, role_name, Some(may_describe_every_key())).await;
    let (key_id, _) = create_key(&keyed, "the transform's user data key").await;

    // A create that names NO key resolves none, whatever the role carries: the check is about
    // the key a request states.
    let bare = given_role(&keyed, "ml-key-bare-role", None).await;
    let (status, answered) = call(
        &keyed,
        "CreateMLTransform",
        &body("names-no-key", &bare, json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a create naming no key\": expected the create to be served, got {status} with \
         {answered}"
    );

    // A mode that encrypts nothing names no key either.
    let (status, answered) = call(
        &keyed,
        "CreateMLTransform",
        &body(
            "encryption-disabled",
            &bare,
            json!({
                "TransformEncryption": {
                    "MlUserDataEncryption": { "MlUserDataEncryptionMode": "DISABLED" },
                },
            }),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a mode naming no key\": expected the create to be served, got {status} with \
         {answered}"
    );

    // The key resolves and the role may read it, so the create is served — the control the rows
    // above are read against.
    let (status, answered) = call(
        &keyed,
        "CreateMLTransform",
        &body("resolvable-key", &role, encryption_naming(&key_id)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a resolvable key its role may read\": expected the create to be served, got \
         {status} with {answered}"
    );

    // With no KMS mounted beside this service, nothing is ANSWERED about an identifier KMS could
    // hold a key under, so such a key refuses nothing: this is the reading every other transform
    // suite in this crate registers its transforms under. A value in no key form at all is
    // answered without a lookup, so it is refused whatever is mounted — there was never anything
    // to resolve.
    let alone = emulator();
    // (case, the identifier the create names, whether the create must be served)
    for (case, key, served) in [
        ("a key ARN nothing holds", unheld.as_str(), true),
        ("an alias nothing holds", "alias/never-created", true),
        ("a value in no key form at all", "the-teams-key", false),
    ] {
        let (status, answered) = call(
            &alone,
            "CreateMLTransform",
            &body(case, "glue-ml-transform-role", encryption_naming(key)),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: with nothing to ask about the key the create must be served, got \
                 {status} with {answered}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: a value naming no key at all must be refused, got {status} with \
             {answered}"
        );
        assert_eq!(
            error_message(&answered),
            KEY_UNRESOLVED,
            "case {case:?}: expected Message {KEY_UNRESOLVED:?}, got {answered}"
        );
    }
}
