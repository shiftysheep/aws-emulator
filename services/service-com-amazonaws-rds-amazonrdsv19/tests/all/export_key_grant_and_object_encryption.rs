// SPDX-License-Identifier: CC0-1.0

//! What an ACCEPTED export leaves behind on its KMS key and on the objects it delivered.
//!
//! RULE: an export is performed WITH the key the request named — "the ID of the Amazon Web
//! Services KMS key to use to encrypt the data exported to Amazon S3" (`KmsKeyId`) — so two
//! things exist once it has completed, both naming that key by its OWN ARN whichever spelling
//! the request selected it with: AWS KMS holds the `kms:CreateGrant` the operation documents as
//! required, for the service that performs the export and constrained to the source it was
//! performed for, and every object the export delivered is stored under SSE-KMS with that key,
//! which is what a later read of one reports.
//!
//! The rows span what the rule generalises over: the spellings `KmsKeyId` publishes for one and
//! the same key — its id, its ARN and an alias of it — so what a row varies is the SPELLING and
//! not the key. The grant and the objects are read back through the services that OWN them (AWS
//! KMS's `ListGrants`, Amazon S3's `ListObjectsV2` and `HeadObject`), so what this suite finds is
//! what those services really hold.
//!
//! Amazon S3, IAM and AWS KMS are mounted beside this service on ONE engine, exactly as the
//! assembled router mounts them (`crate::rds_s3_integration::emulator`). This suite therefore
//! needs no cross-crate test target: it used to be driven in `core/router/tests/all/`, whose one
//! binary links every service crate of the workspace and has to stay inside the link budget the
//! merge gate enforces, and it reads the same four services here.

use serde_json::Value;
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{
    available_instance, create_bucket, emulator, export_role_policy, kms, role, s3,
};

/// The destination every export below writes into.
const BUCKET: &str = "emu-keygrant-destination";

/// The source every export below reads, and the snapshot taken of it.
const INSTANCE: &str = "emu-keygrant-source";
const SNAPSHOT: &str = "emu-keygrant-snapshot";

/// The alias one row names the key by.
const ALIAS: &str = "alias/emu-keygrant-key";

/// The service a snapshot export is performed by, and so the principal the grant it takes on
/// the key is created for ("Provide access to an Amazon S3 bucket using an IAM role", Exporting
/// DB snapshot data to Amazon S3). Written out here rather than read from the code under test.
const EXPORT_PRINCIPAL: &str = "export.rds.amazonaws.com";

/// The KMS operations the export's grant has to permit, so the data key it encrypts the
/// objects with can be created, used and read back.
const GRANTED_OPERATIONS: [&str; 4] = ["GenerateDataKey", "Encrypt", "Decrypt", "DescribeKey"];

