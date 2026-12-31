// SPDX-License-Identifier: CC0-1.0

//! What a read of a pipe REPORTS about its configuration, end to end over the wire.
//!
//! Two rules, both read back through `DescribePipe` (and `DeletePipe` for the last one),
//! every assertion going through `MultiServiceRouter::dispatch` — the one path a
//! socket-served request takes — reusing the harness `pipe_lifecycle` and `pipe_update`
//! own rather than copying it.
//!
//! 1. A read reports the pipe's CONFIGURATION, not a record of which members its create
//!    request happened to mention: the configuration containers the model defines —
//!    `SourceParameters`, `EnrichmentParameters`, `TargetParameters` — and `Tags` are
//!    always present, empty where the pipe carries nothing under them, and the source's
//!    parameters carry the `BatchSize` the pipe polls its source with: the configured one,
//!    or the one the pipe has in force where the configuration names none.
//! 2. `DeletePipe` answers with the RUN state the pipe is wound down to, `STOPPED`, while
//!    `CurrentState` moves to `DELETING`.
//!
//! The tables span what each rule generalises over: which containers the request carries
//! and which it leaves out, the source KIND (an Amazon SQS queue, a DynamoDB stream, a
//! Kinesis stream — the kinds `PipeSourceParameters` has a member for), whether the
//! source's parameters name a batch size and where in its `@range` that size sits, the
//! sibling members the container carries beside it, and the lifecycle calls the pipe has
//! been through (none, a stop, an update).

use serde_json::{json, Value};

use crate::pipe_lifecycle::{
    call, create, describe, minimal_body, resting, router, Reply, PAST_SETTLE, REGION,
};
use crate::pipe_update::update;

const ROLE: &str = "arn:aws:iam::000000000000:role/pipes-role";
const SOURCE_SQS: &str = "arn:aws:sqs:us-west-2:000000000000:orders";
const SOURCE_DDB: &str =
    "arn:aws:dynamodb:us-west-2:000000000000:table/orders/stream/2026-01-01T00:00:00.000";
const SOURCE_KINESIS: &str = "arn:aws:kinesis:us-west-2:000000000000:stream/events";
/// A Lambda function target: delivery is ONE call per batch, so no per-call entry limit
/// caps the batch size a row configures (`state::target_batch_size_cap`).
const TARGET_LAMBDA: &str = "arn:aws:lambda:us-west-2:000000000000:function:handler";

/// `BatchSize`'s published bounds, from `PipeSourceSqsQueueParameters` in
/// `smithy-model/com-amazonaws-pipes-pipes.json` (`@range(min: 1, max: 10000)` on the
/// `LimitMax10000` shape it targets).
const BATCH_SIZE_MIN: i64 = 1;
const BATCH_SIZE_MAX: i64 = 10_000;

/// The `BatchSize` a source polls with when its parameters name none, written out here
/// rather than imported from the crate, so a row fails if the service's number changes.
///
/// It is RECORDED — a read of a pipe whose configuration names no `BatchSize` reports ten
/// records per batch, whatever kind of source it polls, as long as the pipe's TARGET is
/// handed a whole batch per delivery (every pipe of these rows delivers to a Lambda
/// function, which is). A pipe whose target takes ONE event per delivery has one record per
/// batch in force instead, which is the table of
/// `a_pipe_reports_the_batch_size_its_target_leaves_in_force`. The
/// STREAM-threshold number beside them is not a default a read reports at all: it is the
/// largest batch a
/// source read per shard may be configured for without a batching window, the number this
/// service's own refusal of such a configuration calls the default
/// (`"… greater than the default 100 value."`).
const DEFAULT_BATCH_SIZE: i64 = 10;
const DEFAULT_STREAM_BATCH_SIZE: i64 = 100;

