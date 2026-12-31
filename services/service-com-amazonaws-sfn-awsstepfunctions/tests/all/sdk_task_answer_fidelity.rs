// SPDX-License-Identifier: CC0-1.0

//! What a `Task` state of the AWS SDK integration family reports out of the answer its call
//! came back with, driven over every service's own wire protocol through the production
//! `MultiServiceRouter` with Step Functions, Amazon S3 and Amazon DynamoDB mounted on ONE
//! engine — the shape `core/router/src/lib.rs` mounts them in — so what the task reports is
//! really what those services' own handlers answered.
//!
//! RULE 1 (a refusal): the cause a failed task reports is the exception the CURRENT AWS SDK
//! raised, whose message closes with one group naming the service, the status and EVERY id
//! the answer named the refused request by — the request id, and the EXTENDED request id
//! after it for a service whose answers carry one — followed by the group naming how many
//! attempts the call took. A field the answer did not carry is written by nothing, which is
//! what the DynamoDB row below holds: that service mints no extended id, so its cause names
//! none.
//!
//! RULE 2 (a result): an INSTANT a task reports is in the one form an SDK response carries
//! one in — the ISO-8601 UTC date-time, at the resolution the instant itself has — whatever
//! the resolution the answering service's own wire text wrote it at. Amazon S3 writes every
//! instant in its documents with a fixed three-digit fraction, so a copy's own answer on the
//! wire closes `.000Z` while the instant the task reports does not.
//!
//! RULE 3 (the members of a result): a member of the invoked operation's output is reported
//! only where the ANSWER carried it, so a copy names the version it was read from exactly when
//! the source bucket addresses that version by an id, and a source bucket that addresses none
//! — one whose versioning state has never been set — leaves the member out rather than
//! reporting an id nothing answered.
//!
//! The rows span what each rule generalises over: for rule 1 the OPERATION refused and the
//! SERVICE that refused it (one that mints an extended id and one that does not); for rule 2
//! WHERE the instant sits in the answer (a member of the payload document, a member of a list
//! entry, and a member bound to a header) and which wire form carried it (the `date-time`
//! text of an element and the `http-date` of a header); for rule 3 the source bucket's
//! versioning state and the order its statuses were applied in.
//!
//! The recorded cases the issue was filed about — a copy whose source key does not exist, and
//! the `CopyObjectResult.LastModified` of a copy that was made — are one row each.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_s3_amazons3::state::NULL_VERSION_ID;
use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::state_machine_lifecycle::{string, REGION, ROLE_ARN, SETTLE_DEADLINE, SETTLE_POLL};

/// Step Functions' wire facts, from its model's own `service_info`: the service shape the
/// `X-Amz-Target` prefix is, its `sigv4Name`, and the `awsJson` version its protocol
/// declares.
const SFN_TARGET_PREFIX: &str = "AWSStepFunctions";
const SFN_SIGNING_NAME: &str = "states";
const SFN_JSON_VERSION: &str = "1.0";

/// S3's signing name, which is what routes a request to it
/// (`smithy_query(query="service_info")` on its model: `sigv4Name` and `endpointPrefix` are
/// both `s3`).
const S3_SIGNING_NAME: &str = "s3";

/// The name the current AWS SDK's own client gives each service this suite calls, which is
/// the name its exception's metadata opens with.
const S3_SDK_NAME: &str = "S3";
/// See [`S3_SDK_NAME`].
const DYNAMODB_SDK_NAME: &str = "DynamoDb";

/// The status each refusal below came back with: S3 answers a missing key or bucket as a
/// Not Found, and DynamoDB answers a table it holds nothing under as a client error.
const NOT_FOUND: u16 = 404;
/// See [`NOT_FOUND`].
const CLIENT_ERROR: u16 = 400;

/// The bucket this suite's objects live in.
const BUCKET: &str = "sdk-task-answers";
/// The object a copy is made FROM.
pub(crate) const SOURCE_KEY: &str = "source/dataset.csv";
/// The bytes it holds.
pub(crate) const SOURCE_BODY: &str = "id,name\n1,first\n";

