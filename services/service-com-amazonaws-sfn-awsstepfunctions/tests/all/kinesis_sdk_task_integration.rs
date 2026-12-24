// SPDX-License-Identifier: CC0-1.0

//! A `Task` state's AWS SDK integration with Amazon Kinesis Data Streams: the workflow that
//! writes a record, driven over both services' own wire protocols through the production
//! `MultiServiceRouter` with Step Functions, IAM and Kinesis mounted on ONE engine — the
//! shape `core/router/src/lib.rs` mounts them in — so the record a task writes is the one
//! that service's own handlers stored and a shard reader serves back.
//!
//! RULE: a member the INVOKED operation types as a `blob` travels in the request as the
//! base64 text of its bytes, because a JSON document has no byte type — so the value a
//! state resolved for such a member IS the bytes the record holds, and the call is one the
//! invoked service deserializes and performs rather than a body it refuses. Only a request
//! the operation itself rejects faults, and then under that operation's own error.
//!
//! The rows differ along what the rule generalises over: what the resolved value is (plain
//! text, text written in the characters base64 itself uses, a multibyte payload, a document
//! a state built), how long the partition key is (one character and the published maximum of
//! 256, `PutRecordInput$PartitionKey` being `@length` 1..256) and WHERE in the request the
//! blob member sits — one per record for the single write, and one per entry of a batch for
//! `PutRecords`.
//!
//! The IAM trust document is `tests/all/task_execution_role.rs`'s, the awsQuery encoding and
//! element reader `tests/all/execution_data_encryption.rs`'s and the member reader
//! `tests/all/state_machine_lifecycle.rs`'s; `tests/all/main.rs` is this binary's crate
//! root, so each is reached through `crate::<suite>`.

use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    STREAM_ACTIVE, SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER,
};
use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::execution_data_encryption::{form_encode, xml_element};
use crate::state_machine_lifecycle::{string, ACCOUNT, REGION, SETTLE_DEADLINE, SETTLE_POLL};
use crate::task_execution_role::trust_document;

/// The `Resource`s the AWS SDK integration family names the two writes by: that family's
/// token for the service (its SDK id `Kinesis` lower-cased) and the operation in
/// lowerCamelCase.
const PUT_RECORD: &str = "arn:aws:states:::aws-sdk:kinesis:putRecord";
/// See [`PUT_RECORD`].
const PUT_RECORDS: &str = "arn:aws:states:::aws-sdk:kinesis:putRecords";

/// The status a run that finished its one task reports
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";

/// The published maximum length of a partition key: `PutRecordInput$PartitionKey` is
/// `@length` 1..256 ("Partition keys are Unicode strings, with a maximum length limit of 256
/// characters for each key"), so a key of exactly that many characters is inside the bound.
const PARTITION_KEY_MAXIMUM: usize = 256;