/// One row of the reported-configuration table.
struct Row {
    case: &'static str,
    /// The `Source` the pipe is created with.
    source: &'static str,
    /// The create members beyond `Source`/`Target`/`RoleArn`, as the request carries them.
    configured: Value,
    /// What `DescribePipe` must report for each of the four containers.
    source_parameters: Value,
    enrichment_parameters: Value,
    target_parameters: Value,
    tags: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The pipe the issue cited: nothing configured beyond the three required
            // members, so every container is reported empty — except the source's, which
            // carries the batch size an Amazon SQS source polls with.
            case: "sqs-source-nothing-configured",
            source: SOURCE_SQS,
            configured: json!({}),
            source_parameters: json!({"SqsQueueParameters": {"BatchSize": DEFAULT_BATCH_SIZE}}),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            case: "sqs-source-batch-size-at-its-minimum",
            source: SOURCE_SQS,
            configured: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MIN}},
            }),
            source_parameters: json!({"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MIN}}),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            case: "sqs-source-batch-size-at-its-maximum",
            source: SOURCE_SQS,
            configured: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MAX}},
            }),
            source_parameters: json!({"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MAX}}),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            // A sibling member of the source's own parameters, with no batch size beside
            // it: the sibling is kept and the batch size in force is reported.
            case: "sqs-source-batching-window-without-a-batch-size",
            source: SOURCE_SQS,
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 30},
                },
            }),
            source_parameters: json!({
                "SqsQueueParameters": {
                    "BatchSize": DEFAULT_BATCH_SIZE,
                    "MaximumBatchingWindowInSeconds": 30,
                },
            }),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            // `FilterCriteria` belongs to no source type, so a configuration carrying only
            // it still reports the source type's own parameters beside it.
            case: "sqs-source-filter-criteria-only",
            source: SOURCE_SQS,
            configured: json!({
                "SourceParameters": {
                    "FilterCriteria": {"Filters": [{"Pattern": "{\"body\":[{\"prefix\":\"a\"}]}"}]},
                },
            }),
            source_parameters: json!({
                "FilterCriteria": {"Filters": [{"Pattern": "{\"body\":[{\"prefix\":\"a\"}]}"}]},
                "SqsQueueParameters": {"BatchSize": DEFAULT_BATCH_SIZE},
            }),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            // Every container configured: each is reported as written, and the source's
            // keeps the batch size the request named.
            case: "sqs-source-everything-configured",
            source: SOURCE_SQS,
            configured: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": 4}},
                "EnrichmentParameters": {"InputTemplate": "$.body"},
                "TargetParameters": {"InputTemplate": "<$.body>"},
                "Tags": {"env": "test"},
            }),
            source_parameters: json!({"SqsQueueParameters": {"BatchSize": 4}}),
            enrichment_parameters: json!({"InputTemplate": "$.body"}),
            target_parameters: json!({"InputTemplate": "<$.body>"}),
            tags: json!({"env": "test"}),
        },
        Row {
            // A stream source: its own parameters are required for the pipe to be legal at
            // all, and the batch size a stream source polls with is the one default.
            case: "dynamodb-stream-source-without-a-batch-size",
            source: SOURCE_DDB,
            configured: json!({
                "SourceParameters": {"DynamoDBStreamParameters": {"StartingPosition": "LATEST"}},
            }),
            source_parameters: json!({
                "DynamoDBStreamParameters": {
                    "StartingPosition": "LATEST",
                    "BatchSize": DEFAULT_BATCH_SIZE,
                },
            }),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            case: "dynamodb-stream-source-with-its-own-batch-size",
            source: SOURCE_DDB,
            configured: json!({
                "SourceParameters": {
                    "DynamoDBStreamParameters": {
                        "StartingPosition": "TRIM_HORIZON",
                        "BatchSize": 5,
                    },
                },
            }),
            source_parameters: json!({
                "DynamoDBStreamParameters": {"StartingPosition": "TRIM_HORIZON", "BatchSize": 5},
            }),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
        Row {
            // A stream source of the other kind: the batch size in force is reported for
            // every source this service polls, not for some of them.
            case: "kinesis-stream-source-without-a-batch-size",
            source: SOURCE_KINESIS,
            configured: json!({
                "SourceParameters": {"KinesisStreamParameters": {"StartingPosition": "LATEST"}},
            }),
            source_parameters: json!({
                "KinesisStreamParameters": {
                    "StartingPosition": "LATEST",
                    "BatchSize": DEFAULT_BATCH_SIZE,
                },
            }),
            enrichment_parameters: json!({}),
            target_parameters: json!({}),
            tags: json!({}),
        },
    ]
}

/// The `CreatePipe` body of one row: the three required members, the members the row
/// configures, and `DesiredState: STOPPED`, because these rows are about what a pipe
/// reports and not about what a running one does.
fn create_body(row: &Row) -> Value {
    let mut body = minimal_body(row.source, TARGET_LAMBDA);
    body["RoleArn"] = json!(ROLE);
    body["DesiredState"] = json!("STOPPED");
    for (member, value) in row
        .configured
        .as_object()
        .expect("the row's configured members are an object")
    {
        body[member] = value.clone();
    }
    body
}

/// Assert the four containers of one reply against a row.
fn assert_containers(described: &Reply, case: &str, row: &Row, after: &str) {
    for (member, expected) in [
        ("SourceParameters", &row.source_parameters),
        ("EnrichmentParameters", &row.enrichment_parameters),
        ("TargetParameters", &row.target_parameters),
        ("Tags", &row.tags),
    ] {
        assert_eq!(
            described.member(member),
            expected,
            "case {case:?}{after}: DescribePipe must report {member} as {expected}, got {:?}",
            described.member(member)
        );
    }
}

/// RULE: `DescribePipe` reports the pipe's configuration — every container present, empty
/// where the pipe carries nothing under it, and the source's parameters carrying the
/// `BatchSize` the pipe polls its source with.
#[tokio::test]
async fn describe_pipe_reports_every_configuration_container() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = router();
        let name = format!("reported{index}");
        let created = create(&router, &name, create_body(&row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );

        let described = describe(&router, &name).await;
        assert_eq!(
            described.status, 200,
            "case {:?}: DescribePipe must find the pipe just created, got {described:?}",
            row.case
        );
        assert_containers(&described, row.case, &row, "");
    }
}

