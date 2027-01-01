// SPDX-License-Identifier: CC0-1.0

//! The output configuration a metric attribution is CREATED with, resolved end to end against
//! the services that own what it names.
//!
//! RULE: `CreateMetricAttribution` resolves the configuration its reports would be written
//! through while the call is served, and a configuration the owning services answer cannot be
//! written through is refused with the modelled `InvalidInputException` and persists nothing —
//! the role has to be one Amazon Personalize can act as, the destination a bucket the object
//! store holds whose objects that ROLE's own permissions allow Amazon S3's write of, with the
//! bucket's own policy weighed beside them so an explicit `Deny` from either refuses, and a
//! destination naming a KMS key has to name one KMS resolves. Only what an owning service
//! ANSWERED refuses a submission: a role this emulator's IAM holds nothing under establishes
//! nothing, so such a submission is served.
//!
//! Every case drives the production `MultiServiceRouter` with four services mounted on ONE
//! shared engine — the Personalize control plane (awsJson1_1), Amazon S3, IAM and KMS — so what
//! is asserted is what a signing AWS client would see, the cross-service reads included, and
//! the role, the bucket and the bucket policy a case sets up are written through those
//! services' own operations rather than into a store.
//!
//! The suite is a TABLE: the rows vary what the rule generalises over — which of the three
//! questions the configuration fails, which document withholds the write, and whether anything
//! was established at all — and each row asserts the refusal (or the create) and that the ARN
//! the name would have been minted under resolves to no attribution where the create was
//! refused.
//!
//! What a SERVED create leaves behind — the attribution `DescribeMetricAttribution` reads back,
//! the listing of a group's attributions, and the refusal of a metric expression no report can
//! be computed from — is the sibling suite, driven over the wire in
//! `tests/all/dataset_group_lifecycle/metric_attributions.rs`.

use std::sync::Arc;

use ::serde_json::{json, Value};
use ::smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// The region every request is signed for, and every minted ARN is scoped to.
const REGION: &str = "us-east-1";

/// The account id this emulator mints every ARN under, as the emulator's own ARN helper writes
/// it ([`::emulator_server::emulator_arn`]).
const ACCOUNT: &str = "000000000000";

/// The bucket a metric attribution's reports are written into.
const BUCKET: &str = "personalize-metric-reports";

/// A bucket nothing creates, so a write into it can never be carried out.
const MISSING_BUCKET: &str = "personalize-metric-reports-absent";

/// The folder below the bucket a destination names.
const FOLDER: &str = "metrics/";

/// The objects the write a destination at [`FOLDER`] would make addresses.
const DESTINATION_OBJECTS: &str = "arn:aws:s3:::personalize-metric-reports/metrics/*";

/// Objects of the same bucket OUTSIDE the destination, for a grant that does not cover it.
const OTHER_OBJECTS: &str = "arn:aws:s3:::personalize-metric-reports/elsewhere/*";

/// Amazon S3's own write of one object, the action the destination's authorization is decided
/// for.
const WRITE_ACTION: &str = "s3:PutObject";

/// Amazon S3's own listing of the bucket those objects go in, the second action storing a report
/// is made of.
const LIST_ACTION: &str = "s3:ListBucket";

/// The service principal a role has to trust for Amazon Personalize to act as it.
const PERSONALIZE: &str = "personalize.amazonaws.com";

/// Another AWS service's principal, for a trust policy that admits something else.
const ANOTHER_SERVICE: &str = "sagemaker.amazonaws.com";

/// A well-formed key ARN of this account and Region that identifies no KMS key, in the form
/// `S3DataConfig$kmsKeyArn`'s own pattern requires (`^arn:aws.*:kms:.*:[0-9]{12}:key/`).
const ABSENT_KEY: &str =
    "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-4333-8444-555555555555";

/// The one status an `awsJson1_1` service puts on a client error, whatever `@httpError` the
/// error shape declares (the rule `tests/all/client_error_status.rs` states for this service).
const CLIENT_ERROR_STATUS: u16 = 400;

/// What Amazon Personalize answers for an output configuration whose reports it cannot write.
/// Written out here rather than read from the handler's own constant: a test that asserted the
/// handler's own helper would pass whatever that helper said.
const NO_ACCESS: &str = "Insufficient privileges for writing data in S3. Please ensure that \
     the supplied role is configured correctly.";