/// Step Functions, IAM and Kinesis over ONE engine.
struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `awsJson` RPC call against the service whose signing name is `signing_name`.
    async fn rpc(
        &self,
        signing_name: &str,
        target_prefix: &str,
        json_version: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header("authorization", authorization)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one Step Functions operation, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .rpc("states", "AWSStepFunctions", "1.0", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// Call one Kinesis operation through its own API, requiring a 200: the service shape
    /// its `X-Amz-Target` names is `Kinesis_20131202` and its protocol is `awsJson1_1`.
    async fn kinesis(&self, operation: &str, body: &Value) -> Value {
        let (status, parsed) = self
            .rpc("kinesis", "Kinesis_20131202", "1.1", operation, body)
            .await;
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200 from Kinesis, got {status} with body {parsed}"
        );
        parsed
    }

    /// One awsQuery call to IAM, requiring a 200.
    async fn iam(&self, action: &str, params: &[(&str, String)]) -> String {
        let mut body = format!("Action={action}&Version=2010-05-08");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iam/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "case {action:?}: expected 200 from IAM, got {status} with {text}"
        );
        text
    }

    /// A role trusted by Step Functions carrying a grant of the two writes, by the ARN IAM
    /// minted for it.
    async fn role(&self, name: &str) -> String {
        let created = self
            .iam(
                "CreateRole",
                &[
                    ("RoleName", name.to_string()),
                    ("AssumeRolePolicyDocument", trust_document().to_string()),
                ],
            )
            .await;
        let arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateRole answers the role Arn, got {created}"));
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyName", "writes".to_string()),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["kinesis:PutRecord", "kinesis:PutRecords"],
                            "Resource": "*",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
        arn
    }

    /// A one-shard stream of `name`, looked at again through its own
    /// `DescribeStreamSummary` until the `CREATING` -> `ACTIVE` transition the create armed
    /// has fallen due — "You should perform read and write operations only on an ACTIVE
    /// stream" (`CreateStream`).
    async fn stream(&self, name: &str) {
        self.kinesis(
            "CreateStream",
            &json!({ "StreamName": name, "ShardCount": 1 }),
        )
        .await;
        let began = Instant::now();
        loop {
            let described = self
                .kinesis(
                    "DescribeStreamSummary",
                    &json!({ "StreamName": name }),
                )
                .await;
            let status = described
                .get("StreamDescriptionSummary")
                .and_then(|summary| summary.get("StreamStatus"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if status == STREAM_ACTIVE {
                return;
            }
            assert!(
                began.elapsed() < SETTLE_DEADLINE,
                "the stream {name:?} is owed {STREAM_ACTIVE} within {SETTLE_DEADLINE:?}, got \
                 {status:?}"
            );
            ::tokio::time::sleep(SETTLE_POLL).await;
        }
    }

    /// An EXPRESS state machine under `role_arn` whose one `Task` state calls `resource`
    /// with `parameters`, and whose `Catch` on `States.ALL` reports what a failed call came
    /// to; answers its ARN.
    async fn machine(
        &self,
        name: &str,
        role_arn: &str,
        resource: &str,
        parameters: &Value,
    ) -> String {
        let definition = json!({
            "StartAt": "Write",
            "States": {
                "Write": {
                    "Type": "Task",
                    "Resource": resource,
                    "Parameters": parameters,
                    "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": "Caught" }],
                    "End": true,
                },
                "Caught": { "Type": "Pass", "End": true },
            },
        })
        .to_string();
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({
                    "name": name,
                    "definition": definition,
                    "roleArn": role_arn,
                    "type": "EXPRESS",
                }),
            )
            .await;
        string(&created, "stateMachineArn")
    }

    /// Run one synchronous execution of `machine_arn` with `input` and answer the result
    /// document it reported, requiring that the run SUCCEEDED.
    async fn ran(&self, machine_arn: &str, name: &str, input: &Value, case: &str) -> Value {
        let answer = self
            .sfn(
                "StartSyncExecution",
                &json!({
                    "stateMachineArn": machine_arn,
                    "name": name,
                    "input": input.to_string(),
                }),
            )
            .await;
        assert_eq!(
            answer.get("status").and_then(Value::as_str),
            Some(SUCCEEDED),
            "case {case:?}: expected {SUCCEEDED}, got {answer}"
        );
        answer
            .get("output")
            .and_then(Value::as_str)
            .map(|text| serde_json::from_str(text).expect("the output is JSON"))
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {answer}"))
    }

    /// The record stored at `sequence_number` of `shard`, as the bytes it holds and the
    /// partition key it was written under — read through Kinesis' own pull reader
    /// (`GetShardIterator` at that position, then `GetRecords`).
    async fn record_at(
        &self,
        stream: &str,
        shard: &str,
        sequence_number: &str,
        case: &str,
    ) -> (Vec<u8>, Option<String>) {
        let iterator = self
            .kinesis(
                "GetShardIterator",
                &json!({
                    "StreamName": stream,
                    "ShardId": shard,
                    "ShardIteratorType": SHARD_ITERATOR_TYPE_AT_SEQUENCE_NUMBER,
                    "StartingSequenceNumber": sequence_number,
                }),
            )
            .await["ShardIterator"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a ShardIterator"))
            .to_string();
        let answer = self
            .kinesis(
                "GetRecords",
                &json!({ "ShardIterator": iterator, "Limit": 1 }),
            )
            .await;
        let records = answer["Records"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: GetRecords answered no Records, got {answer}"));
        let record = records
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the shard serves no record at all"));
        // A blob is base64 on this wire in BOTH directions, so what the reader serves is
        // decoded the way a client of that service decodes it.
        let data = ::aws_smithy_types::base64::decode(record["Data"].as_str().unwrap_or_default())
            .unwrap_or_else(|error| panic!("case {case:?}: a record's Data must be base64: {error}"));
        (data, record["PartitionKey"].as_str().map(str::to_string))
    }
}

/// The result members `PutRecord` answers, which an AWS SDK family task reports as its own
/// result.
fn placed(result: &Value, case: &str) -> (String, String) {
    let shard = result
        .get("ShardId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a ShardId in {result}"))
        .to_string();
    let sequence_number = result
        .get("SequenceNumber")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a SequenceNumber in {result}"))
        .to_string();
    (shard, sequence_number)
}