/// RULE: the same holds once the pipe has been through a lifecycle call and an update —
/// its configuration is not a side effect of the last call it answered.
#[tokio::test]
async fn a_lifecycle_call_and_an_update_leave_every_container_reported() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = router();
        let name = format!("lifecycle{index}");
        let created = create(&router, &name, create_body(&row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );
        tokio::time::sleep(PAST_SETTLE).await;

        // A stop, which moves the pipe's state and touches no configuration.
        let stopped = call(
            &router,
            "POST",
            &format!("/v1/pipes/{name}/stop"),
            None,
            REGION,
        )
        .await;
        assert_eq!(
            stopped.status, 200,
            "case {:?}: StopPipe must succeed, got {stopped:?}",
            row.case
        );
        tokio::time::sleep(PAST_SETTLE).await;
        assert_containers(&describe(&router, &name).await, row.case, &row, " after a stop");

        // An update that carries only the member it must (`RoleArn`) touches no parameters
        // object, so every one of them still reads back.
        let updated = update(&router, &name, json!({"RoleArn": ROLE})).await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: UpdatePipe must succeed, got {updated:?}",
            row.case
        );
        tokio::time::sleep(PAST_SETTLE).await;
        assert_containers(
            &describe(&router, &name).await,
            row.case,
            &row,
            " after an update",
        );
    }
}

/// One row of the carried-size table: the source a pipe is created over, the
/// `SourceParameters` its create carries, the `SourceParameters` a later update carries, and
/// the whole `SourceParameters` a read must report once the update has landed.
struct Carried {
    case: &'static str,
    source: &'static str,
    /// The create's `SourceParameters`, or `Value::Null` for a create that carries none.
    configured: Value,
    /// The `SourceParameters` the update carries beside the `RoleArn` it must.
    sent: Value,
    reported: Value,
}

/// RULE: the `BatchSize` a pipe's source is polled under is a size the service holds IN FORCE
/// for the pipe rather than a bound a write states or leaves unset — a pipe always polls in
/// batches of some size — so a write that names none leaves the size in force standing: a read
/// after an update reports the size the LAST write to name one named, and the service's own
/// number only for a pipe no write ever named a size for. Every OTHER optional member of a
/// parameters object an update NAMES is overridden as one, so a member that update leaves out
/// reads back absent.
///
/// The rows differ along what the rule generalises over: the KIND of source (a queue, both
/// kinds of stream), whether the pipe was created with a size and where in `LimitMax10000`'s
/// `@range` it sits, whether the update names a size, which sibling member the update names
/// beside it (a batching window, a parallelization factor, a retry limit, none at all), and
/// whether the update names the source's own object at all.
#[tokio::test]
async fn an_update_that_names_no_batch_size_leaves_the_one_in_force_standing() {
    let rows = [
        Carried {
            // The cited class: the update restates the batching window only, so the window
            // it names moves and the size the pipe already polls under stands.
            case: "queue-update-omits-the-batch-size",
            source: SOURCE_SQS,
            configured: json!({
                "SqsQueueParameters": {"BatchSize": 4, "MaximumBatchingWindowInSeconds": 20},
            }),
            sent: json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 5}}),
            reported: json!({
                "SqsQueueParameters": {"BatchSize": 4, "MaximumBatchingWindowInSeconds": 5},
            }),
        },
        Carried {
            // The object the update names is otherwise EMPTY: the window it leaves out is
            // back at its system default (absent), and the size in force still stands.
            case: "queue-update-names-an-empty-object",
            source: SOURCE_SQS,
            configured: json!({
                "SqsQueueParameters": {"BatchSize": 4, "MaximumBatchingWindowInSeconds": 20},
            }),
            sent: json!({"SqsQueueParameters": {}}),
            reported: json!({"SqsQueueParameters": {"BatchSize": 4}}),
        },
        Carried {
            // A size the update DOES name replaces the one in force, whichever it was.
            case: "queue-update-names-a-batch-size",
            source: SOURCE_SQS,
            configured: json!({"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MIN}}),
            sent: json!({"SqsQueueParameters": {"BatchSize": 7}}),
            reported: json!({"SqsQueueParameters": {"BatchSize": 7}}),
        },
        Carried {
            // An empty array of filters removes the filter, so no `FilterCriteria` is left
            // to report; the queue parameters this request does not name are untouched.
            case: "queue-update-carries-only-filter-criteria",
            source: SOURCE_SQS,
            configured: json!({
                "SqsQueueParameters": {"BatchSize": BATCH_SIZE_MAX},
                "FilterCriteria": {"Filters": [{"Pattern": "{\"body\":[\"keep\"]}"}]},
            }),
            sent: json!({"FilterCriteria": {"Filters": []}}),
            reported: json!({"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MAX}}),
        },
        Carried {
            // No write of this pipe ever named a size, so the one in force is the service's
            // own number and the update leaves that standing too.
            case: "queue-created-without-a-size-and-updated-without-one",
            source: SOURCE_SQS,
            configured: Value::Null,
            sent: json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 2}}),
            reported: json!({
                "SqsQueueParameters": {
                    "BatchSize": DEFAULT_BATCH_SIZE,
                    "MaximumBatchingWindowInSeconds": 2,
                },
            }),
        },
        Carried {
            // A source read per shard: the update names the factor only, and the size the
            // stream is polled under — one record per batch, the published minimum — stands.
            case: "kinesis-stream-update-names-only-the-parallelization-factor",
            source: SOURCE_KINESIS,
            configured: json!({
                "KinesisStreamParameters": {
                    "StartingPosition": "TRIM_HORIZON",
                    "BatchSize": BATCH_SIZE_MIN,
                },
            }),
            sent: json!({"KinesisStreamParameters": {"ParallelizationFactor": 1}}),
            reported: json!({
                "KinesisStreamParameters": {
                    "StartingPosition": "TRIM_HORIZON",
                    "BatchSize": BATCH_SIZE_MIN,
                    "ParallelizationFactor": 1,
                },
            }),
        },
        Carried {
            // The other kind of stream, with a different sibling named: one rule for every
            // source type, not one per member that happens to be recorded.
            case: "dynamodb-stream-update-names-only-the-retry-limit",
            source: SOURCE_DDB,
            configured: json!({
                "DynamoDBStreamParameters": {"StartingPosition": "LATEST", "BatchSize": 5},
            }),
            sent: json!({"DynamoDBStreamParameters": {"MaximumRetryAttempts": 3}}),
            reported: json!({
                "DynamoDBStreamParameters": {
                    "StartingPosition": "LATEST",
                    "BatchSize": 5,
                    "MaximumRetryAttempts": 3,
                },
            }),
        },
        Carried {
            // A stream created without a size: the number in force is the service's own, and
            // an update that names a size installs the named one in its place.
            case: "dynamodb-stream-created-without-a-size-and-updated-with-one",
            source: SOURCE_DDB,
            configured: json!({"DynamoDBStreamParameters": {"StartingPosition": "LATEST"}}),
            sent: json!({"DynamoDBStreamParameters": {"BatchSize": DEFAULT_BATCH_SIZE - 1}}),
            reported: json!({
                "DynamoDBStreamParameters": {
                    "StartingPosition": "LATEST",
                    "BatchSize": DEFAULT_BATCH_SIZE - 1,
                },
            }),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("updated{index}");
        let mut body = minimal_body(row.source, TARGET_LAMBDA);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!("STOPPED");
        if !row.configured.is_null() {
            body["SourceParameters"] = row.configured.clone();
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );
        resting(&router, &name).await;

        let updated = update(
            &router,
            &name,
            json!({"RoleArn": ROLE, "SourceParameters": row.sent}),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: UpdatePipe must succeed, got {updated:?}",
            row.case
        );
        let described = resting(&router, &name).await;
        assert_eq!(
            described.member("SourceParameters"),
            &row.reported,
            "case {:?}: DescribePipe must report SourceParameters as {}, got {:?}",
            row.case,
            row.reported,
            described.member("SourceParameters")
        );
    }
}

