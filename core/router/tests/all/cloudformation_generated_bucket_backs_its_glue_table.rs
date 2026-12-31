// SPDX-License-Identifier: CC0-1.0

//! A stack whose `AWS::S3::Bucket` carries NO name of its own, and whose AWS Glue table stores
//! its data in that bucket, reaches `CREATE_COMPLETE` in the Region its caller addressed — on an
//! emulator that VERIFIES request signatures.
//!
//! RULE under test: **a stack provisions every declared resource through the owning service's
//! own API, addressed at and signed for the endpoint of the stack's OWN Region, and the value a
//! `Ref` or `Fn::Sub` to a resource resolves to is the physical id that call really created** —
//! so a bucket whose name CloudFormation generates is created in that Region under that
//! generated name, and the table declared over it stores its data in exactly that bucket. A
//! SigV4 credential scope is part of the signing key, so it states which endpoint a request was
//! built for: Amazon S3 answers a request whose scope names another Region than the endpoint it
//! reached with HTTP 400 `AuthorizationHeaderMalformed` ("The authorization header is malformed;
//! the region '<signed>' is wrong; expecting '<expected>'"). A provisioning call that earns that
//! refusal is a call built for one endpoint and sent to another: the bucket resource fails, the
//! whole stack rolls back, and the catalog resources declared BEHIND the bucket are never
//! reached at all — which is what the reported deployment of an `AWS::S3::Bucket` +
//! `AWS::Glue::Database` + `AWS::Glue::Table` estate saw from a `us-west-2` endpoint:
//! `ROLLBACK_COMPLETE`, with the bucket `CREATE_FAILED` for that sentence on the create and on
//! the rollback's delete alike.
//!
//! The rows differ along what the rule generalises over: the Region the caller addresses (the
//! default one, which could never show the defect; the Region of the reported deployment; and
//! two Regions of other geographies) and the FORM the template names its bucket in (left to
//! CloudFormation, which is the reported template's form, or stated outright). Each row reads
//! back, through the owning services' own operations, what the deployment claims it made: the
//! bucket's Region (`GetBucketLocation`), the versioning and the default encryption the
//! declaration asked for — the sub-resource calls the provider makes AFTER the bucket exists,
//! which are the calls a wrongly addressed endpoint refuses — and the catalog table AWS Glue
//! holds, whose `StorageDescriptor$Location` must name the bucket the deployment really
//! created. Then it DELETES the stack, because the teardown makes those same calls again, and
//! checks that both services released what the stack owned.
//!
//! What a bucket's own `GetBucketLocation` reports per Region is also pinned by
//! `cloudformation_bucket_stack_deploys_in_every_region`, for a bucket the template NAMES; what
//! is new here is the generated name — the one value nothing in the template states, which every
//! reference to the bucket has to resolve to.
//!
//! Three crates have to agree for the rule to hold (CloudFormation makes the calls, Amazon S3
//! holds the bucket and AWS Glue the catalog), so the suite lives here: a crate-local test can
//! only ever see one side of it. Request authentication is ON, as the emulator serves traffic:
//! the Region judgement under test is made only for a request whose signature this process can
//! reproduce, so a router with authentication off cannot see it, and every call below is signed
//! with the published key pair the way an SDK signs.
//!
//! Nothing is waited out: each stack is polled to the status it settles on, against a deadline
//! far longer than the spans this emulator gives those transitions.
//!
//! Assembling services costs stack, so the router is built — and the requests driven — on an
//! explicitly sized thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The form encoder and the XML readers this test crate writes ONCE.
use crate::query_wire::{block_of, element, elements, form_encode, outputs_of};

/// Keep this at or above the size the other assembling suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// How long a row waits for a stack to reach a terminal status, and how often it looks
/// meanwhile. Generous: what is asserted is which status the stack settles at, never how fast
/// the host runs.
const TERMINAL_WAIT: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The statuses a stack operation settles at, as `StackStatus` spells them
/// (`smithy_query(query="shape", shape="StackStatus")`).
const TERMINAL_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
];

const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The signing names of the three services a row calls.
const CLOUDFORMATION: &str = "cloudformation";
const S3: &str = "s3";
const GLUE: &str = "glue";

