// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the value set the command-rename row PUBLISHES.
//!
//! The rule under test: `Parameter$AllowedValues` is a catalog FACT about the
//! parameter, so the command-rename row reports the engine's published
//! renameable-command list — the same list, term for term and in the published
//! order, for every family line that publishes the row and through either read
//! that reports a catalog — rather than a set projected from the commands this
//! emulator's own data plane happens to answer. The published list withholds the
//! commands a rename would stop the service running (the connection,
//! configuration and cluster-administration commands) and carries read-only and
//! legacy spellings no cache of this emulator answers, so the two sets are not
//! each other.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`] and the engine-default driver
//! in [`crate::custom_group_parameter_catalog`]; only the HTTP status and the XML
//! body are inspected, so a set that was not projected from the persisted
//! catalog cannot pass.
//!
//! The table ranges over what the rule generalises over — the FAMILY reading the
//! catalog (the line that introduced the row, two later Redis OSS lines and two
//! Valkey lines) and the READ that reports it — so the one family a recorded call
//! happens to name is one row of many.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{create_group, describe_ok, one};
use crate::harness::Emulator;

/// The families whose line publishes the command-rename row: the line that
/// introduced it and the later lines of both Redis OSS-compatible engines.
const FAMILIES: [&str; 5] = ["redis5.0", "redis6.x", "redis7", "valkey8", "valkey9"];

/// Runs of the published list that are ADJACENT in it, so a set re-ordered by
/// this crate — alphabetically, say — cannot pass.
///
/// Source: the renameable-command list of the ElastiCache User Guide's "Renaming
/// commands" section, which is the published order: its opening run, the
/// geospatial run whose terms the engine's own command order does not sort, and
/// the closing run of spellings later releases appended. None of the three is in
/// ascending order.
const ADJACENT_RUNS: [&[&str]; 3] = [
    &["APPEND", "BITCOUNT", "BITFIELD", "BITOP", "BITPOS", "BLPOP"],
    &["GEOADD", "GEOHASH", "GEOPOS", "GEODIST", "GEORADIUS"],
    &[
        "GEORADIUS_RO",
        "GEORADIUSBYMEMBER_RO",
        "LOLWUT",
        "XSETID",
        "SUBSTR",
        "BITFIELD_RO",
        "ACL",
        "STRALGO",
    ],
];

/// Commands the published list carries that no cache of this emulator answers —
/// the terms a set projected from the served command surface would be short of.
const PUBLISHED_BUT_NOT_SERVED: [&str; 5] =
    ["STRALGO", "LOLWUT", "SUBSTR", "BITFIELD_RO", "GEORADIUSBYMEMBER_RO"];

/// Commands this emulator's data plane answers that the published list withholds
/// — the terms a set projected from the served command surface would carry too
/// many of.
const SERVED_BUT_NOT_PUBLISHED: [&str; 4] = ["AUTH", "CONFIG", "CLUSTER", "GETDEL"];

#[tokio::test]
async fn every_family_and_every_read_reports_one_published_command_set() {
    let emulator = Emulator::new();
    let mut seen: Option<String> = None;

    for (index, family) in FAMILIES.into_iter().enumerate() {
        let group = format!("published-rename-set-{index}");
        create_group(&emulator, &group, family).await;
        let defaults = engine_defaults(&emulator, family).await;
        let own = describe_ok(&emulator, &group, &[("MaxRecords", "100")]).await;

        for (read, reply) in [
            ("DescribeEngineDefaultParameters", &defaults),
            ("DescribeCacheParameters", &own),
        ] {
            let case = format!("{family} through {read}");
            let row = one(reply, &case, state::RENAME_COMMANDS_PARAMETER);
            let allowed = row
                .field("AllowedValues")
                .unwrap_or_else(|| {
                    panic!("case {case}: the row publishes a value set, got {row:?}")
                })
                .to_string();
            let terms: Vec<&str> = allowed.split(',').collect();

            // The published runs, adjacent and in the published order.
            for run in ADJACENT_RUNS {
                let at = terms
                    .windows(run.len())
                    .position(|window| window == run)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case}: expected the published run {run:?} adjacent and in \
                             order, got {allowed}"
                        )
                    });
                assert!(
                    at < terms.len(),
                    "case {case}: the run {run:?} must sit inside the set, got {allowed}"
                );
            }

            // The set is the published list and not the served command surface,
            // in both directions.
            for command in PUBLISHED_BUT_NOT_SERVED {
                assert!(
                    terms.contains(&command),
                    "case {case}: the published list carries {command} whether or not a cache \
                     answers it, got {allowed}"
                );
            }
            for command in SERVED_BUT_NOT_PUBLISHED {
                assert!(
                    !terms.contains(&command),
                    "case {case}: the published list withholds {command} though a cache answers \
                     it, got {allowed}"
                );
            }

            // One list for every family and every read: a catalog fact about the
            // parameter, not something a read composes.
            match &seen {
                None => seen = Some(allowed),
                Some(first) => assert_eq!(
                    &allowed, first,
                    "case {case}: every family and read publishes one set, got {allowed}"
                ),
            }
        }
    }

    assert!(
        seen.is_some(),
        "the table must report the row at least once, got none"
    );
}
