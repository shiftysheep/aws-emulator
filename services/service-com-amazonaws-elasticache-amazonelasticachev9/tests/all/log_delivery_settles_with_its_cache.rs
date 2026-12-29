// SPDX-License-Identifier: CC0-1.0

//! WHEN a cache and the log-delivery configurations it carries reach their settled statuses,
//! relative to each other.
//!
//! RULE: the span the clock owes a log-delivery configuration runs from the CALL THAT ASKED
//! for it, concurrently with every other span that call opened — so one report judges a cache
//! and the configurations it carries against the SAME instant, and the first report that
//! answers the cache's own settled `CacheClusterStatus` answers that configuration's settled
//! `LogDeliveryConfiguration$Status` in the same body. A client that stands a cache up with a
//! delivery, or turns one off and on again, therefore waits ONE span per call it made and
//! never one span per member it polls.
//!
//! The configuration's own span is the done-in-call one, because its status gates no call of
//! this service (`crate::log_delivery_settles_on_the_first_report`), so it settles no LATER
//! than its cache and in practice on the report before it. What this suite pins is the half
//! that matters to a client either way: the body that answers the cache settled answers the
//! configuration settled too, so polling the cache out is the only wait there is.
//!
//! Why this is a suite of its own: a configuration whose span began only once its cache had
//! settled would still reach `active` — every status this service reports would look right —
//! while costing a client that polls both members a second wait it cannot see the reason for.
//! What is pinned here is the ORDER, which no status on its own shows:
//! `crate::log_delivery_withdrawal_window` pins which status each change puts a configuration
//! in and what the clock settles it at, and
//! `crate::report_converges_without_a_poll_interval` pins that a report neither waits for a
//! change nor hides the phase before it; neither says anything about the two spans being one.
//!
//! Nothing here waits a fixed span: each stage is reached by looking again until the condition
//! holds, under the harness's generous deadline ([`poll_until`]).

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::create_available_cluster;
use crate::harness::{params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE};

/// The log types `LogDeliveryConfigurationRequest$LogType` takes
/// (`smithy_query(query="shape", shape="LogType")`: `slow-log | engine-log`).
const SLOW_LOG: &str = "slow-log";
/// See [`SLOW_LOG`].
const ENGINE_LOG: &str = "engine-log";

/// The `DestinationType`s a configuration names
/// (`smithy_query(query="shape", shape="DestinationType")`:
/// `cloudwatch-logs | kinesis-firehose`).
const CLOUDWATCH: &str = "cloudwatch-logs";
/// See [`CLOUDWATCH`].
const FIREHOSE: &str = "kinesis-firehose";