/// Step Functions, S3 and DynamoDB over ONE engine, so every answer a `Task` state's call
/// reports is the one those services' own handlers wrote.
///
/// This suite drives three services, where `tests/all/map_item_reader.rs` drives two and
/// holds no refusal of its own, so the chain is built here rather than shared: what this one
/// needs is the DynamoDB mount, which is what makes the "no extended id" row possible.
///
/// `pub(crate)` because `tests/all/s3_copy_object_task_output.rs` asks the OTHER half of rule
/// 3's question — the version id a copy's DESTINATION bucket addresses the version the copy
/// created by — of the same services, and `tests/all/main.rs` is one crate root: one wiring
/// and one set of S3 calls for both, so neither can drift from how a client reaches them.
pub(crate) struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// Call one Step Functions operation, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{SFN_SIGNING_NAME}/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{SFN_SIGNING_NAME}.{REGION}.amazonaws.com"))
            .header(
                "content-type",
                format!("application/x-amz-json-{SFN_JSON_VERSION}"),
            )
            .header("x-amz-target", format!("{SFN_TARGET_PREFIX}.{operation}"))
            .header("authorization", authorization)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "case {operation}: expected a JSON body, got {error} for {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        assert_eq!(
            status, 200,
            "case {operation}: expected 200, got {status} with body {parsed:?}"
        );
        parsed
    }

    /// Put one S3 request on the wire, PATH-STYLE against the Region's own endpoint — the way
    /// a client with no bucket in its host addresses S3 — and report its status, its headers
    /// and its body.
    async fn s3(&self, method: &str, uri: &str, body: &[u8], headers: &[(&str, String)]) -> Answer {
        let host = format!("{S3_SIGNING_NAME}.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{S3_SIGNING_NAME}/\
             aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
        );
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{uri}"))
            .header("host", host)
            .header("authorization", authorization);
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let response = self
            .router
            .dispatch(
                request
                    .body(Bytes::copy_from_slice(body))
                    .expect("a well-formed request"),
            )
            .await;
        let status = response.status().as_u16();
        let carried: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_string(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        Answer {
            status,
            headers: carried,
            body: response.into_body().to_vec(),
        }
    }

    /// A bucket in this Region, and the one object a copy is made from.
    async fn dataset(&self) {
        self.bucket(BUCKET).await;
        self.object(BUCKET, SOURCE_KEY, SOURCE_BODY).await;
    }

    /// One bucket in this Region, through S3's own `CreateBucket`.
    pub(crate) async fn bucket(&self, name: &str) {
        let configuration = format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
             </CreateBucketConfiguration>"
        );
        let created = self
            .s3("PUT", &format!("/{name}"), configuration.as_bytes(), &[])
            .await;
        assert_eq!(
            created.status,
            200,
            "the bucket {name:?} must be created first, got {} with body {:?}",
            created.status,
            created.text()
        );
    }

    /// One object, stored through S3's own `PutObject`.
    pub(crate) async fn object(&self, bucket: &str, key: &str, body: &str) {
        let stored = self
            .s3("PUT", &format!("/{bucket}/{key}"), body.as_bytes(), &[])
            .await;
        assert_eq!(
            stored.status,
            200,
            "the object {key:?} must be stored first, got {} with body {:?}",
            stored.status,
            stored.text()
        );
    }

    /// `PUT /<bucket>?versioning` with one `BucketVersioningStatus`, through S3's own
    /// `PutBucketVersioning`.
    pub(crate) async fn versioning(&self, bucket: &str, status: &str) {
        let payload = format!(
            "<VersioningConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <Status>{status}</Status></VersioningConfiguration>"
        );
        let answer = self
            .s3(
                "PUT",
                &format!("/{bucket}?versioning"),
                payload.as_bytes(),
                &[],
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "the bucket {bucket:?} must take the versioning status {status:?}, got {} with body \
             {:?}",
            answer.status,
            answer.text()
        );
    }

    /// What S3 holds under `bucket`/`key`, read back through its own `GetObject` with
    /// whatever `query` addresses it — a `versionId`, or nothing for the key's current
    /// version — as the answer's status beside its bytes, so a row can require the id a copy
    /// NAMED to address the version that copy was read from.
    pub(crate) async fn read(&self, bucket: &str, key: &str, query: &str) -> (u16, String) {
        let answer = self
            .s3("GET", &format!("/{bucket}/{key}{query}"), &[], &[])
            .await;
        (answer.status, answer.text())
    }

    /// Run one single-`Task` state machine over `resource` with `parameters` and report what
    /// the execution ended as, looked for again until it has left `RUNNING` or the suite-wide
    /// deadline passes: the wait is for the CONDITION, so a host that settles an execution
    /// quickly spends none of the deadline.
    pub(crate) async fn ran(&self, name: &str, resource: &str, parameters: &Value) -> Value {
        let definition = json!({
            "StartAt": "Call",
            "States": {
                "Call": {
                    "Type": "Task",
                    "Resource": resource,
                    "Parameters": parameters,
                    "End": true,
                },
            },
        });
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition.to_string(),
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;
        let machine = string(&created, "stateMachineArn");
        let started = self
            .sfn(
                "StartExecution",
                &json!({ "stateMachineArn": machine, "name": "only", "input": "{}" }),
            )
            .await;
        let execution = string(&started, "executionArn");
        let began = std::time::Instant::now();
        loop {
            let described = self
                .sfn("DescribeExecution", &json!({ "executionArn": execution }))
                .await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                return described;
            }
            assert!(
                began.elapsed() < SETTLE_DEADLINE,
                "case {name:?}: the execution was still RUNNING after the deadline, last seen \
                 as {described:?}"
            );
            std::thread::sleep(SETTLE_POLL);
        }
    }
}

