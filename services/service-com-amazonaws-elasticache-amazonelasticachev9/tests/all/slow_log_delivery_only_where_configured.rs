// SPDX-License-Identifier: CC0-1.0

//! WHERE a cache's slow log goes, and where it does NOT: only the destination a
//! `LogDeliveryConfiguration` of that log type asks for.
//!
//! RULE: a cache delivers an entry of its slow log only where an enabled `slow-log`
//! `LogDeliveryConfiguration` names a destination for it — so a cache that configured no
//! delivery at all, and one whose only configuration is for the OTHER `LogType`, leave every log
//! group of the account untouched however much their engine records, and a cache whose threshold
//! no command reaches has nothing to deliver in the first place. What `slowlog-max-len` bounds is
//! what the LOG KEEPS, not what was delivered: an entry already carried into the destination stays
//! there after the log that recorded it has dropped it.
//!
//! Why this suite is here rather than beside its siblings: whether a log group holds an event at
//! all is CloudWatch Logs', so every row's destination is created and read back through that
//! service's OWN operations over the one shared engine ([`Emulator::with_logs`], the way the
//! assembled emulator mounts the two services) — a group a cache left untouched is only
//! observable there. `crate::slow_log_delivery_into_the_log_group` is the sibling that drives a
//! configured delivery over its three arms and both `LogFormat` values,
//! `crate::slow_log_record_names_its_client` whose connection each record is of, and
//! `crate::cache_slow_log` what the engine records and what `SLOWLOG` answers at all.
//!
//! The rows span what the rule generalises over: WHAT the cache configured (a slow-log delivery
//! to a group, no configuration at all, a configuration for the other log type) crossed with the
//! THRESHOLD its parameter group states (the published bottom of the parameter's range, which
//! records every command, and a value no command of this emulator reaches).
//!
//! Every absence is read at an instant the destination has demonstrably been given the chance to
//! contradict it: a positive control — a command on the cache whose delivery IS carrying — has to
//! reach its own group first. Nothing here waits a fixed span.

use ::serde_json::json;

use crate::cache_data_plane::{command, endpoint_of, open_in_vpc, Resp, Session};
use crate::cache_slow_log::{recorded, recording_parameter_group, EVERY_COMMAND};
use crate::harness::{cluster_create_params, params, poll_until, Emulator, REGION};
use crate::slow_log_delivery_into_the_log_group::{awaited_record, delivered, marker};

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

/// A threshold no command of this emulator reaches: a minute, in microseconds. Nothing waits for
/// it — it is the row showing a command that was not slow has nothing to deliver.
const NO_COMMAND: &str = "60000000";

/// How many entries the log of a row's cache keeps, as its `slowlog-max-len` states: more than any
/// row of the first test sends.
const DEPTH: &str = "1000";

/// What a row's cache asks to be delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Configured {
    /// An enabled `slow-log` configuration naming the row's own log group.
    SlowLog,
    /// No log-delivery configuration at all.
    Nothing,
    /// A configuration for the OTHER log type, which carries no slow-log entry — one of
    /// `LogType`'s own values (`smithy_query(query="shape", shape="LogType")`:
    /// `slow-log | engine-log`).
    EngineLog,
}

/// One row: the cache it stands up, what that cache configured, the threshold its parameter group
/// states, and what the row's own log group must then hold.
struct Row {
    case: &'static str,
    cluster: &'static str,
    configured: Configured,
    threshold: &'static str,
    /// Whether a command of this row is one the engine records at all.
    records: bool,
    /// Whether the record of that command reaches the row's own log group.
    delivered: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a slow-log delivery naming the group",
        cluster: "sldw-configured",
        configured: Configured::SlowLog,
        threshold: EVERY_COMMAND,
        records: true,
        delivered: true,
    },
    Row {
        case: "no log-delivery configuration at all",
        cluster: "sldw-unconfigured",
        configured: Configured::Nothing,
        threshold: EVERY_COMMAND,
        records: true,
        delivered: false,
    },
    Row {
        case: "a configuration for the other log type",
        cluster: "sldw-engine-log",
        configured: Configured::EngineLog,
        threshold: EVERY_COMMAND,
        records: true,
        delivered: false,
    },
    Row {
        case: "a slow-log delivery and a threshold no command reaches",
        cluster: "sldw-high-threshold",
        configured: Configured::SlowLog,
        threshold: NO_COMMAND,
        records: false,
        delivered: false,
    },
];

