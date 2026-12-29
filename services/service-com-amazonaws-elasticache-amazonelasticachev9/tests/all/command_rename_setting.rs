// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the published catalog row that RENAMES the engine's
//! commands.
//!
//! The rule under test: a parameter read reports one row for every setting the
//! published catalog carries for the family's engine line, each at its place in
//! the catalog's one published order — so the command-rename setting, which the
//! Redis OSS-compatible catalog publishes from the release that introduced it
//! onward, has a row of its own there and the rows after it sit at the ordinal
//! the published order gives them rather than one earlier. Its published
//! `AllowedValues` lists the COMMANDS the setting may name (the engine's
//! published renameable-command list) rather than the values the setting may
//! take, so a value naming
//! command / new-name pairs of that set is the customer's to set and a value
//! naming a command the published list withholds, or a command with no name
//! after it, is refused with the published set.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`], the engine-default driver in
//! [`crate::custom_group_parameter_catalog`] and the writer drivers in
//! [`crate::modify_cache_parameter_group`]; only the HTTP status and the XML body
//! are inspected, so an answer that was not projected from the persisted catalog
//! cannot pass.
//!
//! The tables range over what the rule generalises over — the FAMILY reading the
//! catalog (lines below the release the setting arrived at, the line that
//! introduced it, later Redis OSS lines, a Valkey line and the other engine's
//! catalog), the READ that reports the row, and the FORM of the value a write
//! sends (one pair, several pairs, a command spelled in either case, a command
//! the published list withholds and a command with no new name).

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, one, paged_names, reported};
use crate::harness::Emulator;
use crate::modify_cache_parameter_group::{effective, modify, modify_ok, refused};

/// One family's reading of the row, as `(family, the `MinimumEngineVersion` the
/// family reports for it, or `None` for a family whose line publishes no row at
/// all)`.
///
/// Source: the published catalog's own column for the row — the release the
/// setting arrived at — read inside each family the way every other row is
/// (`state::family_minimum_engine_version`): a line whose engine already had the
/// setting before the line started reports the line's floor, and a line below the
/// release that introduced it carries no row. The rows span both engine catalogs
/// and the lines either side of that release.
const PUBLISHING_FAMILIES: [(&str, Option<&str>); 7] = [
    ("redis2.8", None),
    ("redis4.0", None),
    ("redis5.0", Some("5.0.3")),
    ("redis6.x", Some("6.0.5")),
    ("redis7", Some("7.0.0")),
    ("valkey9", Some("9.0.0")),
    ("memcached1.6", None),
];

/// The published rows the command-rename row sits BETWEEN in the catalog's one
/// published order, as `(the row before it, the row after it)`.
///
/// Source: the published order itself — the catalog is ordered by the words of a
/// parameter's name, so the rename setting follows the protocol-element bound and
/// precedes the replication backlog's size. A client indexes the list by
/// position, so this is what a row sitting at the wrong ordinal shows up as.
const NEIGHBOURS: (&str, &str) = ("proto-max-bulk-len", "repl-backlog-size");

/// Commands the published renameable-command list carries, whose presence in the
/// set the rows below assert — named here rather than taken from the catalog so
/// the set is held against the published list and not against itself.
const RENAMEABLE: [&str; 4] = ["HGETALL", "STRALGO", "ZADD", "XRANGE"];

/// Commands the published list does NOT carry, so no rename may name them: the
/// engine withholds the connection, configuration and cluster-administration
/// commands, and a command a later engine release added is not in the published
/// list either.
const NOT_RENAMEABLE: [&str; 4] = ["AUTH", "CONFIG", "CLUSTER", "GETDEL"];

