// SPDX-License-Identifier: CC0-1.0

//! WHO a delivered slow-log record names as the client that issued the command.
//!
//! RULE: a record a cache delivers for one entry of its slow log describes the CONNECTION that
//! issued that command — the address that client reached the cache from, as the client stated it
//! when it opened the connection, and the name that connection's own `CLIENT SETNAME` gave it.
//! So two clients of one cache are told apart by their own records, a client that named itself is
//! named in them, and a connection whose client this server is told nothing about is given no
//! other client's address and no name it never set.
//!
//! Why it matters, and why it is this suite's whole subject: a record is only a DELIVERED record
//! if it came from the connection that ran the command. A record carrying any other client's
//! address — or one carrying an address when nothing stated one — would be a record authored
//! around the command text, which is what a reader of the slow log cannot tell apart from the
//! real thing without this rule holding.
//!
//! The rows span what the rule generalises over: the POSITION the client is in — one inside the
//! cache's own VPC that states the private address its traffic reaches the cache from (the
//! vantage point an ElastiCache endpoint is reached from, which is what the code this emulator
//! runs there opens a connection from), a SECOND such client at another address, and a client
//! this server is told nothing about, which is what a connection the core accepted on the cache's
//! own socket is (`vendor/server/src/listeners.rs` hands a handler a byte stream rather than a
//! peer) — crossed with whether that connection NAMED itself with `CLIENT SETNAME`.
//!
//! The delivered records are read back through CloudWatch Logs' OWN `FilterLogEvents`, because a
//! log group is that service's resource and a record that never reached its store cannot pass
//! here; `crate::slow_log_delivery_into_the_log_group` is the sibling that pins WHICH records
//! follow a configuration into the group and `crate::cache_slow_log` what the engine records at
//! all. What only this suite asserts is whose connection each record is of.
//!
//! Nothing here waits a fixed span: every stage is reached by looking again until the condition
//! holds, under the harness's generous deadline.

use ::std::net::SocketAddr;

use ::serde_json::{json, Value};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, endpoint_of, open, open_in_vpc_from, Resp, Session};
use crate::cache_slow_log::{recording_parameter_group, EVERY_COMMAND};
use crate::harness::{params, poll_until, Emulator, LOOK_AGAIN_AFTER, REGION, SETTLE_DEADLINE};
use crate::slow_log_delivery_into_the_log_group::{asked_for, delivered as delivered_messages};

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

/// The cache subnet group the cluster of this suite sits in, which is what places it in the
/// account's VPC.
const SUBNET_GROUP: &str = "record-client-subnets";

/// The security group the cluster carries, and the port its engine accepts connections on — the
/// port the inbound rule admitting this suite's clients names.
const SECURITY_GROUP: &str = "record-client-cache";
/// See [`SECURITY_GROUP`].
const CACHE_PORT: i32 = 6379;

/// The cluster, its parameter group and the log group its slow-log configuration delivers into.
const CLUSTER: &str = "record-client-cluster";
/// See [`CLUSTER`].
const LOG_GROUP: &str = "/aws/elasticache/record-client";

/// How many entries the cache's slow log keeps, as its `slowlog-max-len` states: more than the
/// rows below send, so every row's command is still recorded when the group is read.
const DEPTH: &str = "1000";

/// The `LogFormat` the configuration names, one of that member's own values
/// (`smithy_query(query="shape", shape="LogFormat")`: `text | json`) — the rendering that carries
/// each field of a record as a member of its own, which is what a reader of `ClientAddress` and
/// `ClientName` reads.
const JSON_FORMAT: &str = "json";

/// One row: the position its client is in, the name that connection gives itself, the key its
/// marker command reads, and the `ClientAddress` the record of that command must carry.
struct Row {
    case: &'static str,
    /// The address the client STATES its traffic reaches the cache from, and `None` for a client
    /// of this machine's own socket, which states none.
    from: Option<&'static str>,
    /// What the connection calls itself with `CLIENT SETNAME`, and `None` for one that names
    /// itself not at all.
    named: Option<&'static str>,
    /// The key this row's marker command reads, so the records in the group tell the rows apart.
    key: &'static str,
}

