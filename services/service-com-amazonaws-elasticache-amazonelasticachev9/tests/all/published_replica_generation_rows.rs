// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rows the engine's REPLICA generation added to the
//! published cache-parameter catalog.
//!
//! The rule under test: a cache parameter group reports its family's WHOLE
//! published parameter set, in the catalog's one published order — so a setting
//! the engine's replica generation introduced is published by every line from
//! the release that introduced it onwards, under the spelling that line's own
//! engine release uses, carrying that row's own published default, description,
//! data type, value set and modifiability, and it sits among the other rows at
//! the position the published name order gives it. A row left out of the
//! catalog is not one row missing: every row behind it moves up an index, so a
//! client that resolves a parameter by position reads a different parameter
//! than the service serves there and the tail of the list runs short.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`], the engine-default driver in
//! [`crate::custom_group_parameter_catalog`] and the writer drivers in
//! [`crate::modify_cache_parameter_group`]; only the HTTP status and the XML body
//! are inspected, so a row that was not projected from the persisted catalog
//! cannot pass.
//!
//! The tables range over what the rule generalises over — the SETTING (the
//! replica-side eviction flag the generation added and the lazyfree flush it
//! renamed), the version LINE (lines below the setting, lines that spell it the
//! engine's older way, and three lines that spell it the newer way), the other
//! ENGINE's catalog, the READ that reports the catalog (a family's engine
//! defaults and a group created from that family) and the row's modifiability —
//! so the one family a recorded call happens to name is one row of many.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, one, paged_names};
use crate::harness::Emulator;
use crate::modify_cache_parameter_group::{effective, modify, modify_ok, refused};

/// The replica-side eviction flag the engine's replica generation ADDED: it has
/// one spelling only, so no line below that generation publishes a row for it.
const IGNORE_MAXMEMORY: &str = "replica-ignore-maxmemory";

/// The lazyfree flush a replica performs while it syncs, under the spelling the
/// replica generation renamed it TO.
const LAZY_FLUSH: &str = "replica-lazy-flush";

/// The same setting under the spelling the engine used BEFORE that rename.
const LAZY_FLUSH_BEFORE: &str = "slave-lazy-flush";

/// One publication row: a family, a setting and whether that family's published
/// table carries a row for it.
///
/// Source: the engine's own configuration history, which is what
/// `state::WITHDRAWN_PARAMETERS` records — the lazyfree settings arrived with
/// the generation that introduced background freeing and the flush row was
/// renamed with the rest of the engine's replica terminology in Redis OSS 5.0,
/// while the replica-side eviction flag arrived with that same 5.0 generation
/// and was never spelled any other way. Each setting is asserted on lines that
/// publish it AND on lines that do not, on both sides of the rename and on the
/// other engine's catalog, including lines no recorded call names.
const PUBLICATION_ROWS: [(&str, &str, bool); 16] = [
    // Below the lazyfree generation: neither spelling exists yet.
    ("redis2.8", LAZY_FLUSH_BEFORE, false),
    ("redis2.8", LAZY_FLUSH, false),
    ("redis3.2", LAZY_FLUSH_BEFORE, false),
    // The lines that spell the flush the engine's older way.
    ("redis4.0", LAZY_FLUSH_BEFORE, true),
    ("redis4.0", LAZY_FLUSH, false),
    // And the lines that spell it the newer way, from the rename onwards.
    ("redis5.0", LAZY_FLUSH, true),
    ("redis5.0", LAZY_FLUSH_BEFORE, false),
    ("redis7", LAZY_FLUSH, true),
    ("redis7", LAZY_FLUSH_BEFORE, false),
    ("valkey9", LAZY_FLUSH, true),
    // The replica-side eviction flag: published from the generation that
    // introduced it onwards and by no line below it.
    ("redis4.0", IGNORE_MAXMEMORY, false),
    ("redis5.0", IGNORE_MAXMEMORY, true),
    ("redis7", IGNORE_MAXMEMORY, true),
    ("valkey9", IGNORE_MAXMEMORY, true),
    // The other engine's catalog carries neither.
    ("memcached1.6", LAZY_FLUSH, false),
    ("memcached1.6", IGNORE_MAXMEMORY, false),
];