/// The form pairs one `LogDeliveryConfigurationRequest` is sent as: the log type, whether it
/// is asked for at all, and — for one that is — the destination it names.
fn delivery(
    log_type: &str,
    destination: Option<(&str, Option<&str>)>,
) -> Vec<(String, String)> {
    let prefix = "LogDeliveryConfigurations.LogDeliveryConfigurationRequest.1";
    let mut pairs = vec![
        (format!("{prefix}.LogType"), log_type.to_string()),
        (
            format!("{prefix}.Enabled"),
            destination.is_some().to_string(),
        ),
    ];
    if let Some((destination, log_group)) = destination {
        pairs.push((
            format!("{prefix}.DestinationType"),
            destination.to_string(),
        ));
        if let Some(log_group) = log_group {
            pairs.push((
                format!("{prefix}.DestinationDetails.CloudWatchLogsDetails.LogGroup"),
                log_group.to_string(),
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

/// Read the cluster back until it answers `available`, and answer with THAT reply — the first
/// report of this cache that carries its settled status, which is the body the configuration's
/// settled status has to be in too.
async fn first_available_report(emulator: &Emulator, case: &str, cluster: &str) -> Reply {
    poll_until(
        emulator,
        REGION,
        case,
        "the cluster reporting the status the clock owes it",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", cluster)]),
        |reply| reply.text("CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
    )
    .await
}

/// One row of the create table: the delivery a cache is CREATED with, and what the clock
/// settles it at.
struct Created {
    case: &'static str,
    cluster: &'static str,
    log_type: &'static str,
    /// The destination the configuration names, as `(DestinationType, LogGroup)`.
    destination: (&'static str, Option<&'static str>),
    /// The `LogDeliveryConfiguration$Status` the clock owes that configuration.
    settles_at: &'static str,
}

/// The rows span what the rule generalises over: WHICH log type the configuration is of, and
/// WHICH destination it names — one this service holds no view of, so there is nothing to
/// resolve and the configuration settles `active`, and a CloudWatch Logs group the owning
/// service does not hold, so it settles `error`. Both are settled statuses a client polls
/// out of the transient one, and each must be reported in the body that reports the cache
/// settled.
const CREATED: &[Created] = &[
    Created {
        case: "a slow log delivered to a stream this service resolves nothing against",
        cluster: "lds-slow-stream",
        log_type: SLOW_LOG,
        destination: (FIREHOSE, None),
        settles_at: state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE,
    },
    Created {
        case: "an engine log delivered to a stream this service resolves nothing against",
        cluster: "lds-engine-stream",
        log_type: ENGINE_LOG,
        destination: (FIREHOSE, None),
        settles_at: state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE,
    },
    Created {
        case: "a slow log delivered to a log group CloudWatch Logs does not hold",
        cluster: "lds-slow-missing-group",
        log_type: SLOW_LOG,
        destination: (CLOUDWATCH, Some("/aws/elasticache/lds-no-such-group")),
        settles_at: state::log_delivery::LOG_DELIVERY_STATUS_ERROR,
    },
];

#[tokio::test]
async fn a_cache_and_the_delivery_it_was_created_with_settle_in_one_body() {
    let emulator = Emulator::new();
    for row in CREATED {
        let case = row.case;
        let mut request = params(&[
            ("CacheClusterId", row.cluster),
            ("Engine", "redis"),
            ("CacheNodeType", TEST_NODE_TYPE),
            ("NumCacheNodes", "1"),
        ]);
        let (destination, log_group) = row.destination;
        request.extend(delivery(row.log_type, Some((destination, log_group))));
        let created = emulator.call("CreateCacheCluster", &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} {}",
            created.status, created.body
        );
        // Both spans are open, and the call that opened them answers with both transient
        // statuses: the cache being created, and the delivery being set up.
        assert_eq!(
            (
                created.text("CacheClusterStatus"),
                configurations(&created)
                    .first()
                    .map(|(log_type, status)| (log_type.clone(), status.clone())),
            ),
            (
                Some(state::STATUS_CREATING),
                Some((
                    row.log_type.to_string(),
                    state::log_delivery::LOG_DELIVERY_STATUS_ENABLING.to_string(),
                )),
            ),
            "case {case:?}: the create must answer the cache being created beside the \
             delivery being set up, got {}",
            created.body
        );

        // And the FIRST report that answers the cache settled answers the delivery settled
        // in the same body: one call, one span, whatever a client polls for.
        let settled = first_available_report(&emulator, case, row.cluster).await;
        assert_eq!(
            configurations(&settled),
            vec![(row.log_type.to_string(), row.settles_at.to_string())],
            "case {case:?}: the body that reports the cache {:?} must report the delivery \
             {:?}, got {}",
            state::STATUS_AVAILABLE,
            row.settles_at,
            settled.body
        );
    }
}

/// One arm of the flow a client of a vended log delivery drives: what it asks for, the
/// transient status that ask puts the configuration in, and what the clock settles it at —
/// `None` where what the clock owes it is to be taken out of the cache's list.
struct Arm {
    case: &'static str,
    /// The destination asked for, and `None` to ask for that log type no longer.
    asks_for: Option<&'static str>,
    transient: &'static str,
    settles_at: Option<&'static str>,
}

/// The arms span the directions a change to one log type goes: asked for, asked for no
/// longer, and asked for again — the flow a client that wires a cache's slow log into a
/// destination and then suspends and resumes it drives.
const ARMS: &[Arm] = &[
    Arm {
        case: "the delivery asked for",
        asks_for: Some(FIREHOSE),
        transient: state::log_delivery::LOG_DELIVERY_STATUS_ENABLING,
        settles_at: Some(state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE),
    },
    Arm {
        case: "the delivery asked for no longer",
        asks_for: None,
        transient: state::log_delivery::LOG_DELIVERY_STATUS_DISABLING,
        settles_at: None,
    },
    Arm {
        case: "the delivery asked for again",
        asks_for: Some(FIREHOSE),
        transient: state::log_delivery::LOG_DELIVERY_STATUS_ENABLING,
        settles_at: Some(state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE),
    },
];

#[tokio::test]
async fn every_arm_of_a_suspend_and_resume_flow_settles_with_the_cache_it_changed() {
    let emulator = Emulator::new();
    let cluster = "lds-arms";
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
        let case = arm.case;
        let mut request = params(&[("CacheClusterId", cluster), ("ApplyImmediately", "true")]);
        request.extend(delivery(SLOW_LOG, arm.asks_for.map(|named| (named, None))));
        let changed = emulator.call("ModifyCacheCluster", &request).await;
        assert_eq!(
            changed.status, 200,
            "case {case:?}: the change must be served, got {} {}",
            changed.status, changed.body
        );
        // The change is work this service does, so the cache is reported transient too — and
        // the configuration carries the status this ask put it in.
        assert_eq!(
            (
                changed.text("CacheClusterStatus"),
                configurations(&changed),
            ),
            (
                Some(state::STATUS_MODIFYING),
                vec![(SLOW_LOG.to_string(), arm.transient.to_string())],
            ),
            "case {case:?}: the change must answer the cache being changed beside the \
             delivery in {:?}, got {}",
            arm.transient,
            changed.body
        );

        // One span for the whole arm: the first report that answers the cache available again
        // answers what the clock owed this arm's configuration in the same body — the settled
        // status, or nothing at all for the ask that withdrew it.
        let settled = first_available_report(&emulator, case, cluster).await;
        let expected: Vec<(String, String)> = arm
            .settles_at
            .map(|status| vec![(SLOW_LOG.to_string(), status.to_string())])
            .unwrap_or_default();
        assert_eq!(
            configurations(&settled),
            expected,
            "case {case:?}: the body that reports the cache {:?} must report {expected:?}, \
             got {}",
            state::STATUS_AVAILABLE,
            settled.body
        );
    }
}
