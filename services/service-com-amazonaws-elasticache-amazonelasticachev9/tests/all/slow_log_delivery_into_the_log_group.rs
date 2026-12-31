// SPDX-License-Identifier: CC0-1.0

//! What a client that wires a cache's slow log into a CloudWatch Logs group OBSERVES, from the
//! create to the records in that group and back again.
//!
//! RULE: a cache whose `slow-log` `LogDeliveryConfiguration` names a CloudWatch Logs log group
//! delivers every entry its engine records into THAT group, rendered in the `LogFormat` the
//! configuration names and naming the node that executed the command — and it delivers none
//! while that configuration is being withdrawn, however much the engine goes on recording, so
//! asking for the delivery again resumes the stream. Each status the flow waits on falls due on
//! the service's own clock, concurrently with every other span the SAME call opened, so the
//! first report that answers the cache's settled `CacheClusterStatus` answers the
//! configuration's settled `Status` in the same body and a client pays one wait per call it
//! made.
//!
//! Why this suite is here rather than beside its siblings: the three legs a vended delivery is
//! made of — a record delivered, a record withheld, the stream resumed — are only observable
//! where the destination lives, so the log group is created and read back through CloudWatch
//! Logs' OWN operations ([`Emulator::with_logs`], one engine, the way the assembled emulator
//! mounts the two services). A record that never reached that store cannot pass here.
//! `crate::log_delivery_settles_with_its_cache` pins WHEN each status falls due against a
//! destination this service resolves nothing against, `crate::log_delivery_join_terminal_answers`
//! what a polling client reads at every arm, and `crate::cache_slow_log` what the engine records
//! at all; what is new here is that the RECORDS follow those statuses into the destination and
//! stop following them when the delivery is withdrawn.
//!
//! The rows span what the rule generalises over: the `LogFormat` the configuration names
//! (`smithy_query(query="shape", shape="LogFormat")`: `text | json`), which is how one delivered
//! record is rendered. The arms inside each row span the directions a delivery goes (carrying,
//! being withdrawn, asked for again), and the commands they are told apart by are the client's
//! own.
//!
//! Nothing here waits a fixed span: every stage is reached by looking again until the condition
//! holds, under the harness's generous deadline.

use ::serde_json::{json, Value};

use crate::cache_data_plane::{command, endpoint_of, open_in_vpc, Resp, Session};
use crate::cache_slow_log::{recorded, recording_parameter_group, EVERY_COMMAND};
use crate::harness::{
    cluster_create_params, params, poll_until, Emulator, Reply, LOOK_AGAIN_AFTER, REGION,
    SETTLE_DEADLINE,
};

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

/// The log type under test, one of `LogType`'s own values
/// (`smithy_query(query="shape", shape="LogType")`: `slow-log | engine-log`).
const SLOW_LOG: &str = "slow-log";

/// The destination kind under test, one of `DestinationType`'s own values
/// (`smithy_query(query="shape", shape="DestinationType")`:
/// `cloudwatch-logs | kinesis-firehose`).
const CLOUDWATCH_LOGS: &str = "cloudwatch-logs";

/// How many entries the cache's slow log keeps, as its `slowlog-max-len` states: more than the
/// arms below send, so what reaches the group is bounded by the delivery and not by the depth.
const DEPTH: &str = "1000";

/// One row: the `LogFormat` the configuration names, and the cache and log group it is driven
/// over.
struct Row {
    case: &'static str,
    cluster: &'static str,
    log_group: &'static str,
    log_format: &'static str,
}

/// Both values `LogDeliveryConfigurationRequest$LogFormat` takes, because the rendering of a
/// delivered record is what that member decides.
const ROWS: &[Row] = &[
    Row {
        case: "a json-rendered slow-log delivery",
        cluster: "sldg-json",
        log_group: "/aws/elasticache/sldg-json",
        log_format: "json",
    },
    Row {
        case: "a text-rendered slow-log delivery",
        cluster: "sldg-text",
        log_group: "/aws/elasticache/sldg-text",
        log_format: "text",
    },
];

/// What a client does to the delivery before the arm's own command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Nothing: the delivery the create asked for is the one carrying.
    Nothing,
    /// Ask for that log type to be delivered no longer, naming only the log type.
    AskedForNoLonger,
    /// Ask for it again, with the whole request a client turns a delivery on with.
    AskedForAgain,
}

/// One arm of the flow: what the client changed, the key the marker command reads, and whether
/// a record of it must reach the destination.
struct Arm {
    what: &'static str,
    change: Change,
    key: &'static str,
    delivered: bool,
}

