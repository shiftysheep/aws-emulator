// SPDX-License-Identifier: CC0-1.0

//! WHO writes the raw data of a report run into the bucket its group exports to, and what
//! SEALS it there.
//!
//! RULE under test: the objects a build puts in the account's object store are written BY the
//! project's service role — CodeBuild assumes that role for the build, so the store decides
//! each write against the policies in force on the role AND against the destination bucket's
//! own policy, as a write by that role. A bucket that admits only the build's role therefore
//! takes the export, and one that denies that role takes nothing and fails the phase that puts
//! the build's output. What the raw data is sealed with is the destination's own configuration:
//! `S3ReportExportConfig$encryptionKey` is "the encryption key for the report's encrypted raw
//! data", resolved to the account's managed Amazon S3 key when the configuration names none,
//! and `$encryptionDisabled` is the opt-out, whose objects take the bucket's own default
//! instead.
//!
//! Four services have to agree for that to hold — CodeBuild runs the build, Amazon S3 holds the
//! bucket, its policy and the objects, KMS holds the key a reference names and records what
//! sealed each object, IAM holds the role the build runs as — so this suite mounts them on ONE
//! engine, the way the assembled emulator does, and reads what arrived through Amazon S3's own
//! reads rather than out of CodeBuild.
//!
//! The rows differ along what the rule generalises over: what the destination's policy says
//! about the build's role, how the destination names its key, and whether it opts out of
//! encryption at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::artifact_upload_authorization::{create_bucket, keys_held, s3};
use super::build_log_delivery::{
    codebuild, json_call, project_body, role_stating, settled_build, LOG_ACTIONS,
};
use super::report_group_lifecycle::create_report_group_body;

/// KMS' `X-Amz-Target` prefix, from that service's own OPERATIONS.md.
const KMS_TARGET: &str = "TrentService";

/// The result file every row's build writes, and the document it holds — the raw data the
/// export has to carry verbatim.
const RESULT_FILE: &str = "result.xml";
/// See [`RESULT_FILE`].
const RESULT_XML: &str = "<testsuite name=\"unit\" tests=\"1\"><testcase name=\"one\"/></testsuite>";

/// The path every row's destination exports under.
const EXPORT_PATH: &str = "exports";

/// The `ServerSideEncryption` an object sealed with a KMS key reports, and the one the bucket's
/// own default gives an object that named none (`ServerSideEncryption`: AES256 | aws:kms |
/// aws:kms:dsse).
const SSE_KMS: &str = "aws:kms";
/// See [`SSE_KMS`].
const SSE_S3_MANAGED: &str = "AES256";

/// The IAM action the write of one exported object performs.
const PUT_OBJECT: &str = "s3:PutObject";

/// One emulator carrying IAM, CloudWatch Logs, Amazon S3, KMS and CodeBuild over ONE engine.
///
/// Its own rather than a sibling suite's: the key a destination names is resolved by the
/// service that HOLDS it, so this suite needs KMS mounted beside the other four.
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

/// A customer key of this account, answering its ARN.
async fn customer_key(router: &MultiServiceRouter) -> String {
    let created = kms(router, "CreateKey", &json!({})).await;
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a key ARN, got {created}"))
        .to_string()
}

/// A buildspec writing one JUnit document and declaring it as `group_arn`'s raw data.
fn buildspec(group_arn: &str) -> String {
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - mkdir -p junit\n      \
         - printf '%s' '{RESULT_XML}' > junit/{RESULT_FILE}\nreports:\n  \"{group_arn}\":\n    \
         files:\n      - {RESULT_FILE}\n    base-directory: junit\n    file-format: JUNITXML\n"
    )
}

/// What a row's exported object must be sealed with.
enum Sealed {
    /// Under KMS, recording exactly the key the destination named.
    ConfiguredKey,
    /// Under KMS with the account's managed key for the object store, whose ARN the store
    /// resolves for itself — so the row asserts the ALGORITHM and that SOME key was recorded.
    ManagedKey,
    /// Naming no encryption at all, so the object takes the bucket's own default.
    BucketDefault,
    /// Nothing at all: the store took no object, so the build's output phase failed.
    Nothing,
}

