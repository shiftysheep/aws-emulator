// SPDX-License-Identifier: CC0-1.0

//! WHEN the clock owes a cache's LOG-DELIVERY configuration its settled status: from the call
//! that asked for the change, so the client's FIRST report answers it.
//!
//! RULE: a transient phase is held past the call that opened it only where the refusals that
//! phase carries have to stay reachable — a cache's own `CacheClusterStatus`, which every
//! lifecycle state gate of this service reads. A `LogDeliveryConfiguration$Status` gates
//! nothing: no operation refuses a call because a configuration is being set up, changed or
//! withdrawn, and the only work its settled status stands for is resolving the destination it
//! names in the service that owns that destination. So the settled outcome is owed from the
//! call that answered the change: that call still reports the transient status it put the
//! configuration in (`enabling`, `modifying`, `disabling`), and the NEXT report — a client's
//! first poll, whatever its cadence — reports the configuration as it then stands, settled at a
//! status or taken out of the cache's list.
//!
//! Why that matters to a client: a vended-delivery flow is a RUN of such calls (ask for a
//! delivery, turn it off, ask for it again), and a client polls after each of them. A phase held
//! past the call for work this service has nothing left to do about costs that client one whole
//! polling interval per arm, for no refusal it could ever observe in return.
//!
//! The rows span what the rule generalises over: WHICH direction the change goes (a log type
//! newly asked for, one already configured re-pointed, one asked for no longer, one asked for
//! again), WHICH log type it names (`slow-log`, `engine-log`), WHICH destination the
//! configuration carries and so which settled outcome that destination resolves to (a Kinesis
//! Data Firehose stream, which this service resolves nothing against and which settles `active`;
//! a CloudWatch Logs group the owning service does not hold, which settles `error`), and WHICH
//! operation made the change (`CreateCacheCluster`, `ModifyCacheCluster`,
//! `CreateReplicationGroup`).
//!
//! Its companions: [`crate::log_delivery_withdrawal_window`] pins WHICH status each change puts
//! a configuration in and what each settles at; [`crate::log_delivery_settles_with_its_cache`]
//! pins that the body reporting a cache settled reports its configurations settled too; and
//! [`crate::report_converges_without_a_poll_interval`] pins the other half of this rule — that
//! the cache's OWN transient phase is still held past the next call, so the state gates it
//! carries stay reachable. Nothing here waits for a span: every assertion is about the report
//! taken straight after a call.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::create_available_cluster;
use crate::harness::{params, Emulator, Reply, TEST_NODE_TYPE};

/// The log types `LogDeliveryConfigurationRequest$LogType` takes
/// (`smithy_query(query="shape", shape="LogType")`: `slow-log | engine-log`).
const SLOW_LOG: &str = "slow-log";
/// See [`SLOW_LOG`].
const ENGINE_LOG: &str = "engine-log";

/// The `DestinationType`s a configuration names
/// (`smithy_query(query="shape", shape="DestinationType")`:
/// `cloudwatch-logs | kinesis-firehose`).
const FIREHOSE: &str = "kinesis-firehose";
/// See [`FIREHOSE`].
const CLOUDWATCH: &str = "cloudwatch-logs";

/// A CloudWatch Logs log group nothing here creates, so the service that owns log groups holds
/// none by that name and a configuration naming it resolves to the error outcome.
const ABSENT_GROUP: &str = "/aws/elasticache/ldf-no-such-group";

/// The form pairs one `LogDeliveryConfigurationRequest` is sent as: the log type, whether it is
/// asked for at all, and — for one that is — the destination it names.
fn delivery(log_type: &str, destination: Option<&str>) -> Vec<(String, String)> {
    let prefix = "LogDeliveryConfigurations.LogDeliveryConfigurationRequest.1";
    let mut pairs = vec![
        (format!("{prefix}.LogType"), log_type.to_string()),
        (
            format!("{prefix}.Enabled"),
            destination.is_some().to_string(),
        ),
    ];
    if let Some(destination) = destination {
        pairs.push((format!("{prefix}.DestinationType"), destination.to_string()));
        if destination == CLOUDWATCH {
            pairs.push((
                format!("{prefix}.DestinationDetails.CloudWatchLogsDetails.LogGroup"),
                ABSENT_GROUP.to_string(),
            ));
        }
        pairs.push((format!("{prefix}.LogFormat"), "json".to_string()));
    }
    pairs
}

