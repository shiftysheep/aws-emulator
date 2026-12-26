// SPDX-License-Identifier: CC0-1.0

//! This view's projection of the ENGINE-VERSION catalogue the shared `rds` front door
//! publishes for this engine.
//!
//! The catalogue itself — which releases exist, each release's line, that line's DB parameter
//! group family, which default a release is designated, the upgrade chain, the exportable log
//! types and the per-release capabilities — lives once in
//! [`service_common::neptune_engine_catalog`], because Amazon RDS and Amazon Neptune are two
//! views of ONE front door and a client reading this catalogue through either of them must read
//! one list. What lives here is only the projection onto THIS view's modelled shapes, which
//! each view owns.
//!
//! `DescribeDBEngineVersions` answers out of it, and so does every other answer about a release
//! — which family it belongs to ([`super::parameter_group_family`]), which families the
//! engine-default parameter reports resolve against ([`super::engine_parameters`]) — so a
//! client cannot be told a version belongs to a family the catalogue does not publish.
//!
//! It is reference data: no operation writes a row, and a report of it holds no record.

use ::service_common::neptune_engine_catalog as catalog;

use crate::ops::types::{DBEngineVersion, UpgradeTarget};

pub use ::service_common::neptune_engine_catalog::{
    engine_versions, supports_global_databases, EngineVersion, VersionDefault, ENGINE_DESCRIPTION,
    ENGINE_VERSIONS,
};

/// The published row for `engine_version`, or `None` for a value the catalogue publishes no
/// release for; see [`service_common::neptune_engine_catalog::engine_version`].
pub fn published_engine_version(engine_version: &str) -> Option<&'static EngineVersion> {
    catalog::engine_version(engine_version)
}

/// Every DB parameter group family the catalogue names, in the order its lines publish them;
/// see [`service_common::neptune_engine_catalog::parameter_group_families`].
pub fn published_parameter_group_families() -> Vec<&'static str> {
    catalog::parameter_group_families()
}

/// Whether `family` names a DB parameter group family this control plane publishes; see
/// [`published_parameter_group_families`].
pub fn publishes_parameter_group_family(family: &str) -> bool {
    catalog::publishes_parameter_group_family(family)
}

/// `DBEngineVersion$DBEngineVersionDescription` for `engine_version`: the product's name and
/// the RELEASE that version ships; see
/// [`service_common::neptune_engine_catalog::version_description`].
pub fn engine_version_description(engine_version: &str) -> String {
    catalog::version_description(engine_version)
}

/// The log types the release `engine_version` exports to CloudWatch Logs, as the modelled
/// member carries them; see
/// [`service_common::neptune_engine_catalog::exportable_log_types`].
pub fn exportable_log_types(engine_version: &str) -> Vec<String> {
    catalog::exportable_log_types(engine_version)
        .into_iter()
        .map(|log_type| log_type.to_string())
        .collect()
}

/// The versions `row` can be upgraded to, as the modelled `UpgradeTarget` list —
/// `DBEngineVersion$ValidUpgradeTarget`, "a list of engine versions that this database engine
/// version can be upgraded to".
///
/// Which releases those are is the shared catalogue's rule
/// ([`service_common::neptune_engine_catalog::upgrade_targets`]): every later release the
/// catalogue publishes — a later release of the line the version runs, and every release of a
/// line published after it. Every capability a target reports is the TARGET's own, read from
/// the same catalogue — a caller decides whether to take an upgrade by what it would be running
/// afterwards.
pub fn valid_upgrade_targets(row: &EngineVersion) -> Vec<UpgradeTarget> {
    catalog::upgrade_targets(row.version)
        .into_iter()
        .map(|target| UpgradeTarget {
            engine: Some(catalog::ENGINE.to_string()),
            engine_version: Some(target.version.to_string()),
            description: Some(catalog::version_description(target.version)),
            auto_upgrade: Some(catalog::APPLIES_A_PUBLISHED_VERSION_AUTOMATICALLY),
            is_major_version_upgrade: Some(target.line != row.line),
            supports_global_databases: Some(catalog::supports_global_databases(target.version)),
        })
        .collect()
}

/// One published engine version as the modelled `DBEngineVersion`.
///
/// Every member is the catalogue ROW's own or derived from it. The character-set and time-zone
/// members are left absent: the model states `DefaultCharacterSet` and
/// `SupportedCharacterSets` as "(Not supported by Neptune)", and this engine takes no
/// `Timezone` on a create either, so a request that asks for them
/// (`ListSupportedCharacterSets`, `ListSupportedTimezones`) is answered with the records it
/// would have narrowed rather than with invented sets.
pub fn engine_version_to_shape(row: &EngineVersion) -> DBEngineVersion {
    let exportable: Vec<String> = catalog::exportable_log_types(row.version)
        .into_iter()
        .map(|log_type| log_type.to_string())
        .collect();
    DBEngineVersion {
        engine: Some(catalog::ENGINE.to_string()),
        engine_version: Some(row.version.to_string()),
        db_parameter_group_family: Some(row.family.to_string()),
        db_engine_description: Some(catalog::ENGINE_DESCRIPTION.to_string()),
        db_engine_version_description: Some(catalog::version_description(row.version)),
        default_character_set: None,
        supported_character_sets: None,
        valid_upgrade_target: Some(valid_upgrade_targets(row)),
        supported_timezones: None,
        supports_log_exports_to_cloudwatch_logs: Some(!exportable.is_empty()),
        exportable_log_types: Some(exportable),
        supports_read_replica: Some(catalog::SUPPORTS_READ_REPLICA),
        supports_global_databases: Some(catalog::supports_global_databases(row.version)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The version a cluster is created with when the request names none is the version the
    /// shared catalogue designates the engine's default, so the two cannot name different
    /// releases.
    #[test]
    fn the_engine_default_version_is_the_catalogues_own() {
        assert_eq!(
            crate::state::DEFAULT_ENGINE_VERSION,
            catalog::DEFAULT_ENGINE_VERSION,
            "the version a create provisions is the catalogue's own default"
        );
    }

    /// A record's log-type members agree with each other: the catalogue publishes at least one
    /// log type for every release, so every record reports that it can export to CloudWatch
    /// Logs.
    #[test]
    fn every_record_reports_the_log_types_of_its_own_release() {
        for row in engine_versions() {
            let record = engine_version_to_shape(row);
            let reported = record.exportable_log_types.clone().unwrap_or_default();
            let expected: Vec<String> = catalog::exportable_log_types(row.version)
                .into_iter()
                .map(|log_type| log_type.to_string())
                .collect();
            assert_eq!(
                reported, expected,
                "case {:?}: expected the release's own log types {expected:?}, got {reported:?}",
                row.version
            );
            assert_eq!(
                record.supports_log_exports_to_cloudwatch_logs,
                Some(!reported.is_empty()),
                "case {:?}: the export flag follows the log types the release publishes",
                row.version
            );
        }
    }
}