/// The arms a client drives a delivery over: carrying, withdrawn, and asked for again. Each
/// reads a key of its own, so the records in the group tell the arms apart.
const ARMS: &[Arm] = &[
    Arm {
        what: "while the delivery is carrying",
        change: Change::Nothing,
        key: "marker-carrying",
        delivered: true,
    },
    Arm {
        what: "while the delivery is being withdrawn",
        change: Change::AskedForNoLonger,
        key: "marker-withdrawn",
        delivered: false,
    },
    Arm {
        what: "once the delivery is asked for again",
        change: Change::AskedForAgain,
        key: "marker-resumed",
        delivered: true,
    },
];

/// The form pairs of one `LogDeliveryConfigurationRequest` that asks for a slow-log delivery to
/// `log_group` in `log_format` — the whole request, as a client that turns one on sends it.
///
/// `pub(crate)` because a second suite that stands a delivering cache up sends the same request
/// (`crate::slow_log_record_names_its_client`).
pub(crate) fn asked_for(log_group: &str, log_format: &str) -> Vec<(String, String)> {
    let prefix = "LogDeliveryConfigurations.LogDeliveryConfigurationRequest.1";
    vec![
        (format!("{prefix}.LogType"), SLOW_LOG.to_string()),
        (format!("{prefix}.Enabled"), "true".to_string()),
        (
            format!("{prefix}.DestinationType"),
            CLOUDWATCH_LOGS.to_string(),
        ),
        (
            format!("{prefix}.DestinationDetails.CloudWatchLogsDetails.LogGroup"),
            log_group.to_string(),
        ),
        (format!("{prefix}.LogFormat"), log_format.to_string()),
    ]
}

/// The form pairs of the request that asks for that delivery NO LONGER, naming only the log
/// type — which is all such a request carries.
fn asked_for_no_longer() -> Vec<(String, String)> {
    let prefix = "LogDeliveryConfigurations.LogDeliveryConfigurationRequest.1";
    vec![
        (format!("{prefix}.LogType"), SLOW_LOG.to_string()),
        (format!("{prefix}.Enabled"), "false".to_string()),
    ]
}

/// The slow-log configuration `reply` reports, as
/// `(LogType, DestinationType, LogGroup, LogFormat, Status)`.
fn configuration(case: &str, reply: &Reply) -> (String, String, String, String, String) {
    let member = |suffix: &str| {
        reply
            .text(suffix)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the cache must report its log-delivery configuration's \
                     {suffix}, got {}",
                    reply.body
                )
            })
            .to_string()
    };
    (
        member("LogDeliveryConfiguration/LogType"),
        member("LogDeliveryConfiguration/DestinationType"),
        member("CloudWatchLogsDetails/LogGroup"),
        member("LogDeliveryConfiguration/LogFormat"),
        member("LogDeliveryConfiguration/Status"),
    )
}

/// The `LogDeliveryConfiguration$Status` `reply` reports for the slow-log configuration, or
/// `None` where the cache carries none at all.
fn delivery_status(reply: &Reply) -> Option<String> {
    reply
        .text("LogDeliveryConfiguration/Status")
        .map(str::to_string)
}