/// One row of the batch-size-in-force table: the source a pipe is created over, the
/// `SourceParameters` member its kind of source is configured by, the parameters the create
/// carries under it and what a read must report for it.
struct InForce {
    case: &'static str,
    source: &'static str,
    member: &'static str,
    /// The create's `SourceParameters`, or `Value::Null` for a create that carries none.
    configured: Value,
    /// What `DescribePipe` must report under `member`.
    reported: Value,
}

/// RULE: the `BatchSize` a read reports is the one the create SUPPLIED, exactly as supplied,
/// and the default of that SOURCE'S OWN KIND only where the create supplied none — a queue
/// source and a source read per shard having defaults of their own; every other batching
/// member the create supplied reads back beside it.
///
/// The rows differ along what the rule generalises over: the kind of source (a queue, both
/// kinds of stream), whether the create named a batch size at all (none, one at each
/// published bound of `LimitMax10000`, one between, one past the stream default), whether it
/// named the batching window beside it, and whether it carried a `SourceParameters` object
/// at all.
#[tokio::test]
async fn the_reported_batch_size_is_the_supplied_one_or_that_kind_of_sources_default() {
    let rows = [
        InForce {
            // No source parameters at all: the queue's own default is what the pipe polls
            // with, and the read reports the configuration rather than the request.
            case: "queue-without-any-source-parameters",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: Value::Null,
            reported: json!({"BatchSize": DEFAULT_BATCH_SIZE}),
        },
        InForce {
            // The cited class: a supplied size is never replaced by the default, however
            // close to it the supplied one sits.
            case: "queue-at-the-published-minimum",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MIN}},
            }),
            reported: json!({"BatchSize": BATCH_SIZE_MIN}),
        },
        InForce {
            case: "queue-at-the-published-maximum-with-a-window",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {
                        "BatchSize": BATCH_SIZE_MAX,
                        "MaximumBatchingWindowInSeconds": 30,
                    },
                },
            }),
            reported: json!({
                "BatchSize": BATCH_SIZE_MAX,
                "MaximumBatchingWindowInSeconds": 30,
            }),
        },
        InForce {
            case: "queue-window-without-a-batch-size",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 7},
                },
            }),
            reported: json!({
                "BatchSize": DEFAULT_BATCH_SIZE,
                "MaximumBatchingWindowInSeconds": 7,
            }),
        },
        InForce {
            // A source read per shard: its parameters are required, and the default in
            // force under them is the one every source has.
            case: "dynamodb-stream-without-a-batch-size",
            source: SOURCE_DDB,
            member: "DynamoDBStreamParameters",
            configured: json!({
                "SourceParameters": {"DynamoDBStreamParameters": {"StartingPosition": "LATEST"}},
            }),
            reported: json!({
                "StartingPosition": "LATEST",
                "BatchSize": DEFAULT_BATCH_SIZE,
            }),
        },
        InForce {
            case: "dynamodb-stream-under-the-stream-default",
            source: SOURCE_DDB,
            member: "DynamoDBStreamParameters",
            configured: json!({
                "SourceParameters": {
                    "DynamoDBStreamParameters": {"StartingPosition": "LATEST", "BatchSize": 2},
                },
            }),
            reported: json!({"StartingPosition": "LATEST", "BatchSize": 2}),
        },
        InForce {
            // Past the stream default, so the configuration names the window the service
            // may fill the batch within — and both members read back as supplied.
            case: "dynamodb-stream-past-the-stream-default-with-a-window",
            source: SOURCE_DDB,
            member: "DynamoDBStreamParameters",
            configured: json!({
                "SourceParameters": {
                    "DynamoDBStreamParameters": {
                        "StartingPosition": "TRIM_HORIZON",
                        "BatchSize": DEFAULT_STREAM_BATCH_SIZE + 50,
                        "MaximumBatchingWindowInSeconds": 1,
                    },
                },
            }),
            reported: json!({
                "StartingPosition": "TRIM_HORIZON",
                "BatchSize": DEFAULT_STREAM_BATCH_SIZE + 50,
                "MaximumBatchingWindowInSeconds": 1,
            }),
        },
        InForce {
            // The other kind of stream: the same default, because one number answers for
            // every source read per shard.
            case: "kinesis-stream-without-a-batch-size",
            source: SOURCE_KINESIS,
            member: "KinesisStreamParameters",
            configured: json!({
                "SourceParameters": {"KinesisStreamParameters": {"StartingPosition": "LATEST"}},
            }),
            reported: json!({
                "StartingPosition": "LATEST",
                "BatchSize": DEFAULT_BATCH_SIZE,
            }),
        },
        InForce {
            case: "kinesis-stream-at-the-published-maximum-with-a-window",
            source: SOURCE_KINESIS,
            member: "KinesisStreamParameters",
            configured: json!({
                "SourceParameters": {
                    "KinesisStreamParameters": {
                        "StartingPosition": "LATEST",
                        "BatchSize": BATCH_SIZE_MAX,
                        "MaximumBatchingWindowInSeconds": 300,
                    },
                },
            }),
            reported: json!({
                "StartingPosition": "LATEST",
                "BatchSize": BATCH_SIZE_MAX,
                "MaximumBatchingWindowInSeconds": 300,
            }),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("inforce{index}");
        let mut body = minimal_body(row.source, TARGET_LAMBDA);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!("STOPPED");
        if let Some(configured) = row.configured.as_object() {
            for (member, value) in configured {
                body[member.clone()] = value.clone();
            }
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );

        let described = describe(&router, &name).await;
        assert_eq!(
            &described.member("SourceParameters")[row.member],
            &row.reported,
            "case {:?}: DescribePipe must report {} as {}, got {:?}",
            row.case,
            row.member,
            row.reported,
            described.member("SourceParameters")
        );
    }
}

