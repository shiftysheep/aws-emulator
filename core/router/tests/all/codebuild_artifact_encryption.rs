// SPDX-License-Identifier: CC0-1.0

//! What a CodeBuild build's output artifacts are SEALED with in the account's object store.
//!
//! RULE: a build's output artifacts are encrypted with the KMS key the build runs with —
//! `Project$encryptionKey` ("if you don't specify a value, CodeBuild uses the managed CMK for
//! Amazon Simple Storage Service"), with `StartBuild$encryptionKeyOverride` applied over it —
//! so every object the upload writes carries server-side encryption with that key, and the
//! object store reports the key the reference resolved to whichever of its spellings the
//! project named. A destination that OPTS OUT (`ProjectArtifacts$encryptionDisabled`, "set to
//! true if you do not want your output artifacts encrypted") names no encryption at all, so
//! its objects take the bucket's own default instead; the opt-out is the DESTINATION's, so a
//! build that overrides it for its own run leaves the project's own destination as it was.
//!
//! Four crates have to agree for that to hold — CodeBuild runs the build, Amazon S3 holds the
//! object and records what it was stored under, KMS resolves the key a reference names and IAM
//! holds the role the build runs as — so the suite lives here rather than in the CodeBuild
//! crate, exactly as `codebuild_s3_build_output.rs` does for the destination a build uploads
//! to. The wire those services are driven over is that suite's, shared rather than copied: the
//! router's one integration-test target compiles every suite into one binary whose code has to
//! stay inside the link budget, so a second copy of the same request builder is code for
//! nothing.
//!
//! The rows span what the rule generalises over: a project that names no key at all (the
//! account's managed key for the object store), one that names a customer key by its ARN, one
//! that names the same key by an ALIAS, a destination that opts out, and a build that
//! overrides the flag the project stored.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The request builder, the CodeBuild wire, the bucket and the role every row needs are the
// ones `codebuild_s3_build_output.rs` owns: the same four services over the same Region.
use crate::codebuild_s3_build_output::{
    codebuild, codebuild_role, create_bucket, send, settled, REGION,
};

/// The `ServerSideEncryption` value an object encrypted with a KMS key reports, and the one
/// the bucket's own default gives an object that named none (`ServerSideEncryption`: AES256 |
/// aws:kms | aws:kms:dsse).
///
/// `pub(crate)` with the helpers below: the suite that pins what a report group's S3 export is
/// sealed with (`codebuild_report_export_to_s3.rs`) reads the same two answers out of the same
/// store, so the documented values live here once.
pub(crate) const SSE_KMS: &str = "aws:kms";
/// See [`SSE_KMS`].
pub(crate) const SSE_S3_MANAGED: &str = "AES256";

/// The emulator for this suite: the three services `codebuild_s3_build_output.rs` mounts plus
/// KMS, on ONE engine exactly as the router mounts them, with request authentication off so
/// each call carries a credential scope (naming the Region and the service) without a computed
/// signature.
///
/// Its own, rather than that suite's: the key a reference names is resolved by the service that
/// holds it, so this suite needs one more service mounted beside the three.
///
/// `pub(crate)` with the two helpers below: the suite that pins what a report group's S3 export
/// is sealed with (`codebuild_report_export_to_s3.rs`) needs the same four services and reads
/// the same two answers, so it shares them rather than growing a second copy.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codebuild_codebuild_20161006::EmulatedService::new(Arc::clone(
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
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One awsJson1_1 call to KMS, over the shared request builder.
async fn kms(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let (status, bytes) = send(
        router,
        "kms",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1".to_string()),
            ("x-amz-target", format!("TrentService.{operation}")),
        ],
        Bytes::from(serde_json::to_vec(&body).expect("the test body serializes")),
    )
    .await;
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// What S3 reports an object was stored under: its `ServerSideEncryption` and, for an object
/// under a KMS key, the key that object records.
///
/// Built here rather than through the shared builder because what is read is the RESPONSE's
/// headers, which that builder does not hand back.
pub(crate) async fn sealed_under(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
) -> (String, Option<String>) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("HEAD")
        .uri(format!("https://{host}/{bucket}/{key}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert_eq!(
        response.status().as_u16(),
        200,
        "HeadObject({bucket}/{key}): expected the object to be there"
    );
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    (
        header("x-amz-server-side-encryption").unwrap_or_default(),
        header("x-amz-server-side-encryption-aws-kms-key-id"),
    )
}

