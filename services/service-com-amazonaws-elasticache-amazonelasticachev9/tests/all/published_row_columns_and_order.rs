// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the published COLUMNS of a parameter catalog row and for
//! the position that row holds in the published order.
//!
//! The rule under test: a parameter read answers the row the published catalog
//! carries for that parameter — its default value, description, data type,
//! value set and modifiability as the catalog states them, not a sentence or a
//! bound this crate composed about the setting — and it carries a row for
//! exactly the settings that catalog publishes, so the rows a client indexes by
//! position are the published ones with nothing extra between them. The same
//! row answers every read of the catalog, so `DescribeEngineDefaultParameters`
//! on a family and `DescribeCacheParameters` on a group created from that
//! family report it identically, and the value set a row publishes is the one a
//! write to that row is held to.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`], the engine-default driver
//! in [`crate::custom_group_parameter_catalog`] and the writer drivers in
//! [`crate::modify_cache_parameter_group`]; only the HTTP status and the XML
//! body are inspected, so a column that was not projected from the persisted
//! catalog cannot pass.
//!
//! The tables range over what the rule generalises over — the SETTING (an
//! eviction sample count, the write quorum's lag bound under both of the
//! spellings the replica rename gave it, the protocol element bound), the FAMILY
//! that publishes it (lines of the Redis OSS-compatible catalog from the oldest
//! this service publishes to the newest, under both the Redis OSS and the Valkey
//! naming), the READ that reports it, the FORM of the published value set (an
//! open `<lo>-` bound and a range closed at both ends) and, for the write rows,
//! the published floor, a value at it, values far above it and one below it — so
//! the one row, the one family and the one read a recorded call happens to name
//! are each one row of many.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, one, paged_names};
use crate::harness::Emulator;
use crate::modify_cache_parameter_group::{effective, modify, modify_ok, refused};

/// One published row, as `(parameter, the families that publish it, default
/// value, data type, value set, modifiable, published description or `None`
/// where the published wording is not transcribed yet)`.
///
/// Source: the published parameter catalog's own columns for these rows. Each
/// column is a LITERAL here, so a row whose value, wording, type, set or
/// modifiability drifts fails this test rather than being echoed back by
/// comparing the catalog against itself. The value set of the sample count is
/// the open `<lo>-` form the catalog publishes it with — a ceiling read off the
/// engine's own configuration reference instead would show up here — and the
/// protocol element's is the range the catalog closes at both ends.
#[allow(clippy::type_complexity)]
const PUBLISHED_ROWS: [(&str, &[&str], &str, &str, &str, bool, Option<&str>); 5] = [
    (
        "maxmemory-samples",
        &["redis2.6", "redis6.x", "redis7", "valkey9"],
        "3",
        "integer",
        "1-",
        true,
        Some("Max memory samples."),
    ),
    (
        "min-replicas-max-lag",
        &["redis5.0", "redis7", "valkey9"],
        "10",
        "integer",
        "0-",
        true,
        Some(
            "The maximum amount of replica lag in seconds beyond which the master would stop \
             taking writes. A value of 0 means the master always takes writes.",
        ),
    ),
    // The same published row under the spelling the engine used before the
    // replica rename, which the lines below it publish: one setting of one
    // engine, so its published columns are the same, worded with the engine's
    // own pre-rename term.
    (
        "min-slaves-max-lag",
        &["redis2.8", "redis4.0"],
        "10",
        "integer",
        "0-",
        true,
        Some(
            "The maximum amount of slave lag in seconds beyond which the master would stop \
             taking writes. A value of 0 means the master always takes writes.",
        ),
    ),
    (
        "min-replicas-to-write",
        &["redis5.0", "redis7", "valkey9"],
        "0",
        "integer",
        "0-",
        true,
        None,
    ),
    (
        "proto-max-bulk-len",
        &["redis5.0", "redis7", "valkey9"],
        "536870912",
        "integer",
        "1048576-536870912",
        true,
        Some("Max size of a single element request"),
    ),
];

/// The writes the published value set of the eviction sample count is held to,
/// as `(value, accepted)`.
///
/// The set the catalog publishes for that row bounds it at the BOTTOM alone, so
/// a value at the floor and values far above it are the client's to set and only
/// one below the floor is refused. The rows span the floor itself, a value above
/// the ceiling a reader of the engine's configuration reference would expect,
/// one far above it, and one below the floor.
const SAMPLE_COUNT_WRITES: [(&str, bool); 5] = [
    ("1", true),
    ("64", true),
    ("65", true),
    ("1000", true),
    ("0", false),
];