/// One row of the named-size table: the source the pipe is created over, the
/// `SourceParameters` its create carries (`Value::Null` for a create that carries the member
/// not at all), the member its kind of source is configured by, and the `BatchSize` a read
/// must report under that member.
struct Named {
    case: &'static str,
    source: &'static str,
    member: &'static str,
    configured: Value,
    reported: i64,
}

/// RULE: the `BatchSize` a read reports is the one the pipe's configuration NAMES, reported
/// exactly as written, and the value the service has in force for that PIPE only where
/// no write named one at all — no other number is ever substituted for a member the model
/// gives no `@default`.
///
/// The rows differ along what the rule generalises over: the FORM a configuration that names
/// no size takes (no `SourceParameters` at all, the source's own object empty, that object
/// carrying only its sibling member, a `SourceParameters` carrying only `FilterCriteria`), the
/// SIZE a configuration does name (both published bounds of `LimitMax10000`, the number in
/// force, one past it and one well above it), and
/// the KIND of source (a queue, both kinds of stream).
#[tokio::test]
async fn a_named_batch_size_is_never_replaced_by_the_one_in_force() {
    let rows = [
        Named {
            case: "queue-create-carries-no-source-parameters",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: Value::Null,
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "queue-object-carrying-no-member-at-all",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({"SourceParameters": {"SqsQueueParameters": {}}}),
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "queue-object-carrying-only-its-sibling",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 300},
                },
            }),
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "queue-source-parameters-carrying-only-filter-criteria",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "FilterCriteria": {"Filters": [{"Pattern": "{\"body\":[\"keep\"]}"}]},
                },
            }),
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "queue-named-at-the-published-minimum",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MIN}},
            }),
            reported: BATCH_SIZE_MIN,
        },
        Named {
            case: "queue-named-one-past-the-value-in-force",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {"BatchSize": DEFAULT_BATCH_SIZE + 1},
                },
            }),
            reported: DEFAULT_BATCH_SIZE + 1,
        },
        Named {
            // Well ABOVE the number in force for a pipe handed a batch — the number a source
            // read per shard may be configured for without a batching window: a configuration
            // that asks for a bigger batch than the one in force is reported as it asked,
            // never lowered to that number.
            case: "queue-named-well-above-the-value-in-force",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {"BatchSize": DEFAULT_STREAM_BATCH_SIZE},
                },
            }),
            reported: DEFAULT_STREAM_BATCH_SIZE,
        },
        Named {
            case: "queue-named-the-value-in-force-itself",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {
                    "SqsQueueParameters": {"BatchSize": DEFAULT_BATCH_SIZE},
                },
            }),
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "queue-named-at-the-published-maximum",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": BATCH_SIZE_MAX}},
            }),
            reported: BATCH_SIZE_MAX,
        },
        Named {
            case: "dynamodb-stream-naming-no-size",
            source: SOURCE_DDB,
            member: "DynamoDBStreamParameters",
            configured: json!({
                "SourceParameters": {"DynamoDBStreamParameters": {"StartingPosition": "LATEST"}},
            }),
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "dynamodb-stream-named-under-the-value-in-force",
            source: SOURCE_DDB,
            member: "DynamoDBStreamParameters",
            configured: json!({
                "SourceParameters": {
                    "DynamoDBStreamParameters": {
                        "StartingPosition": "LATEST",
                        "BatchSize": DEFAULT_BATCH_SIZE - 1,
                    },
                },
            }),
            reported: DEFAULT_BATCH_SIZE - 1,
        },
        Named {
            case: "kinesis-stream-naming-no-size",
            source: SOURCE_KINESIS,
            member: "KinesisStreamParameters",
            configured: json!({
                "SourceParameters": {
                    "KinesisStreamParameters": {"StartingPosition": "TRIM_HORIZON"},
                },
            }),
            reported: DEFAULT_BATCH_SIZE,
        },
        Named {
            case: "kinesis-stream-named-past-the-per-shard-threshold",
            source: SOURCE_KINESIS,
            member: "KinesisStreamParameters",
            configured: json!({
                "SourceParameters": {
                    "KinesisStreamParameters": {
                        "StartingPosition": "TRIM_HORIZON",
                        // Past the size a source read per shard may be configured for
                        // without one, so the configuration names the window too.
                        "BatchSize": DEFAULT_STREAM_BATCH_SIZE + 1,
                        "MaximumBatchingWindowInSeconds": 1,
                    },
                },
            }),
            reported: DEFAULT_STREAM_BATCH_SIZE + 1,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("named{index}");
        let mut body = minimal_body(row.source, TARGET_LAMBDA);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!("STOPPED");
        if let Some(configured) = row.configured.as_object() {
            for (member, value) in configured {
                body[member.clone()] = value.clone();
            }
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );

        let described = describe(&router, &name).await;
        let reported = &described.member("SourceParameters")[row.member]["BatchSize"];
        assert_eq!(
            reported,
            &json!(row.reported),
            "case {:?}: DescribePipe must report {}.BatchSize as {}, got {:?}",
            row.case,
            row.member,
            row.reported,
            described.member("SourceParameters")
        );
    }
}

