// SPDX-License-Identifier: CC0-1.0

//! A report export into a bucket whose policy is scoped to ONE PRINCIPAL ARN.
//!
//! RULE under test: a call made for a build is made by an assumed-role session of the project's
//! service role, and "for IAM roles, the request context returns the ARN of the role, not the ARN
//! of the user that assumed the role" (`aws:PrincipalArn`), so every document in force is decided
//! against THAT role's ARN. A bucket policy that denies every principal whose `aws:PrincipalArn`
//! is not the build's service role therefore still lets the build's own export land, while one
//! whose clause names any other ARN refuses it and nothing is written.
//!
//! The rows differ along what the rule generalises over: the comparison the clause is written
//! with (string and ARN spellings, positive and negated), whose ARN it names, and whether the
//! clause is on a grant or on a deny.

use serde_json::json;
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

/// The `ServerSideEncryption` an object sealed with a KMS key reports (`ServerSideEncryption`:
/// AES256 | aws:kms | aws:kms:dsse).
const SSE_KMS: &str = "aws:kms";

/// The IAM action the write of one exported object performs.
const PUT_OBJECT: &str = "s3:PutObject";

/// An ARN naming a role this account does not hold, which a clause scoping the bucket to
/// SOMEBODY ELSE names.
const ANOTHER_ROLE: &str = "arn:aws:iam::123456789012:role/somebody-else";

/// One emulator carrying IAM, CloudWatch Logs, Amazon S3, KMS and CodeBuild over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        std::sync::Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_kms_trentservice::EmulatedService::new(std::sync::Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(engine),
    );
    router
}

/// A customer key of this account, answering its ARN.
async fn customer_key(router: &MultiServiceRouter) -> String {
    let (status, created) = json_call(router, "kms", KMS_TARGET, "CreateKey", &json!({})).await;
    assert_eq!(
        status, 200,
        "setup: kms CreateKey must answer 200, got {status} with {created}"
    );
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

/// One row: the statement the bucket's policy carries over `aws:PrincipalArn`, and whether the
/// build's own export is then written.
struct Row {
    /// What every assertion of the row reports.
    case: &'static str,
    /// The `Effect` of the bucket policy's one statement.
    effect: &'static str,
    /// The condition operator that statement compares `aws:PrincipalArn` with.
    operator: &'static str,
    /// Whether the clause names the build's own service role, or another account's role.
    names_the_build_role: bool,
    /// Whether the export must land in the bucket.
    exports: bool,
}

/// The rows: the shapes a principal-scoped bucket policy takes over the one write an export
/// makes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded arrangement: everybody but the build's role is denied, and the build
            // writes AS that role, so its export lands.
            case: "a deny of every principal whose ARN is not the build's role",
            effect: "Deny",
            operator: "StringNotEquals",
            names_the_build_role: true,
            exports: true,
        },
        Row {
            case: "the same deny written with the ARN comparison",
            effect: "Deny",
            operator: "ArnNotEquals",
            names_the_build_role: true,
            exports: true,
        },
        Row {
            case: "a grant conditioned on the build's own role",
            effect: "Allow",
            operator: "StringEquals",
            names_the_build_role: true,
            exports: true,
        },
        Row {
            case: "a deny of every principal whose ARN is not somebody else's role",
            effect: "Deny",
            operator: "StringNotEquals",
            names_the_build_role: false,
            exports: false,
        },
        Row {
            case: "a deny naming the build's own role",
            effect: "Deny",
            operator: "StringEquals",
            names_the_build_role: true,
            exports: false,
        },
    ]
}

/// RULE: the documents in force on a build's export are decided against the ARN of the role the
/// build runs as.
#[tokio::test]
async fn an_export_is_decided_against_the_arn_of_the_role_the_build_runs_as() {
    let router = emulator();
    let key_arn = customer_key(&router).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("codebuild-principal-scoped-{index:02}");
        let role_name = format!("codebuild-principal-scoped-role-{index:02}");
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
        let named = if row.names_the_build_role {
            role.clone()
        } else {
            ANOTHER_ROLE.to_string()
        };
        put_principal_scoped_policy(case, &router, &bucket, row.effect, row.operator, &named).await;

        let group_name = format!("principal-scoped-group-{index:02}");
        let group = codebuild(
            &router,
            case,
            "CreateReportGroup",
            &create_report_group_body(
                &group_name,
                "TEST",
                json!({
                    "exportConfigType": "S3",
                    "s3Destination": {
                        "bucket": bucket.clone(),
                        "path": EXPORT_PATH,
                        "packaging": "NONE",
                        "encryptionKey": key_arn.clone(),
                        "encryptionDisabled": false,
                    },
                }),
                None,
            ),
        )
        .await;
        let group_arn = group["reportGroup"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the group must carry an ARN, got {group}"))
            .to_string();

        let project = format!("principal-scoped-project-{index:02}");
        codebuild(
            &router,
            case,
            "CreateProject",
            &project_body(&project, &role, &buildspec(&group_arn), json!({})),
        )
        .await;
        let build = settled_build(&router, case, &project).await;
        let keys = keys_held(case, &router, &bucket).await;

        if !row.exports {
            assert_eq!(
                build["buildStatus"],
                json!("FAILED"),
                "case {case:?}: a build whose export is refused must end FAILED, got {build}"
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
        assert_eq!(
            build["reportArns"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: expected the build to name the one run it minted, got {build}"
        );
        let body = object_text(&router, &bucket, &key).await;
        assert_eq!(
            body.as_deref(),
            Some(RESULT_XML),
            "case {case:?}: expected the exported raw data to be the build's own document, got \
             {body:?}"
        );
        let stored = sealed_under(&router, &bucket, &key).await;
        assert_eq!(
            stored
                .clone()
                .map(|(algorithm, recorded)| (algorithm, recorded.unwrap_or_default())),
            Some((SSE_KMS.to_string(), key_arn.clone())),
            "case {case:?}: expected the export sealed under {key_arn:?}, got {stored:?}"
        );
    }
}

/// Put a one-statement policy on `bucket` whose `effect` applies to every principal whose
/// `aws:PrincipalArn` the clause `operator` relates to `named`.
async fn put_principal_scoped_policy(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
    effect: &str,
    operator: &str,
    named: &str,
) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": "*",
            "Action": PUT_OBJECT,
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
            "Condition": {operator: {"aws:PrincipalArn": named}},
        }],
    })
    .to_string();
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

/// What the object store reports the object `key` of `bucket` was stored under: its
/// `ServerSideEncryption` and the key it records — `None` when it holds no such object.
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