/// The group this suite creates from `family` for row `index`.
fn group_of(index: usize, family: &str) -> String {
    format!("row-columns-{index}-{}", family.replace('.', ""))
}

#[tokio::test]
async fn a_published_row_reports_the_catalogs_own_columns_through_both_reads() {
    let emulator = Emulator::new();

    for (index, (parameter, families, value, data_type, allowed_values, modifiable, description)) in
        PUBLISHED_ROWS.into_iter().enumerate()
    {
        for family in families {
            let case = format!("{family}/{parameter}");
            let group = group_of(index, family);
            create_group(&emulator, &group, family).await;

            // The two reads of one catalog row: the family's engine defaults and
            // a group created from that family.
            let defaults = engine_defaults(&emulator, family).await;
            let own = describe_ok(&emulator, &group, &[("MaxRecords", "100")]).await;
            for (read, reply) in [
                ("DescribeEngineDefaultParameters", &defaults),
                ("DescribeCacheParameters", &own),
            ] {
                let case = format!("{case} through {read}");
                let row = one(reply, &case, parameter);
                let reported = (
                    row.field("ParameterValue"),
                    row.field("DataType"),
                    row.field("AllowedValues"),
                    row.field("IsModifiable"),
                );
                let expected = (
                    Some(value),
                    Some(data_type),
                    Some(allowed_values),
                    Some(if modifiable { "true" } else { "false" }),
                );
                assert_eq!(
                    reported, expected,
                    "case {case}: expected the published columns {expected:?}, got {reported:?}"
                );
                if let Some(description) = description {
                    assert_eq!(
                        row.field("Description"),
                        Some(description),
                        "case {case}: expected the published description {description:?}, got \
                         {:?}",
                        row.field("Description")
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn the_published_order_carries_no_row_between_the_keyspace_events_and_the_protocol_element() {
    let emulator = Emulator::new();

    // Every Redis OSS-compatible line this service publishes carries both rows —
    // the keyspace notifications arrived with the oldest of them and the
    // protocol element bound with the Redis OSS 5 generation — and the published
    // order puts them side by side, so a client that indexes the paged list
    // finds the protocol element right behind the notifications. A row the
    // catalog does not carry would show up exactly here.
    for family in state::PARAMETER_GROUP_FAMILIES {
        let engine = state::family_engine(family);
        if engine != state::DEFAULT_ENGINE && engine != state::ENGINE_VALKEY {
            continue;
        }
        let reply = engine_defaults(&emulator, family).await;
        let names = paged_names(&reply);
        let notifications = names
            .iter()
            .position(|name| name == "notify-keyspace-events")
            .unwrap_or_else(|| {
                panic!("case {family}: the keyspace notifications are published, got {names:?}")
            });
        // The protocol element bound is published from the Redis OSS 5 line on,
        // so an older line has the row that follows the notifications on its own
        // line behind them instead.
        if !names.iter().any(|name| name == "proto-max-bulk-len") {
            continue;
        }
        assert_eq!(
            names.get(notifications + 1).map(String::as_str),
            Some("proto-max-bulk-len"),
            "case {family}: expected the protocol element right behind the keyspace \
             notifications at position {notifications}, got {names:?}"
        );
    }
}

#[tokio::test]
async fn a_write_is_held_to_the_value_set_the_catalog_publishes_for_the_row() {
    let emulator = Emulator::new();
    let group = "row-columns-writes";
    create_group(&emulator, group, "redis7").await;
    let parameter = "maxmemory-samples";

    // The axis: where the value sits against the published floor — at it, above
    // the ceiling the engine's own configuration reference would impose, far
    // above it, and below the floor.
    for (value, accepted) in SAMPLE_COUNT_WRITES {
        let case = format!("{parameter}={value:?}");
        if accepted {
            modify_ok(&emulator, &case, group, &[(parameter, value)]).await;
            let (in_effect, source) = effective(&emulator, &case, group, parameter).await;
            assert_eq!(
                (in_effect.as_str(), source.as_str()),
                (value, state::PARAMETER_SOURCE_USER),
                "case {case}: expected the value the published set covers to be stored, got \
                 {in_effect}/{source}"
            );
        } else {
            let reply = modify(&emulator, group, &[(parameter, value)]).await;
            let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
            assert!(
                message.contains("1-"),
                "case {case}: the refusal must name the published set 1-, got {message}"
            );
        }
    }
}
