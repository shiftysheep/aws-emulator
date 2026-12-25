// SPDX-License-Identifier: CC0-1.0

//! What an event source mapping on an Amazon MSK cluster does across a PAUSE, read where every
//! OTHER client of that cluster reads it: the consumer GROUP the brokers coordinate.
//!
//! RULE: "when true, the event source mapping is active. When false, Lambda pauses polling and
//! invocation" (`CreateEventSourceMapping$Enabled`), so a mapping the request pauses stops being a
//! consumer of the group it reads the cluster as — the group reports no member of it, nothing is
//! delivered and the position it committed stays where it was while records keep landing — and a
//! mapping the request enables again is a member once more, delivers exactly the records produced
//! while it was paused, once each, and moves the group's committed position past them. Nothing is
//! consumed from the log by any of it: a Kafka record is read from an offset and removed by
//! nobody, so the log a mapping has read through still holds every record for a consumer that
//! reads it independently.
//!
//! The rows differ along what the rule generalises over: how many PARTITIONS of the topic the
//! mapping reads, how many records land before the pause and how many during it, and whether the
//! records carry a key. Every record travels over the cluster's own published SASL/IAM address
//! with the protocol a client speaks, and the topic is created over the brokers' own
//! `CreateTopics` — the one path a serverless cluster's clients have — so what is asserted here is
//! what a client of that cluster sees.
//!
//! Every verdict is computed from what the HANDLER was handed: it refuses an event of any other
//! shape and forwards each record's own decoded value to a sink queue, so a body on that queue is
//! a record that really reached a run of the function. The group's membership and its committed
//! positions are read back over the brokers' own `DescribeGroups` and `OffsetFetch`, and the log's
//! own bounds over their `ListOffsets`.
//!
//! Every observation here is opened by a CONDITION — a state reported, a record forwarded, a
//! position committed, a record in the log, a pass that handed nothing over — looked at again
//! until it holds or [`BUDGET`] passes, and that budget is taken from what the emulator ALLOWS
//! the work rather than picked. The NEGATIVE observations are opened the same way: what says a
//! mapping handed nothing over is the state the emulator reports around the reading — the group
//! holding no member of it, the position it committed staying where it was, a pass of its poller
//! that found nothing left — and never a span of wall clock watched out, so no row's outcome
//! turns on how much work the host got through in one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kafka_protocol::messages::{
    list_offsets_request::{ListOffsetsPartition, ListOffsetsTopic},
    ApiKey, BrokerId, DescribeGroupsRequest, DescribeGroupsResponse, GroupId, ListOffsetsRequest,
    ListOffsetsResponse, TopicName,
};
use kafka_protocol::protocol::StrBytes;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    HOST_WAIT_CEILING, PERMIT_WAIT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_stream_event_source_delivery::results_until;
use crate::event_source_mapping_pause_and_resume_delivery::set_enabled;
use crate::event_source_mappings::{
    await_mapping_state, call, create_queue, create_running_function, forwarded_records_named,
    forwarded_so_far, get_mapping, LOOK_AGAIN, MAPPINGS_URI, RESULTS_QUEUE_URL, STATE_DISABLED,
    STATE_ENABLED,
};
use crate::msk_sasl_iam_event_source_mapping_delivery::{
    forwarding_handler, given_cluster, published_sasl_iam, Client, ClusterKind,
    CLUSTER_ARN_VARIABLE, FUNCTION_TIMEOUT, TRIM_HORIZON,
};

/// How long a wait for work this chain OWES is given before the row is a failure: one span for
/// every such wait below, so no observation of this suite is bounded tighter than another.
///
/// Taken from what the emulator ALLOWS one delivery rather than picked here. A record reaches
/// the function through an invocation that may wait [`PERMIT_WAIT`] for its share of the run
/// memory and then run for as long as [`HOST_WAIT_CEILING`], and the poller's next pass — the
/// one that renews or leaves the group membership and moves the committed position — comes only
/// after the pass in flight is answered, so every wait here is on work that can legitimately
/// take those two spans. The span above them covers the settle spans the chain crosses beside
/// them: the cluster's, the topic's, the function's, the mapping's and the poller's own
/// interval. So a row fails only when the work was not done at all, and a loaded host delays it
/// instead of failing it.
const BUDGET: Duration = PERMIT_WAIT
    .saturating_add(HOST_WAIT_CEILING)
    .saturating_add(Duration::from_secs(60));