impl Row {
    /// The log group this row's configuration names, created through CloudWatch Logs itself —
    /// one per row, so what a row's cache delivered is read apart from every other row's.
    fn log_group(&self) -> String {
        format!("/aws/elasticache/{}", self.cluster)
    }

    /// The log-delivery form pairs the row's `CreateCacheCluster` carries.
    fn delivery_params(&self) -> Vec<(String, String)> {
        let log_type = match self.configured {
            Configured::Nothing => return Vec::new(),
            Configured::SlowLog => state::slow_log::LOG_TYPE,
            Configured::EngineLog => "engine-log",
        };
        let prefix = "LogDeliveryConfigurations.LogDeliveryConfigurationRequest.1";
        vec![
            (format!("{prefix}.LogType"), log_type.to_string()),
            (format!("{prefix}.Enabled"), "true".to_string()),
            (
                format!("{prefix}.DestinationType"),
                state::slow_log::CLOUDWATCH_LOGS_DESTINATION.to_string(),
            ),
            (
                format!("{prefix}.DestinationDetails.CloudWatchLogsDetails.LogGroup"),
                self.log_group(),
            ),
            (
                format!("{prefix}.LogFormat"),
                state::slow_log::JSON_LOG_FORMAT.to_string(),
            ),
        ]
    }
}