/// Create a customer KMS key and an alias for it, answering `(key ARN, alias name)`.
pub(crate) async fn customer_key(router: &MultiServiceRouter, alias: &str) -> (String, String) {
    let (status, created) = kms(router, "CreateKey", json!({})).await;
    assert_eq!(
        status, 200,
        "setup: CreateKey must succeed, got {status} / {created}"
    );
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: expected a key ARN, got {created}"))
        .to_string();
    let key_id = created["KeyMetadata"]["KeyId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let alias_name = format!("alias/{alias}");
    let (status, aliased) = kms(
        router,
        "CreateAlias",
        json!({"AliasName": alias_name, "TargetKeyId": key_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateAlias must succeed, got {status} / {aliased}"
    );
    (key_arn, alias_name)
}

/// Start a build of `project` with `overrides` and poll until it reports itself complete,
/// through the shared polling loop.
async fn settled_build(router: &MultiServiceRouter, project: &str, overrides: Value) -> Value {
    let mut request = json!({"projectName": project});
    if let (Value::Object(target), Value::Object(stated)) = (&mut request, &overrides) {
        for (name, value) in stated {
            target.insert(name.clone(), value.clone());
        }
    }
    let (status, started) = codebuild(router, "StartBuild", request).await;
    assert_eq!(
        status, 200,
        "StartBuild({project:?}): expected 200, got {status} / {started}"
    );
    let id = started["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("StartBuild({project:?}) must mint a build, got {started}"))
        .to_string();
    settled(router, &id).await
}

/// A buildspec whose build phase writes one file and declares it as the artifact.
fn buildspec() -> String {
    [
        "version: 0.2",
        "phases:",
        "  build:",
        "    commands:",
        "      - \"printf '%s' sealed > result.txt\"",
        "artifacts:",
        "  files:",
        "    - result.txt",
    ]
    .join("\n")
}

/// Create a project writing to `artifacts`, with `extra`'s members merged in.
async fn create_project(
    router: &MultiServiceRouter,
    name: &str,
    role_arn: &str,
    artifacts: Value,
    extra: Value,
) {
    let mut body = json!({
        "name": name,
        "source": {"type": "NO_SOURCE", "buildspec": buildspec()},
        "artifacts": artifacts,
        "environment": {
            "type": "LINUX_CONTAINER",
            "image": "aws/codebuild/standard:7.0",
            "computeType": "BUILD_GENERAL1_SMALL",
        },
        "serviceRole": role_arn,
    });
    if let (Value::Object(members), Value::Object(stated)) = (&mut body, &extra) {
        for (member, value) in stated {
            members.insert(member.clone(), value.clone());
        }
    }
    let (status, created) = codebuild(router, "CreateProject", body).await;
    assert_eq!(
        status, 200,
        "setup: CreateProject({name:?}) must succeed, got {status} / {created}"
    );
}

/// RULE: every object a build's upload writes is sealed under the key the build runs with,
/// and a destination that opts out of encryption takes the bucket's own default instead.
#[tokio::test]
async fn a_builds_artifacts_are_sealed_under_the_key_it_runs_with() {
    let router = emulator();
    let role = codebuild_role(&router, "artifact-encryption-role").await;
    create_bucket(&router, "sealed-artifacts").await;
    let (key_arn, alias_name) = customer_key(&router, "artifact-encryption").await;

    /// One row: the case, the project's `encryptionKey`, the `artifacts` it stores, the key
    /// under which the object must be sealed (`None` for the bucket's own default), and the
    /// path the artifact lands under.
    type Row = (&'static str, Option<String>, Value, Option<String>, &'static str);
    let rows: Vec<Row> = vec![
        (
            "a project naming no key at all, which runs with the account's managed key",
            None,
            json!({"type": "S3", "location": "sealed-artifacts", "path": "managed", "name": "/"}),
            // The managed key of the object store, whose ARN the store resolves for itself:
            // the row asserts the ALGORITHM alone, since the key is the account's rather than
            // one this test created.
            Some(String::new()),
            "managed/result.txt",
        ),
        (
            "a project naming a customer key by its ARN",
            Some(key_arn.clone()),
            json!({"type": "S3", "location": "sealed-artifacts", "path": "by-arn", "name": "/"}),
            Some(key_arn.clone()),
            "by-arn/result.txt",
        ),
        (
            "a project naming the same key by its ALIAS",
            Some(alias_name.clone()),
            json!({"type": "S3", "location": "sealed-artifacts", "path": "by-alias", "name": "/"}),
            Some(key_arn.clone()),
            "by-alias/result.txt",
        ),
        (
            "a destination that opts out of encryption",
            Some(key_arn.clone()),
            json!({
                "type": "S3",
                "location": "sealed-artifacts",
                "path": "opted-out",
                "name": "/",
                "encryptionDisabled": true,
            }),
            None,
            "opted-out/result.txt",
        ),
    ];

    for (index, (case, encryption_key, artifacts, sealed, key)) in rows.into_iter().enumerate() {
        let project = format!("sealed-project-{index:02}");
        let extra = match encryption_key {
            Some(named) => json!({"encryptionKey": named}),
            None => json!({}),
        };
        create_project(&router, &project, &role, artifacts, extra).await;
        let settled = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            settled["buildStatus"],
            json!("SUCCEEDED"),
            "case {case:?}: the build writing its artifact must succeed, got {settled}"
        );

        let (algorithm, recorded) = sealed_under(&router, "sealed-artifacts", key).await;
        match sealed {
            Some(expected_key) if expected_key.is_empty() => {
                assert_eq!(
                    algorithm, SSE_KMS,
                    "case {case:?}: expected the object under KMS encryption, got \
                     {algorithm:?}/{recorded:?}"
                );
                assert!(
                    recorded.is_some(),
                    "case {case:?}: an object under KMS records the key it was sealed with, \
                     got {recorded:?}"
                );
            }
            Some(expected_key) => {
                assert_eq!(
                    (algorithm.as_str(), recorded.as_deref()),
                    (SSE_KMS, Some(expected_key.as_str())),
                    "case {case:?}: expected the object sealed under {expected_key:?}"
                );
            }
            None => {
                assert_eq!(
                    algorithm, SSE_S3_MANAGED,
                    "case {case:?}: a destination that opted out takes the bucket's own \
                     default, got {algorithm:?}/{recorded:?}"
                );
            }
        }
    }
}

/// The same rule for the OVERRIDE: the opt-out belongs to the DESTINATION a build runs with, so
/// a build that overrides it writes its own objects under the bucket's default while the
/// project's own destination keeps encrypting.
#[tokio::test]
async fn a_build_that_overrides_the_opt_out_leaves_the_projects_destination_encrypting() {
    let router = emulator();
    let role = codebuild_role(&router, "artifact-override-role").await;
    create_bucket(&router, "override-artifacts").await;
    let (key_arn, _) = customer_key(&router, "artifact-override").await;

    create_project(
        &router,
        "override-project",
        &role,
        json!({
            "type": "S3",
            "location": "override-artifacts",
            "path": "inherited",
            "name": "/",
        }),
        json!({"encryptionKey": key_arn.clone()}),
    )
    .await;

    // The build that inherits the project's destination: its object is sealed under the
    // project's key.
    let inherited = settled_build(&router, "override-project", json!({})).await;
    assert_eq!(
        inherited["buildStatus"],
        json!("SUCCEEDED"),
        "the inheriting build must succeed, got {inherited}"
    );
    assert_eq!(
        sealed_under(&router, "override-artifacts", "inherited/result.txt").await,
        (SSE_KMS.to_string(), Some(key_arn.clone())),
        "the inheriting build's object must be sealed under the project's key"
    );

    // The build that overrides the destination, opting out: its own object takes the
    // bucket's default, and nothing about the project's destination changed.
    let overridden = settled_build(
        &router,
        "override-project",
        json!({"artifactsOverride": {
            "type": "S3",
            "location": "override-artifacts",
            "path": "overridden",
            "name": "/",
            "encryptionDisabled": true,
        }}),
    )
    .await;
    assert_eq!(
        overridden["buildStatus"],
        json!("SUCCEEDED"),
        "the overriding build must succeed, got {overridden}"
    );
    assert_eq!(
        sealed_under(&router, "override-artifacts", "overridden/result.txt")
            .await
            .0,
        SSE_S3_MANAGED,
        "the overriding build's object takes the bucket's own default"
    );

    let (status, read) = codebuild(
        &router,
        "BatchGetProjects",
        json!({"names": ["override-project"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} / {read}"
    );
    assert_eq!(
        read["projects"][0]["artifacts"]["encryptionDisabled"],
        json!(false),
        "the override is the BUILD's, so the project's destination keeps encrypting, got \
         {read}"
    );
}