/// The logical ids the template below gives its three resources — the bucket every reference
/// resolves against, the catalog database and the table stored in the bucket.
const BUCKET_ID: &str = "AthenaDataBucket";
const DATABASE_ID: &str = "GlueDatabase";
const TABLE_ID: &str = "AthenaTable";

/// The parameters the template takes, and the outputs it publishes.
const DATABASE_PARAMETER: &str = "DatabaseName";
const TABLE_PARAMETER: &str = "TableName";
const BUCKET_OUTPUT: &str = "BucketName";
const DATABASE_OUTPUT: &str = "DatabaseName";
const TABLE_OUTPUT: &str = "TableName";

/// The prefix inside the bucket the table's location names, as the declaration spells it
/// through `Fn::Sub`.
const DATA_PREFIX: &str = "data/";

/// The one server-side encryption algorithm the template asks for, as
/// `ServerSideEncryptionByDefault$SSEAlgorithm` spells it, and the versioning state it asks
/// for, as `BucketVersioningStatus` spells it.
const ALGORITHM: &str = "AES256";
const VERSIONING_ENABLED: &str = "Enabled";

/// What AWS Glue answers a read of an entity its catalog does not hold with
/// (`smithy_query(query="operation", operation="GetTable")` reports `EntityNotFoundException`
/// among its errors).
const ENTITY_NOT_FOUND: &str = "EntityNotFoundException";

/// The documented bounds on an Amazon S3 general purpose bucket name, which a name
/// CloudFormation GENERATES is fitted to: "Bucket names must be between 3 (min) and 63 (max)
/// characters long" and "can consist only of lowercase letters, numbers, dots (.), and hyphens
/// (-)", beginning and ending with a letter or a number (Amazon S3 bucket naming rules).
const MIN_BUCKET_NAME: usize = 3;
const MAX_BUCKET_NAME: usize = 63;

/// The emulator this suite drives: the three services over one engine, and the key pair every
/// call it makes is signed with.
struct Emulator {
    router: MultiServiceRouter,
    key_id: String,
    secret: String,
}

impl Emulator {
    /// One signed request against the regional endpoint of `signing_name`, answering the status
    /// and the body as answered.
    async fn send(
        &self,
        signing_name: &str,
        region: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, String) {
        let host = format!("{signing_name}.{region}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        // The digest the service verifies the body against, as an Amazon S3 client states it.
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        let built = builder
            .header("x-amz-content-sha256", digest)
            .body(body)
            .expect("the test request is well formed");
        let signed = crate::sigv4_request_signing::signed_request(
            built,
            signing_name,
            region,
            &self.key_id,
            &self.secret,
        );
        let (parts, payload) = signed.into_parts();
        let request = http::Request::from_parts(parts, Bytes::from(payload));
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, String::from_utf8_lossy(response.body()).into_owned())
    }