/// The same, for a destination naming a KMS key this account and Region hold none of.
const KMS_KEY_NOT_FOUND: &str = "The KMS key used in the S3 bucket can not be found";

/// The same, for a destination naming a bucket the object store does not hold — a different
/// class from [`NO_ACCESS`], which words permissions that withhold the write.
const NO_BUCKET: &str = "The Amazon S3 bucket personalize-metric-reports-absent does not exist.";

/// One emulator: the Personalize control plane, Amazon S3, IAM and KMS on ONE shared engine —
/// which is what the assembled router does.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        Self::assembled(true)
    }

    /// The emulator with `object_store` deciding whether Amazon S3 is mounted at all: an
    /// assembly with no object store to ask establishes NOTHING about a destination, which is
    /// the non-answer the rule serves rather than refuses.
    fn assembled(object_store: bool) -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so it signs with a fixed scope and verifies nothing.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        if object_store {
            router.register_service(
                ::service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
            );
        }
        router.register_service(
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            ::service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    /// The in-process transport every emulated service reaches another through, which is the
    /// seam the handler asks IAM, Amazon S3 and KMS over.
    fn callback(&self) -> EmbeddedEmulator {
        EmbeddedEmulator::from_router(self.router.clone())
    }

    /// One control-plane call (`AmazonPersonalize.<Operation>` on `POST /`).
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("personalize.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                     /personalize/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create the dataset group a metric attribution reports on, and answer its ARN.
    async fn given_dataset_group(&self, name: &str) -> String {
        let (status, body) = self.call("CreateDatasetGroup", json!({ "name": name })).await;
        assert_eq!(
            status, 200,
            "CreateDatasetGroup {name}: expected 200, got {status} {body:?}"
        );
        body["datasetGroupArn"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateDatasetGroup {name} answered no ARN: {body:?}"))
            .to_string()
    }

    /// Create [`BUCKET`] through Amazon S3's own `CreateBucket`.
    async fn given_bucket(&self) {
        ::service_common::s3_client::s3_client(&self.callback(), REGION)
            .create_bucket()
            .bucket(BUCKET)
            .send()
            .await
            .expect("the object store takes the bucket");
    }

    /// Put `document` on [`BUCKET`] through Amazon S3's own `PutBucketPolicy`.
    async fn given_bucket_policy(&self, document: &str) {
        ::service_common::s3_client::s3_client(&self.callback(), REGION)
            .put_bucket_policy()
            .bucket(BUCKET)
            .policy(document)
            .send()
            .await
            .expect("the object store takes the bucket policy");
    }

    /// Create one IAM role trusting `principal`, optionally carrying an inline policy that
    /// allows [`WRITE_ACTION`] on `grant`, and answer the ARN IAM persisted for it.
    async fn given_role(&self, name: &str, principal: &str, grant: Option<&str>) -> String {
        let iam = ::service_common::iam_client::iam_client_through(&self.callback(), REGION);
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": principal },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let created = iam
            .create_role()
            .role_name(name)
            .assume_role_policy_document(trust)
            .send()
            .await
            .expect("IAM takes the role");
        if let Some(grant) = grant {
            let document = json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": WRITE_ACTION,
                    "Resource": grant,
                }],
            })
            .to_string();
            iam.put_role_policy()
                .role_name(name)
                .policy_name("write-reports")
                .policy_document(document)
                .send()
                .await
                .expect("IAM takes the role policy");
        }
        created
            .role()
            .map(|role| role.arn().to_string())
            .unwrap_or_else(|| format!("arn:aws:iam::{ACCOUNT}:role/{name}"))
    }
}

/// A bucket policy with one statement about storing reports in [`BUCKET`] — Amazon S3's write
/// of the objects and the listing of the bucket they go in, on the bucket and on its objects —
/// naming the service principal `principal` under the effect `effect`. That is the shape of the
/// bucket policy AWS documents for giving Amazon Personalize access to a bucket.
fn bucket_policy(effect: &str, principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "Service": principal },
            "Action": [WRITE_ACTION, LIST_ACTION],
            "Resource": [
                format!("arn:aws:s3:::{BUCKET}"),
                format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        }],
    })
    .to_string()
}