/// One row of the one-number table: the source a pipe is created over, the
/// `SourceParameters` member its kind of source is configured by, the parameters the create
/// carries under it and the parameters a later update rewrites that object with — neither of
/// them naming a `BatchSize`.
struct OneNumber {
    case: &'static str,
    source: &'static str,
    member: &'static str,
    /// The create's `SourceParameters`, or `Value::Null` for a create that carries none.
    configured: Value,
    /// The `SourceParameters` the update rewrites the object with, naming no size either.
    rewritten: Value,
    /// The number this kind of source has in force.
    expected: i64,
}

/// RULE: the `BatchSize` in force — the one a read reports where no write of the pipe named a
/// size — is the same number for every kind of source the pipe may poll, is inside the
/// member's published `@range`, and stays in force after a write that rewrites the parameters
/// object without naming a size. It is ONE number per pipe, not one per operation or per read
/// path.
///
/// The rows differ along what the rule generalises over: the KIND of source (a queue and both
/// kinds of stream), the FORM a write that names no size takes (no `SourceParameters` at all,
/// the source's own object empty, that object carrying only a sibling member, only the
/// member the source type requires), and whether the pipe has been through an update.
#[tokio::test]
async fn the_batch_size_in_force_is_one_number_for_every_polled_source_type() {
    let rows = [
        OneNumber {
            case: "queue-create-carries-no-source-parameters",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: Value::Null,
            rewritten: json!({"SqsQueueParameters": {}}),
            expected: DEFAULT_BATCH_SIZE,
        },
        OneNumber {
            case: "queue-object-carrying-only-its-sibling",
            source: SOURCE_SQS,
            member: "SqsQueueParameters",
            configured: json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 2}}),
            rewritten: json!({"SqsQueueParameters": {"MaximumBatchingWindowInSeconds": 4}}),
            expected: DEFAULT_BATCH_SIZE,
        },
        OneNumber {
            case: "dynamodb-stream-naming-no-size",
            source: SOURCE_DDB,
            member: "DynamoDBStreamParameters",
            configured: json!({"DynamoDBStreamParameters": {"StartingPosition": "LATEST"}}),
            // The update shape of a stream carries no `StartingPosition` — the stored one is
            // carried over — so the object it rewrites names a sibling member only.
            rewritten: json!({"DynamoDBStreamParameters": {"ParallelizationFactor": 2}}),
            expected: DEFAULT_BATCH_SIZE,
        },
        OneNumber {
            case: "kinesis-stream-naming-no-size",
            source: SOURCE_KINESIS,
            member: "KinesisStreamParameters",
            configured: json!({
                "KinesisStreamParameters": {"StartingPosition": "TRIM_HORIZON"},
            }),
            rewritten: json!({"KinesisStreamParameters": {"MaximumRetryAttempts": 3}}),
            expected: DEFAULT_BATCH_SIZE,
        },
    ];

    // Every number a read reported for a configuration that named none: the rule holds only
    // if this comes to exactly ONE number, whichever kind of source was read.
    let mut in_force: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
    for (index, row) in rows.into_iter().enumerate() {
        let router = router();
        let name = format!("one-number{index}");
        let mut body = minimal_body(row.source, TARGET_LAMBDA);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!("STOPPED");
        if !row.configured.is_null() {
            body["SourceParameters"] = row.configured.clone();
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );

        let described = resting(&router, &name).await;
        let reported = described.member("SourceParameters")[row.member]["BatchSize"].as_i64();
        assert_eq!(
            reported,
            Some(row.expected),
            "case {:?}: a read of a pipe whose configuration names no BatchSize must report \
             the number in force ({}) under {}, got {:?}",
            row.case,
            row.expected,
            row.member,
            described.member("SourceParameters")
        );
        let number = reported.unwrap_or_default();
        assert!(
            (BATCH_SIZE_MIN..=BATCH_SIZE_MAX).contains(&number),
            "case {:?}: the BatchSize in force must sit inside the member's published range \
             ({BATCH_SIZE_MIN}..={BATCH_SIZE_MAX}), got {number}",
            row.case
        );
        if row.source != SOURCE_SQS {
            in_force.insert(number);
        }

        let updated = update(
            &router,
            &name,
            json!({"RoleArn": ROLE, "SourceParameters": row.rewritten}),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: UpdatePipe must succeed, got {updated:?}",
            row.case
        );
        let described = resting(&router, &name).await;
        let after = described.member("SourceParameters")[row.member]["BatchSize"].as_i64();
        assert_eq!(
            after,
            Some(row.expected),
            "case {:?}: an update that rewrites the object without naming a size leaves the \
             number in force ({}) reported, got {:?}",
            row.case,
            row.expected,
            described.member("SourceParameters")
        );
        if row.source != SOURCE_SQS {
            in_force.insert(after.unwrap_or_default());
        }
    }

    assert_eq!(
        in_force.len(),
        1,
        "the BatchSize in force must be ONE number for every source read shard by shard, the \
         reads reported {in_force:?}"
    );
}