/// The published columns of each row, as `(parameter, the families that publish
/// it, default value, data type, value set, modifiable, published
/// description)`.
///
/// Source: the published parameter catalog's own columns for these rows. Each
/// column is a LITERAL here, so a row whose value, wording, type, set or
/// modifiability drifts fails this test rather than being echoed back by
/// comparing the catalog against itself.
#[allow(clippy::type_complexity)]
const PUBLISHED_COLUMNS: [(&str, &[&str], &str, &str, &str, bool, &str); 3] = [
    (
        IGNORE_MAXMEMORY,
        &["redis5.0", "redis7", "valkey9"],
        "yes",
        "string",
        "yes,no",
        false,
        "Determines if replica ignores maxmemory setting by not evicting items independent from \
         the master",
    ),
    (
        LAZY_FLUSH,
        &["redis5.0", "redis7", "valkey9"],
        "no",
        "string",
        "yes,no",
        true,
        "Perform an asynchronous flushDB during replica sync",
    ),
    // The same published row under the pre-rename spelling: one setting of one
    // engine, so its published columns are the same, worded with the engine's
    // own pre-rename term.
    (
        LAZY_FLUSH_BEFORE,
        &["redis4.0"],
        "no",
        "string",
        "yes,no",
        true,
        "Perform an asynchronous flushDB during slave sync",
    ),
];

/// Where each spelling sits in the published name ORDER, as `(family, the row
/// published just before the run, the rows of the run, the row published just
/// after it)`.
///
/// A catalog's order is its parameter names' ("the ACL-log row precedes the
/// ACL-pubsub row", `state::parameter_page_key`), so a replica-side row belongs
/// between the replication-backlog rows and the reserved-memory rows, and the
/// pre-rename spelling between the set-encoding row and the slow-log rows. The
/// anchors are LITERALS, so a row appended to the end of the catalog instead of
/// placed in its published position fails here.
const ORDERED_RUNS: [(&str, &str, &[&str], &str); 4] = [
    (
        "redis5.0",
        "repl-backlog-ttl",
        &[IGNORE_MAXMEMORY, LAZY_FLUSH],
        "reserved-memory",
    ),
    (
        "redis7",
        "repl-backlog-ttl",
        &[IGNORE_MAXMEMORY, LAZY_FLUSH],
        "reserved-memory",
    ),
    (
        "valkey9",
        "repl-backlog-ttl",
        &[IGNORE_MAXMEMORY, LAZY_FLUSH],
        "reserved-memory",
    ),
    (
        "redis4.0",
        "set-max-intset-entries",
        &[LAZY_FLUSH_BEFORE],
        "slowlog-log-slower-than",
    ),
];

/// The group this suite creates from `family` for row `index`.
fn group_of(index: usize, family: &str) -> String {
    format!("replica-rows-{index}-{}", family.replace('.', ""))
}