/// The ephemeral port each stated address is stated with — the port half of the pair the engine
/// reports for a client, which is the client's own and not the cache's.
const CLIENT_PORT: u16 = 49_152;

const ROWS: &[Row] = &[
    Row {
        case: "a client inside the cache's VPC that names itself",
        from: Some("10.42.1.11"),
        named: Some("the-first-client"),
        key: "record-client-first",
    },
    Row {
        case: "a second client inside the VPC, at another address, naming itself not at all",
        from: Some("10.42.1.12"),
        named: None,
        key: "record-client-second",
    },
    Row {
        case: "a client of this machine's own socket, whose peer this server is not told",
        from: None,
        named: None,
        key: "record-client-unnamed",
    },
];

/// The address `row` states, as a stated source: the address with [`CLIENT_PORT`].
fn stated(row: &Row) -> Option<SocketAddr> {
    let address = row.from?;
    Some(SocketAddr::new(
        address
            .parse()
            .unwrap_or_else(|error| panic!("{address} is an address: {error}")),
        CLIENT_PORT,
    ))
}

/// The `ClientAddress` the record of `row`'s command must carry, for a client that STATED the
/// address it reaches the cache from: the pair it stated, verbatim.
///
/// `None` for the client that stated none. Nothing here states what the record must carry for
/// that one: the engine renders a peer it cannot name as it renders one, and whether such a
/// client should be named at all is the open report on the CONTENT of a delivered record. What
/// this suite holds it to is the invariant below — it carries no OTHER client's address.
fn expected_address(row: &Row) -> Option<String> {
    stated(row).map(|from| from.to_string())
}

/// Create the log group, the cache subnet group, the security group that admits this suite's
/// clients and the cluster itself — and answer the node endpoint the cluster publishes once the
/// clock has carried it to `available`: `(address, port)`.
async fn served_cache(emulator: &Emulator) -> (String, String) {
    let (created_group, answer) = emulator
        .logs("CreateLogGroup", &json!({ "logGroupName": LOG_GROUP }))
        .await;
    assert_eq!(
        created_group, 200,
        "setup: the destination log group must be created, got {created_group} {answer}"
    );
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets this suite's cache sits in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
    // The gate on WHO reaches the cache is its own security groups'
    // (`crate::cache_endpoint_security_group_gate` is what pins that rule): this suite is about
    // the NAME a record carries, so every row's client is admitted by one rule on the engine's
    // own port.
    let group = emulator.security_group_named(SECURITY_GROUP).await;
    emulator
        .authorize_ingress(
            &group,
            Emulator::ingress_permission(
                "tcp",
                Some((CACHE_PORT, CACHE_PORT)),
                Some("0.0.0.0/0"),
                None,
            ),
        )
        .await;
    let parameters = recording_parameter_group(emulator, CLUSTER, EVERY_COMMAND, DEPTH).await;
    let mut request = params(&[
        ("CacheClusterId", CLUSTER),
        ("Engine", "redis"),
        ("CacheNodeType", "cache.t3.micro"),
        ("NumCacheNodes", "1"),
        ("Port", &CACHE_PORT.to_string()),
        ("CacheSubnetGroupName", SUBNET_GROUP),
        ("SecurityGroupIds.SecurityGroupId.1", &group),
        ("CacheParameterGroupName", &parameters),
    ]);
    request.extend(asked_for(LOG_GROUP, JSON_FORMAT));
    let created = emulator.call("CreateCacheCluster", &request).await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheCluster must answer 200, got {} {}",
        created.status, created.body
    );
    let settled = poll_until(
        emulator,
        REGION,
        CLUSTER,
        "the cluster reporting the status the clock owes it",
        "DescribeCacheClusters",
        &params(&[("CacheClusterId", CLUSTER), ("ShowCacheNodeInfo", "true")]),
        |reply| reply.text("CacheCluster/CacheClusterStatus") == Some("available"),
    )
    .await;
    assert_eq!(
        settled.text("LogDeliveryConfiguration/Status"),
        Some(state::log_delivery::LOG_DELIVERY_STATUS_ACTIVE),
        "setup: the body that reports the cache available must report the delivery carrying, got \
         {}",
        settled.body
    );
    endpoint_of(
        &settled,
        "CacheNodes/CacheNode/Endpoint/Address",
        "CacheNodes/CacheNode/Endpoint/Port",
        CLUSTER,
    )
}