/// One row of the target table: a `Target` of one kind of pipe target, the `TargetParameters`
/// a target of that kind cannot be created without, and the `BatchSize` a read reports for a
/// pipe whose source parameters name none.
struct ByTarget {
    case: &'static str,
    target: &'static str,
    /// The `TargetParameters` the create carries, `Value::Null` for a target that needs none.
    parameters: Value,
    /// The number of records that kind of target is handed per delivery, which is the batch
    /// the pipe has in force where its configuration names no size.
    in_force: i64,
}

/// A record of one record per delivery: what a target built from a SINGLE event leaves in
/// force.
const ONE_RECORD: i64 = 1;

/// The `BatchSize` the rows below NAME: a size between the two numbers a target can leave in
/// force, and inside the per-call entry limit of every target that has one (ten entries for a
/// queue, a topic and an event bus), so no row is refused for the size itself.
const NAMED_SIZE: i64 = 5;

/// Every kind of pipe target, named by an ARN of the vendor it is addressed by, with the
/// parameters its kind cannot be created without. Source: the members of
/// `PipeTargetParameters` in `smithy-model/com-amazonaws-pipes-pipes.json`, each with the kind
/// of resource it configures and the `@required` members of its own shape.
///
/// Each target whose delivery is one call of that service's API built from ONE event — an
/// Amazon ECS task, an AWS Batch job, a SageMaker pipeline execution, a Timestream write, a
/// Redshift Data statement — takes a single record per delivery; every other target is handed
/// the batch itself, so the pipe's own default stands.
fn by_target() -> Vec<ByTarget> {
    vec![
        ByTarget {
            case: "lambda-function",
            target: TARGET_LAMBDA,
            parameters: Value::Null,
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "step-functions-state-machine",
            target: "arn:aws:states:us-west-2:000000000000:stateMachine:orders",
            parameters: Value::Null,
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "sqs-queue",
            target: "arn:aws:sqs:us-west-2:000000000000:results",
            parameters: Value::Null,
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "event-bus",
            target: "arn:aws:events:us-west-2:000000000000:event-bus/orders",
            parameters: Value::Null,
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "sns-topic",
            target: "arn:aws:sns:us-west-2:000000000000:results",
            parameters: Value::Null,
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "log-group",
            target: "arn:aws:logs:us-west-2:000000000000:log-group:orders",
            parameters: Value::Null,
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "kinesis-stream",
            target: "arn:aws:kinesis:us-west-2:000000000000:stream/results",
            parameters: json!({"KinesisStreamParameters": {"PartitionKey": "orders"}}),
            in_force: DEFAULT_BATCH_SIZE,
        },
        ByTarget {
            case: "ecs-task",
            target: "arn:aws:ecs:us-west-2:000000000000:cluster/orders",
            parameters: json!({"EcsTaskParameters": {
                "TaskDefinitionArn": "arn:aws:ecs:us-west-2:000000000000:task-definition/orders:1",
                "TaskCount": 1,
            }}),
            in_force: ONE_RECORD,
        },
        ByTarget {
            case: "batch-job",
            target: "arn:aws:batch:us-west-2:000000000000:job-queue/orders",
            parameters: json!({"BatchJobParameters": {
                "JobDefinition": "orders:1",
                "JobName": "orders",
            }}),
            in_force: ONE_RECORD,
        },
        ByTarget {
            case: "sagemaker-pipeline",
            target: "arn:aws:sagemaker:us-west-2:000000000000:pipeline/orders",
            parameters: Value::Null,
            in_force: ONE_RECORD,
        },
        ByTarget {
            case: "timestream-table",
            target: "arn:aws:timestream:us-west-2:000000000000:database/orders/table/events",
            parameters: json!({"TimestreamParameters": {
                "TimeValue": "$.time",
                "VersionValue": "1",
                "DimensionMappings": [{
                    "DimensionName": "order",
                    "DimensionValue": "$.order",
                    "DimensionValueType": "VARCHAR",
                }],
            }}),
            in_force: ONE_RECORD,
        },
        ByTarget {
            case: "redshift-cluster",
            target: "arn:aws:redshift:us-west-2:000000000000:cluster:orders",
            parameters: json!({"RedshiftDataParameters": {
                "Database": "orders",
                "Sqls": ["select 1"],
            }}),
            in_force: ONE_RECORD,
        },
        ByTarget {
            case: "redshift-serverless-workgroup",
            target: "arn:aws:redshift-serverless:us-west-2:000000000000:workgroup/orders",
            parameters: json!({"RedshiftDataParameters": {
                "Database": "orders",
                "Sqls": ["select 1"],
            }}),
            in_force: ONE_RECORD,
        },
    ]
}