/// Create `log_group` through CloudWatch Logs' own `CreateLogGroup`, so a group a cache leaves
/// untouched is a group that EXISTS and holds nothing.
async fn log_group(emulator: &Emulator, case: &str, log_group: &str) {
    let (status, answer) = emulator
        .logs("CreateLogGroup", &json!({ "logGroupName": log_group }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the destination log group must be created, got {status} {answer}"
    );
}

/// The messages `log_group` holds, read through the one reader of a destination group this crate
/// has ([`crate::slow_log_delivery_into_the_log_group::delivered`]).
async fn messages(emulator: &Emulator, case: &str, group: &str) -> Vec<String> {
    delivered(emulator, case, group)
        .await
        .into_iter()
        .map(|(_stream, message)| message)
        .collect()
}

/// Stand the row's cache up — its log group, its parameter group and the cluster itself — and
/// answer a RESP session on the node endpoint it published once the clock has carried it to
/// `available`.
async fn driven_cache(emulator: &Emulator, row: &Row, depth: &str) -> Session {
    log_group(emulator, row.case, &row.log_group()).await;
    let parameters = recording_parameter_group(emulator, row.cluster, row.threshold, depth).await;
    let mut request = cluster_create_params(
        row.cluster,
        &[
            ("Engine", "redis"),
            ("NumCacheNodes", "1"),
            ("CacheParameterGroupName", &parameters),
        ],
    );
    request.extend(row.delivery_params());
    let created = emulator.call("CreateCacheCluster", &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: the cluster must be created, got {} {}",
        row.case, created.status, created.body
    );
    let settled = poll_until(
        emulator,
        REGION,
        row.case,
        "the cluster reporting the status the clock owes it",
        "DescribeCacheClusters",
        &params(&[
            ("CacheClusterId", row.cluster),
            ("ShowCacheNodeInfo", "true"),
        ]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some("available"),
    )
    .await;
    let (address, port) = endpoint_of(
        &settled,
        "CacheNodes/CacheNode/Endpoint/Address",
        "CacheNodes/CacheNode/Endpoint/Port",
        row.case,
    );
    open_in_vpc(emulator, row.case, &address, &port).await
}

#[tokio::test]
async fn a_cache_delivers_its_slow_log_only_where_a_configuration_asks_for_it() {
    let emulator = Emulator::with_logs();
    // The CONTROL: the row whose delivery is carrying. Its session is kept open, because every
    // absence below is read only once a command of this cache has reached its own group — so
    // "nothing arrived" can never pass because nothing was delivering at all.
    let control = &ROWS[0];
    let mut control_session = driven_cache(&emulator, control, DEPTH).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let key = format!("marker-of-{}", row.cluster);
        let mut session = match index {
            0 => None,
            _ => Some(driven_cache(&emulator, row, DEPTH).await),
        };
        let driven = session.as_mut().unwrap_or(&mut control_session);
        marker(case, driven, &key).await;
        assert_eq!(
            recorded(case, driven)
                .await
                .iter()
                .any(|arguments| arguments.get(1).map(String::as_str) == Some(key.as_str())),
            row.records,
            "case {case:?}: the engine records the command exactly while its threshold makes it \
             slow (expected {})",
            row.records
        );

        match row.delivered {
            true => {
                awaited_record(&emulator, case, &row.log_group(), &key).await;
            }
            false => {
                // The positive control first: a command of the carrying cache has to reach ITS
                // group before this row's group is read as empty.
                let control_key = format!("control-after-{}", row.cluster);
                marker(case, &mut control_session, &control_key).await;
                awaited_record(&emulator, case, &control.log_group(), &control_key).await;
                let held = messages(&emulator, case, &row.log_group()).await;
                assert!(
                    !held.iter().any(|message| message.contains(&key)),
                    "case {case:?}: no record of the command on {key:?} may reach {}, got \
                     {held:?}",
                    row.log_group()
                );
            }
        }
    }
}

/// The DEPTH axis: `slowlog-max-len` bounds what the log KEEPS and bounds the delivery not at all
/// — every entry the engine recorded was delivered as it was recorded, and stays in the
/// destination after the log has dropped it.
#[tokio::test]
async fn the_depth_parameter_bounds_what_the_slow_log_keeps_and_not_what_was_delivered() {
    /// How many entries the log of this cache keeps, which is fewer than the commands below.
    const KEPT: usize = 2;

    let emulator = Emulator::with_logs();
    let row = Row {
        case: "a log two entries deep",
        cluster: "sldw-depth",
        configured: Configured::SlowLog,
        threshold: EVERY_COMMAND,
        records: true,
        delivered: true,
    };
    let case = row.case;
    let mut session = driven_cache(&emulator, &row, &KEPT.to_string()).await;

    let keys: Vec<String> = (1..=5).map(|index| format!("depth-{index}")).collect();
    for key in &keys {
        assert_eq!(
            command(case, &mut session, &["SET", key, "kept"]).await,
            Resp::Status("OK".to_string()),
            "case {case:?}: the cache must take the write of {key}"
        );
    }

    let entries = recorded(case, &mut session).await;
    assert_eq!(
        entries.len(),
        KEPT,
        "case {case:?}: the log keeps what its depth parameter states, got {entries:?}"
    );
    assert_eq!(
        entries.first().and_then(|arguments| arguments.get(1)),
        keys.last(),
        "case {case:?}: the newest entry is the last command executed, got {entries:?}"
    );

    // Every write reached the destination all the same: the depth bounds the log, not the
    // delivery. The LAST key is waited for; the earlier ones are read from the same answer.
    awaited_record(
        &emulator,
        case,
        &row.log_group(),
        keys.last().expect("the row writes keys"),
    )
    .await;
    let held = messages(&emulator, case, &row.log_group()).await;
    for key in &keys {
        let written = format!("SET {key} kept");
        assert!(
            held.iter().any(|message| message.contains(&written)),
            "case {case:?}: the record of {key} must be in {}, got {held:?}",
            row.log_group()
        );
    }
}