/// One S3 answer as the wire carried it.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    /// Its body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The value of one header it carried.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(carried, _)| carried.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// The ids a cause names the refused request by, read out of the ONE group the current AWS
/// SDK's exception message states them in: the group must open with the service and the
/// status, close with the attempt count, and name nothing after it.
///
/// Reported as the request id and the extended one beside it, `None` where the cause names
/// no extended id at all.
fn named_ids(case: &str, cause: &str, service: &str, status: u16) -> (String, Option<String>) {
    let opens = format!(" (Service: {service}, Status Code: {status}, Request ID: ");
    let (sentence, rest) = cause.split_once(opens.as_str()).unwrap_or_else(|| {
        panic!("case {case:?}: expected a cause whose metadata opens {opens:?}, got {cause:?}")
    });
    assert!(
        !sentence.is_empty(),
        "case {case:?}: expected the invoked service's own sentence before the metadata, got \
         {cause:?}"
    );
    let closes = ") (SDK Attempt Count: 1)";
    let ids = rest.strip_suffix(closes).unwrap_or_else(|| {
        panic!("case {case:?}: expected a cause closing {closes:?}, got {cause:?}")
    });
    match ids.split_once(", Extended Request ID: ") {
        Some((request_id, extended)) => (request_id.to_string(), Some(extended.to_string())),
        None => (ids.to_string(), None),
    }
}

/// One refusal row: the case, the `Resource` the task names, the request it makes, the
/// service whose client renders the refusal, the status its answer carried, and whether that
/// service mints an EXTENDED identifier for the answer.
struct Refusal {
    case: &'static str,
    resource: &'static str,
    parameters: Value,
    service: &'static str,
    status: u16,
    extended: bool,
}