/// One write of the row, as `(value, accepted)`.
///
/// The rows span the forms the setting's value takes — one pair, several pairs
/// and a command spelled the way a client sends it (any case) — and the two ways
/// a value falls outside the published set: a command the published list
/// withholds, and a command with no name after it, which names no rename at all.
const WRITES: [(&str, bool); 8] = [
    ("FLUSHALL cache_flushall", true),
    ("GET renamed_get SET renamed_set", true),
    ("flushall cache_flushall", true),
    // A command the published list carries is renameable whether or not this
    // emulator's data plane answers it: the set is the published list.
    ("STRALGO renamed_stralgo", true),
    ("APPEND", false),
    ("NOTACOMMAND renamed_nothing", false),
    // A command the published list withholds is refused even though the data
    // plane answers it.
    ("AUTH renamed_auth", false),
    ("GET renamed_get SET", false),
];

/// The published set the row reports for `family`, read off the engine defaults.
async fn published_set(emulator: &Emulator, family: &str) -> String {
    let defaults = engine_defaults(emulator, family).await;
    let row = one(&defaults, family, state::RENAME_COMMANDS_PARAMETER);
    row.field("AllowedValues")
        .unwrap_or_else(|| panic!("case {family}: the row publishes a value set, got {row:?}"))
        .to_string()
}