/// An `aws-sdk:kinesis:putRecord` task writes the record the state's parameters describe:
/// the result carries the sequence number and shard the write was placed at, and the shard
/// serves back exactly the bytes the resolved value is, under the partition key sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_sdk_put_record_task_writes_the_bytes_the_state_resolved() {
    let long_key = "k".repeat(PARTITION_KEY_MAXIMUM);
    // (case, the value `Data` resolves to, the bytes the record must hold, the partition key)
    let rows: &[(&str, Value, &[u8], &str)] = &[
        (
            "plain text",
            json!("first payload for the live stream"),
            b"first payload for the live stream",
            "order-17",
        ),
        (
            "text written in the characters base64 uses, which is bytes like any other",
            json!("AAECAwQ="),
            b"AAECAwQ=",
            "k",
        ),
        (
            "a multibyte payload",
            json!("ünïcode ✓ sent through"),
            "ünïcode ✓ sent through".as_bytes(),
            "order-18",
        ),
        (
            "a document the state built, carried as its own JSON text",
            json!({ "id": 7 }),
            br#"{"id":7}"#,
            &long_key,
        ),
        (
            "the empty payload the member's own length bound admits",
            json!(""),
            b"",
            "order-19",
        ),
    ];

    let chain = Chain::new();
    let stream = "sfn-sdk-put-record";
    chain.stream(stream).await;
    let role_arn = chain.role("SdkKinesisWriteRole").await;
    let machine = chain
        .machine(
            "sdk-put-record",
            &role_arn,
            PUT_RECORD,
            &json!({
                "StreamName.$": "$.stream",
                "PartitionKey.$": "$.key",
                "Data.$": "$.data",
            }),
        )
        .await;

    for (index, (case, data, expected, key)) in rows.iter().enumerate() {
        let result = chain
            .ran(
                &machine,
                &format!("write-{index}"),
                &json!({ "stream": stream, "key": key, "data": data }),
                case,
            )
            .await;
        let (shard, sequence_number) = placed(&result, case);
        let (bytes, partition_key) = chain
            .record_at(stream, &shard, &sequence_number, case)
            .await;
        assert_eq!(
            bytes,
            expected.to_vec(),
            "case {case:?}: expected the record to hold {:?}, got {:?}",
            String::from_utf8_lossy(expected),
            String::from_utf8_lossy(&bytes)
        );
        assert_eq!(
            partition_key.as_deref(),
            Some(*key),
            "case {case:?}: expected the key sent, got {partition_key:?}"
        );
    }
}