/// RULE: the `BatchSize` a read reports where the configuration names none is the batch the
/// pipe has IN FORCE — the service's own default bounded by the records the pipe's TARGET
/// takes in one delivery — so a pipe to a target built from a single event reports one record
/// per batch and a pipe to a target handed the batch reports the default; a `BatchSize` the
/// configuration DOES name is reported verbatim whichever kind of target the pipe delivers to.
///
/// The rows span every kind of target `PipeTargetParameters` configures (`by_target`),
/// including kinds no recording of this service covers, each read back both with no size
/// configured and with one named — the one past the default, which no target lowers.
#[tokio::test]
async fn a_pipe_reports_the_batch_size_its_target_leaves_in_force() {
    for (index, row) in by_target().into_iter().enumerate() {
        let router = router();

        // No `BatchSize` anywhere in the request: the read reports the number in force.
        let name = format!("inforce{index}");
        let mut body = minimal_body(SOURCE_SQS, row.target);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!("STOPPED");
        if !row.parameters.is_null() {
            body["TargetParameters"] = row.parameters.clone();
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );
        let described = describe(&router, &name).await;
        let reported =
            described.member("SourceParameters")["SqsQueueParameters"]["BatchSize"].as_i64();
        assert_eq!(
            reported,
            Some(row.in_force),
            "case {:?}: a read of a pipe whose configuration names no BatchSize must report \
             the number its target leaves in force ({}), got {:?}",
            row.case,
            row.in_force,
            described.member("SourceParameters")
        );

        // The same pipe with a size NAMED: the target decides nothing about it.
        let named = NAMED_SIZE;
        let name = format!("named{index}");
        let mut body = minimal_body(SOURCE_SQS, row.target);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!("STOPPED");
        body["SourceParameters"] = json!({"SqsQueueParameters": {"BatchSize": named}});
        if !row.parameters.is_null() {
            body["TargetParameters"] = row.parameters.clone();
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: CreatePipe naming a BatchSize must succeed, got {created:?}",
            row.case
        );
        let described = describe(&router, &name).await;
        let reported =
            described.member("SourceParameters")["SqsQueueParameters"]["BatchSize"].as_i64();
        assert_eq!(
            reported,
            Some(named),
            "case {:?}: a read reports the BatchSize the configuration names ({named}), got \
             {:?}",
            row.case,
            described.member("SourceParameters")
        );
    }
}

/// RULE: `DeletePipe` answers with the run state the pipe is wound down to — `STOPPED` —
/// while `CurrentState` moves to `DELETING`, whatever run state the pipe was in.
#[tokio::test]
async fn delete_pipe_reports_the_run_state_the_pipe_is_wound_down_to() {
    // The run states a pipe can be in when it is deleted, from `RequestedPipeState` in
    // `smithy-model/com-amazonaws-pipes-pipes.json`, plus the pipe still mid-move.
    for (case, desired, settle) in [
        ("running-pipe", "STOPPED", true),
        ("stopped-pipe", "STOPPED", true),
        ("pipe-still-creating", "RUNNING", false),
    ] {
        let router = router();
        let name = "doomed";
        let mut body = minimal_body(SOURCE_SQS, TARGET_LAMBDA);
        body["RoleArn"] = json!(ROLE);
        body["DesiredState"] = json!(desired);
        let created = create(&router, name, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePipe must succeed, got {created:?}"
        );
        if settle {
            tokio::time::sleep(PAST_SETTLE).await;
        }

        let deleted = call(&router, "DELETE", &format!("/v1/pipes/{name}"), None, REGION).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeletePipe must succeed, got {deleted:?}"
        );
        assert_eq!(
            deleted.string("DesiredState"),
            "STOPPED",
            "case {case:?}: DeletePipe must report DesiredState STOPPED, got {deleted:?}"
        );
        assert_eq!(
            deleted.string("CurrentState"),
            "DELETING",
            "case {case:?}: DeletePipe must report CurrentState DELETING, got {deleted:?}"
        );
    }
}
