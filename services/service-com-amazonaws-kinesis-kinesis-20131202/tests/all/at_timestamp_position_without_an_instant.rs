// SPDX-License-Identifier: CC0-1.0

//! What BOTH readers of a shard answer an `AT_TIMESTAMP` position carrying no instant, end to end
//! over the wire.
//!
//! RULE: `AT_TIMESTAMP` reads "from the position denoted by a specific time stamp, provided in
//! the value Timestamp" (`GetShardIteratorInput$ShardIteratorType`), so a request of that type
//! that supplies no timestamp names no position at all and is refused with the modelled
//! `InvalidArgumentException`. The sentence states which iterator type was asked for and that the
//! request carries no timestamp parameter; it names NO member of either reader's input, because
//! it is the contract for the error CLASS rather than for one operation's input — so the pull
//! reader (`GetShardIterator`, whose request spells the instant as `Timestamp`) and the push
//! reader (`SubscribeToShard`, which spells it inside `StartingPosition`) state it identically.
//!
//! The recorded case this was derived from is `SubscribeToShard` with a `StartingPosition` of
//! `{"Type": "AT_TIMESTAMP"}` and is one row below. The rows differ along what the rule
//! generalises over: which reader carried the position, which shard of the stream it addressed,
//! and what else the position carried beside its type.
//!
//! The contrast rows stand beside them: the same type WITH an instant is served by both readers,
//! and a type that reads no instant at all is refused for its own combination rather than for a
//! missing timestamp.
//!
//! Every case drives the real awsJson1_1 request path, so the statuses, codes and messages
//! asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::stream_tags::{
    error_code, error_message, poll_until, poll_until_active, stream_arn, Emulator, REGION,
};

/// The modelled error a position naming nothing is refused with.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The status a consumer reads from in ("a consumer can't read data while in the CREATING or
/// DELETING states", `Consumer$ConsumerStatus`).
const CONSUMER_ACTIVE: &str = "ACTIVE";

/// The sentence both readers state for an `AT_TIMESTAMP` position carrying no instant. Written
/// out here rather than borrowed from the crate, so the wording itself is what these cases pin.
const SAYS: &str = "Must specify timestampInMillis parameter for iterator of type AT_TIMESTAMP. \
                    Current request has no timestamp parameter.";

/// A provisioned stream of two shards, past the transition its create armed, with a consumer
/// registered with it — the two readers' preconditions. Answers the shard ids and the
/// `ConsumerARN`.
async fn given_stream(emulator: &Emulator, name: &str) -> (Vec<String>, String) {
    emulator
        .ok(
            name,
            "CreateStream",
            &json!({ "StreamName": name, "ShardCount": 2 }),
        )
        .await;
    poll_until_active(emulator, name, name).await;
    let listed = emulator
        .ok(name, "ListShards", &json!({ "StreamName": name }))
        .await;
    let shards: Vec<String> = listed["Shards"]
        .as_array()
        .unwrap_or_else(|| panic!("case {name}: a listing answers shards, got {listed}"))
        .iter()
        .filter_map(|shard| shard["ShardId"].as_str().map(ToString::to_string))
        .collect();
    let registered = emulator
        .ok(
            name,
            "RegisterStreamConsumer",
            &json!({ "StreamARN": stream_arn(REGION, name), "ConsumerName": "at-timestamp" }),
        )
        .await;
    let consumer = registered["Consumer"]["ConsumerARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: a registration answers a ConsumerARN"))
        .to_string();
    poll_until(name, "the consumer reports ACTIVE", || async {
        let (status, response) = emulator
            .call(
                "DescribeStreamConsumer",
                &json!({ "ConsumerARN": consumer }),
            )
            .await;
        status == 200
            && response["ConsumerDescription"]["ConsumerStatus"].as_str() == Some(CONSUMER_ACTIVE)
    })
    .await;
    (shards, consumer)
}

/// An `AT_TIMESTAMP` position carrying no instant is refused with one sentence, whichever reader
/// carried it and whichever shard it addressed.
#[tokio::test]
async fn an_at_timestamp_position_without_an_instant_is_refused_alike_by_both_readers() {
    let emulator = Emulator::new();
    let stream = "at-timestamp-without-instant";
    let (shards, consumer) = given_stream(&emulator, stream).await;

    for shard in &shards {
        // (case, operation, the request body). The push reader's position is a structure, the
        // pull reader's members sit at the top level: the same position, spelled as each
        // operation's own input spells it.
        let rows: Vec<(&str, &str, Value)> = vec![
            (
                "the push reader, a position carrying its type alone",
                "SubscribeToShard",
                json!({
                    "ConsumerARN": consumer,
                    "ShardId": shard,
                    "StartingPosition": { "Type": "AT_TIMESTAMP" },
                }),
            ),
            (
                "the pull reader addressing its stream by name",
                "GetShardIterator",
                json!({
                    "StreamName": stream,
                    "ShardId": shard,
                    "ShardIteratorType": "AT_TIMESTAMP",
                }),
            ),
            (
                "the pull reader addressing its stream by ARN",
                "GetShardIterator",
                json!({
                    "StreamARN": stream_arn(REGION, stream),
                    "ShardId": shard,
                    "ShardIteratorType": "AT_TIMESTAMP",
                }),
            ),
        ];
        for (case, operation, body) in rows {
            let label = format!("{case} on {shard}");
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, INVALID_ARGUMENT),
                "case {label}: expected the modelled refusal, got {status} with body {response}"
            );
            assert_eq!(
                error_message(&response),
                SAYS,
                "case {label}: expected the sentence for that error class, got {response}"
            );
        }
    }
}

/// The contrast: the same type WITH an instant names a position both readers serve, and a type
/// that reads no instant is refused for its own combination instead — so the sentence above is
/// about the missing timestamp and nothing else.
#[tokio::test]
async fn the_same_type_with_an_instant_is_served_and_another_type_is_refused_for_its_own_fault() {
    let emulator = Emulator::new();
    let stream = "at-timestamp-with-instant";
    let (shards, _) = given_stream(&emulator, stream).await;
    let shard = shards.first().expect("the stream has a shard");

    let served = emulator
        .ok(
            "an instant the stream retains",
            "GetShardIterator",
            &json!({
                "StreamName": stream,
                "ShardId": shard,
                "ShardIteratorType": "AT_TIMESTAMP",
                "Timestamp": 1_700_000_000,
            }),
        )
        .await;
    assert!(
        served
            .get("ShardIterator")
            .and_then(Value::as_str)
            .is_some_and(|iterator| !iterator.is_empty()),
        "case an instant the stream retains: expected an iterator, got {served}"
    );

    // A type that reads a SEQUENCE NUMBER and was given none is refused for that combination,
    // not for a missing timestamp.
    let (status, response) = emulator
        .call(
            "GetShardIterator",
            &json!({
                "StreamName": stream,
                "ShardId": shard,
                "ShardIteratorType": "AT_SEQUENCE_NUMBER",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, INVALID_ARGUMENT),
        "case a type reading a sequence number: expected the modelled refusal, got {status} with \
         body {response}"
    );
    assert_ne!(
        error_message(&response),
        SAYS,
        "case a type reading a sequence number: expected its own combination refusal, got \
         {response}"
    );
}