/// The `(stream, message)` pairs the log group holds, read through CloudWatch Logs' own
/// `FilterLogEvents`.
///
/// `pub(crate)` because a second suite that reads what a cache DELIVERED reads it here: the one
/// read of a destination group, so no suite carries a second copy of it
/// (`crate::slow_log_record_names_its_client`, `crate::slow_log_delivery_only_where_configured`).
pub(crate) async fn delivered(
    emulator: &Emulator,
    case: &str,
    log_group: &str,
) -> Vec<(String, String)> {
    let (status, answer) = emulator
        .logs("FilterLogEvents", &json!({ "logGroupName": log_group }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the log group must be readable, got {status} {answer}"
    );
    answer["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|event| {
            Some((
                event["logStreamName"].as_str()?.to_string(),
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Look at the group again until a record naming `key` is there, and answer everything it holds
/// at that point.
///
/// The condition, never a fixed wait: a delivery this emulator makes as the command is executed
/// is in the group by the time the next read answers, and a loaded host may still take longer to
/// get there.
///
/// `pub(crate)` for the reason [`delivered`] is: the one poll a suite of this crate waits for a
/// delivered record with.
pub(crate) async fn awaited_record(
    emulator: &Emulator,
    case: &str,
    log_group: &str,
    key: &str,
) -> Vec<(String, String)> {
    let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let events = delivered(emulator, case, log_group).await;
        if events.iter().any(|(_, message)| message.contains(key)) {
            return events;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: a record of the command on {key:?} must reach {log_group}, got \
             {events:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Read the one marker command of this arm: a read-only command over the key the arm names, so
/// the engine records it and what the group holds can be told apart arm by arm.
///
/// `pub(crate)` for the reason [`delivered`] is: the one read-only command a suite of this crate
/// drives a delivery with.
pub(crate) async fn marker(case: &str, session: &mut Session, key: &str) {
    let answered = command(case, session, &["GETRANGE", key, "0", "-1"]).await;
    assert!(
        matches!(answered, Resp::Bulk(_)),
        "case {case:?}: the marker read of {key:?} must be served, got {answered:?}"
    );
}

/// The members a json-rendered record carries, asserted against the cache that delivered it.
fn assert_json_record(case: &str, message: &str, cluster: &str, node: &str, key: &str) {
    let record: Value = ::serde_json::from_str(message).unwrap_or_else(|error| {
        panic!("case {case:?}: a json-rendered record must be a JSON object, got {error} in {message}")
    });
    assert_eq!(
        (
            record["CacheClusterId"].as_str(),
            record["CacheNodeId"].as_str(),
        ),
        (Some(cluster), Some(node)),
        "case {case:?}: a record names the node that logged the command, got {message}"
    );
    for member in ["Id", "Timestamp", "Duration (us)"] {
        assert!(
            record[member].is_i64(),
            "case {case:?}: a record's {member} must be a number, got {message}"
        );
    }
    let command = record["Command"].as_str().unwrap_or_default();
    assert!(
        command.starts_with("GETRANGE") && command.contains(key),
        "case {case:?}: a record states the command it is of, got {message}"
    );
}

/// The same, for a text-rendered record: the same fields in the same order, one line, with the
/// command the only quoted one.
fn assert_text_record(case: &str, message: &str, cluster: &str, node: &str, key: &str) {
    let fields: Vec<&str> = message.splitn(6, ' ').collect();
    assert!(
        fields.len() >= 6,
        "case {case:?}: a text-rendered record carries the node, the entry's id, its instant, \
         its duration and the command, got {message}"
    );
    assert_eq!(
        (fields[0], fields[1]),
        (cluster, node),
        "case {case:?}: a record names the node that logged the command, got {message}"
    );
    for (at, what) in [(2, "id"), (3, "instant"), (4, "duration")] {
        assert!(
            fields[at].parse::<i64>().is_ok(),
            "case {case:?}: a record's {what} must be a number, got {message}"
        );
    }
    assert!(
        message.contains(&format!("\"GETRANGE {key} 0 -1\"")),
        "case {case:?}: a record quotes the command it is of, got {message}"
    );
}

#[tokio::test]
async fn a_slow_log_delivery_carries_its_records_into_the_group_until_it_is_withdrawn() {
    let emulator = Emulator::with_logs();
    for row in ROWS {
        let case = row.case;
        // The destination is the ACCOUNT's resource: it is created where CloudWatch Logs holds
        // it, which is also where everything below is read back from.
        let (created_group, answer) = emulator
            .logs("CreateLogGroup", &json!({ "logGroupName": row.log_group }))
            .await;
        assert_eq!(
            created_group, 200,
            "case {case:?}: the destination log group must be created, got {created_group} \
             {answer}"
        );
        let parameters = recording_parameter_group(&emulator, row.cluster, EVERY_COMMAND, DEPTH)
            .await;
        let mut request = cluster_create_params(
            row.cluster,
            &[
                ("Engine", "redis"),
                ("NumCacheNodes", "1"),
                ("CacheParameterGroupName", &parameters),
            ],
        );
        request.extend(asked_for(row.log_group, row.log_format));
        let created = emulator.call("CreateCacheCluster", &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the cluster must be created, got {} {}",
            created.status, created.body
        );
        assert_eq!(
            (
                created.text("CacheClusterStatus"),
                delivery_status(&created).as_deref()
            ),
            (
                Some(state::STATUS_CREATING),
                Some(state::log_delivery::LOG_DELIVERY_STATUS_ENABLING)
            ),
            "case {case:?}: the create answers the cache being created beside the delivery \
             being set up, got {}",
            created.body
        );

        // ONE wait for the two spans that create opened: the first body that answers the
        // cache's settled status answers the delivery's settled status too.
        let settled = poll_until(
            &emulator,
            REGION,
            case,
            "the cluster reporting the status the clock owes it",
            "DescribeCacheClusters",
            &params(&[
                ("CacheClusterId", row.cluster),
                ("ShowCacheNodeInfo", "true"),
            ]),
            |reply| reply.text("CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
        )
        .await;
        assert_eq!(
            configuration(case, &settled),
            (
                SLOW_LOG.to_string(),
                CLOUDWATCH_LOGS.to_string(),
                row.log_group.to_string(),
                row.log_format.to_string(),
                state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE.to_string(),
            ),
            "case {case:?}: the body that reports the cache available must report the delivery \
             it was asked for, carrying, got {}",
            settled.body
        );
        let node = settled
            .text("CacheNodes/CacheNode/CacheNodeId")
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the cache must report its node, got {}",
                    settled.body
                )
            })
            .to_string();
        let (address, port) = endpoint_of(
            &settled,
            "CacheNodes/CacheNode/Endpoint/Address",
            "CacheNodes/CacheNode/Endpoint/Port",
            case,
        );
        let mut session = open_in_vpc(&emulator, case, &address, &port).await;

        for arm in ARMS {
            let arm_case = format!("{case} {}", arm.what);
            match arm.change {
                // The arm that resumes the stream asks for the delivery again, with the whole
                // request a client turns one on with, and waits for the status the clock owes
                // it; the first arm is the delivery the create already asked for.
                Change::AskedForAgain => {
                    let mut again = params(&[
                        ("CacheClusterId", row.cluster),
                        ("ApplyImmediately", "true"),
                    ]);
                    again.extend(asked_for(row.log_group, row.log_format));
                    let modified = emulator.call("ModifyCacheCluster", &again).await;
                    assert_eq!(
                        modified.status, 200,
                        "case {arm_case:?}: the delivery must be asked for again, got {} {}",
                        modified.status, modified.body
                    );
                    let resumed = poll_until(
                        &emulator,
                        REGION,
                        &arm_case,
                        "the delivery asked for again reaching the status the clock owes it",
                        "DescribeCacheClusters",
                        &params(&[("CacheClusterId", row.cluster)]),
                        |reply| {
                            delivery_status(reply).as_deref()
                                == Some(state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE)
                        },
                    )
                    .await;
                    assert_eq!(
                        resumed.text("CloudWatchLogsDetails/LogGroup"),
                        Some(row.log_group),
                        "case {arm_case:?}: the delivery asked for again names the group it was \
                         asked for, got {}",
                        resumed.body
                    );
                }
                Change::Nothing => {}
                // The arm that withdraws it names only the log type, which is all such a
                // request carries, and the answer to that call already reports the delivery
                // off `active` — nothing is waited for.
                Change::AskedForNoLonger => {
                    let mut off = params(&[
                        ("CacheClusterId", row.cluster),
                        ("ApplyImmediately", "true"),
                    ]);
                    off.extend(asked_for_no_longer());
                    let modified = emulator.call("ModifyCacheCluster", &off).await;
                    assert_eq!(
                        modified.status, 200,
                        "case {arm_case:?}: the delivery must be asked for no longer, got {} {}",
                        modified.status, modified.body
                    );
                    assert_eq!(
                        delivery_status(&modified).as_deref(),
                        Some(state::log_delivery::LOG_DELIVERY_STATUS_DISABLING),
                        "case {arm_case:?}: the call that withdraws a delivery answers it being \
                         withdrawn, got {}",
                        modified.body
                    );
                }
            }
            marker(&arm_case, &mut session, arm.key).await;
        }

        // What reached the destination: the arms whose delivery was carrying, and nothing of
        // the arm it had been asked for no longer. The last arm's record is waited for, so the
        // absence of the withheld one is read from the same answer rather than from a window
        // nothing had arrived in yet.
        let events = awaited_record(&emulator, case, row.log_group, "marker-resumed").await;
        for arm in ARMS {
            let carried: Vec<&String> = events
                .iter()
                .filter(|(_, message)| message.contains(arm.key))
                .map(|(_, message)| message)
                .collect();
            assert_eq!(
                !carried.is_empty(),
                arm.delivered,
                "case {case:?} {}: a record of the marker on {:?} must{} be in {}, got {events:?}",
                arm.what,
                arm.key,
                if arm.delivered { "" } else { " not" },
                row.log_group
            );
            let Some(message) = carried.first() else {
                continue;
            };
            assert!(
                events
                    .iter()
                    .any(|(stream, held)| held == *message && stream == row.cluster),
                "case {case:?} {}: a record is written to the stream of the node that logged \
                 it, got {events:?}",
                arm.what
            );
            match row.log_format {
                "json" => assert_json_record(case, message, row.cluster, &node, arm.key),
                _ => assert_text_record(case, message, row.cluster, &node, arm.key),
            }
        }

        // The engine went on RECORDING through every arm: what a withdrawn delivery stops is
        // the delivery, not the slow log the cache keeps.
        let entries = recorded(case, &mut session).await;
        for arm in ARMS {
            assert!(
                entries
                    .iter()
                    .any(|arguments| arguments.get(1).map(String::as_str) == Some(arm.key)),
                "case {case:?} {}: the engine records the command whatever its delivery does, \
                 got {entries:?}",
                arm.what
            );
        }
    }
}