/// The `(LogType, Status)` of every configuration `reply` reports, in the order reported.
fn configurations(reply: &Reply) -> Vec<(String, String)> {
    let types = reply.all("LogDeliveryConfiguration/LogType");
    let statuses = reply.all("LogDeliveryConfiguration/Status");
    assert_eq!(
        types.len(),
        statuses.len(),
        "every configuration reports its log type beside its status, got {}",
        reply.body
    );
    types
        .into_iter()
        .zip(statuses)
        .map(|(log_type, status)| (log_type.to_string(), status.to_string()))
        .collect()
}

/// The ONE report a client takes straight after the call it made — never a poll.
async fn first_report(emulator: &Emulator, case: &str, cluster: &str) -> Reply {
    let reply = emulator
        .call(
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", cluster)]),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the report must be served, got {} {}",
        reply.status, reply.body
    );
    reply
}

/// What the clock owes a configuration asking for `destination`: a settled status, or `None`
/// where what it owes is to take the configuration out of the cache's list.
fn settles_at(destination: Option<&str>) -> Option<&'static str> {
    match destination {
        None => None,
        Some(CLOUDWATCH) => Some(state::log_delivery::LOG_DELIVERY_STATUS_ERROR),
        Some(_) => Some(state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE),
    }
}

/// One row of the CREATE table: the delivery a cache is created with.
struct Created {
    case: &'static str,
    cluster: &'static str,
    log_type: &'static str,
    destination: &'static str,
}

/// The rows span the log type the configuration is of and the destination it names, which is
/// what decides the settled outcome the first report has to carry.
const CREATED: &[Created] = &[
    Created {
        case: "a slow log delivered to a stream this service resolves nothing against",
        cluster: "ldf-create-slow-stream",
        log_type: SLOW_LOG,
        destination: FIREHOSE,
    },
    Created {
        case: "an engine log delivered to the same kind of stream",
        cluster: "ldf-create-engine-stream",
        log_type: ENGINE_LOG,
        destination: FIREHOSE,
    },
    Created {
        case: "a slow log delivered to a log group CloudWatch Logs does not hold",
        cluster: "ldf-create-slow-missing-group",
        log_type: SLOW_LOG,
        destination: CLOUDWATCH,
    },
    Created {
        case: "an engine log delivered to a log group CloudWatch Logs does not hold",
        cluster: "ldf-create-engine-missing-group",
        log_type: ENGINE_LOG,
        destination: CLOUDWATCH,
    },
];

#[tokio::test]
async fn the_delivery_a_create_asked_for_is_settled_by_the_first_report() {
    let emulator = Emulator::new();
    for row in CREATED {
        let case = row.case;
        let mut request = params(&[
            ("CacheClusterId", row.cluster),
            ("Engine", "redis"),
            ("CacheNodeType", TEST_NODE_TYPE),
            ("NumCacheNodes", "1"),
        ]);
        request.extend(delivery(row.log_type, Some(row.destination)));
        let created = emulator.call("CreateCacheCluster", &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} {}",
            created.status, created.body
        );
        // The call that asked reports the configuration being set up — the status a client
        // reads off the answer it was given.
        assert_eq!(
            configurations(&created),
            vec![(
                row.log_type.to_string(),
                state::log_delivery::LOG_DELIVERY_STATUS_ENABLING.to_string(),
            )],
            "case {case:?}: the create must report the delivery being set up, got {}",
            created.body
        );

        // And the ONE report taken after it — not a poll, not a wait — answers the settled
        // outcome the destination resolves to.
        let reported = first_report(&emulator, case, row.cluster).await;
        let expected = vec![(
            row.log_type.to_string(),
            settles_at(Some(row.destination))
                .expect("a configuration asked for settles at a status")
                .to_string(),
        )];
        assert_eq!(
            configurations(&reported),
            expected,
            "case {case:?}: the first report must answer {expected:?}, got {}",
            reported.body
        );
    }
}

/// One arm of the flow a client of a vended delivery drives: the destination it asks for —
/// `None` to ask for that log type no longer — and the transient status that ask puts the
/// configuration in.
struct Arm {
    case: &'static str,
    asks_for: Option<&'static str>,
    transient: &'static str,
}