    /// One CloudFormation action over its `awsQuery` wire, signed for `region`.
    async fn cloudformation(
        &self,
        region: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-15");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        self.send(
            CLOUDFORMATION,
            region,
            "POST",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        )
        .await
    }

    /// One Amazon S3 read of a bucket's sub-resource: `GET /<bucket>?<sub_resource>`, addressed
    /// at `region`'s own endpoint and signed for it.
    async fn s3_read(&self, region: &str, bucket: &str, sub_resource: &str) -> (u16, String) {
        self.send(
            S3,
            region,
            "GET",
            &format!("/{bucket}?{sub_resource}"),
            &[],
            Vec::new(),
        )
        .await
    }

    /// One AWS Glue operation over its `awsJson1_1` wire, through `region`'s endpoint.
    async fn glue(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let target = format!("AWSGlue.{operation}");
        let (status, answered) = self
            .send(
                GLUE,
                region,
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &target),
                ],
                serde_json::to_vec(body).expect("the request body serializes"),
            )
            .await;
        (
            status,
            serde_json::from_str(&answered).unwrap_or(Value::Null),
        )
    }

    /// The stack's status, polled until it is terminal or [`TERMINAL_WAIT`] passes — the wait a
    /// client makes on a stack — with the answer it was last read from.
    async fn settled(&self, case: &str, region: &str, stack_id: &str) -> (String, String) {
        let deadline = Instant::now() + TERMINAL_WAIT;
        loop {
            let (status, body) = self
                .cloudformation(region, "DescribeStacks", &[("StackName", stack_id)])
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeStacks must answer, got {status} with body {body}"
            );
            let reported = element(&body, "StackStatus");
            if TERMINAL_STATUSES.contains(&reported.as_str()) {
                return (reported, body);
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stack must reach a terminal status, last reported \
                 {reported:?} in {body}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Every `ResourceStatusReason` the stack's events carry, for the failure message of a row
    /// whose stack did not settle where the rule says it must.
    async fn failure_reasons(&self, region: &str, stack_id: &str) -> Vec<String> {
        let (_, body) = self
            .cloudformation(region, "DescribeStackEvents", &[("StackName", stack_id)])
            .await;
        elements(&body, "ResourceStatusReason")
    }
}

/// One row: the Region the caller addresses, and the form the template names its bucket in.
struct Row {
    case: &'static str,
    region: &'static str,
    /// Empty for `us-east-1`, whose buckets carry no location constraint at all ("buckets in
    /// Region us-east-1 have a LocationConstraint of null").
    location: &'static str,
    /// The bucket name the template states, or `None` where it states none and CloudFormation
    /// generates it — the form the reported template is written in.
    declared_bucket: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the default Region, where the endpoint and the scope agree either way",
        region: "us-east-1",
        location: "",
        declared_bucket: None,
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        location: "us-west-2",
        declared_bucket: None,
    },
    Row {
        case: "a Region of another geography",
        region: "eu-central-1",
        location: "eu-central-1",
        declared_bucket: None,
    },
    Row {
        case: "a Region on the other side of the world, with the bucket named outright",
        region: "ap-southeast-2",
        location: "ap-southeast-2",
        declared_bucket: Some("athorigin-named-store-ap-southeast-2"),
    },
];

/// The stack name a row deploys under: one per row, because a row reads its own stack.
fn stack_of(row: &Row) -> String {
    format!("athorigin-{}", row.region)
}

/// The catalog database and table a row declares, under names of its own. AWS Glue folds a
/// catalog name to lower case, so these are written as that service holds them.
fn database_of(row: &Row) -> String {
    format!("athorigin_{}_db", row.region.replace('-', "_"))
}

fn table_of(row: &Row) -> String {
    format!("athorigin_{}_events", row.region.replace('-', "_"))
}

/// The template a row deploys: the reported estate — a bucket with versioning, default
/// encryption and every public access block on, the catalog database, and the external table
/// whose `StorageDescriptor$Location` is an `Fn::Sub` over the bucket's own reference.
fn template(row: &Row) -> String {
    let mut properties = json!({
        "VersioningConfiguration": { "Status": VERSIONING_ENABLED },
        "BucketEncryption": {
            "ServerSideEncryptionConfiguration": [
                { "ServerSideEncryptionByDefault": { "SSEAlgorithm": ALGORITHM } }
            ]
        },
        "PublicAccessBlockConfiguration": {
            "BlockPublicAcls": true,
            "BlockPublicPolicy": true,
            "IgnorePublicAcls": true,
            "RestrictPublicBuckets": true
        }
    });
    if let Some(name) = row.declared_bucket {
        properties["BucketName"] = json!(name);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a Glue catalog table over a bucket the same stack owns",
        "Parameters": {
            DATABASE_PARAMETER: { "Type": "String" },
            TABLE_PARAMETER: { "Type": "String" }
        },
        "Resources": {
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": properties
            },
            DATABASE_ID: {
                "Type": "AWS::Glue::Database",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DatabaseInput": { "Name": { "Ref": DATABASE_PARAMETER } }
                }
            },
            TABLE_ID: {
                "Type": "AWS::Glue::Table",
                "Properties": {
                    "CatalogId": { "Ref": "AWS::AccountId" },
                    "DatabaseName": { "Ref": DATABASE_ID },
                    "TableInput": {
                        "Name": { "Ref": TABLE_PARAMETER },
                        "TableType": "EXTERNAL_TABLE",
                        "StorageDescriptor": {
                            "Columns": [
                                { "Name": "id", "Type": "bigint" },
                                { "Name": "payload", "Type": "string" }
                            ],
                            "Location": {
                                "Fn::Sub": format!("s3://${{{BUCKET_ID}}}/{DATA_PREFIX}")
                            },
                            "InputFormat": "org.apache.hadoop.mapred.TextInputFormat",
                            "OutputFormat":
                                "org.apache.hadoop.hive.ql.io.HiveIgnoreKeyTextOutputFormat",
                            "SerdeInfo": {
                                "SerializationLibrary":
                                    "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe"
                            }
                        }
                    }
                }
            }
        },
        "Outputs": {
            BUCKET_OUTPUT: { "Value": { "Ref": BUCKET_ID } },
            DATABASE_OUTPUT: { "Value": { "Ref": DATABASE_ID } },
            TABLE_OUTPUT: { "Value": { "Ref": TABLE_ID } }
        }
    })
    .to_string()
}