/// Open the connection `row` is issued over: one through the register of the planes this emulator
/// serves, stating the address the client reaches the cache from, for a client inside the VPC, and
/// one over an ordinary socket of this machine for the client that states none.
async fn session_for(emulator: &Emulator, row: &Row, address: &str, port: &str) -> Session {
    match row.from {
        Some(_stated) => open_in_vpc_from(emulator, row.case, address, port, stated(row)).await,
        None => open(row.case, address, port).await,
    }
}

/// The records the log group holds, parsed as the configuration's `json` `LogFormat` renders them
/// — read through the one reader of a destination group this crate has
/// ([`crate::slow_log_delivery_into_the_log_group::delivered`]).
async fn delivered(emulator: &Emulator, case: &str) -> Vec<Value> {
    delivered_messages(emulator, case, LOG_GROUP)
        .await
        .iter()
        .map(|(_stream, message)| {
            ::serde_json::from_str(message).unwrap_or_else(|error| {
                panic!("a record delivered as JSON parses as one, got {error} in {message}")
            })
        })
        .collect()
}

/// Look at the group again until it holds a record of the command on `key`, and answer everything
/// it holds at that point.
async fn awaited(emulator: &Emulator, case: &str, key: &str) -> Vec<Value> {
    let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let records = delivered(emulator, case).await;
        if records
            .iter()
            .any(|record| names_the_key(record, key).is_some())
        {
            return records;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "a record of the command on {key:?} must reach {LOG_GROUP}, got {records:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// `record` when its `Command` is the marker read of `key`, and `None` for any other record.
fn names_the_key<'a>(record: &'a Value, key: &str) -> Option<&'a Value> {
    let command = record["Command"].as_str()?;
    (command == format!("GETRANGE {key} 0 -1")).then_some(record)
}

#[tokio::test]
async fn a_delivered_slow_log_record_names_the_connection_that_issued_the_command() {
    let emulator = Emulator::with_logs();
    let (address, port) = served_cache(&emulator).await;

    for row in ROWS {
        let mut session = session_for(&emulator, row, &address, &port).await;
        if let Some(name) = row.named {
            assert_eq!(
                command(row.case, &mut session, &["CLIENT", "SETNAME", name]).await,
                Resp::Status("OK".to_string()),
                "case {:?}: a connection must be able to name itself",
                row.case
            );
        }
        let answered = command(row.case, &mut session, &["GETRANGE", row.key, "0", "-1"]).await;
        assert!(
            matches!(answered, Resp::Bulk(_)),
            "case {:?}: the marker read of {:?} must be served, got {answered:?}",
            row.case,
            row.key
        );
        // The session is held until the record it produced has been read: a connection this
        // emulator serves in process is severed when its client drops the stream.
        let records = awaited(&emulator, row.case, row.key).await;
        let record = records
            .iter()
            .find_map(|record| names_the_key(record, row.key))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the group must carry the record of the command on {:?}, got \
                     {records:?}",
                    row.case, row.key
                )
            });
        let stated_address = record["ClientAddress"].as_str().unwrap_or_default().to_string();
        if let Some(expected) = expected_address(row) {
            assert_eq!(
                (stated_address.as_str(), record["ClientName"].as_str().unwrap_or_default()),
                (expected.as_str(), row.named.unwrap_or_default()),
                "case {:?}: the record names the connection that issued the command, got {record}",
                row.case
            );
        } else {
            assert_eq!(
                record["ClientName"].as_str(),
                Some(row.named.unwrap_or_default()),
                "case {:?}: a connection that named itself not at all is named in no record, got \
                 {record}",
                row.case
            );
        }
        // And the record names THAT connection and no other: no row's address stands in another
        // row's record, which is what a record authored around the command text would show — and
        // in particular the client that stated none is given no other client's address.
        for other in ROWS {
            if other.key == row.key {
                continue;
            }
            let Some(elsewhere) = expected_address(other) else {
                continue;
            };
            assert_ne!(
                stated_address, elsewhere,
                "case {:?}: the record of {:?} must not name the client of {:?}, got {record}",
                row.case, row.key, other.case
            );
        }
    }
}