/// RULE 1: a refused AWS SDK integration task reports the ids the answer named the refused
/// request by, in the order and the form the current AWS SDK's own message states them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_sdk_task_names_every_id_the_answer_carried() {
    let chain = Chain::new();
    chain.dataset().await;
    let rows = vec![
        Refusal {
            // The recorded case: a copy whose SOURCE key nothing is stored under.
            case: "a copy whose source key does not exist",
            resource: "arn:aws:states:::aws-sdk:s3:copyObject",
            parameters: json!({
                "Bucket": BUCKET,
                "Key": "copies/absent.csv",
                "CopySource": format!("{BUCKET}/source/nothing-here.csv"),
            }),
            service: S3_SDK_NAME,
            status: NOT_FOUND,
            extended: true,
        },
        Refusal {
            case: "a copy out of a bucket that does not exist",
            resource: "arn:aws:states:::aws-sdk:s3:copyObject",
            parameters: json!({
                "Bucket": BUCKET,
                "Key": "copies/absent-bucket.csv",
                "CopySource": format!("{BUCKET}-no-such/{SOURCE_KEY}"),
            }),
            service: S3_SDK_NAME,
            status: NOT_FOUND,
            extended: true,
        },
        Refusal {
            case: "a read of a key that does not exist",
            resource: "arn:aws:states:::aws-sdk:s3:getObject",
            parameters: json!({ "Bucket": BUCKET, "Key": "source/nothing-here.csv" }),
            service: S3_SDK_NAME,
            status: NOT_FOUND,
            extended: true,
        },
        Refusal {
            // The CONTRAST: a service whose answers carry no extended identifier at all, so
            // its cause names none rather than naming an id nothing answered.
            case: "a read of a table that does not exist",
            resource: "arn:aws:states:::aws-sdk:dynamodb:getItem",
            parameters: json!({
                "TableName": "no-such-table",
                "Key": { "id": { "S": "1" } },
            }),
            service: DYNAMODB_SDK_NAME,
            status: CLIENT_ERROR,
            extended: false,
        },
    ];

    let mut seen: Vec<String> = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let described = chain
            .ran(
                &format!("refused-{index}"),
                row.resource,
                &row.parameters,
            )
            .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: expected the refused call to fail the execution, got {described:?}"
        );
        let cause = string(&described, "cause");
        let (request_id, extended) = named_ids(case, &cause, row.service, row.status);
        assert!(
            !request_id.is_empty() && !request_id.contains(',') && !request_id.contains(' '),
            "case {case:?}: expected the answer's own request id, got {request_id:?} in {cause:?}"
        );
        match (row.extended, &extended) {
            (true, Some(extended)) => assert!(
                !extended.is_empty() && extended != &request_id,
                "case {case:?}: expected an extended id of the answer's own, got {extended:?} \
                 beside {request_id:?}"
            ),
            (true, None) => panic!(
                "case {case:?}: expected the extended id {} answers with, got {cause:?}",
                row.service
            ),
            (false, None) => {}
            (false, Some(extended)) => panic!(
                "case {case:?}: {} mints no extended id, so none may be named, got {extended:?}",
                row.service
            ),
        }
        // Every answer names the call it was given for, so no two refusals may report one id.
        assert!(
            !seen.contains(&request_id),
            "case {case:?}: expected this call's own request id, got {request_id:?} again"
        );
        seen.push(request_id);
    }
}

/// The result a task reports carries exactly the members the ANSWER carried: a copy between
/// buckets that address no object version at all — neither mints an id, and neither carries a
/// versioning configuration — reports neither the version it CREATED nor the version it was
/// READ from, so the two members those headers bind are absent from the result rather than
/// reported as ids nothing answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_result_carries_only_the_members_the_answer_carried() {
    let chain = Chain::new();
    chain.dataset().await;
    let described = chain
        .ran(
            "members",
            "arn:aws:states:::aws-sdk:s3:copyObject",
            &json!({
                "Bucket": BUCKET,
                "Key": "copies/members.csv",
                "CopySource": format!("{BUCKET}/{SOURCE_KEY}"),
            }),
        )
        .await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "expected the copy to be served, got {described:?}"
    );
    let output: Value = serde_json::from_str(&string(&described, "output"))
        .unwrap_or_else(|error| panic!("expected a result document: {error}"));
    let members: Vec<String> = output
        .as_object()
        .map(|carried| carried.keys().cloned().collect())
        .unwrap_or_else(|| panic!("expected the operation's own members, got {output}"));
    assert!(
        !members.iter().any(|member| member == "VersionId"),
        "expected no created version named for a destination bucket that mints none, got \
         {members:?}"
    );
    assert!(
        members.iter().any(|member| member == "CopyObjectResult"),
        "expected the copy's own result container, got {members:?}"
    );
    assert!(
        !members.iter().any(|member| member == SOURCE_VERSION_MEMBER),
        "expected no source version named for a source bucket that addresses none, got \
         {members:?}"
    );
}