#[tokio::test]
async fn every_line_that_publishes_the_rename_setting_reports_its_row() {
    let emulator = Emulator::new();

    for (index, (family, minimum_engine_version)) in PUBLISHING_FAMILIES.into_iter().enumerate() {
        let group = format!("rename-row-{index}");
        create_group(&emulator, &group, family).await;

        // The same row through both reads of one catalog: the family's engine
        // defaults and a group created from that family.
        let defaults = engine_defaults(&emulator, family).await;
        let own = describe_ok(&emulator, &group, &[("MaxRecords", "100")]).await;
        for (read, reply) in [
            ("DescribeEngineDefaultParameters", &defaults),
            ("DescribeCacheParameters", &own),
        ] {
            let case = format!("{family} through {read}");
            let names = paged_names(reply);
            let position = names
                .iter()
                .position(|name| name == state::RENAME_COMMANDS_PARAMETER);
            let Some(expected_version) = minimum_engine_version else {
                assert!(
                    position.is_none(),
                    "case {case}: a line below the release the setting arrived at publishes no \
                     row for it, got it at {position:?} of {names:?}"
                );
                continue;
            };
            let position = position.unwrap_or_else(|| {
                panic!("case {case}: the published row must be reported, got {names:?}")
            });

            // At its own place in the published order, so the rows after it keep
            // the ordinal the catalog gives them.
            let (before, after) = NEIGHBOURS;
            assert_eq!(
                (
                    names.get(position.wrapping_sub(1)).map(String::as_str),
                    names.get(position + 1).map(String::as_str)
                ),
                (Some(before), Some(after)),
                "case {case}: expected the row between {before} and {after}, got {names:?}"
            );

            let row = one(reply, &case, state::RENAME_COMMANDS_PARAMETER);
            assert_eq!(
                (
                    row.field("DataType"),
                    row.field("IsModifiable"),
                    row.field("MinimumEngineVersion"),
                    row.field("Source"),
                    row.field("ParameterValue"),
                ),
                (
                    Some("string"),
                    Some("true"),
                    Some(expected_version),
                    Some(state::PARAMETER_SOURCE_SYSTEM),
                    // Nothing is renamed until a customer names a command, so
                    // the engine's own value carries no text.
                    None,
                ),
                "case {case}: expected the published columns of the row, got {row:?}"
            );
            assert!(
                !row.node_type_specific,
                "case {case}: the setting is no node type's, got {row:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_published_set_is_the_published_renameable_command_list() {
    let emulator = Emulator::new();

    for (family, minimum_engine_version) in PUBLISHING_FAMILIES {
        if minimum_engine_version.is_none() {
            continue;
        }
        let allowed = published_set(&emulator, family).await;
        let terms: Vec<&str> = allowed.split(',').collect();

        // Every command the published list carries is a command a rename may
        // name, and no command it withholds is.
        for command in RENAMEABLE {
            assert!(
                terms.contains(&command),
                "case {family}/{command}: a command the published list carries is in the set, \
                 got {allowed}"
            );
        }
        for command in NOT_RENAMEABLE {
            assert!(
                !terms.contains(&command),
                "case {family}/{command}: the published set names no command the list withholds, \
                 got {allowed}"
            );
        }

        // The published ORDER, not an order this crate imposed: the set opens at
        // the first command of the published list and closes at its last two.
        let tail: Vec<&str> = terms.iter().rev().take(2).copied().collect();
        assert_eq!(
            (terms.first().copied(), tail),
            (Some("APPEND"), vec!["STRALGO", "ACL"]),
            "case {family}: expected the published list's own first and last terms, got {allowed}"
        );

        // No term repeated, and each spelled the way the catalog spells a
        // command name.
        let mut deduped = terms.clone();
        deduped.sort_unstable();
        deduped.dedup();
        assert_eq!(
            deduped.len(),
            terms.len(),
            "case {family}: the published set names each command once, got {allowed}"
        );
        for term in &terms {
            assert_eq!(
                *term,
                term.to_ascii_uppercase(),
                "case {family}: a command is named the way the catalog spells it, got {allowed}"
            );
        }
    }
}

#[tokio::test]
async fn a_rename_names_pairs_of_commands_the_published_set_carries() {
    let emulator = Emulator::new();

    let family = "redis7";
    let group = "rename-writes";
    create_group(&emulator, group, family).await;
    let allowed = published_set(&emulator, family).await;

    for (value, accepted) in WRITES {
        let case = format!("{family}/{}={value}", state::RENAME_COMMANDS_PARAMETER);
        if accepted {
            modify_ok(
                &emulator,
                &case,
                group,
                &[(state::RENAME_COMMANDS_PARAMETER, value)],
            )
            .await;
            let reply = describe_ok(
                &emulator,
                group,
                &[
                    ("Source", state::PARAMETER_SOURCE_USER),
                    ("MaxRecords", "100"),
                ],
            )
            .await;
            let row = one(&reply, &case, state::RENAME_COMMANDS_PARAMETER);
            assert_eq!(
                (row.field("ParameterValue"), row.field("Source")),
                (Some(value), Some(state::PARAMETER_SOURCE_USER)),
                "case {case}: expected the value that was set verbatim under the user source, \
                 got {row:?}"
            );
            // The row a customer set is still the catalog's own row otherwise.
            assert_eq!(
                row.field("AllowedValues"),
                Some(allowed.as_str()),
                "case {case}: expected the published set, got {row:?}"
            );
            continue;
        }

        // A value the published set does not cover is refused with that set, and
        // the refused write changes nothing.
        let before = effective(&emulator, &case, group, state::RENAME_COMMANDS_PARAMETER).await;
        let reply = modify(
            &emulator,
            group,
            &[(state::RENAME_COMMANDS_PARAMETER, value)],
        )
        .await;
        let message = refused(&case, &reply, 400, "InvalidParameterValue");
        assert_eq!(
            message,
            format!("invalid parameter value, allowed values are:{allowed}"),
            "case {case}: the refusal must name the published set, got {message:?}"
        );
        let after = effective(&emulator, &case, group, state::RENAME_COMMANDS_PARAMETER).await;
        assert_eq!(
            after, before,
            "case {case}: a refused write must change nothing, got {after:?}"
        );
    }

    // And the row is reported in exactly one of the two lists, whatever a
    // customer set on it.
    let reply = describe_ok(&emulator, group, &[("MaxRecords", "100")]).await;
    let rows: Vec<_> = reported(&reply)
        .into_iter()
        .filter(|row| row.name == state::RENAME_COMMANDS_PARAMETER)
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "the catalog carries one row for the setting, got {rows:?}"
    );
}
