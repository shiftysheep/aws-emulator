// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the engine RELEASES a cache parameter group family's
//! line covers, and with them the rows its published catalog carries.
//!
//! The rule under test: a family publishes exactly the parameters whose minimum
//! engine version its own line covers, and the releases a line covers are the
//! ones this service offers on it — from the line's floor up to the HIGHEST
//! release the engine-version catalog offers for that line. So a setting the
//! engine introduced in a release above that ceiling is published by the
//! families whose own engine offers that release and by no line below it: the
//! Redis OSS 7 line is 7.0 and 7.1, and every release from 7.2 on is a Valkey
//! one, so the engine's 7.2 settings belong to the Valkey families.
//!
//! Every assertion goes over the wire through the same router the production
//! emulator mounts, reusing the harness in [`crate::harness`], the parameter
//! scanners in [`crate::describe_cache_parameters`] and the engine-default read
//! in [`crate::custom_group_parameter_catalog`]; only the HTTP status and the
//! XML body are inspected, so a row that is not projected from the persisted
//! catalog cannot pass. The table ranges over what the rule generalises over —
//! the SETTING (one the engine introduced above the Redis OSS 7 line and one it
//! introduced on that line), the version line (lines that reach the release and
//! lines that do not, over both engine catalogs) and the read that reports a
//! catalog — and the invariant below is asserted over EVERY published family
//! rather than the few a recorded call names.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::custom_group_parameter_catalog::engine_defaults;
use crate::describe_cache_parameters::{describe_ok, paged_names, reported, unpaged_names};
use crate::harness::Emulator;

/// One publication row: a family, a setting, and whether that family's line
/// reaches the engine release the setting arrived in.
///
/// Source: the engine releases this service offers (`state::CACHE_ENGINE_VERSIONS`
/// — Redis OSS up to 7.1, Valkey from 7.2 up) read against the release each
/// setting was introduced in: the SET encoding rows arrived with the engine's
/// 7.2 release, which is a Valkey release here, while the HASH encoding rows
/// arrived with 7.0, a release the Redis OSS 7 line itself has. Every setting is
/// asserted on lines that reach its release and on lines that do not, including
/// the other engine's catalog, which has neither.
const PUBLICATION_ROWS: [(&str, &str, bool); 11] = [
    ("redis6.x", "set-max-listpack-entries", false),
    ("redis7", "set-max-listpack-entries", false),
    ("valkey7", "set-max-listpack-entries", true),
    ("valkey9", "set-max-listpack-entries", true),
    ("redis7", "set-max-listpack-value", false),
    ("valkey8", "set-max-listpack-value", true),
    ("memcached1.6", "set-max-listpack-entries", false),
    // A setting the Redis OSS 7 line's OWN releases carry: that line publishes
    // it and the line below it does not.
    ("redis6.x", "hash-max-listpack-entries", false),
    ("redis7", "hash-max-listpack-entries", true),
    ("valkey9", "hash-max-listpack-entries", true),
    ("memcached1.6", "hash-max-listpack-entries", false),
];

/// The group every published family reports its catalog through.
fn default_group(family: &str) -> String {
    format!("default.{family}")
}

/// The line floor of `family` (`state::FAMILY_LINES`), the oldest release this
/// service publishes parameters for on that line.
fn line_floor(family: &str) -> &'static str {
    state::FAMILY_LINES
        .iter()
        .find(|(name, _, _)| *name == family)
        .map(|(_, _, floor)| *floor)
        .unwrap_or_else(|| panic!("case {family}: a published family names its line floor"))
}

/// The highest engine release this service OFFERS on `family`'s line, derived
/// here from the engine-version catalog rather than from the parameter module,
/// so the two cannot agree with each other by construction.
///
/// A family's name is its engine followed by the line it covers, so the line is
/// the name with the engine stripped off (`redis6.x` is the 6 line), and a line
/// the catalog offers no release for — the retired Redis OSS lines — is covered
/// by its floor alone.
fn line_ceiling(family: &str) -> &'static str {
    let engine = state::family_engine(family);
    let line = family.strip_prefix(engine).unwrap_or(family);
    let line = line.strip_suffix(".x").unwrap_or(line);
    state::CACHE_ENGINE_VERSIONS
        .iter()
        .filter(|row| row.engine == engine && state::version_matches(line, row.engine_version))
        .map(|row| row.engine_version)
        .max_by_key(|version| state::version_rank(version))
        .unwrap_or_else(|| line_floor(family))
}

#[tokio::test]
async fn a_line_publishes_the_settings_the_releases_it_offers_introduced() {
    let emulator = Emulator::new();

    for (family, parameter, published) in PUBLICATION_ROWS {
        for (read, reply) in [
            ("EngineDefaults", engine_defaults(&emulator, family).await),
            (
                "CacheParameters",
                describe_ok(&emulator, &default_group(family), &[("MaxRecords", "100")]).await,
            ),
        ] {
            let mut reported_names = paged_names(&reply);
            reported_names.extend(unpaged_names(&reply));
            let ceiling = line_ceiling(family);
            assert_eq!(
                reported_names.iter().filter(|row| *row == parameter).count(),
                usize::from(published),
                "case {family}/{read}/{parameter}: the line reaches {ceiling}, so expected \
                 published={published}, got {reported_names:?}"
            );
        }
    }
}

#[tokio::test]
async fn no_family_reports_a_parameter_from_above_the_releases_its_line_offers() {
    let emulator = Emulator::new();

    // The invariant over BOTH lists of EVERY published family: a line covers the
    // releases this service offers on it, so no version a family reports a
    // parameter under can be above the highest of them — and the ceiling itself
    // is never below the line's floor.
    for family in state::PARAMETER_GROUP_FAMILIES {
        let reply = describe_ok(
            &emulator,
            &default_group(family),
            &[("MaxRecords", "100")],
        )
        .await;
        let rows = reported(&reply);
        assert!(
            !rows.is_empty(),
            "case {family}: a published family reports its catalog, got {}",
            reply.body
        );
        let ceiling = line_ceiling(family);
        let floor = line_floor(family);
        assert!(
            state::version_rank(ceiling) >= state::version_rank(floor),
            "case {family}: the line's ceiling {ceiling} cannot be below its floor {floor}"
        );
        for row in &rows {
            let version = row
                .field("MinimumEngineVersion")
                .unwrap_or_else(|| panic!("case {family}/{}: no version: {row:?}", row.name));
            assert!(
                state::version_rank(version) <= state::version_rank(ceiling),
                "case {family}/{}: a parameter cannot apply from above the release {ceiling} \
                 this line offers, got {version}",
                row.name
            );
        }
    }
}
