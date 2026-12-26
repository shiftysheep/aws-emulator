// SPDX-License-Identifier: CC0-1.0

//! How a `CreateStream` request SIZES the stream it provisions, end to end over the wire.
//!
//! RULE: a create sizes its stream ONCE. `ShardCount` is "the number of shards that the stream
//! will use. The throughput of the stream is a function of the number of shards" and
//! `WarmThroughputMiBps` is "the target warm throughput in MB/s that the stream should be scaled
//! to handle" (`CreateStreamInput`), so a request naming BOTH states the capacity of one stream
//! twice and is refused with the modelled `InvalidArgumentException` — and, because the refusal
//! comes before the store is reached, NO stream is left behind by it. A request naming one of
//! them, or neither, is served and the stream it creates carries what it asked for.
//!
//! The recorded case this was derived from names a shard count of 1 beside a warm throughput of
//! 100 and is one row below. The rows differ along what the rule generalises over: the values
//! each member carries (its published bounds included), the capacity mode the request names
//! beside them, and whether the members are named at all.
//!
//! Every case drives the real awsJson1_1 request path, so the statuses, codes and messages
//! asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The modelled error a request sizing one stream twice is refused with.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The sentence that refusal carries: fixed text naming the two members as the wire spells them,
/// with nothing taken from the request. Written out here rather than borrowed from the crate, so
/// the wording itself is what these cases pin.
const SAYS: &str = "Either 'warmThroughputMiBps' or 'shardCount' can be set but not both";

/// The capacity modes a create may name, as `StreamMode` spells them
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#StreamMode")`).
const PROVISIONED: &str = "PROVISIONED";

/// The other one.
const ON_DEMAND: &str = "ON_DEMAND";

/// A `CreateStream` body naming `name`, and whichever of the two sizing members a case states.
fn create(name: &str, shard_count: Option<i64>, warm: Option<i64>, mode: Option<&str>) -> Value {
    let mut body = json!({ "StreamName": name });
    if let Some(shard_count) = shard_count {
        body["ShardCount"] = json!(shard_count);
    }
    if let Some(warm) = warm {
        body["WarmThroughputMiBps"] = json!(warm);
    }
    if let Some(mode) = mode {
        body["StreamModeDetails"] = json!({ "StreamMode": mode });
    }
    body
}

/// Whether this Region's endpoint holds a stream under `name`.
async fn stream_exists(emulator: &Emulator, name: &str) -> bool {
    let (status, _) = emulator
        .call("DescribeStreamSummary", &json!({ "StreamName": name }))
        .await;
    status == 200
}

/// A create naming BOTH sizing members is refused, and leaves no stream behind — over the values
/// each member may carry and whichever capacity mode the request names beside them.
#[tokio::test]
async fn a_create_naming_both_sizing_members_is_refused_and_creates_nothing() {
    let emulator = Emulator::new();

    // (case, the shard count, the warm throughput, the capacity mode named). The first row is the
    // recorded one; `WarmThroughputMiBps` is modelled `range 0..` and `ShardCount` `range 1..`,
    // so the rows sit at those floors as well as above them.
    let rows: [(&str, i64, i64, Option<&str>); 6] = [
        ("one shard beside a hundred MiB/s", 1, 100, None),
        ("the floor of each member", 1, 0, None),
        ("many shards beside a large target", 64, 10_240, None),
        ("both beside the provisioned mode", 2, 8, Some(PROVISIONED)),
        ("both beside the on-demand mode", 2, 8, Some(ON_DEMAND)),
        ("both beside a shard count of one", 1, 1, Some(PROVISIONED)),
    ];

    for (index, (case, shard_count, warm, mode)) in rows.into_iter().enumerate() {
        let name = format!("capacity-sizing-{index}");
        let (status, response) = emulator
            .call(
                "CreateStream",
                &create(&name, Some(shard_count), Some(warm), mode),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, INVALID_ARGUMENT),
            "case {case}: expected the modelled refusal, got {status} with body {response}"
        );
        assert_eq!(
            error_message(&response),
            SAYS,
            "case {case}: expected the sentence this service states for that rule, got {response}"
        );
        assert!(
            !stream_exists(&emulator, &name).await,
            "case {case}: a refused create must leave no stream behind"
        );
    }
}

/// One row of the served table: what a failing assertion calls it, the two sizing members (at
/// most one of them named), the capacity mode named beside them, and the open shard count the
/// stream then reports.
struct Served {
    case: &'static str,
    shard_count: Option<i64>,
    warm: Option<i64>,
    mode: Option<&'static str>,
    open_shards: i64,
}

/// The contrast: a create naming ONE of the two is served, and the stream it creates carries what
/// the request asked for — so the refusal is about the two being named together, not about either
/// member.
#[tokio::test]
async fn a_create_naming_one_sizing_member_is_served() {
    let emulator = Emulator::new();

    // An on-demand stream is the only one that carries a warm throughput at all ("This is only
    // present for On-Demand Kinesis Data Streams", `WarmThroughputObject`).
    let rows: [Served; 4] = [
        Served {
            case: "a shard count alone",
            shard_count: Some(3),
            warm: None,
            mode: None,
            open_shards: 3,
        },
        Served {
            case: "a shard count beside the provisioned mode",
            shard_count: Some(1),
            warm: None,
            mode: Some(PROVISIONED),
            open_shards: 1,
        },
        Served {
            case: "a warm throughput alone, beside the on-demand mode",
            shard_count: None,
            warm: Some(100),
            mode: Some(ON_DEMAND),
            open_shards: 4,
        },
        Served {
            case: "neither member at all",
            shard_count: None,
            warm: None,
            mode: None,
            open_shards: 4,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Served {
            case,
            shard_count,
            warm,
            mode,
            open_shards,
        } = row;
        let name = format!("capacity-sizing-served-{index}");
        let (status, response) = emulator
            .call("CreateStream", &create(&name, shard_count, warm, mode))
            .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the create to be served, got {status} with body {response}"
        );
        crate::stream_tags::poll_until_active(&emulator, case, &name).await;
        let described = emulator
            .ok(case, "DescribeStreamSummary", &json!({ "StreamName": name }))
            .await;
        let summary = &described["StreamDescriptionSummary"];
        assert_eq!(
            summary.get("OpenShardCount").and_then(Value::as_i64),
            Some(open_shards),
            "case {case}: expected the shard map the create asked for, got {described}"
        );
        let reported_warm = summary
            .get("WarmThroughput")
            .and_then(|warm| warm.get("TargetMiBps"))
            .and_then(Value::as_i64);
        if let (Some(target), Some(ON_DEMAND)) = (warm, mode) {
            assert_eq!(
                reported_warm,
                Some(target),
                "case {case}: expected the warm throughput the create named, got {described}"
            );
        }
        assert_eq!(
            summary.get("StreamARN").and_then(Value::as_str),
            Some(crate::stream_tags::stream_arn(REGION, &name).as_str()),
            "case {case}: expected the stream of this Region, got {described}"
        );
    }
}