/// The arms span the directions a change to one log type goes, in the order a suspend-and-resume
/// flow drives them: asked for, re-pointed at another destination, asked for no longer, and
/// asked for again.
const ARMS: &[Arm] = &[
    Arm {
        case: "the delivery asked for",
        asks_for: Some(FIREHOSE),
        transient: state::log_delivery::LOG_DELIVERY_STATUS_ENABLING,
    },
    Arm {
        case: "the delivery re-pointed at another destination",
        asks_for: Some(CLOUDWATCH),
        transient: state::log_delivery::LOG_DELIVERY_STATUS_MODIFYING,
    },
    Arm {
        case: "the delivery asked for no longer",
        asks_for: None,
        transient: state::log_delivery::LOG_DELIVERY_STATUS_DISABLING,
    },
    Arm {
        case: "the delivery asked for again",
        asks_for: Some(FIREHOSE),
        transient: state::log_delivery::LOG_DELIVERY_STATUS_ENABLING,
    },
];

#[tokio::test]
async fn every_arm_of_a_suspend_and_resume_flow_is_settled_by_the_first_report() {
    let emulator = Emulator::new();
    for log_type in [SLOW_LOG, ENGINE_LOG] {
        let cluster = match log_type {
            SLOW_LOG => "ldf-arms-slow",
            _ => "ldf-arms-engine",
        };
        create_available_cluster(
            &emulator,
            cluster,
            &[
                ("Engine", "redis"),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("NumCacheNodes", "1"),
            ],
        )
        .await;

        for arm in ARMS {
            let case = format!("{} ({log_type})", arm.case);
            let mut request = params(&[("CacheClusterId", cluster), ("ApplyImmediately", "true")]);
            request.extend(delivery(log_type, arm.asks_for));
            let changed = emulator.call("ModifyCacheCluster", &request).await;
            assert_eq!(
                changed.status, 200,
                "case {case:?}: the change must be served, got {} {}",
                changed.status, changed.body
            );
            assert_eq!(
                configurations(&changed),
                vec![(log_type.to_string(), arm.transient.to_string())],
                "case {case:?}: the change must report the delivery in {:?}, got {}",
                arm.transient,
                changed.body
            );

            // The ONE report after it answers what the clock owed that arm: the settled status,
            // or no configuration at all for the ask that withdrew it.
            let reported = first_report(&emulator, &case, cluster).await;
            let expected: Vec<(String, String)> = settles_at(arm.asks_for)
                .map(|status| vec![(log_type.to_string(), status.to_string())])
                .unwrap_or_default();
            assert_eq!(
                configurations(&reported),
                expected,
                "case {case:?}: the first report must answer {expected:?}, got {}",
                reported.body
            );
        }
    }
}

#[tokio::test]
async fn a_group_s_delivery_is_settled_by_the_first_report_of_the_group() {
    let emulator = Emulator::new();
    let case = "a replication group created with a delivery";
    let group = "ldf-group";
    let mut request = params(&[
        ("ReplicationGroupId", group),
        ("ReplicationGroupDescription", "the delivery under test"),
        ("Engine", "redis"),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("NumCacheClusters", "1"),
    ]);
    request.extend(delivery(SLOW_LOG, Some(FIREHOSE)));
    let created = emulator.call("CreateReplicationGroup", &request).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the group must be created, got {} {}",
        created.status, created.body
    );
    assert_eq!(
        configurations(&created),
        vec![(
            SLOW_LOG.to_string(),
            state::log_delivery::LOG_DELIVERY_STATUS_ENABLING.to_string(),
        )],
        "case {case:?}: the create must report the delivery being set up, got {}",
        created.body
    );

    // The same rule through the group's own reader: one report, and the configuration is
    // settled — whatever the group's own status still is.
    let reported = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", group)]),
        )
        .await;
    assert_eq!(
        reported.status, 200,
        "case {case:?}: the report must be served, got {} {}",
        reported.status, reported.body
    );
    assert_eq!(
        configurations(&reported),
        vec![(
            SLOW_LOG.to_string(),
            state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE.to_string(),
        )],
        "case {case:?}: the first report of the group must answer the delivery settled, got {}",
        reported.body
    );
}