/// The `ServerSideEncryption` value an object encrypted with a KMS key carries on the wire.
const KMS_SSE_ALGORITHM: &str = "aws:kms";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The grants AWS KMS itself holds on `key_arn`, read through its own `ListGrants`.
///
/// Driven as the JSON call an SDK client makes rather than through the generated client,
/// because the constraint an export's grant carries is the SOURCE it was taken for, which the
/// generated `GrantConstraints` does not model.
async fn listed_grants(router: &MultiServiceRouter, key_arn: &str) -> Value {
    let host = format!("kms.{REGION}.amazonaws.com");
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "TrentService.ListGrants")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/kms/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(::bytes::Bytes::from(
            serde_json::json!({ "KeyId": key_arn }).to_string(),
        ))
        .expect("a well-formed request");
    let (parts, body) = router.dispatch(request).await.into_parts();
    let body = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        parts.status.as_u16(),
        200,
        "AWS KMS must report the key's grants, got HTTP {} with {body}",
        parts.status.as_u16()
    );
    serde_json::from_str(&body).expect("AWS KMS answers JSON")
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_accepted_export_holds_a_grant_and_seals_its_objects_with_the_key() {
    let (router, _engine) = emulator();
    available_instance(&router, INSTANCE, "mysql").await;
    expect_ok(
        "snapshot the source",
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    // The snapshot is `creating` when the call answers and an export reads one that is
    // available: wait for that CONDITION rather than for a span.
    let described = params!["DBSnapshotIdentifier" => SNAPSHOT];
    let (reported, _) = poll_until(
        "the export's source",
        "the DB snapshot",
        || call(&router, "DescribeDBSnapshots", &described),
        |status, body| status == 200 && body.contains("<Status>available</Status>"),
    )
    .await;
    // The `SourceArn` every export passes — and the constraint its grant carries — is the ARN
    // the service itself reports for the snapshot.
    let snapshot_arn = text(&reported, "DBSnapshotArn");

    create_bucket(&router, BUCKET, REGION).await;
    let created = kms(&router)
        .create_key()
        .description("the key the export runs under")
        .send()
        .await
        .expect("the emulated AWS KMS creates the export key");
    let metadata = created
        .key_metadata()
        .expect("the created key reports its metadata");
    let key_id = metadata.key_id().to_string();
    let key_arn = metadata
        .arn()
        .expect("the created key reports its ARN")
        .to_string();
    kms(&router)
        .create_alias()
        .alias_name(ALIAS)
        .target_key_id(&key_id)
        .send()
        .await
        .expect("the emulated AWS KMS aliases the export key");
    let role_arn = role(
        &router,
        "emu-keygrant-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(BUCKET)),
    )
    .await;

    // One key, named by each spelling `KmsKeyId` publishes.
    let rows: [(&str, &str, &str); 3] = [
        ("the key named by its id", "emu-keygrant-by-id", &key_id),
        ("the key named by its ARN", "emu-keygrant-by-arn", &key_arn),
        ("the key named by an alias", "emu-keygrant-by-alias", ALIAS),
    ];
    for (case, task, reference) in rows {
        expect_ok(
            case,
            call(
                &router,
                "StartExportTask",
                &params![
                    "ExportTaskIdentifier" => task,
                    "SourceArn" => snapshot_arn,
                    "S3BucketName" => BUCKET,
                    "IamRoleArn" => role_arn,
                    "KmsKeyId" => reference,
                ],
            )
            .await,
        );
        let watched = params!["ExportTaskIdentifier" => task];
        poll_until(
            case,
            "the export task",
            || call(&router, "DescribeExportTasks", &watched),
            |status, body| status == 200 && body.contains("<Status>COMPLETE</Status>"),
        )
        .await;

        // The GRANT the export runs under: AWS KMS holds one on the key — named by the key's
        // own ARN, which is what a grant is taken on whichever spelling the export was asked
        // with — for the service that performs the export, constrained to the source it was
        // performed for, and permitting the operations that key use needs.
        let listed = listed_grants(&router, &key_arn).await;
        let grants = listed["Grants"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: AWS KMS reports a grant list: {listed}"))
            .clone();
        let held = grants
            .iter()
            .find(|grant| {
                grant["GranteePrincipal"].as_str() == Some(EXPORT_PRINCIPAL)
                    && grant["Constraints"]["SourceArn"].as_str() == Some(snapshot_arn.as_str())
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the key must hold the export's grant for \
                     {EXPORT_PRINCIPAL} on {snapshot_arn}, got {listed}"
                )
            });
        assert_eq!(
            held["KeyId"].as_str(),
            Some(key_arn.as_str()),
            "case {case:?}: the grant names the key by its own ARN, got {held}"
        );
        let operations: Vec<&str> = held["Operations"]
            .as_array()
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for operation in GRANTED_OPERATIONS {
            assert!(
                operations.contains(&operation),
                "case {case:?}: the export's grant must permit {operation}, got {operations:?}"
            );
        }

        // And the OBJECTS: each one the export delivered is recorded under SSE-KMS with that
        // same key, so a read of one reports the algorithm and the key.
        let objects = s3(&router)
            .list_objects_v2()
            .bucket(BUCKET)
            .prefix(task)
            .send()
            .await
            .expect("the emulated Amazon S3 lists the export's objects");
        let keys: Vec<String> = objects
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        assert!(
            !keys.is_empty(),
            "case {case:?}: the export must deliver objects under its own prefix, got none"
        );
        for object in &keys {
            let read = s3(&router)
                .head_object()
                .bucket(BUCKET)
                .key(object)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: {object} must be readable, got {error:?}")
                });
            assert_eq!(
                read.server_side_encryption().map(|value| value.as_str()),
                Some(KMS_SSE_ALGORITHM),
                "case {case:?}: {object} must be stored under SSE-KMS, got {:?}",
                read.server_side_encryption()
            );
            assert_eq!(
                read.ssekms_key_id(),
                Some(key_arn.as_str()),
                "case {case:?}: {object} must be sealed with the export's key, got {:?}",
                read.ssekms_key_id()
            );
        }
    }
}