/// What `LastProcessingResult` reports for an attempt that processed the batch it was handed
/// (`EventSourceMappingConfiguration$LastProcessingResult`).
const RESULT_OK: &str = "OK";

/// What `LastProcessingResult` reports for an attempt whose FUNCTION CALL did not come back —
/// a run one of the bounds this whole test binary shares ended (the run slots an invocation
/// waits for, the memory read from the whole process, the host time one run may take), after
/// which the records that attempt was handed are handed over again, since a batch is only
/// committed once the invocation it went to has been answered
/// (`EventSourceMappingConfiguration$LastProcessingResult`).
const RESULT_FUNCTION_CALL_FAILED: &str = "PROBLEM: Function call failed";

/// The `BatchSize` every mapping below reads with: "the maximum number of records in each batch
/// that Lambda pulls from your stream or queue", well above the records any row produces, so a
/// partition's records are handed over together.
const BATCH_SIZE: i64 = 10;

/// The `timestamp` a `ListOffsets` partition entry asks the EARLIEST offset of the log with, and
/// the one it asks the LATEST with (Apache Kafka protocol constants, `ListOffsets` api key 2).
const OFFSET_EARLIEST: i64 = -2;
/// See [`OFFSET_EARLIEST`].
const OFFSET_LATEST: i64 = -1;

/// The protocol version each request below is framed at, inside the range the cluster's brokers
/// advertise for that api key.
const DESCRIBE_GROUPS_VERSION: i16 = 4;
/// See [`DESCRIBE_GROUPS_VERSION`].
const LIST_OFFSETS_VERSION: i16 = 5;

/// One row: how the topic is shaped and how many records land on each of its partitions before
/// and during the pause.
struct Row {
    case: &'static str,
    slug: &'static str,
    /// How many partitions the wire-created topic has.
    partitions: i32,
    /// How many records each partition holds before the mapping is paused.
    before: usize,
    /// How many each of them takes while it is paused.
    during: usize,
    /// Whether the records carry a key.
    keyed: bool,
}

/// The rows: a single-partition topic whose records carry keys, and a three-partition one whose
/// records carry none — read by a mapping that reads every partition of it.
const ROWS: &[Row] = &[
    Row {
        case: "one partition, keyed records",
        slug: "msk-pause-one",
        partitions: 1,
        before: 2,
        during: 3,
        keyed: true,
    },
    Row {
        case: "three partitions, keyless records",
        slug: "msk-pause-three",
        partitions: 3,
        before: 1,
        during: 2,
        keyed: false,
    },
];

/// The values a row produces to one partition in one arm of the run, each of them unique across
/// the whole suite: the sink is keyed by the value a record carried, so a body on it names the
/// record it came from.
fn values(row: &Row, arm: &str, partition: i32, count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("{}/{arm}/p{partition}/{index}", row.slug))
        .collect()
}

/// Produce `values` to one partition of `topic`, each with a key where the row asks for one.
async fn produce(client: &mut Client, row: &Row, topic: &str, partition: i32, values: &[String]) {
    let keys: Vec<String> = (0..values.len())
        .map(|index| format!("{}-key-{partition}-{index}", row.slug))
        .collect();
    let batch: Vec<(Option<&str>, Option<&str>)> = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let key = match row.keyed {
                true => keys.get(index).map(String::as_str),
                false => None,
            };
            (key, Some(value.as_str()))
        })
        .collect();
    client.produce(row.case, topic, partition, &batch).await;
}

