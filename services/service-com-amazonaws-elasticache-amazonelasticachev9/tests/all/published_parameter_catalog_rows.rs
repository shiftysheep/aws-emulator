// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the published metadata of the cache-parameter catalog
//! rows this crate transcribes from the engines' own parameter tables.
//!
//! The rule under test: the catalog a family publishes IS its engine's published
//! parameter table, transcribed — every row that table carries up to the family's
//! line is reported (a setting the engine has is one a client reading the catalog
//! can find), each with the table's own wording, default, data type,
//! modifiability and value set, and with the earliest engine version of THAT
//! family it applies to. A row whose value set the engine publishes reports it,
//! whether that set is a range, an enumeration or the single value the service
//! fixes the setting at, and whether or not a customer may modify it; only a
//! setting the engine publishes no set for reports none.
//!
//! The rows below therefore span what the rule generalises over: the ENGINE (both
//! catalogs), the RELEASE a setting arrived in (a line's first release and the
//! later releases of the same line), the FAMILY that reports it (all three
//! published Memcached lines and four of the Redis OSS-compatible ones, so the
//! reported minimum engine version is the family's floor for an older row and the
//! introducing release for one the line itself introduced), the READ that reports
//! it (a family's default group, a group of one's own and the engine-default
//! read) and the KIND of row (a plain parameter and one whose value the cache node
//! type fixes).
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`] and the parameter
//! scanners in [`crate::describe_cache_parameters`]; only the HTTP status and the
//! XML body are inspected, so metadata that was not read out of the persisted
//! catalog cannot pass. The columns are LITERALS, so a row re-authored into prose
//! of this crate's own, or a value set widened or dropped here, fails rather than
//! being echoed back.

use crate::describe_cache_parameters::{create_group, describe_ok, one};
use crate::harness::{params, Emulator, Reply};

/// Every published Memcached family, oldest line first.
const MEMCACHED_FAMILIES: [&str; 3] = ["memcached1.4", "memcached1.5", "memcached1.6"];

/// One published row: the family that reports it, the parameter, the engine's
/// default for it, its data type, its published value set, whether a customer may
/// modify it and the published description.
///
/// Source: the engines' own published parameter tables. The Memcached rows are
/// from the ElastiCache User Guide's "Memcached specific parameters" section —
/// the connection ceiling and the core-file flag of the line's first release, and
/// the idle timeout, the modern alias, the size tracker and the two logging
/// buffers the 1.4.33 release added, each read on the oldest line that has it and
/// on the newest. The Redis OSS-compatible rows are the ones the recorded
/// catalog read reports a value set, a wording, a default or a modifiability for
/// that this crate did not publish: the script threshold the service fixes at
/// one value, the client ceiling, the eviction policy and its sample count, and
/// the list encoding's size setting under both of its spellings — the one the
/// service runs the engine with and does not let a customer set. Each column is
/// a literal, so a row whose wording, default, type, value set or modifiability
/// drifts from the published table fails here.
const PUBLISHED_ROWS: [(&str, &str, &str, &str, &str, bool, &str); 21] = [
    (
        "memcached1.4",
        "max_simultaneous_connections",
        "65000",
        "integer",
        "10-",
        false,
        "The maximum number of simultaneous connections.",
    ),
    (
        "memcached1.6",
        "max_simultaneous_connections",
        "65000",
        "integer",
        "10-",
        false,
        "The maximum number of simultaneous connections.",
    ),
    (
        "memcached1.4",
        "maximize_core_file_limit",
        "0",
        "boolean",
        "0,1",
        false,
        "If 1 (true), maximize the core file limit.",
    ),
    (
        "memcached1.4",
        "idle_timeout",
        "0",
        "integer",
        "0,10-",
        true,
        "The minimum number of seconds a client is allowed to be idle before it is asked to \
         close the connection.",
    ),
    (
        "memcached1.6",
        "idle_timeout",
        "0",
        "integer",
        "0,10-",
        true,
        "The minimum number of seconds a client is allowed to be idle before it is asked to \
         close the connection.",
    ),
    (
        "memcached1.4",
        "modern",
        "1",
        "boolean",
        "0,1",
        true,
        "An alias to multiple features. Enabling modern is equivalent to turning the following \
         commands on and using a murmur3 hash algorithm: slab_reassign, slab_automove, \
         lru_crawler, lru_maintainer, maxconns_fast, and hash_algorithm=murmur3.",
    ),
    (
        "memcached1.4",
        "track_sizes",
        "0",
        "boolean",
        "0,1",
        true,
        "Shows the sizes each slab group has consumed, which lets you determine whether slab \
         classes are receiving too many or too few items.",
    ),
    (
        "memcached1.5",
        "watcher_logbuf_size",
        "256",
        "integer",
        "1-",
        true,
        "Watcher client logging buffer size, in kilobytes.",
    ),
    (
        "memcached1.4",
        "worker_logbuf_size",
        "64",
        "integer",
        "1-",
        true,
        "Logging buffer size per worker thread, in kilobytes.",
    ),
    // The Redis OSS-compatible catalog: the script threshold and the client
    // ceiling, whose published value set is a single fixed value and a bounded
    // range, and the eviction policy's enumeration.
    (
        "redis2.6",
        "lua-time-limit",
        "5000",
        "integer",
        "5000",
        false,
        "Max execution time of a Lua script in milliseconds. 0 for unlimited execution without \
         warnings.",
    ),
    (
        "redis7",
        "lua-time-limit",
        "5000",
        "integer",
        "5000",
        false,
        "Max execution time of a Lua script in milliseconds. 0 for unlimited execution without \
         warnings.",
    ),
    (
        "valkey9",
        "lua-time-limit",
        "5000",
        "integer",
        "5000",
        false,
        "Max execution time of a Lua script in milliseconds. 0 for unlimited execution without \
         warnings.",
    ),
    (
        "redis3.2",
        "maxclients",
        "65000",
        "integer",
        "1-65000",
        false,
        "The maximum number of Redis clients.",
    ),
    (
        "redis7",
        "maxclients",
        "65000",
        "integer",
        "1-65000",
        false,
        "The maximum number of Redis clients.",
    ),
    (
        "valkey8",
        "maxclients",
        "65000",
        "integer",
        "1-65000",
        false,
        "The maximum number of Redis clients.",
    ),
    (
        "redis6.x",
        "maxmemory-policy",
        "volatile-lru",
        "string",
        "volatile-lru,allkeys-lru,volatile-lfu,allkeys-lfu,volatile-random,allkeys-random,\
         volatile-ttl,noeviction",
        true,
        "Max memory policy.",
    ),
    (
        "valkey9",
        "maxmemory-policy",
        "volatile-lru",
        "string",
        "volatile-lru,allkeys-lru,volatile-lfu,allkeys-lfu,volatile-random,allkeys-random,\
         volatile-ttl,noeviction",
        true,
        "Max memory policy.",
    ),
    // The list encoding's size setting, which the Redis OSS 7.0 listpack rename
    // left word for word as it was: how a list node is laid out in memory is the
    // SERVICE's to run the engine with, so the published row carries the
    // engine's own default (`-2`, a per-node size of 8 KiB rather than an entry
    // count) and is not a customer's to set. Read under both of its spellings,
    // and on the lines above and below the rename.
    (
        "redis7",
        "list-max-listpack-size",
        "-2",
        "integer",
        "-5,-4,-3,-2,-1,1-",
        false,
        "The number of entries allowed per internal list node can be specified as a fixed \
         maximum size or a maximum number of elements",
    ),
    (
        "valkey9",
        "list-max-listpack-size",
        "-2",
        "integer",
        "-5,-4,-3,-2,-1,1-",
        false,
        "The number of entries allowed per internal list node can be specified as a fixed \
         maximum size or a maximum number of elements",
    ),
    (
        "redis6.x",
        "list-max-ziplist-size",
        "-2",
        "integer",
        "-5,-4,-3,-2,-1,1-",
        false,
        "The number of entries allowed per internal list node can be specified as a fixed \
         maximum size or a maximum number of elements",
    ),
    // The eviction sample count beside the policy above, whose published wording
    // closes with a stop the same way.
    (
        "redis7",
        "maxmemory-samples",
        "3",
        "integer",
        "1-",
        true,
        "Max memory samples.",
    ),
];

/// The `MinimumEngineVersion` a family reports for a published row: the
/// introducing release where the family's own line introduced the setting, and
/// the family's line floor where the engine already had it.
///
/// Source: the release each Memcached row above arrived in (the 1.4 line's first
/// release, and the 1.4.33 release that added the modern option set) against the
/// floors of the three published Memcached lines (1.4.5, 1.5.10 and 1.6.6).
const REPORTED_VERSIONS: [(&str, &str, &str); 9] = [
    ("memcached1.4", "max_simultaneous_connections", "1.4.5"),
    ("memcached1.5", "max_simultaneous_connections", "1.5.10"),
    ("memcached1.6", "max_simultaneous_connections", "1.6.6"),
    ("memcached1.4", "maximize_core_file_limit", "1.4.5"),
    ("memcached1.4", "idle_timeout", "1.4.33"),
    ("memcached1.5", "slab_chunk_max", "1.5.10"),
    ("memcached1.4", "modern", "1.4.33"),
    ("memcached1.5", "modern", "1.5.10"),
    ("memcached1.6", "worker_logbuf_size", "1.6.6"),
];

/// Rows whose published value set is asserted on a KIND of row the table above
/// does not cover: one whose value the cache node type fixes, a Memcached
/// enumeration, and a setting the engine publishes no set for at all.
const VALUE_SET_ROWS: [(&str, &str, Option<&str>); 4] = [
    ("memcached1.4", "max_cache_memory", Some("1-100000")),
    ("memcached1.6", "num_threads", Some("1-")),
    ("memcached1.6", "hash_algorithm", Some("jenkins,murmur3")),
    // The engine takes any combination of its event classes here, so the
    // published set really is empty — the one case there is nothing to publish.
    ("redis7", "notify-keyspace-events", None),
];

/// The default group of `family` — the group every published family's catalog can
/// be read through without creating one.
fn default_group(family: &str) -> String {
    format!("default.{family}")
}

/// Read a whole catalog in one page: the documented `MaxRecords` maximum is 100,
/// which is above every published family's parameter count.
async fn describe_whole(emulator: &Emulator, group: &str) -> Reply {
    describe_ok(emulator, group, &[("MaxRecords", "100")]).await
}

/// Read a family's engine defaults — the other read that reports these rows.
async fn engine_defaults(emulator: &Emulator, family: &str) -> Reply {
    let reply = emulator
        .call(
            "DescribeEngineDefaultParameters",
            &params(&[
                ("CacheParameterGroupFamily", family),
                ("MaxRecords", "100"),
            ]),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {family}: DescribeEngineDefaultParameters must answer 200, got {} {}",
        reply.status, reply.body
    );
    reply
}

#[tokio::test]
async fn a_published_row_carries_its_tables_own_metadata_through_every_read() {
    let emulator = Emulator::new();

    for (index, (family, parameter, value, data_type, allowed, modifiable, description)) in
        PUBLISHED_ROWS.into_iter().enumerate()
    {
        // The axis: the READ. A group of one's own is what a client creates and
        // then renders; the family's default group and the engine-default read
        // report the same published rows.
        let own = format!("published-row-{index}");
        create_group(&emulator, &own, family).await;
        let reads = [
            (
                "default-group",
                describe_whole(&emulator, &default_group(family)).await,
            ),
            ("own-group", describe_whole(&emulator, &own).await),
            ("engine-defaults", engine_defaults(&emulator, family).await),
        ];
        for (read, reply) in &reads {
            let case = format!("{family}/{parameter}/{read}");
            let row = one(reply, &case, parameter);
            assert_eq!(
                (
                    row.field("ParameterValue"),
                    row.field("DataType"),
                    row.field("AllowedValues"),
                    row.field("IsModifiable"),
                    row.field("Description"),
                ),
                (
                    Some(value),
                    Some(data_type),
                    Some(allowed),
                    Some(if modifiable { "true" } else { "false" }),
                    Some(description),
                ),
                "case {case}: expected the published row \
                 {value:?}/{data_type:?}/{allowed:?}/{modifiable}/{description:?}, got {row:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_published_row_reports_the_earliest_version_of_its_own_family() {
    let emulator = Emulator::new();

    for (family, parameter, version) in REPORTED_VERSIONS {
        let case = format!("{family}/{parameter}");
        let reply = describe_whole(&emulator, &default_group(family)).await;
        let row = one(&reply, &case, parameter);
        assert_eq!(
            row.field("MinimumEngineVersion"),
            Some(version),
            "case {case}: expected the earliest version of this family the row applies to \
             ({version}), got {row:?}"
        );
    }
}

#[tokio::test]
async fn a_row_reports_the_value_set_its_engine_publishes_for_it() {
    let emulator = Emulator::new();

    for (family, parameter, allowed) in VALUE_SET_ROWS {
        let case = format!("{family}/{parameter}");
        let reply = describe_whole(&emulator, &default_group(family)).await;
        let row = one(&reply, &case, parameter);
        assert_eq!(
            row.field("AllowedValues"),
            allowed,
            "case {case}: expected the published value set {allowed:?}, got {row:?}"
        );
        // A row whose value the cache node type fixes carries that set beside its
        // per-node-type values rather than instead of them: the set bounds what a
        // customer may ask for, the values say what each node type has.
        let node_type_values = row.node_type_values();
        if !node_type_values.is_empty() {
            assert!(
                node_type_values
                    .iter()
                    .all(|(cache_node_type, value)| cache_node_type.starts_with("cache.")
                        && value.parse::<i64>().is_ok()),
                "case {case}: every per-node-type value names a cache node type and a number, \
                 got {node_type_values:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_memcached_family_publishes_the_rows_its_line_covers() {
    let emulator = Emulator::new();

    // A later line carries every setting an earlier one of the same engine has:
    // the engine adds settings with its releases and the catalog is read up to
    // the family's line, so the oldest published Memcached line's set is a subset
    // of the newest one's.
    let mut earlier: Vec<String> = Vec::new();
    let mut earlier_family = "";
    for family in MEMCACHED_FAMILIES {
        let reply = describe_whole(&emulator, &default_group(family)).await;
        let reported: Vec<String> = crate::describe_cache_parameters::reported(&reply)
            .into_iter()
            .map(|row| row.name)
            .collect();
        let missing: Vec<&String> = earlier
            .iter()
            .filter(|name| !reported.contains(name))
            .collect();
        assert!(
            missing.is_empty(),
            "case {family}: must publish every row {earlier_family} does, missing {missing:?}"
        );
        earlier = reported;
        earlier_family = family;
    }
}
