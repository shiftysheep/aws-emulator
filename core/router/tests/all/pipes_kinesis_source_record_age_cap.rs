// SPDX-License-Identifier: CC0-1.0

//! What a RUNNING EventBridge Pipe whose SOURCE is an Amazon Kinesis data stream does with a
//! record its `MaximumRecordAgeInSeconds` puts PAST its cap, end to end over the wire.
//!
//! Three crates have to agree for the rule to hold — EventBridge Pipes runs the pipe, Kinesis
//! Data Streams holds the records it reads with no client action, Amazon SQS holds the sink the
//! deliveries land on — so the suite lives here rather than in any one of them. Every call goes
//! through `MultiServiceRouter::dispatch`, the one path a socket-served request takes: the
//! record is put with `PutRecord` and what the pipe delivered is read off the sink with
//! `ReceiveMessage`, with nothing in between asked to do anything.
//!
//! RULE: a stream source's `MaximumRecordAgeInSeconds` is documented "Discard records older
//! than the specified age. The default value is -1, which sets the maximum age to infinite", so
//! a pipe DISCARDS every record whose source reports it arrived longer than that ago — it
//! reaches no stage and no target — while a pipe configuring no cap delivers a record however
//! old it is, and a cap no record is past discards nothing. What this suite can drive is the
//! second half: the smallest cap the service accepts is a minute ("MaximumRecordAgeInSeconds
//! must be either -1 (forever) or between 60 and 604800 (inclusive)") and no record put by a
//! test is a minute old, so the DISCARD is pinned where the arrival instant can be driven
//! rather than waited for — the pipes crate's own unit tests over `maximum_record_age`.
//!
//! The rows differ along what the rule generalises over: the cap the pipe configures (none, the
//! longest the member admits, the shortest the service accepts, and one in between) and the age
//! of the record against it — one that arrived longer ago than the cap, one put BEFORE the pipe
//! was created, and one put while the pipe is already running.
//!
//! Every row configures a cap the service ACCEPTS: the shortest cap a pipe can carry is a
//! minute, and a record a minute old cannot be waited for in a test, so the record a cap puts
//! past is one whose reported ARRIVAL TIME was set back instead — the same thing the pipes
//! crate's own Kinesis read chooses directly over its store
//! (`services/service-com-amazonaws-pipes-pipes/src/state/data_plane/kinesis_source.rs`).
//!
//! The member names are the pipes model's own
//! (`smithy_query(query="shape", shape="PipeSourceKinesisStreamParameters")`), whose
//! `MaximumRecordAgeInSeconds` is `@range(min: -1, max: 604800)`; the service accepts either
//! `-1` (forever) or a span of at least 60 seconds inside that range, so a record a cap puts
//! past has to have arrived more than a minute ago. No test waits a minute: the record's own
//! arrival instant — what the source reports its age from — is set back in the Kinesis store it
//! was written to, which is a record that arrived then as far as every reader is concerned.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The role every pipe below names. Nothing in this suite turns on its policies: the engine
/// carries no IAM store, which says nothing about what the role may do.
const ROLE: &str = "arn:aws:iam::000000000000:role/pipes-kinesis-record-age";

/// The `CurrentState` a pipe that is reading its source rests in.
const RUNNING: &str = "RUNNING";

/// How long work the pipe owes — settling into `RUNNING`, reading the shard and delivering —
/// is given before a row fails. Far above the data plane's own poll interval and the span a
/// pipe takes to settle, so a row fails only when the work did not happen at all.
const BUDGET: Duration = Duration::from_secs(60);

/// How long a sink that must stay EMPTY is watched, looked at again and again across the span.
/// Many times the data plane's poll interval, so a discarded record that was in fact delivered
/// is seen.
const QUIET: Duration = Duration::from_secs(5);

/// How often a stream, a queue or a pipe is looked at again while waiting for a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The longest cap the member admits (`@range(max: 604800)`), and the shortest the service
/// accepts: the member's range admits every second from `-1` up, but EventBridge Pipes refuses a
/// stream source's cap below a minute with a 400 `ValidationException` naming the member
/// ("MaximumRecordAgeInSeconds must be either -1 (forever) or between 60 and 604800
/// (inclusive)"), so a minute is the shortest cap a pipe can be created with over the wire.
const LONGEST_CAP: i64 = 604_800;
/// See [`LONGEST_CAP`].
const SHORTEST_CAP: i64 = 60;

/// How much older than its cap the aged row's record is made: the record arrived that long
/// before the pipe read it, which is what puts it past a [`SHORTEST_CAP`] cap.
const AGED_BY: Duration = Duration::from_secs(600);

/// Pipes, Kinesis Data Streams and Amazon SQS on ONE engine, exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_pipes_pipes::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, \
         Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One `awsJson` RPC call against the service whose signing name is `signing_name`.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon SQS call that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = rpc(router, "sqs", "AmazonSQS", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} answered {status} {answered}"
    );
    answered
}