/// One row: what the bucket's policy says about the build's role, what the destination states
/// about its key, and what must then be at the export path.
struct Row {
    /// What every assertion of the row reports.
    case: &'static str,
    /// Whether the destination names the customer key this suite created.
    names_the_key: bool,
    /// Whether the destination opts out of encryption.
    encryption_disabled: bool,
    /// What the bucket's own policy says about the role the build runs as: `Some(effect)` puts
    /// a one-statement policy naming that role in force, `None` leaves the bucket without one.
    bucket_policy: Option<&'static str>,
    /// What the exported object must be sealed with.
    sealed: Sealed,
}

/// The rows: every shape the destination's policy and key configuration can take over the one
/// write a report export makes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a customer key, into a bucket carrying no policy",
            names_the_key: true,
            encryption_disabled: false,
            bucket_policy: None,
            sealed: Sealed::ConfiguredKey,
        },
        Row {
            // The issue's own arm: the bucket admits the build's role and denies every other
            // principal, which is the documented way to lock an export destination down. The
            // write is made BY that role, so it lands.
            case: "a bucket whose policy admits only the build's service role",
            names_the_key: true,
            encryption_disabled: false,
            bucket_policy: Some("Allow"),
            sealed: Sealed::ConfiguredKey,
        },
        Row {
            // And the other side of the same decision: a bucket that denies that role takes
            // nothing, however the role's own documents read.
            case: "a bucket whose policy denies the build's service role",
            names_the_key: true,
            encryption_disabled: false,
            bucket_policy: Some("Deny"),
            sealed: Sealed::Nothing,
        },
        Row {
            case: "a destination naming no key, which exports under the managed key",
            names_the_key: false,
            encryption_disabled: false,
            bucket_policy: None,
            sealed: Sealed::ManagedKey,
        },
        Row {
            case: "a destination that opts out of encryption",
            names_the_key: true,
            encryption_disabled: true,
            bucket_policy: None,
            sealed: Sealed::BucketDefault,
        },
    ]
}

/// RULE: the raw data of a report run is written by the project's service role, into the bucket
/// the group exports to, sealed as that destination configures it.
#[tokio::test]
async fn a_report_export_is_written_by_the_service_role_under_the_configured_key() {
    let router = emulator();
    let key_arn = customer_key(&router).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("codebuild-report-export-{index:02}");
        let role_name = format!("codebuild-report-export-role-{index:02}");
        let role = role_stating(
            &router,
            &role_name,
            json!([
                {"Effect": "Allow", "Action": LOG_ACTIONS, "Resource": "*"},
                {"Effect": "Allow", "Action": PUT_OBJECT, "Resource": "*"},
                // Sealing an object under a customer-managed key is a use of that key by
                // whoever writes it: "you must also have the kms:GenerateDataKey and
                // kms:Decrypt permissions" (`PutObject`'s own documentation of SSE-KMS).
                {
                    "Effect": "Allow",
                    "Action": ["kms:GenerateDataKey", "kms:Encrypt", "kms:Decrypt"],
                    "Resource": "*",
                },
            ]),
        )
        .await;
        create_bucket(case, &router, &bucket).await;
        if let Some(effect) = row.bucket_policy {
            put_bucket_policy(case, &router, &bucket, effect, &role).await;
        }

        let mut destination = json!({
            "bucket": bucket.clone(),
            "path": EXPORT_PATH,
            "packaging": "NONE",
            "encryptionDisabled": row.encryption_disabled,
        });
        if let (Value::Object(members), true) = (&mut destination, row.names_the_key) {
            members.insert("encryptionKey".to_string(), json!(key_arn.clone()));
        }
        let group_name = format!("report-export-group-{index:02}");
        let group = codebuild(
            &router,
            case,
            "CreateReportGroup",
            &create_report_group_body(
                &group_name,
                "TEST",
                json!({"exportConfigType": "S3", "s3Destination": destination}),
                None,
            ),
        )
        .await;
        let group_arn = group["reportGroup"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the group must carry an ARN, got {group}"))
            .to_string();

        let project = format!("report-export-project-{index:02}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(&project, &role, &buildspec(&group_arn), json!({})),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        let keys = keys_held(case, &router, &bucket).await;

        if matches!(row.sealed, Sealed::Nothing) {
            assert_eq!(
                build["buildStatus"],
                json!("FAILED"),
                "case {case:?}: a build whose export is refused must end FAILED, got {build}"
            );
            let phase = phase_of(&build, "UPLOAD_ARTIFACTS");
            assert_eq!(
                phase["phaseStatus"],
                json!("FAILED"),
                "case {case:?}: expected the output phase to carry the refusal, got {phase}"
            );
            assert!(
                keys.is_empty(),
                "case {case:?}: a refused export writes nothing, got {keys:?}"
            );
            continue;
        }

        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build exporting its report must succeed, got {build}"
        );
        assert_eq!(
            keys.len(),
            1,
            "case {case:?}: expected the one exported raw file, got {keys:?}"
        );
        let key = keys[0].clone();
        assert!(
            key.starts_with(&format!("{EXPORT_PATH}/")),
            "case {case:?}: expected the object under the configured path, got {key:?}"
        );
        // The raw data is the document the build's own command wrote, verbatim.
        let body = object_text(&router, &bucket, &key).await;
        assert_eq!(
            body.as_deref(),
            Some(RESULT_XML),
            "case {case:?}: expected the exported raw data to be the build's own document, got \
             {body:?}"
        );
        // And the build names the one run it minted for the group.
        let minted = build["reportArns"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            minted.len(),
            1,
            "case {case:?}: expected the build to name the one run it minted, got {build}"
        );

        let stored = sealed_under(&router, &bucket, &key).await;
        let (algorithm, recorded) = stored
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: expected the object at {key}, got nothing"));
        match row.sealed {
            Sealed::ConfiguredKey => assert_eq!(
                (algorithm.as_str(), recorded.as_deref()),
                (SSE_KMS, Some(key_arn.as_str())),
                "case {case:?}: expected the export sealed under {key_arn:?}, got {stored:?}"
            ),
            Sealed::ManagedKey => {
                assert_eq!(
                    algorithm, SSE_KMS,
                    "case {case:?}: expected the export under KMS encryption, got {stored:?}"
                );
                assert!(
                    recorded.is_some_and(|key| !key.is_empty()),
                    "case {case:?}: an object under KMS records the key it was sealed with, got \
                     {stored:?}"
                );
            }
            Sealed::BucketDefault => assert_eq!(
                algorithm, SSE_S3_MANAGED,
                "case {case:?}: a destination that opted out takes the bucket's own default, \
                 got {stored:?}"
            ),
            Sealed::Nothing => unreachable!("handled above"),
        }
    }
}