/// A bucket policy that admits Amazon Personalize the WRITE of the objects and nothing else, so
/// the listing of the bucket those objects go in is withheld.
fn write_only_bucket_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": PERSONALIZE },
            "Action": WRITE_ACTION,
            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
        }],
    })
    .to_string()
}

/// One metric a `CreateMetricAttribution` reports on: the model's own example expression
/// (`smithy_query(query="doc", shape="MetricAttribute", member="expression")`).
fn metrics() -> Value {
    json!([{
        "eventType": "Purchase",
        "metricName": "revenue",
        "expression": "SUM(Items.PRICE)",
    }])
}

/// The `__type` discriminator an error body carries, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `message` an error body carries, or `""`.
fn error_message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// What one row of the table sets up and expects.
struct OutputCase {
    /// The case this row is, named in every assertion it makes.
    case: &'static str,
    /// The service principal the role's trust policy admits.
    trusts: &'static str,
    /// The resource the role's own inline policy allows the write on, if any.
    grant: Option<&'static str>,
    /// The `(effect, principal)` the bucket's own policy states about storing reports, if any.
    bucket_policy: Option<(&'static str, &'static str)>,
    /// Whether the bucket's policy admits Amazon Personalize the WRITE alone, withholding the
    /// listing of the bucket the objects go in. Set instead of `bucket_policy`.
    write_only_bucket_policy: bool,
    /// Whether the bucket the destination names is created at all.
    bucket_exists: bool,
    /// The KMS key the destination names, if any.
    kms_key: Option<&'static str>,
    /// The refusal message the create must answer, or `None` for a create that is served.
    refused_with: Option<&'static str>,
}

/// Every row of the table: each varies one of the three questions the configuration is
/// resolved against, or which of the two documents in force withholds the write.
const OUTPUT_CASES: &[OutputCase] = &[
    OutputCase {
        case: "the role trusts Personalize, allows the destination, and the bucket admits it",
        trusts: PERSONALIZE,
        grant: Some(DESTINATION_OBJECTS),
        bucket_policy: Some(("Allow", PERSONALIZE)),
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: None,
    },
    OutputCase {
        case: "the role allows the destination though the bucket carries no policy",
        trusts: PERSONALIZE,
        grant: Some(DESTINATION_OBJECTS),
        bucket_policy: None,
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: None,
    },
    OutputCase {
        case: "the bucket admits the service though no policy on the role allows the write",
        trusts: PERSONALIZE,
        grant: None,
        bucket_policy: Some(("Allow", PERSONALIZE)),
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        // The reports are written AS the role, so the role's OWN permissions have to allow the
        // write: a bucket policy admitting the service principal does not stand in for them.
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "the bucket admits the write alone and withholds the listing",
        trusts: PERSONALIZE,
        grant: None,
        bucket_policy: None,
        write_only_bucket_policy: true,
        bucket_exists: true,
        kms_key: None,
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "neither the bucket policy nor the role names Personalize",
        trusts: PERSONALIZE,
        grant: None,
        bucket_policy: Some(("Allow", ANOTHER_SERVICE)),
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "the role's trust policy admits another service, not Personalize",
        trusts: ANOTHER_SERVICE,
        grant: Some(DESTINATION_OBJECTS),
        bucket_policy: Some(("Allow", PERSONALIZE)),
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "no document in force allows the write",
        trusts: PERSONALIZE,
        grant: None,
        bucket_policy: None,
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "the role's grant covers objects outside the destination",
        trusts: PERSONALIZE,
        grant: Some(OTHER_OBJECTS),
        bucket_policy: None,
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "the bucket policy denies the service the role's own grant allows",
        trusts: PERSONALIZE,
        grant: Some(DESTINATION_OBJECTS),
        bucket_policy: Some(("Deny", PERSONALIZE)),
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: None,
        refused_with: Some(NO_ACCESS),
    },
    OutputCase {
        case: "the destination names a bucket the object store does not hold",
        trusts: PERSONALIZE,
        grant: Some(DESTINATION_OBJECTS),
        bucket_policy: None,
        write_only_bucket_policy: false,
        bucket_exists: false,
        kms_key: None,
        refused_with: Some(NO_BUCKET),
    },
    OutputCase {
        case: "the destination names a KMS key KMS holds none of",
        trusts: PERSONALIZE,
        grant: Some(DESTINATION_OBJECTS),
        bucket_policy: Some(("Allow", PERSONALIZE)),
        write_only_bucket_policy: false,
        bucket_exists: true,
        kms_key: Some(ABSENT_KEY),
        refused_with: Some(KMS_KEY_NOT_FOUND),
    },
];