/// One Kinesis call that must answer 200.
async fn kinesis(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = rpc(router, "kinesis", "Kinesis_20131202", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Kinesis {operation} answered {status} {answered}"
    );
    answered
}

/// One EventBridge Pipes call over its `restJson1` wire.
async fn pipes(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(body.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("pipes.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("pipes"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// A queue called `name`; answers its url and the ARN a pipe names it by.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    (url, arn)
}

/// A one-shard stream called `name`, waited out until it is ACTIVE; answers its ARN.
async fn given_stream(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    kinesis(
        router,
        case,
        "CreateStream",
        &json!({ "StreamName": name, "ShardCount": 1 }),
    )
    .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let described = kinesis(
            router,
            case,
            "DescribeStreamSummary",
            &json!({ "StreamName": name }),
        )
        .await;
        let summary = &described["StreamDescriptionSummary"];
        let arn = summary["StreamARN"].as_str().unwrap_or_default().to_string();
        if summary["StreamStatus"].as_str() == Some("ACTIVE") && !arn.is_empty() {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stream to reach ACTIVE with an ARN, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Put one record carrying `payload` on `stream`.
async fn put_record(router: &MultiServiceRouter, case: &str, stream: &str, payload: &str) {
    kinesis(
        router,
        case,
        "PutRecord",
        &json!({
            "StreamARN": stream,
            "PartitionKey": "orders",
            // A record's `Data` is bytes, which travel base64-encoded on the wire.
            "Data": aws_smithy_types::base64::encode(payload.as_bytes()),
        }),
    )
    .await;
}

/// Receive whatever the queue at `url` holds right now, deleting each message so the next read
/// hands over what is behind it.
async fn drained(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<String> {
    let answered = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    let mut bodies = Vec::new();
    for message in answered["Messages"].as_array().cloned().unwrap_or_default() {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                case,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
        }
        bodies.push(
            message["Body"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        );
    }
    bodies
}

/// The bodies the sink holds once at least one is there, or none when the budget lapses — a
/// LOOK AGAIN until the condition holds, never a fixed pause.
async fn waited_for_delivery(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<String> {
    let deadline = Instant::now() + BUDGET;
    let mut collected: Vec<String> = Vec::new();
    loop {
        collected.extend(drained(router, case, url).await);
        if !collected.is_empty() || Instant::now() >= deadline {
            return collected;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Assert the sink holds nothing for the whole of [`QUIET`], looking again across the span: a
/// record the pipe discarded is a record no target ever receives.
async fn stays_empty(router: &MultiServiceRouter, case: &str, url: &str) {
    let until = Instant::now() + QUIET;
    while Instant::now() < until {
        let held = drained(router, case, url).await;
        assert!(
            held.is_empty(),
            "case {case:?}: expected the discarded record to reach no target, the sink holds \
             {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until the pipe `name` reports it RUNS, which is the state it reads its source in.
async fn wait_until_running(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, described) = pipes(router, "GET", &format!("/v1/pipes/{name}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribePipe answered {status} {described}"
        );
        if described["CurrentState"].as_str() == Some(RUNNING) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the pipe to reach {RUNNING}, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Set a stream and every record it holds back by `by`, so the source reports a record that
/// arrived that long ago.
///
/// `Record$ApproximateArrivalTimestamp` is "the approximate time that the record was inserted
/// into the stream", which is what a stream source measures a record's age from, and the
/// service accepts no cap shorter than a minute — so the only way to have a record a cap puts
/// past, without a test waiting out that minute, is for the record to have arrived earlier. The
/// instants are moved in the Kinesis store that holds the record, so every reader of it, the
/// pipe included, sees one record that arrived then. The STREAM is set back with its records
/// because nothing is retained from before a stream existed (its trim horizon never reaches
/// past its creation), so a record older than its stream would be a record no read answers.
fn aged_the_records(engine: &Arc<engine::InMemoryEngine>, case: &str, by: Duration) {
    let store = service_com_amazonaws_kinesis_kinesis_20131202::state::service_state(&**engine)
        .unwrap_or_else(|| panic!("case {case:?}: the Kinesis store must be mounted"));
    let mut held = store.lock();
    let mut aged = 0_usize;
    for stream in held.streams.values_mut() {
        if let Some(earlier) = stream.created_at.checked_sub(by) {
            stream.created_at = earlier;
        }
        for shard in &mut stream.shards {
            for record in &mut shard.records {
                if let Some(earlier) = record.arrived_at.checked_sub(by) {
                    record.arrived_at = earlier;
                    aged += 1;
                }
            }
        }
    }
    assert!(
        aged > 0,
        "case {case:?}: expected a stored record to set back, the store holds none"
    );
}

/// When the row's record is put, relative to the pipe that reads it.
#[derive(Clone, Copy)]
enum PutAt {
    /// BEFORE the pipe is created, so the record has an age by the time the pipe first polls
    /// its shard.
    BeforeThePipe,
    /// While the pipe is already RUNNING, so the record is as fresh as a record can be.
    WhileItRuns,
}

/// One row of the table: the cap the pipe configures and when its record was put.
struct Row {
    case: &'static str,
    /// `MaximumRecordAgeInSeconds`, `None` for a pipe whose parameters name none — the
    /// documented default of `-1`, the infinite age.
    cap: Option<i64>,
    put_at: PutAt,
    /// How much earlier than it was written the record is made to have arrived, `None` for a
    /// record left at the instant it was put.
    aged_by: Option<Duration>,
    /// Whether the record reaches the pipe's target.
    delivered: bool,
}

/// RULE: a pipe whose stream source configures a `MaximumRecordAgeInSeconds` discards every
/// record older than that age instead of delivering it, while a pipe configuring none — the
/// documented `-1`, "which sets the maximum age to infinite" — delivers a record however old
/// it is, and a cap no record is past discards nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_kinesis_sourced_pipe_discards_the_records_its_maximum_age_puts_past_its_cap() {
    let rows: &[Row] = &[
        Row {
            case: "no-cap-at-all",
            cap: None,
            put_at: PutAt::BeforeThePipe,
            aged_by: None,
            delivered: true,
        },
        Row {
            case: "no-cap-at-all-over-a-record-that-arrived-long-ago",
            cap: None,
            put_at: PutAt::BeforeThePipe,
            aged_by: Some(AGED_BY),
            delivered: true,
        },
        Row {
            case: "the-longest-cap-the-member-admits",
            cap: Some(LONGEST_CAP),
            put_at: PutAt::BeforeThePipe,
            aged_by: Some(AGED_BY),
            delivered: true,
        },
        Row {
            case: "the-shortest-cap-the-service-admits-over-a-record-past-it",
            cap: Some(SHORTEST_CAP),
            put_at: PutAt::BeforeThePipe,
            aged_by: Some(AGED_BY),
            delivered: false,
        },
        Row {
            case: "a-cap-no-record-is-past",
            cap: Some(SHORTEST_CAP),
            put_at: PutAt::BeforeThePipe,
            aged_by: None,
            delivered: true,
        },
        Row {
            case: "a-cap-over-a-record-that-arrives-while-the-pipe-runs",
            cap: Some(SHORTEST_CAP),
            put_at: PutAt::WhileItRuns,
            aged_by: None,
            delivered: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine) = emulator();
        let stream_arn = given_stream(&router, case, &format!("{case}-stream")).await;
        let (sink_url, sink_arn) = given_queue(&router, case, &format!("{case}-sink")).await;
        let payload = format!(r#"{{"case":"{case}"}}"#);

        if matches!(row.put_at, PutAt::BeforeThePipe) {
            put_record(&router, case, &stream_arn, &payload).await;
            if let Some(by) = row.aged_by {
                aged_the_records(&engine, case, by);
            }
        }

        let mut source_parameters = json!({
            "KinesisStreamParameters": {
                "StartingPosition": "TRIM_HORIZON",
                "BatchSize": 1,
            },
        });
        if let Some(cap) = row.cap {
            source_parameters["KinesisStreamParameters"]["MaximumRecordAgeInSeconds"] = json!(cap);
        }
        let (status, created) = pipes(
            &router,
            "POST",
            &format!("/v1/pipes/{case}"),
            Some(json!({
                "Source": stream_arn,
                "Target": sink_arn,
                "RoleArn": ROLE,
                "DesiredState": RUNNING,
                "SourceParameters": source_parameters,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePipe must succeed, got {status} {created}"
        );
        wait_until_running(&router, case, case).await;

        if matches!(row.put_at, PutAt::WhileItRuns) {
            put_record(&router, case, &stream_arn, &payload).await;
        }

        if row.delivered {
            let delivered = waited_for_delivery(&router, case, &sink_url).await;
            // A Kinesis record travels to the target as the record ENVELOPE, whose `data` is
            // the record's own bytes base64-encoded: the delivery is asserted on what the
            // producer put, decoded, rather than on the envelope's text.
            let carried: Vec<String> = delivered
                .iter()
                .filter_map(|body| serde_json::from_str::<Value>(body).ok())
                .filter_map(|envelope| {
                    envelope["data"]
                        .as_str()
                        .and_then(|data| aws_smithy_types::base64::decode(data).ok())
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                })
                .collect();
            assert!(
                carried.iter().any(|data| data == &payload),
                "case {case:?}: expected the record to reach the target carrying {payload:?}, \
                 got {carried:?} from {delivered:?}"
            );
        } else {
            stays_empty(&router, case, &sink_url).await;
        }
    }
}