/// The same rule where the blob member sits one level in: every entry of a
/// `aws-sdk:kinesis:putRecords` batch carries its own `Data`, and each is stored as the
/// bytes that entry's value is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_sdk_put_records_task_writes_every_entrys_bytes() {
    let case = "a batch of three entries";
    let chain = Chain::new();
    let stream = "sfn-sdk-put-records";
    chain.stream(stream).await;
    let role_arn = chain.role("SdkKinesisBatchRole").await;
    let machine = chain
        .machine(
            "sdk-put-records",
            &role_arn,
            PUT_RECORDS,
            &json!({
                "StreamName.$": "$.stream",
                "Records.$": "$.records",
            }),
        )
        .await;

    // Each entry's own value, which the batch must store one for one.
    let payloads: &[&str] = &["one payload", "AAECAwQ=", "ünïcode ✓"];
    let records: Vec<Value> = payloads
        .iter()
        .enumerate()
        .map(|(index, payload)| json!({ "Data": payload, "PartitionKey": format!("key-{index}") }))
        .collect();
    let result = chain
        .ran(
            &machine,
            "batch",
            &json!({ "stream": stream, "records": records }),
            case,
        )
        .await;
    assert_eq!(
        result.get("FailedRecordCount").and_then(Value::as_i64),
        Some(0),
        "case {case:?}: expected every entry stored, got {result}"
    );
    let placed_entries = result
        .get("Records")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected the stored entries in {result}"));
    assert_eq!(
        placed_entries.len(),
        payloads.len(),
        "case {case:?}: expected one result entry per record, got {result}"
    );
    for (index, (entry, payload)) in placed_entries.iter().zip(payloads).enumerate() {
        let (shard, sequence_number) = placed(entry, case);
        let (bytes, partition_key) = chain
            .record_at(stream, &shard, &sequence_number, case)
            .await;
        assert_eq!(
            bytes,
            payload.as_bytes().to_vec(),
            "case {case:?}: entry {index} must hold {payload:?}, got {:?}",
            String::from_utf8_lossy(&bytes)
        );
        assert_eq!(
            partition_key.as_deref(),
            Some(format!("key-{index}").as_str()),
            "case {case:?}: entry {index} keeps the key sent, got {partition_key:?}"
        );
    }
}

/// A call the invoked operation itself rejects faults under THAT operation's own error,
/// which is what a `Catch` keyed on it matches — never as a refusal of the request's BODY:
/// a stream nothing created reaches the catcher as the invoked service's
/// `ResourceNotFoundException`, carrying the sentence that service words the class with.
///
/// The rows differ along how the request ADDRESSES the stream it names: `PutRecord` takes
/// "either the StreamARN or the StreamName parameter, or both", and a stream nothing created
/// is found under neither.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rejected_put_record_task_faults_under_the_operations_own_error() {
    let absent = "sfn-sdk-put-record-never-created";
    let absent_arn = format!("arn:aws:kinesis:{REGION}:{ACCOUNT}:stream/{absent}");
    // (case, the parameters the task's request is built from)
    let rows: &[(&str, Value)] = &[
        (
            "a stream named by a name nothing created",
            json!({
                "StreamName": absent,
                "PartitionKey": "order-17",
                "Data.$": "$.data",
            }),
        ),
        (
            "the same stream named by its ARN",
            json!({
                "StreamARN": absent_arn,
                "PartitionKey": "order-17",
                "Data.$": "$.data",
            }),
        ),
    ];

    let chain = Chain::new();
    let role_arn = chain.role("SdkKinesisFaultRole").await;
    // The sentence the invoked service words that class with, built from the request and
    // this emulator's own account: a reader of the cause is told which stream was not found.
    let sentence =
        service_com_amazonaws_kinesis_kinesis_20131202::state::stream_not_found_message(absent);
    for (index, (case, parameters)) in rows.iter().enumerate() {
        let machine = chain
            .machine(
                &format!("sdk-put-record-fault-{index}"),
                &role_arn,
                PUT_RECORD,
                parameters,
            )
            .await;
        let result = chain
            .ran(
                &machine,
                &format!("fault-{index}"),
                &json!({ "data": "a payload" }),
                case,
            )
            .await;
        assert_eq!(
            result.get("Error").and_then(Value::as_str),
            Some("Kinesis.ResourceNotFoundException"),
            "case {case:?}: expected the operation's own error, got {result}"
        );
        let cause = result
            .get("Cause")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            cause.contains(&sentence),
            "case {case:?}: expected the cause to carry {sentence:?}, got {cause:?}"
        );
    }
}