/// The member a copy's answer names the version it was READ from by: "Version ID of the
/// source object that was copied" (`CopyObjectOutput$CopySourceVersionId`), bound to the
/// `x-amz-copy-source-version-id` header.
pub(crate) const SOURCE_VERSION_MEMBER: &str = "CopySourceVersionId";

/// The member a copy's answer names the version it CREATED by: "Version ID of the newly
/// created copy" (`CopyObjectOutput$VersionId`), bound to the `x-amz-version-id` header.
///
/// Declared beside [`SOURCE_VERSION_MEMBER`] so the two members of one answer are named in one
/// place; the destination's half of the rule is asserted in
/// `tests/all/s3_copy_object_task_output.rs`.
pub(crate) const VERSION_ID_MEMBER: &str = "VersionId";

/// The members a copy's answer carries for EVERY row of the table below besides the source
/// version: the container its body is ("Container for all response elements",
/// `CopyObjectOutput$CopyObjectResult`) and the encryption the destination bucket stored the
/// copy under, which every object S3 holds has.
pub(crate) const COPY_ANSWER_MEMBERS: &[&str] = &["CopyObjectResult", "ServerSideEncryption"];

/// What a copy must name one of its two versions by — the SOURCE version here, and the version
/// the copy CREATED for the sibling suite that asks the destination's half of the question.
///
/// `pub(crate)` for the reason [`Chain`] is: the addressing a bucket reports is ONE rule, so
/// both halves name the three answers it has the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceVersion {
    /// No version at all: the bucket carries no versioning configuration, so it addresses
    /// none and the answer leaves the member out.
    Absent,
    /// The literal `null` version id.
    Null,
    /// An id the bucket GENERATED for the version it stored.
    Minted,
}

