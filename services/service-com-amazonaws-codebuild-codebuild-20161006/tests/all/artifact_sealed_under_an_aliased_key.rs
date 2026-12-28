// SPDX-License-Identifier: CC0-1.0

//! What a build's output artifacts are SEALED with — read back out of the object store that
//! holds them.
//!
//! RULE under test: `Project$encryptionKey` is "the Key Management Service customer master key
//! (CMK) to be used for encrypting the build output artifacts … You can specify either the
//! Amazon Resource Name (ARN) of the CMK or, if available, the CMK's alias (using the format
//! `alias/<alias-name>`). If you don't specify a value, CodeBuild uses the managed CMK for
//! Amazon Simple Storage Service (Amazon S3)". Every spelling of ONE key therefore names that
//! one key: the key's own ARN, the bare alias form and the alias's own ARN all seal the build's
//! output under the key the reference RESOLVES to, which for an alias is its TARGET key — so the
//! object the upload wrote records the target key's ARN and never the alias's. A reference that
//! resolves to no key at all seals nothing: the object store refuses the write, so the
//! `UPLOAD_ARTIFACTS` phase ends `FAILED` carrying what it could not put, the build ends `FAILED`
//! — a terminal `StatusType`, never a build left in flight — and nothing of its output is at the
//! destination. A destination that OPTS OUT (`ProjectArtifacts$encryptionDisabled`, "set to true
//! if you do not want your output artifacts encrypted") names no encryption at all, so its
//! objects take the bucket's own default instead.
//!
//! Four services have to agree for that to hold — CodeBuild runs the build, Amazon S3 holds the
//! object and records what sealed it, KMS resolves the reference and holds the alias, and IAM
//! holds the role the build runs as — so this suite mounts all four on ONE engine, the way the
//! assembled emulator does, and reads what arrived through Amazon S3's own reads rather than out
//! of CodeBuild.
//!
//! The rows differ along what the rule generalises over: the FORM the reference takes, whether
//! it resolves to a key at all, whether the project names a key at all, and whether the
//! destination opts out.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, s3};
use super::build_log_delivery::{
    codebuild, json_call, project_body, role_stating, settled_build, LOG_ACTIONS,
};
use super::project_build_lifecycle::REGION;

/// KMS' `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const KMS_TARGET: &str = "TrentService";

/// The bucket every row's artifacts are bound for.
const BUCKET: &str = "codebuild-aliased-artifacts";

/// The file every row's build writes, and the one path its `artifacts` section declares.
const PRODUCED_FILE: &str = "result.txt";

/// The `ServerSideEncryption` value an object sealed with a KMS key reports, and the one the
/// bucket's own default gives an object that named none (`ServerSideEncryption`: AES256 |
/// aws:kms | aws:kms:dsse).
const SSE_KMS: &str = "aws:kms";
/// See [`SSE_KMS`].
const SSE_S3_MANAGED: &str = "AES256";

/// One emulator carrying IAM, CloudWatch Logs, Amazon S3, KMS and CodeBuild over ONE engine.
///
/// Its own rather than the one `artifact_upload_authorization.rs` shares: the key a reference
/// names is resolved by the service that HOLDS it, so this suite needs one more service mounted
/// beside those four.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// One KMS operation that has to succeed.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, answer) = json_call(router, "kms", KMS_TARGET, operation, body).await;
    assert_eq!(
        status, 200,
        "setup: kms {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// The ARN a KMS alias of this account carries in `REGION` — the form `encryptionKey` takes when
/// a caller names the alias by its own ARN rather than by `alias/<alias-name>`.
fn alias_arn(alias_name: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:{alias_name}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// Create a customer key and an alias pointing at it, answering `(the key's ARN, the alias name)`.
async fn aliased_key(router: &MultiServiceRouter, alias: &str) -> (String, String) {
    let created = kms(router, "CreateKey", &json!({})).await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a key ARN, got {created}"))
        .to_string();
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let alias_name = format!("alias/{alias}");
    kms(
        router,
        "CreateAlias",
        &json!({"AliasName": alias_name, "TargetKeyId": key_id}),
    )
    .await;
    (key_arn, alias_name)
}

/// The buildspec every row runs: one command writing one file, and an `artifacts` section
/// declaring exactly that file.
fn buildspec() -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - \"printf '%s' sealed > \
         {PRODUCED_FILE}\"\nartifacts:\n  files:\n    - {PRODUCED_FILE}\n"
    )
}

/// What the object store reports the object `key` of [`BUCKET`] was stored under: its
/// `ServerSideEncryption` and the key it records — `None` when the store holds no such object.
async fn sealed_under(router: &MultiServiceRouter, key: &str) -> Option<(String, Option<String>)> {
    let headed = s3(router)
        .head_object()
        .bucket(BUCKET)
        .key(key)
        .send()
        .await
        .ok()?;
    Some((
        headed
            .server_side_encryption()
            .map(|algorithm| algorithm.as_str().to_string())
            .unwrap_or_default(),
        headed.ssekms_key_id().map(str::to_string),
    ))
}

/// What a row's artifact object must be sealed with.
enum Sealed {
    /// Under KMS, recording exactly this key's ARN.
    Key(String),
    /// Under KMS, with the account's own managed key for the object store — whose ARN the store
    /// resolves for itself, so the row asserts the ALGORITHM and that SOME key was recorded
    /// rather than a key this suite created.
    ManagedKey,
    /// Naming no encryption at all, so the object takes the bucket's own default.
    BucketDefault,
    /// Nothing at all: no object is at the destination.
    Nothing,
}