/// Create the mapping this row's function reads its cluster with, answering its `UUID`.
async fn given_mapping(
    router: &MultiServiceRouter,
    row: &Row,
    function: &str,
    cluster: &str,
    topic: &str,
    group: &str,
) -> String {
    let case = row.case;
    let created = call(
        router,
        "POST",
        MAPPINGS_URI,
        &json!({
            "FunctionName": function,
            "EventSourceArn": cluster,
            "Topics": [topic],
            "StartingPosition": TRIM_HORIZON,
            "BatchSize": BATCH_SIZE,
            "Enabled": true,
            "AmazonManagedKafkaEventSourceConfig": { "ConsumerGroupId": group },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "case {case:?}: CreateEventSourceMapping answered {} {}",
        created.status,
        created.text()
    );
    created.string("UUID").unwrap_or_else(|| {
        panic!(
            "case {case:?}: the mapping carries no UUID: {}",
            created.text()
        )
    })
}

/// Every member the group `group` holds right now, as the brokers' own `DescribeGroups` reports
/// them: the client id each member goes by.
async fn members(client: &mut Client, case: &str, group: &str) -> Vec<String> {
    let answered: DescribeGroupsResponse = client
        .call(
            case,
            ApiKey::DescribeGroups,
            DESCRIBE_GROUPS_VERSION,
            &DescribeGroupsRequest::default()
                .with_groups(vec![GroupId(StrBytes::from_string(group.to_string()))]),
        )
        .await;
    let described = answered
        .groups
        .iter()
        .find(|reported| reported.group_id.0.as_str() == group);
    let Some(described) = described else {
        panic!("case {case:?}: DescribeGroups reported nothing for the group {group:?}");
    };
    assert_eq!(
        described.error_code, 0,
        "case {case:?}: DescribeGroups on {group:?} answered error {}",
        described.error_code
    );
    described
        .members
        .iter()
        .map(|member| member.client_id.to_string())
        .collect()
}

/// Wait until the group `group` holds exactly `wanted` members, answering the client ids they go
/// by — the condition is looked at again rather than waited out, and the deadline is generous so a
/// loaded host delays the row instead of failing it.
///
/// It waits on [`BUDGET`] rather than on a span of the group's own, because a membership this
/// poller renews or releases moves on its NEXT pass, which comes after the pass in flight has
/// been answered — an invocation's whole span.
async fn await_members(
    client: &mut Client,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = members(client, case, group).await;
        if held.len() == wanted {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {group:?} must hold {wanted} member(s), got {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The offset the group `group` has committed for every partition of `topic`, in partition order.
async fn committed(
    client: &mut Client,
    case: &str,
    group: &str,
    topic: &str,
    partitions: i32,
) -> Vec<Option<i64>> {
    let mut held = Vec::new();
    for partition in 0..partitions {
        held.push(
            client
                .committed_offset(case, group, topic, partition)
                .await,
        );
    }
    held
}

/// Wait until the group `group` has committed `wanted` for every partition of `topic`: a
/// committed offset is the one a consumer reads FROM next, so it is the count of the records the
/// group has handled in that partition.
async fn await_committed(
    client: &mut Client,
    case: &str,
    group: &str,
    topic: &str,
    partitions: i32,
    wanted: i64,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = committed(client, case, group, topic, partitions).await;
        if held.iter().all(|offset| *offset == Some(wanted)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {group:?} must report a committed offset of {wanted} for \
             every partition of {topic:?}, got {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The consumer group one arm reads a topic as, which is what the committed position below is
/// addressed by: the case it belongs to, the group, the topic and how many partitions it has.
struct GroupPosition<'a> {
    case: &'a str,
    group: &'a str,
    topic: &'a str,
    partitions: i32,
}

/// Wait until the group has committed `wanted` for every partition of its topic, as
/// [`await_committed`] does, answering every `LastProcessingResult` the mapping `uuid` names
/// reported on the way.
///
/// The committed position is the FENCE: a batch's position is committed only once the
/// invocation it was handed to has been answered, so a group that has committed every record of
/// the log has nothing still on its way. The results are collected along it rather than waited
/// for in turn, because `LastProcessingResult` reports the last processing ATTEMPT — the passes
/// that found nothing left to read attempted no batch and leave the reading of the attempt
/// before them where it is — so there is no later reading to wait for once the catch-up is
/// committed.
async fn results_while_committing(
    router: &MultiServiceRouter,
    client: &mut Client,
    at: &GroupPosition<'_>,
    uuid: &str,
    wanted: i64,
) -> Vec<String> {
    let GroupPosition {
        case,
        group,
        topic,
        partitions,
    } = *at;
    let deadline = Instant::now() + BUDGET;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let read = get_mapping(router, uuid).await;
        if let Some(result) = read.string("LastProcessingResult") {
            if seen.last() != Some(&result) {
                seen.push(result);
            }
        }
        let held = committed(client, case, group, topic, partitions).await;
        if held.iter().all(|offset| *offset == Some(wanted)) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {group:?} must report a committed offset of {wanted} for \
             every partition of {topic:?}, got {held:?} while it reported {seen:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The EARLIEST and LATEST offset the log of one partition holds, as the brokers' own
/// `ListOffsets` reports them — the bounds a consumer that reads the partition independently
/// reads between.
async fn log_bounds(
    client: &mut Client,
    case: &str,
    topic: &str,
    partition: i32,
) -> (Option<i64>, Option<i64>) {
    let mut bounds = (None, None);
    for timestamp in [OFFSET_EARLIEST, OFFSET_LATEST] {
        let answered: ListOffsetsResponse = client
            .call(
                case,
                ApiKey::ListOffsets,
                LIST_OFFSETS_VERSION,
                &ListOffsetsRequest::default()
                    .with_replica_id(BrokerId(-1))
                    .with_isolation_level(0)
                    .with_topics(vec![ListOffsetsTopic::default()
                        .with_name(TopicName(StrBytes::from_string(topic.to_string())))
                        .with_partitions(vec![ListOffsetsPartition::default()
                            .with_partition_index(partition)
                            .with_timestamp(timestamp)])]),
            )
            .await;
        let read = answered
            .topics
            .iter()
            .find(|reported| reported.name.0.as_str() == topic)
            .and_then(|reported| {
                reported
                    .partitions
                    .iter()
                    .find(|held| held.partition_index == partition)
            })
            .map(|held| (held.error_code, held.offset));
        let Some((error_code, offset)) = read else {
            panic!("case {case:?}: ListOffsets reported nothing for {topic}-{partition}");
        };
        assert_eq!(
            error_code, 0,
            "case {case:?}: ListOffsets on {topic}-{partition} answered error {error_code}"
        );
        match timestamp {
            OFFSET_EARLIEST => bounds.0 = Some(offset),
            _ => bounds.1 = Some(offset),
        }
    }
    bounds
}

/// Wait until the log of every partition of `topic` holds `wanted` records, as the brokers' own
/// `ListOffsets` reports its LATEST offset — which for a log that starts at offset 0 is the count
/// of the records in it.
///
/// The CONDITION a negative observation of the paused mapping opens on: a sink that is empty says
/// nothing about a mapping that was not polled unless the records it must not have delivered are
/// in the log for it to read. So the row looks again until the brokers report them there, rather
/// than reading the sink at an instant of its own choosing.
async fn await_log_latest(
    client: &mut Client,
    case: &str,
    topic: &str,
    partitions: i32,
    wanted: i64,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let mut held: Vec<Option<i64>> = Vec::new();
        for partition in 0..partitions {
            held.push(log_bounds(client, case, topic, partition).await.1);
        }
        if held.iter().all(|latest| *latest == Some(wanted)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the log of every partition of {topic:?} must hold {wanted} record(s), \
             got latest offsets {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The COORDINATE each of the records `of` names came from, as the handler reports it: the
/// partition the event keyed it by and its offset in that partition's log.
///
/// Which coordinates reached a run is what "exactly the records produced while it was paused"
/// means: a value alone would not tell a redelivery of the same record from a delivery of it.
///
/// Read over the records the arm is ABOUT rather than over every body the sink has handed over,
/// so that a record of another arm handed over again — the sink's own account of a run one of
/// this binary's shared bounds ended — is judged as the repeat it is ([`nothing_beside`]) instead
/// of showing up as a coordinate this arm never produced.
fn coordinates(delivered: &BTreeMap<String, Value>, of: &[String]) -> BTreeSet<(String, i64)> {
    of.iter()
        .filter_map(|body| delivered.get(body))
        .map(|record| {
            let key = record["partitionKey"]
                .as_str()
                .unwrap_or_else(|| panic!("a forwarded record carrying no partitionKey: {record}"))
                .to_string();
            let offset = record["offset"]
                .as_i64()
                .unwrap_or_else(|| panic!("a forwarded record carrying no offset: {record}"));
            (key, offset)
        })
        .collect()
}

/// Fail the row for every body `held` carries that is no record of `arm`: one the row never
/// produced at all, and one the mapping has already handed over once.
///
/// `produced` is every record the row has produced so far and `results` every processing attempt
/// the mapping reported over the span the reading covers. A body the row never produced is a
/// failure whatever happened. A body it DID produce, arriving a second time, is a failure too —
/// unless the mapping itself reported an attempt whose function call did not come back
/// ([`RESULT_FUNCTION_CALL_FAILED`]): a batch is committed only once the invocation it went to
/// has been answered, so the records of an attempt one of this test binary's shared bounds ended
/// are handed over again, which is the emulator's own at-least-once reading of a run it could not
/// finish rather than this mapping handing a record it had handled over again.
fn nothing_beside(
    case: &str,
    arm: &str,
    held: &BTreeMap<String, Value>,
    expected: &[String],
    produced: &[String],
    results: &[String],
) {
    let beside: Vec<&String> = held
        .keys()
        .filter(|body| !expected.contains(body))
        .collect();
    let unknown: Vec<&&String> = beside
        .iter()
        .filter(|body| !produced.contains(**body))
        .collect();
    assert!(
        unknown.is_empty(),
        "case {case:?}: {arm} must hand over no body this row never produced, got {unknown:?}"
    );
    let ended = results
        .iter()
        .any(|result| result == RESULT_FUNCTION_CALL_FAILED);
    assert!(
        beside.is_empty() || ended,
        "case {case:?}: {arm} must hand each record over once, got {beside:?} beside the records \
         it was about, while every attempt it reported came back ({results:?})"
    );
}

/// The coordinates a row's records occupy over `offsets` of every partition of `topic`.
fn expected_coordinates(
    topic: &str,
    partitions: i32,
    offsets: std::ops::Range<i64>,
) -> BTreeSet<(String, i64)> {
    (0..partitions)
        .flat_map(|partition| {
            offsets
                .clone()
                .map(move |offset| (format!("{topic}-{partition}"), offset))
        })
        .collect()
}

/// One row of the table: the whole pause and resume, on its own cluster, topic, sink and mapping.
async fn pause_and_resume(row: &Row) {
    let case = row.case;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = crate::msk_event_source_mapping_delivery::emulator_on(&engine);
    let cluster = given_cluster(
        &router,
        case,
        ClusterKind::Serverless,
        &format!("{}-cluster", row.slug),
    )
    .await;
    let address = published_sasl_iam(&router, case, &cluster).await;
    let mut client = Client::connect(case, &address).await;
    let topic = format!("{}-topic", row.slug);
    client.create_topic(case, &topic, row.partitions).await;
    client
        .await_topic(case, &topic, usize::try_from(row.partitions).unwrap_or(1))
        .await;
    let (sink, _queue_arn) = create_queue(&router, case, &format!("{}-sink", row.slug), &json!({}))
        .await;
    let function = format!("{}-fn", row.slug);
    create_running_function(
        &router,
        case,
        &function,
        &forwarding_handler(),
        FUNCTION_TIMEOUT,
        &json!({
            RESULTS_QUEUE_URL: sink.clone(),
            CLUSTER_ARN_VARIABLE: cluster.clone(),
        }),
    )
    .await;
    let group = format!("{}-group", row.slug);
    let uuid = given_mapping(&router, row, &function, &cluster, &topic, &group).await;
    await_mapping_state(&router, case, &uuid, STATE_ENABLED).await;

    // ENABLED: every record produced to every partition reaches the function, and the mapping is
    // a member of the group it reads the cluster as.
    let mut landed: Vec<String> = Vec::new();
    for partition in 0..row.partitions {
        let batch = values(row, "before", partition, row.before);
        produce(&mut client, row, &topic, partition, &batch).await;
        landed.extend(batch);
    }
    // The wait ends on the records NAMED arriving rather than on a count of bodies, so what it
    // reads is the delivery of these records and not whatever reached the sink first.
    let delivered = forwarded_records_named(&router, &sink, &landed, BUDGET).await;
    for value in &landed {
        assert!(
            delivered.contains_key(value),
            "case {case:?}: the record {value:?} must be delivered while the mapping is \
             {STATE_ENABLED}, got {:?}",
            delivered.keys().collect::<Vec<&String>>()
        );
    }
    let before_position = i64::try_from(row.before).unwrap_or_default();
    // Every processing attempt the mapping reports is collected as the row goes, for the one
    // judgement that needs them ([`nothing_beside`]): pausing a mapping CLEARS the member, since
    // `LastProcessingResult` is a reading of the poller that is making those attempts, so each
    // arm's results are read while that arm is the one being made. Waiting for the result of the
    // attempt that handed this batch over is a CONDITION, reached as soon as the invocation it
    // was handed to has been answered.
    let mut attempts = results_until(&router, case, &uuid, RESULT_OK, Instant::now() + BUDGET).await;
    let reached = coordinates(&delivered, &landed);
    let wanted = expected_coordinates(&topic, row.partitions, 0..before_position);
    assert_eq!(
        reached, wanted,
        "case {case:?}: exactly the coordinates {wanted:?} must reach the function, got {reached:?}"
    );
    nothing_beside(
        case,
        &format!("a mapping that reports {STATE_ENABLED}"),
        &delivered,
        &landed,
        &landed,
        &attempts,
    );
    await_committed(
        &mut client,
        case,
        &group,
        &topic,
        row.partitions,
        before_position,
    )
    .await;
    let holding = await_members(&mut client, case, &group, 1).await;
    assert!(
        holding.iter().any(|client_id| client_id.contains(&uuid)),
        "case {case:?}: the group {group:?} must hold the mapping {uuid} as its member, got \
         {holding:?}"
    );

    // PAUSED: the mapping leaves the group, delivers nothing and moves no committed position,
    // while the records produced meanwhile keep landing in the log.
    set_enabled(&router, case, &uuid, false).await;
    await_members(&mut client, case, &group, 0).await;
    let mut missed: Vec<String> = Vec::new();
    for partition in 0..row.partitions {
        let batch = values(row, "during", partition, row.during);
        produce(&mut client, row, &topic, partition, &batch).await;
        missed.extend(batch);
    }
    // The records are IN the log before the sink is read for them: what the paused mapping must
    // not have delivered is what a mapping reading that log would have found there.
    let total = before_position + i64::try_from(row.during).unwrap_or_default();
    await_log_latest(&mut client, case, &topic, row.partitions, total).await;
    // The sink is read ONCE here, after the conditions that make the reading mean something: the
    // group reports no member of this mapping — a poller leaves the group as the last thing it
    // does before it ends — and the records it must not hand over are in the log for it to read.
    // No span is watched out for them: a record this mapping did hand over while it was paused
    // would leave the position it committed moved (asserted next) and, since that position stayed
    // where it was, would be handed over a SECOND time once the mapping is enabled again, where
    // the fenced reading at the end of the row catches it.
    let while_paused = forwarded_so_far(&router, &sink).await;
    let paused_again: Vec<&String> = while_paused
        .keys()
        .filter(|body| missed.contains(body))
        .collect();
    assert!(
        paused_again.is_empty(),
        "case {case:?}: a mapping that reports {STATE_DISABLED} must deliver nothing of what lands \
         while it is paused, got {paused_again:?}"
    );
    let frozen = committed(&mut client, case, &group, &topic, row.partitions).await;
    assert!(
        frozen.iter().all(|offset| *offset == Some(before_position)),
        "case {case:?}: the committed position of {group:?} must stay at {before_position} while \
         the mapping is {STATE_DISABLED}, got {frozen:?}"
    );
    assert!(
        members(&mut client, case, &group).await.is_empty(),
        "case {case:?}: the group {group:?} must still hold no member of a paused mapping"
    );

    // ENABLED AGAIN: exactly the records produced during the pause are delivered, once each, and
    // the committed position moves past every record of the partition.
    set_enabled(&router, case, &uuid, true).await;
    // The FENCE every reading of this arm is opened by: the resumed poller has COMMITTED every
    // record the catch-up read — a batch's position is committed only once the invocation it
    // was handed to has been answered — so by then everything it handed over has reached the
    // sink and nothing is still on its way. The results it reported on the road there are read
    // with it, since a batch whose invocation never came back is handed over again
    // ([`nothing_beside`]).
    let results = results_while_committing(
        &router,
        &mut client,
        &GroupPosition {
            case,
            group: &group,
            topic: &topic,
            partitions: row.partitions,
        },
        &uuid,
        total,
    )
    .await;
    attempts.extend(results);
    let caught_up = forwarded_records_named(&router, &sink, &missed, BUDGET).await;
    for value in &missed {
        assert!(
            caught_up.contains_key(value),
            "case {case:?}: the record {value:?} produced while the mapping was paused must be \
             delivered once it is {STATE_ENABLED}, got {:?}",
            caught_up.keys().collect::<Vec<&String>>()
        );
    }
    let reached = coordinates(&caught_up, &missed);
    let wanted = expected_coordinates(&topic, row.partitions, before_position..total);
    assert_eq!(
        reached, wanted,
        "case {case:?}: exactly the coordinates missed while the mapping was paused ({wanted:?}) \
         must be delivered once it is {STATE_ENABLED}, got {reached:?}"
    );
    await_committed(&mut client, case, &group, &topic, row.partitions, total).await;
    // And NOTHING else is handed over: a record the mapping had already handled is not delivered
    // again, and neither is one it has just handled. Read behind the fence above rather than over
    // a span of wall clock — the pass that found nothing left has already been made, so whatever
    // the mapping handed over is in the sink by now — and over both readings of this arm, since
    // either of them would have taken a repeat off the queue.
    let mut beside = caught_up;
    beside.extend(forwarded_so_far(&router, &sink).await);
    let produced: Vec<String> = landed.iter().chain(missed.iter()).cloned().collect();
    nothing_beside(
        case,
        "a resumed mapping",
        &beside,
        &missed,
        &produced,
        &attempts,
    );
    let read = get_mapping(&router, &uuid).await;
    assert_eq!(
        read.string("State").as_deref(),
        Some(STATE_ENABLED),
        "case {case:?}: the resumed mapping must report {STATE_ENABLED}: {}",
        read.text()
    );

    // And the log itself was not consumed by any of it: every record is still there, from the
    // first offset through the last, for a consumer that reads the partition independently.
    for partition in 0..row.partitions {
        let bounds = log_bounds(&mut client, case, &topic, partition).await;
        assert_eq!(
            bounds,
            (Some(0), Some(total)),
            "case {case:?}: the log of {topic}-{partition} must still hold every record from \
             offset 0 through {total}, got {bounds:?}"
        );
    }
}

#[tokio::test]
async fn a_paused_mapping_leaves_its_group_and_a_resumed_one_delivers_exactly_what_it_missed() {
    for row in ROWS {
        pause_and_resume(row).await;
    }
}