/// RULE 3: a member of an answer a `Task` state's call came back with is reported in the
/// task's result exactly as that answer CARRIED it — so a copy's result names the source
/// version the copy read exactly where the source bucket ADDRESSES that version by an id: the
/// id the bucket minted for it while its status was `Enabled` ("All objects added to the bucket
/// receive a unique version ID") and the literal `null` where a bucket that carries a
/// versioning status minted none ("All objects added to the bucket receive the version ID
/// null", both `PutBucketVersioning`). A bucket whose versioning state has never been set has
/// no versioning state and addresses no version, so its copy's result leaves the member out
/// rather than naming an id nothing answered.
///
/// The rows differ along what the rule generalises over: the source bucket's versioning state
/// and the ORDER the states were applied in, including a bucket enabled and then suspended and
/// one suspended and then enabled again — so neither the presence of a configuration nor the
/// bucket's last status alone decides the answer. Every row's destination bucket carries no
/// versioning configuration, so no row's result names a version the copy CREATED.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_copy_task_names_the_source_version_only_when_the_source_addresses_one() {
    // (case, the versioning statuses applied to the source bucket before the write, what the
    // copy must name the source version by)
    let rows: &[(&str, &[&str], SourceVersion)] = &[
        (
            // The recorded case: a source bucket that never had versioning enabled, whose
            // answer names no source version at all.
            "a source bucket whose versioning was never set",
            &[],
            SourceVersion::Absent,
        ),
        (
            "a source bucket suspended from the start",
            &["Suspended"],
            SourceVersion::Null,
        ),
        (
            "a source bucket enabled and then suspended",
            &["Enabled", "Suspended"],
            SourceVersion::Null,
        ),
        (
            "a versioning-enabled source bucket",
            &["Enabled"],
            SourceVersion::Minted,
        ),
        (
            "a source bucket suspended and then enabled again",
            &["Suspended", "Enabled"],
            SourceVersion::Minted,
        ),
    ];

    let chain = Chain::new();
    let destination = "copy-source-version-destination";
    chain.bucket(destination).await;

    for (index, (case, statuses, names)) in rows.iter().enumerate() {
        let source = format!("copy-source-version-{index}");
        chain.bucket(&source).await;
        for status in *statuses {
            chain.versioning(&source, status).await;
        }
        chain.object(&source, SOURCE_KEY, SOURCE_BODY).await;

        let key = format!("copies/source-version-{index}.csv");
        let described = chain
            .ran(
                &format!("source-version-{index}"),
                "arn:aws:states:::aws-sdk:s3:copyObject",
                &json!({
                    "Bucket": destination,
                    "Key": key,
                    "CopySource": format!("{source}/{SOURCE_KEY}"),
                }),
            )
            .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the copy to be served, got {described:?}"
        );
        let output: Value = serde_json::from_str(&string(&described, "output"))
            .unwrap_or_else(|error| panic!("case {case:?}: expected a result document: {error}"));
        let carried = output.as_object().unwrap_or_else(|| {
            panic!("case {case:?}: expected the operation's own members, got {output}")
        });

        // The member SET the result carries: the copy's own answer members, beside the source
        // version for a source bucket that addresses one.
        let mut members: Vec<&str> = carried.keys().map(String::as_str).collect();
        members.sort_unstable();
        let mut expected: Vec<&str> = COPY_ANSWER_MEMBERS.to_vec();
        if *names != SourceVersion::Absent {
            expected.push(SOURCE_VERSION_MEMBER);
        }
        expected.sort_unstable();
        assert_eq!(
            members, expected,
            "case {case:?}: expected exactly the members {expected:?}, got {members:?} out of \
             {output}"
        );

        // And the id it names, which is the one a read of that same version is addressed by.
        let named = carried.get(SOURCE_VERSION_MEMBER).and_then(Value::as_str);
        match names {
            SourceVersion::Absent => assert_eq!(
                named, None,
                "case {case:?}: a source bucket that addresses no version names none, got \
                 {named:?}"
            ),
            SourceVersion::Null => assert_eq!(
                named,
                Some(NULL_VERSION_ID),
                "case {case:?}: expected the source version named {NULL_VERSION_ID:?}, got \
                 {named:?}"
            ),
            SourceVersion::Minted => {
                let minted = named.unwrap_or_else(|| {
                    panic!("case {case:?}: expected the id the bucket generated, got {output}")
                });
                assert!(
                    !minted.is_empty() && minted != NULL_VERSION_ID,
                    "case {case:?}: expected an id the bucket generated for the version it \
                     stored, got {minted:?}"
                );
            }
        }
        if let Some(named) = named {
            let addressed = chain
                .read(&source, SOURCE_KEY, &format!("?versionId={named}"))
                .await;
            assert_eq!(
                (addressed.0, addressed.1.as_str()),
                (200, SOURCE_BODY),
                "case {case:?}: expected {named:?} to address the version the copy was read \
                 from, got {addressed:?}"
            );
        }

        // The copy itself is an object S3 really holds, with the source's own bytes — the
        // result above describes a copy that was made.
        let held = chain.read(destination, &key, "").await;
        assert_eq!(
            (held.0, held.1.as_str()),
            (200, SOURCE_BODY),
            "case {case:?}: expected the copy to hold the source's bytes, got {held:?}"
        );
        assert!(
            output
                .pointer("/CopyObjectResult/ETag")
                .and_then(Value::as_str)
                .is_some_and(|tag| !tag.is_empty()),
            "case {case:?}: expected the copy's own entity tag in its result, got {output}"
        );
    }
}

/// Whether `text` is an ISO-8601 UTC stamp at the resolution a whole-second instant has:
/// `YYYY-MM-DDTHH:MM:SSZ`, with no fractional part at all.
fn is_second_resolution_stamp(text: &str) -> bool {
    let shape = "0000-00-00T00:00:00Z";
    text.len() == shape.len()
        && text.chars().zip(shape.chars()).all(|(carried, form)| {
            match form.is_ascii_digit() {
                true => carried.is_ascii_digit(),
                false => carried == form,
            }
        })
        && ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .is_ok()
}

/// One instant row: the case, the `Resource` the task names, the request it makes, and the
/// path to the instant inside the task's result.
struct Instant {
    case: &'static str,
    resource: &'static str,
    parameters: Value,
    /// The members to walk, each either an object member or the first entry of a list.
    at: &'static [&'static str],
}