/// Put a one-statement policy on `bucket` whose `effect` names `role_arn` as its principal: the
/// `Allow` form admits that role and, through its `NotPrincipal` deny, every other principal is
/// refused; the `Deny` form refuses the role itself.
async fn put_bucket_policy(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
    effect: &str,
    role_arn: &str,
) {
    let resource = format!("arn:aws:s3:::{bucket}/*");
    let statements = if effect == "Deny" {
        json!([{
            "Effect": "Deny",
            "Principal": {"AWS": role_arn},
            "Action": PUT_OBJECT,
            "Resource": resource,
        }])
    } else {
        json!([
            {
                "Effect": "Allow",
                "Principal": {"AWS": role_arn},
                "Action": PUT_OBJECT,
                "Resource": resource.clone(),
            },
            {
                "Effect": "Deny",
                "NotPrincipal": {"AWS": role_arn},
                "Action": PUT_OBJECT,
                "Resource": resource,
            },
        ])
    };
    let document = json!({"Version": "2012-10-17", "Statement": statements}).to_string();
    s3(router)
        .put_bucket_policy()
        .bucket(bucket)
        .policy(document)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the policy of {bucket} must be stored, got {error:?}")
        });
}

/// The phase `phase_type` of `build`.
fn phase_of(build: &Value, phase_type: &str) -> Value {
    build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|phase| phase["phaseType"] == json!(phase_type))
        .unwrap_or_else(|| panic!("expected a {phase_type} phase, got {build}"))
}

/// What the object store reports the object `key` of `bucket` was stored under: its
/// `ServerSideEncryption` and the key it records — `None` when the store holds no such object.
async fn sealed_under(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> Option<(String, Option<String>)> {
    let headed = s3(router)
        .head_object()
        .bucket(bucket)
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

/// The text the object `key` of `bucket` holds — `None` when the store serves no such object.
async fn object_text(router: &MultiServiceRouter, bucket: &str, key: &str) -> Option<String> {
    let object = s3(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .ok()?;
    let bytes = object.body.collect().await.ok()?.into_bytes();
    String::from_utf8(bytes.to_vec()).ok()
}