#[tokio::test]
async fn each_line_publishes_the_replica_side_rows_its_own_engine_release_has() {
    let emulator = Emulator::new();

    // The axes: the setting, the version line (lines below it, lines on either
    // side of the rename, and the other engine's catalog) and the read that
    // reports the catalog.
    for (index, (family, parameter, published)) in PUBLICATION_ROWS.into_iter().enumerate() {
        let group = group_of(index, family);
        create_group(&emulator, &group, family).await;
        for (read, reply) in [
            ("DescribeEngineDefaultParameters", engine_defaults(&emulator, family).await),
            (
                "DescribeCacheParameters",
                describe_ok(&emulator, &group, &[("MaxRecords", "100")]).await,
            ),
        ] {
            let names = paged_names(&reply);
            assert_eq!(
                names.iter().filter(|name| *name == parameter).count(),
                usize::from(published),
                "case {family}/{read}/{parameter}: expected published={published}, got {names:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_replica_side_row_reports_the_catalogs_own_columns_through_both_reads() {
    let emulator = Emulator::new();

    // The axes: the row, the family publishing it and the read that reports it.
    for (index, (parameter, families, value, data_type, allowed_values, modifiable, description)) in
        PUBLISHED_COLUMNS.into_iter().enumerate()
    {
        for family in families {
            let group = group_of(100 + index, family);
            create_group(&emulator, &group, family).await;
            let defaults = engine_defaults(&emulator, family).await;
            let own = describe_ok(&emulator, &group, &[("MaxRecords", "100")]).await;
            for (read, reply) in [
                ("DescribeEngineDefaultParameters", &defaults),
                ("DescribeCacheParameters", &own),
            ] {
                let case = format!("{family}/{parameter} through {read}");
                let row = one(reply, &case, parameter);
                let reported = (
                    row.field("ParameterValue"),
                    row.field("DataType"),
                    row.field("AllowedValues"),
                    row.field("IsModifiable"),
                    row.field("Description"),
                    row.field("Source"),
                );
                let expected = (
                    Some(value),
                    Some(data_type),
                    Some(allowed_values),
                    Some(if modifiable { "true" } else { "false" }),
                    Some(description),
                    Some(state::PARAMETER_SOURCE_SYSTEM),
                );
                assert_eq!(
                    reported, expected,
                    "case {case}: expected the published columns {expected:?}, got {reported:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_replica_side_row_sits_at_its_published_position() {
    let emulator = Emulator::new();

    // The axes: the family and the spelling its line publishes.
    for (index, (family, before, run, after)) in ORDERED_RUNS.into_iter().enumerate() {
        let group = group_of(200 + index, family);
        create_group(&emulator, &group, family).await;
        let reply = describe_ok(&emulator, &group, &[("MaxRecords", "100")]).await;
        let names = paged_names(&reply);
        let at = |parameter: &str| {
            names
                .iter()
                .position(|name| name == parameter)
                .unwrap_or_else(|| {
                    panic!("case {family}/{parameter}: the row is published, got {names:?}")
                })
        };
        let opens = at(before);
        let closes = at(after);
        let mut last = opens;
        for parameter in run {
            let position = at(parameter);
            assert!(
                position > last && position < closes,
                "case {family}/{parameter}: expected a position between {before} at {opens} and \
                 {after} at {closes}, got {position} in {names:?}"
            );
            last = position;
        }
    }
}

#[tokio::test]
async fn the_lazyfree_flush_is_a_customers_to_set_and_the_eviction_flag_is_not() {
    let emulator = Emulator::new();

    // The axis: the row's modifiability. The flush row the catalog publishes as
    // modifiable takes a value its set covers, round-trips it as the customer's
    // and refuses a value outside the set naming it; the eviction flag the
    // catalog publishes as the service's own is refused to any write at all.
    let family = "redis7";
    let group = group_of(300, family);
    create_group(&emulator, &group, family).await;

    let case = format!("{family}/{LAZY_FLUSH}");
    modify_ok(&emulator, &case, &group, &[(LAZY_FLUSH, "yes")]).await;
    assert_eq!(
        effective(&emulator, &case, &group, LAZY_FLUSH).await,
        ("yes".to_string(), state::PARAMETER_SOURCE_USER.to_string()),
        "case {case}: expected the value the write set, reported as the customer's"
    );
    let reply = modify(&emulator, &group, &[(LAZY_FLUSH, "always")]).await;
    let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
    assert!(
        message.contains("yes,no"),
        "case {case}: the refusal must name the published set yes,no, got {message}"
    );

    let case = format!("{family}/{IGNORE_MAXMEMORY}");
    let reply = modify(&emulator, &group, &[(IGNORE_MAXMEMORY, "no")]).await;
    let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
    assert_eq!(
        message,
        format!("The parameter {IGNORE_MAXMEMORY} cannot be modified."),
        "case {case}: expected the refusal of a row the catalog publishes as the service's own, \
         got {message}"
    );
    assert_eq!(
        effective(&emulator, &case, &group, IGNORE_MAXMEMORY).await,
        (
            "yes".to_string(),
            state::PARAMETER_SOURCE_SYSTEM.to_string()
        ),
        "case {case}: the refused write leaves the engine's own value in place"
    );

    // And a line that spells the flush the engine's older way publishes no row
    // under the newer spelling: a write naming it is refused as a parameter the
    // family publishes none of.
    let older = "redis4.0";
    let older_group = group_of(301, older);
    create_group(&emulator, &older_group, older).await;
    let case = format!("{older}/{LAZY_FLUSH_BEFORE}");
    modify_ok(&emulator, &case, &older_group, &[(LAZY_FLUSH_BEFORE, "yes")]).await;
    assert_eq!(
        effective(&emulator, &case, &older_group, LAZY_FLUSH_BEFORE).await,
        ("yes".to_string(), state::PARAMETER_SOURCE_USER.to_string()),
        "case {case}: expected the value the write set, reported as the customer's"
    );
    let case = format!("{older}/{LAZY_FLUSH}");
    let reply = modify(&emulator, &older_group, &[(LAZY_FLUSH, "yes")]).await;
    let message = refused(&case, &reply, 400, "InvalidParameterValue").to_string();
    assert_eq!(
        message,
        state::unknown_parameter_message(LAZY_FLUSH),
        "case {case}: expected the refusal for a parameter the family publishes none of, got \
         {message}"
    );
}