/// The value `at` names inside `document`, walking a list through its first entry.
fn held<'a>(case: &str, document: &'a Value, at: &[&str]) -> &'a Value {
    let mut held = document;
    for member in at {
        held = held
            .get(*member)
            .unwrap_or_else(|| panic!("case {case:?}: expected a {member:?} in {document}"));
        if let Some(entries) = held.as_array() {
            held = entries
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: expected an entry in {document}"));
        }
    }
    held
}

/// RULE 2: every instant a task of this family reports is the date-time form at the
/// instant's own resolution, wherever in the answer it sat and whichever wire form carried
/// it — while the answering service's own wire text keeps the form that service writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_instant_a_task_reports_is_the_date_time_form_at_its_own_resolution() {
    let chain = Chain::new();
    chain.dataset().await;
    let rows = vec![
        Instant {
            // The recorded case: the copy result's own last-modified date, which this
            // protocol carries as the text of an element.
            case: "the last-modified date of a copy's result",
            resource: "arn:aws:states:::aws-sdk:s3:copyObject",
            parameters: json!({
                "Bucket": BUCKET,
                "Key": "copies/dataset.csv",
                "CopySource": format!("{BUCKET}/{SOURCE_KEY}"),
            }),
            at: &["CopyObjectResult", "LastModified"],
        },
        Instant {
            // The same member nested in a LIST entry of a listing's document.
            case: "the last-modified date of a listed object",
            resource: "arn:aws:states:::aws-sdk:s3:listObjectsV2",
            parameters: json!({ "Bucket": BUCKET }),
            at: &["Contents", "LastModified"],
        },
        Instant {
            // A member bound to a HEADER instead, carried as an HTTP date.
            case: "the last-modified date a head of one object reports",
            resource: "arn:aws:states:::aws-sdk:s3:headObject",
            parameters: json!({ "Bucket": BUCKET, "Key": SOURCE_KEY }),
            at: &["LastModified"],
        },
        Instant {
            // Another instant of another operation's document: a bucket's creation date.
            case: "the creation date of a listed bucket",
            resource: "arn:aws:states:::aws-sdk:s3:listBuckets",
            parameters: json!({}),
            at: &["Buckets", "CreationDate"],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let described = chain
            .ran(&format!("instant-{index}"), row.resource, &row.parameters)
            .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the call to be served, got {described:?}"
        );
        let output: Value = serde_json::from_str(&string(&described, "output"))
            .unwrap_or_else(|error| panic!("case {case:?}: expected a result document: {error}"));
        let reported = held(case, &output, row.at);
        let stamp = reported
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a stamp, got {reported}"));
        assert!(
            is_second_resolution_stamp(stamp),
            "case {case:?}: expected an ISO-8601 UTC stamp at the instant's own resolution, \
             got {stamp:?}"
        );
    }

    // The answering service's own wire form is untouched: S3 writes every instant in its
    // documents with a fixed three-digit fraction, so the copy's own answer closes `.000Z`
    // where the instant the task reported above does not.
    let copied = chain
        .s3(
            "PUT",
            &format!("/{BUCKET}/copies/direct.csv"),
            &[],
            &[(
                "x-amz-copy-source",
                format!("/{BUCKET}/{SOURCE_KEY}"),
            )],
        )
        .await;
    assert_eq!(
        copied.status,
        200,
        "the direct copy must be served, got {} with body {:?}",
        copied.status,
        copied.text()
    );
    let document = copied.text();
    let wire = document
        .split_once("<LastModified>")
        .and_then(|(_, rest)| rest.split_once("</LastModified>"))
        .map(|(instant, _)| instant.to_string())
        .unwrap_or_else(|| panic!("expected a LastModified element in {document:?}"));
    assert!(
        wire.ends_with(".000Z"),
        "expected S3's own document to keep the fraction it writes, got {wire:?}"
    );
    // And that same answer names the request by both ids, which is where the refusal above
    // reads them from.
    assert!(
        copied.header("x-amz-request-id").is_some_and(|id| !id.is_empty())
            && copied.header("x-amz-id-2").is_some_and(|id| !id.is_empty()),
        "expected S3's answer to name the request by both ids, got {:?}",
        copied.headers
    );
}