/// Whether `name` satisfies the Amazon S3 bucket naming rules this suite can read off a name:
/// the documented length bounds, the documented character set, and an alphanumeric at each
/// edge.
fn is_legal_bucket_name(name: &str) -> bool {
    (MIN_BUCKET_NAME..=MAX_BUCKET_NAME).contains(&name.len())
        && name.chars().all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || character == '.'
                || character == '-'
        })
        && name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && name
            .chars()
            .next_back()
            .is_some_and(|last| last.is_ascii_alphanumeric())
}

/// RULE: a stack deployed through a Region's endpoint creates its bucket, its catalog database
/// and its table in that Region, reaching `CREATE_COMPLETE`, and every reference to the bucket
/// resolves to the name the create really used — whether the template stated that name or left
/// it to CloudFormation.
#[test]
fn a_glue_table_over_a_stack_generated_bucket_deploys_in_every_region() {
    std::thread::Builder::new()
        .name("cfn-glue-table-bucket-regions".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("build a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them, with request authentication ON.
fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    Emulator {
        router,
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    }
}

/// Every row against one emulator: each row deploys under a stack, database and table name of
/// its own, so one Region's estate is never another's.
async fn drive() {
    let emulator = emulator();
    for row in ROWS {
        let case = row.case;
        let region = row.region;
        let stack = stack_of(row);
        let database = database_of(row);
        let table = table_of(row);

        let (status, created) = emulator
            .cloudformation(
                region,
                "CreateStack",
                &[
                    ("StackName", &stack),
                    ("TemplateBody", &template(row)),
                    ("Parameters.member.1.ParameterKey", DATABASE_PARAMETER),
                    ("Parameters.member.1.ParameterValue", &database),
                    ("Parameters.member.2.ParameterKey", TABLE_PARAMETER),
                    ("Parameters.member.2.ParameterValue", &table),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must be accepted, got {status} with body {created}"
        );
        let stack_id = element(&created, "StackId");
        assert!(
            !stack_id.is_empty(),
            "case {case:?}: CreateStack must report a StackId, got {created}"
        );

        // 1. The estate deploys in the Region its caller addressed: no resource of it is
        // refused for the endpoint the deployment's own calls reached.
        let (settled, described) = emulator.settled(case, region, &stack_id).await;
        assert_eq!(
            settled,
            CREATE_COMPLETE,
            "case {case:?}: a stack deployed at {region}'s endpoint must reach \
             {CREATE_COMPLETE}, got {settled:?}; the failures it reported: {:?}; last answer \
             {described}",
            emulator.failure_reasons(region, &stack_id).await
        );

        // 2. The bucket every reference resolves against is the one the create really used.
        let outputs = outputs_of(&described);
        let bucket = outputs
            .get(BUCKET_OUTPUT)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no {BUCKET_OUTPUT} output in {described}"));
        match row.declared_bucket {
            Some(declared) => assert_eq!(
                bucket, declared,
                "case {case:?}: a bucket the template names keeps that name, got {bucket:?}"
            ),
            None => {
                let generated_prefix = format!(
                    "{}-{}-",
                    stack.to_ascii_lowercase(),
                    BUCKET_ID.to_ascii_lowercase()
                );
                assert!(
                    bucket.starts_with(&generated_prefix),
                    "case {case:?}: a generated bucket name is built from the stack and the \
                     logical id ({generated_prefix:?}), got {bucket:?}"
                );
                assert!(
                    is_legal_bucket_name(&bucket),
                    "case {case:?}: a generated bucket name must satisfy Amazon S3's naming \
                     rules, got {bucket:?}"
                );
            }
        }
        assert_eq!(
            outputs.get(DATABASE_OUTPUT).map(String::as_str),
            Some(database.as_str()),
            "case {case:?}: the stack must publish the declared database name, got {outputs:?}"
        );
        assert_eq!(
            outputs.get(TABLE_OUTPUT).map(String::as_str),
            Some(table.as_str()),
            "case {case:?}: the stack must publish the declared table name, got {outputs:?}"
        );

        // 3. Amazon S3 holds that bucket, at the endpoint of the Region the stack was deployed
        // in, with the sub-resources the declaration asked for — the calls the provider makes
        // after the bucket exists.
        let (status, located) = emulator.s3_read(region, &bucket, "location").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketLocation({bucket:?}) at {region}'s endpoint must answer \
             200, got {status} with body {located}"
        );
        // The element carries the service's own `xmlns`, so the BLOCK is read rather than a
        // bare `<LocationConstraint>` tag.
        let reported = block_of(&located, "LocationConstraint")
            .unwrap_or_default()
            .trim()
            .to_string();
        assert_eq!(
            reported, row.location,
            "case {case:?}: expected LocationConstraint {:?}, got {reported:?} in {located}",
            row.location
        );

        let (status, versioning) = emulator.s3_read(region, &bucket, "versioning").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketVersioning must answer 200, got {status} with body \
             {versioning}"
        );
        let state = block_of(&versioning, "Status")
            .unwrap_or_default()
            .trim()
            .to_string();
        assert_eq!(
            state, VERSIONING_ENABLED,
            "case {case:?}: expected versioning {VERSIONING_ENABLED:?}, got {state:?} in \
             {versioning}"
        );

        let (status, encryption) = emulator.s3_read(region, &bucket, "encryption").await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetBucketEncryption must answer 200, got {status} with body \
             {encryption}"
        );
        let algorithm = element(&encryption, "SSEAlgorithm");
        assert_eq!(
            algorithm, ALGORITHM,
            "case {case:?}: expected SSEAlgorithm {ALGORITHM:?}, got {algorithm:?} in \
             {encryption}"
        );

        // 4. AWS Glue holds the table, in the stack's Region, storing its data in the bucket
        // the deployment really created — which is what the `Fn::Sub` over the bucket's
        // reference had to resolve to.
        let (status, answered) = emulator
            .glue(
                region,
                "GetTable",
                &json!({ "DatabaseName": &database, "Name": &table }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetTable({table:?}) in {region} must answer 200, got {status} with \
             body {answered}"
        );
        let held = answered.get("Table").cloned().unwrap_or(Value::Null);
        assert_eq!(
            held.get("DatabaseName").and_then(Value::as_str),
            Some(database.as_str()),
            "case {case:?}: expected the table in database {database:?}, got {held}"
        );
        let location = held
            .pointer("/StorageDescriptor/Location")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            location,
            format!("s3://{bucket}/{DATA_PREFIX}"),
            "case {case:?}: expected the table to store its data in the bucket the stack \
             created, got {location:?} in {held}"
        );

        // 5. The teardown makes those same calls again, so a Region that cannot be deployed in
        // cannot be torn down in either — and both services release what the stack owned.
        let (status, deleted) = emulator
            .cloudformation(region, "DeleteStack", &[("StackName", &stack_id)])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must be accepted, got {status} with body {deleted}"
        );
        let (settled, redescribed) = emulator.settled(case, region, &stack_id).await;
        assert_eq!(
            settled,
            DELETE_COMPLETE,
            "case {case:?}: the deleted stack must reach {DELETE_COMPLETE}, got {settled:?}; \
             the failures it reported: {:?}; last answer {redescribed}",
            emulator.failure_reasons(region, &stack_id).await
        );

        let (status, gone) = emulator.s3_read(region, &bucket, "location").await;
        assert_eq!(
            status, 404,
            "case {case:?}: the deleted stack's bucket must be gone from Amazon S3, got \
             {status} with body {gone}"
        );
        let (status, released) = emulator
            .glue(
                region,
                "GetTable",
                &json!({ "DatabaseName": &database, "Name": &table }),
            )
            .await;
        let code = released
            .get("__type")
            .and_then(Value::as_str)
            .map(|code| code.rsplit('#').next().unwrap_or(code).to_string())
            .unwrap_or_default();
        assert_eq!(
            code, ENTITY_NOT_FOUND,
            "case {case:?}: the deleted stack's table must be gone from AWS Glue, got {status} \
             with body {released}"
        );
    }
}