/// RULE: the output configuration is resolved against the services that own what it names, and
/// a configuration they answer cannot be written through is refused with
/// `InvalidInputException` and persists nothing.
#[tokio::test]
async fn an_output_configuration_is_resolved_before_the_attribution_is_persisted() {
    for (ordinal, row) in OUTPUT_CASES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let group = emulator.given_dataset_group("metrics-group").await;
        if row.bucket_exists {
            emulator.given_bucket().await;
        }
        if let Some((effect, principal)) = row.bucket_policy {
            emulator.given_bucket_policy(&bucket_policy(effect, principal)).await;
        }
        if row.write_only_bucket_policy {
            emulator
                .given_bucket_policy(&write_only_bucket_policy())
                .await;
        }
        let role = emulator
            .given_role(&format!("MetricsRole{ordinal}"), row.trusts, row.grant)
            .await;

        let bucket = if row.bucket_exists {
            BUCKET
        } else {
            MISSING_BUCKET
        };
        let mut destination = json!({ "path": format!("s3://{bucket}/{FOLDER}") });
        if let Some(key) = row.kms_key {
            destination["kmsKeyArn"] = json!(key);
        }
        let name = format!("attribution-{ordinal}");
        let (status, body) = emulator
            .call(
                "CreateMetricAttribution",
                json!({
                    "name": name,
                    "datasetGroupArn": group,
                    "metrics": metrics(),
                    "metricsOutputConfig": {
                        "s3DataDestination": destination,
                        "roleArn": role,
                    },
                }),
            )
            .await;

        let expected_arn =
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:metric-attribution/{name}");
        match row.refused_with {
            Some(expected) => {
                assert_eq!(
                    status, CLIENT_ERROR_STATUS,
                    "case {case:?}: expected the create to be refused with \
                     {CLIENT_ERROR_STATUS}, got {status} {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    "InvalidInputException",
                    "case {case:?}: expected InvalidInputException, got {body:?}"
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?}: expected the refusal {expected:?}, got {:?}",
                    error_message(&body)
                );
                // Nothing is persisted by a refused create: the ARN the name would have been
                // minted under resolves to no metric attribution.
                let (read, answered) = emulator
                    .call(
                        "DescribeMetricAttribution",
                        json!({ "metricAttributionArn": expected_arn }),
                    )
                    .await;
                assert_eq!(
                    read, CLIENT_ERROR_STATUS,
                    "case {case:?}: expected the refused attribution to resolve to nothing, \
                     got {read} {answered:?}"
                );
                assert_eq!(
                    error_code(&answered),
                    "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {answered:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be served, got {status} {body:?}"
                );
                assert_eq!(
                    body["metricAttributionArn"].as_str(),
                    Some(expected_arn.as_str()),
                    "case {case:?}: expected the ARN {expected_arn:?}, got {body:?}"
                );
            }
        }
    }
}

/// RULE: a destination nothing was established about establishes NOTHING about the
/// configuration, so the create is served — a refusal is grounded in what an owning service
/// said and never in a non-answer.
#[tokio::test]
async fn a_configuration_nothing_was_established_about_is_served() {
    // No object store is mounted, so nothing answers about the bucket, and no role of this
    // name is ever created, so IAM answers nothing about the write either.
    let emulator = Emulator::assembled(false);
    let group = emulator.given_dataset_group("unestablished-group").await;
    let role = format!("arn:aws:iam::{ACCOUNT}:role/provisioned-out-of-band");
    let (status, body) = emulator
        .call(
            "CreateMetricAttribution",
            json!({
                "name": "unestablished",
                "datasetGroupArn": group,
                "metrics": metrics(),
                "metricsOutputConfig": {
                    "s3DataDestination": { "path": format!("s3://{BUCKET}/{FOLDER}") },
                    "roleArn": role,
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected a configuration nothing was established about to be served, got \
         {status} {body:?}"
    );
}