/// One row: the case, the `encryptionKey` the project states (`None` states none at all), the
/// extra `artifacts` members beside the destination, and what the object must be sealed with.
struct Row {
    case: &'static str,
    encryption_key: Option<String>,
    artifacts: Value,
    sealed: Sealed,
}

/// RULE: every spelling of one key seals the build's artifact under the key the reference
/// resolves to; a project naming none runs with the account's managed key; a destination that
/// opts out takes the bucket's own default; and a reference that resolves to no key fails the
/// build at its upload.
#[tokio::test]
async fn a_builds_artifact_is_sealed_under_the_key_its_reference_resolves_to() {
    let router = emulator();
    let role = role_stating(
        &router,
        "codebuild-alias-key-role",
        json!([
            {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
            {"Effect": "Allow", "Action": "s3:PutObject", "Resource": "*"},
            // The build writes its artifact AS this role, and sealing an object under a
            // customer-managed key is a use of that key by whoever writes it: "you must also
            // have the kms:GenerateDataKey and kms:Decrypt permissions" (`PutObject`'s own
            // documentation of SSE-KMS), so the role the build runs as carries them.
            {
                "Effect": "Allow",
                "Action": ["kms:GenerateDataKey", "kms:Encrypt", "kms:Decrypt"],
                "Resource": "*",
            },
        ]),
    )
    .await;
    create_bucket("setup", &router, BUCKET).await;
    let (key_arn, alias_name) = aliased_key(&router, "build-artifacts").await;

    let rows: Vec<Row> = vec![
        Row {
            case: "the key's own ARN",
            encryption_key: Some(key_arn.clone()),
            artifacts: json!({}),
            sealed: Sealed::Key(key_arn.clone()),
        },
        Row {
            case: "the bare alias form the member documents",
            encryption_key: Some(alias_name.clone()),
            artifacts: json!({}),
            sealed: Sealed::Key(key_arn.clone()),
        },
        Row {
            case: "the alias's own ARN, which names the same alias",
            encryption_key: Some(alias_arn(&alias_name)),
            artifacts: json!({}),
            sealed: Sealed::Key(key_arn.clone()),
        },
        Row {
            case: "a project naming no key at all, which runs with the managed key",
            encryption_key: None,
            artifacts: json!({}),
            sealed: Sealed::ManagedKey,
        },
        Row {
            case: "a destination that opts out of encryption",
            encryption_key: Some(key_arn.clone()),
            artifacts: json!({"encryptionDisabled": true}),
            sealed: Sealed::BucketDefault,
        },
        Row {
            // Well formed, and nothing behind it: the write is refused inside the object store,
            // so the build ends at a terminal status with nothing at its destination.
            case: "an alias this endpoint holds no key for",
            encryption_key: Some(alias_arn("alias/nothing-points-here")),
            artifacts: json!({}),
            sealed: Sealed::Nothing,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let project = format!("aliased-key-project-{index:02}");
        let path = format!("out{index:02}");
        let mut artifacts = json!({
            "type": "S3",
            "location": BUCKET,
            "path": path.clone(),
            // "If you set the name to be a forward slash ('/'), then the artifact is stored in
            // the root of the output bucket", so the key the destination composes is the row's
            // own path.
            "name": "/",
        });
        if let (Value::Object(target), Value::Object(members)) = (&mut artifacts, row.artifacts) {
            target.extend(members);
        }
        let mut extra = json!({"artifacts": artifacts});
        if let (Value::Object(members), Some(named)) = (&mut extra, row.encryption_key) {
            members.insert("encryptionKey".to_string(), json!(named));
        }
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(&project, &role, &buildspec(), extra),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        let object_key = format!("{path}/{PRODUCED_FILE}");
        let stored = sealed_under(&router, &object_key).await;

        if matches!(row.sealed, Sealed::Nothing) {
            assert_eq!(
                build["buildStatus"],
                json!("FAILED"),
                "case {case:?}: a build whose output cannot be sealed must end FAILED, got {build}"
            );
            let phase = build["phases"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|phase| phase["phaseType"] == json!("UPLOAD_ARTIFACTS"))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected an UPLOAD_ARTIFACTS phase, got {build}")
                });
            assert_eq!(
                phase["phaseStatus"],
                json!("FAILED"),
                "case {case:?}: expected the upload phase to report the refusal, got {phase}"
            );
            assert_eq!(
                stored, None,
                "case {case:?}: a refused upload writes nothing, got {stored:?}"
            );
            continue;
        }

        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build writing its artifact must succeed, got {build}"
        );
        let (algorithm, recorded) = stored.clone().unwrap_or_else(|| {
            panic!("case {case:?}: expected the object at {object_key}, got nothing")
        });
        match row.sealed {
            Sealed::Key(expected) => assert_eq!(
                (algorithm.as_str(), recorded.as_deref()),
                (SSE_KMS, Some(expected.as_str())),
                "case {case:?}: expected the object at {object_key} sealed under {expected:?}, \
                 got {stored:?}"
            ),
            Sealed::ManagedKey => {
                assert_eq!(
                    algorithm, SSE_KMS,
                    "case {case:?}: expected the object under KMS encryption, got {stored:?}"
                );
                assert!(
                    recorded.is_some_and(|key| !key.is_empty()),
                    "case {case:?}: an object under KMS records the key it was sealed with, got \
                     {stored:?}"
                );
            }
            Sealed::BucketDefault => assert_eq!(
                algorithm, SSE_S3_MANAGED,
                "case {case:?}: a destination that opted out takes the bucket's own default, got \
                 {stored:?}"
            ),
            Sealed::Nothing => unreachable!("handled above"),
        }
    }
}
