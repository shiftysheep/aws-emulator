// SPDX-License-Identifier: CC0-1.0

//! The ENGINE VERSIONS the graph engine of the one `rds` front door publishes, and the facts
//! a record of one carries.
//!
//! Amazon RDS, Amazon DocumentDB and Amazon Neptune are three Smithy models of ONE AWS front
//! door (`AmazonRDSv19`, API version 2014-10-31, `awsQuery`, `endpointPrefix`/`sigv4Name`
//! `rds` on all three), so the engine-version catalog it publishes for the graph engine is one
//! catalog: the same releases, the same DB parameter group family per release, the same
//! default designations and the same upgrade chain, whichever view a client addressed. The
//! table lives here once — beside the published-builds table of the same engine
//! ([`crate::neptune_engine_releases`]) — so two views cannot publish different versions of
//! one engine, which is the same reason the document engine's catalog lives in
//! [`crate::docdb_engine_catalog`].
//!
//! Nothing here names a modelled shape: it is pure data plus the rules over it, and each view
//! projects it onto its own `DBEngineVersion` / `UpgradeTarget` shapes.
//!
//! The engine numbers a release as four numeric parts (`1.4.8.0`) and publishes the first two
//! of them as that release's major version LINE, so the rows of one line are its releases in
//! ascending order rather than one sample of it: a client reads this catalog to pick the
//! version it creates a cluster with and to walk the upgrade chain from the version it runs,
//! so a line that published one row would offer no minor upgrade at all. The DB parameter
//! group family is a COLUMN rather than a derivation, because the engine writes the family of
//! its first lines as `neptune1` and the family of every later line as the line itself.

/// The engine this catalog is about, as `Engine` spells it; see
/// [`crate::neptune_engine_releases::ENGINE`], which is where the one spelling lives.
pub const ENGINE: &str = crate::neptune_engine_releases::ENGINE;

/// `DBEngineVersion$DBEngineDescription` — "the description of the database engine" — as this
/// control plane publishes it: the engine's own NAME, which is what it is recorded reporting.
/// It answers a different question from a VERSION description ([`version_description`]), which
/// names the product and the release.
pub const ENGINE_DESCRIPTION: &str = "neptune";

/// How a version description names the product: the product's own name, followed by the
/// RELEASE the version ships; see [`version_description`].
const PRODUCT: &str = "Neptune";

/// The audit log every published release exports to CloudWatch Logs.
pub const AUDIT_LOG: &str = "audit";

/// The slow-query log a release from [`SLOW_QUERY_LOG_FIRST_VERSION`] on exports.
pub const SLOW_QUERY_LOG: &str = "slowquery";

/// The earliest release that writes the slow-query log, the second log type this engine
/// exports.
///
/// Source: "Slow query logging in Amazon Neptune" (Amazon Neptune User Guide), which states
/// this minimum engine version; the recorded engine-version record of the oldest published
/// release names the audit log alone. An earlier release therefore exports that one log type
/// rather than claiming an export its engine cannot write.
pub const SLOW_QUERY_LOG_FIRST_VERSION: &str = "1.2.1.0";

/// The earliest release whose clusters can be joined into a global database, which is what
/// `DBEngineVersion$SupportsGlobalDatabases` reports per version.
///
/// Source: "Neptune global database" (Amazon Neptune User Guide), which states this minimum
/// engine version; the releases before it report the capability as absent rather than claiming
/// one their clusters cannot join.
pub const GLOBAL_DATABASE_FIRST_VERSION: &str = "1.2.0.0";

/// The serverless capacity window this engine PUBLISHES, as `(MinCapacity, MaxCapacity)` in
/// the engine's own capacity units — the window `ServerlessV2FeaturesSupport` reports, both on
/// a version of this engine and on a serverless platform version it runs on.
///
/// Source: the RECORDED reports of this front door, which publish half a capacity unit up to
/// [`SERVERLESS_CONFIGURED_CAPACITY_RANGE`]'s ceiling for this engine, rather than the
/// whole-unit floor the "Using Amazon Neptune Serverless" page of the Amazon Neptune User Guide
/// documents for a CLUSTER's own configuration; where a recording and the prose differ about
/// what a member carries, the recording is what the API reports. The floor is NOT zero either
/// way: a zero floor is how that member reports the automatic pause/resume feature, which this
/// engine's serverless clusters do not have.
///
/// It lives beside the engine-version table for the reason that table does: both views of this
/// one front door publish it, and a client reading the window through either of them must read
/// one window.
pub const SERVERLESS_CAPACITY_WINDOW: (f64, f64) = (0.5, SERVERLESS_CONFIGURED_CAPACITY_RANGE.1);

/// The capacity range a serverless CLUSTER of this engine may be CONFIGURED in, as
/// `(MinCapacity, MaxCapacity)`.
///
/// A different fact from [`SERVERLESS_CAPACITY_WINDOW`], which reports the capacity a cluster
/// RUNS AT: a capacity value this control plane will not take is refused naming "the valid
/// scaling range for this cluster", and the range that refusal states is recorded as starting
/// at ZERO capacity, while the ceiling is the same one every report publishes.
pub const SERVERLESS_CONFIGURED_CAPACITY_RANGE: (f64, f64) = (0.0, 128.0);

/// The increment a serverless capacity value is specified in: "You can specify NCU values in
/// half-step increments, such as 8, 8.5, 9, and so on"
/// (`ServerlessV2ScalingConfiguration$MinCapacity` of this engine's model), so a value off that
/// grid is a value the control plane will not take.
pub const SERVERLESS_CAPACITY_STEP: f64 = 0.5;

/// Whether a version of this engine supports an RDS READ REPLICA —
/// `DBEngineVersion$SupportsReadReplica`, "whether the database engine version supports read
/// replicas".
///
/// It does not, for any release. The member answers whether a DB INSTANCE of this version can
/// be created as a read replica of another instance, and this control plane models no such
/// operation at all: the one promotion it publishes is `PromoteReadReplicaDBCluster`, at the
/// CLUSTER level, and a reader of one of its clusters is another MEMBER of that cluster.
pub const SUPPORTS_READ_REPLICA: bool = false;

/// Whether an upgrade onto a later published version of this engine is one the service
/// applies by itself, which is what `UpgradeTarget$AutoUpgrade` reports about a target
/// ("whether the target version is applied to any source DB instances that have
/// `AutoMinorVersionUpgrade` set to true").
///
/// It is not. What this control plane applies by itself is a later BUILD of the version a
/// cluster is already on ([`crate::neptune_engine_releases`]); moving onto another published
/// version — a release of its own line as much as of a later line — is an upgrade a caller
/// asks for, so no version this catalog publishes is an automatic destination of another.
pub const APPLIES_A_PUBLISHED_VERSION_AUTOMATICALLY: bool = false;

/// Which default a published release is designated: the engine's own, its line's, or neither.
///
/// `DescribeDBEngineVersionsMessage$DefaultOnly` asks for "only the default version of the
/// specified engine or engine and major version combination", so a row carries which of the
/// two designations it holds. The engine's default version is the default of its line too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionDefault {
    /// The engine's own default version — the release a create naming no `EngineVersion`
    /// provisions — and so the default of its line as well.
    Engine,
    /// The default release of its own line, but not the engine's: what a request naming only
    /// that line resolves to.
    Line,
    /// Neither: an earlier release of a line.
    Neither,
}

impl VersionDefault {
    /// Whether this release is the engine's own default version.
    pub const fn is_engine_default(self) -> bool {
        matches!(self, Self::Engine)
    }

    /// Whether this release is the default of its own line, which the engine's default is.
    pub const fn is_line_default(self) -> bool {
        matches!(self, Self::Engine | Self::Line)
    }
}

/// One engine version this catalog publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineVersion {
    /// `EngineVersion` (`1.4.8.0`), four numeric parts.
    pub version: &'static str,
    /// The major version LINE this release belongs to (`1.4`) — the first two parts of the
    /// version, which is the granularity a DB parameter group family and a major version
    /// upgrade are named at.
    pub line: &'static str,
    /// `DBParameterGroupFamily` — the family of this release's line (`neptune1.4`, and
    /// `neptune1` for the engine's first lines).
    pub family: &'static str,
    /// Which default this release is designated; see [`VersionDefault`].
    pub default_of: VersionDefault,
}

/// The engine versions this front door publishes for the graph engine, OLDEST FIRST — the
/// order the report publishes them in, and the order an upgrade chain is read off.
///
/// A line's last row is that line's default version and the last line's last row is the
/// engine's own default ([`DEFAULT_ENGINE_VERSION`], the release a create that names no
/// version provisions).
///
/// The rows are the releases this emulator publishes, which is a PREFIX of the engine's
/// release history rather than whatever the engine published most recently: a release is
/// carried here only where its version, its line and that line's family are known, because a
/// client resolves an `EngineVersion` against this table and a row invented for a release the
/// engine may or may not have shipped would name a version no cluster can run. A release the
/// engine publishes after this table was written is therefore absent rather than guessed at,
/// and adding it is one row here that both views then serve.
pub const ENGINE_VERSIONS: &[EngineVersion] = &[
    // The 1.1 line, whose releases belong to the engine's first parameter group family.
    version("1.1.1.0", "1.1", "neptune1", VersionDefault::Neither),
    version("1.1.2.0", "1.1", "neptune1", VersionDefault::Line),
    // From the 1.2 line on, the family IS the line.
    version("1.2.0.0", "1.2", "neptune1.2", VersionDefault::Neither),
    version("1.2.0.1", "1.2", "neptune1.2", VersionDefault::Neither),
    version("1.2.0.2", "1.2", "neptune1.2", VersionDefault::Neither),
    version("1.2.1.0", "1.2", "neptune1.2", VersionDefault::Neither),
    version("1.2.1.1", "1.2", "neptune1.2", VersionDefault::Neither),
    version("1.2.1.2", "1.2", "neptune1.2", VersionDefault::Line),
    version("1.3.0.0", "1.3", "neptune1.3", VersionDefault::Neither),
    version("1.3.1.0", "1.3", "neptune1.3", VersionDefault::Neither),
    version("1.3.2.0", "1.3", "neptune1.3", VersionDefault::Neither),
    version("1.3.2.1", "1.3", "neptune1.3", VersionDefault::Neither),
    version("1.3.3.0", "1.3", "neptune1.3", VersionDefault::Neither),
    version("1.3.4.0", "1.3", "neptune1.3", VersionDefault::Line),
    version("1.4.0.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.1.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.2.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.3.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.4.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.5.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.6.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.7.0", "1.4", "neptune1.4", VersionDefault::Neither),
    version("1.4.8.0", "1.4", "neptune1.4", VersionDefault::Engine),
];

/// One catalog row, so the table above reads as a table. Columns, in order: the engine
/// version, the line it belongs to, that line's DB parameter group family, and which default
/// the release is designated.
const fn version(
    version: &'static str,
    line: &'static str,
    family: &'static str,
    default_of: VersionDefault,
) -> EngineVersion {
    EngineVersion {
        version,
        line,
        family,
        default_of,
    }
}

/// The engine's own default version: the release a create that names no `EngineVersion`
/// provisions, read off the table's own designation so a view cannot name another one.
pub const DEFAULT_ENGINE_VERSION: &str = engine_default_version();

/// [`DEFAULT_ENGINE_VERSION`], read in a CONST context: the one row the table designates the
/// engine's default. A table with no such row, or with two, is a mistake in this file rather
/// than something a caller can cause, so it fails the compile.
const fn engine_default_version() -> &'static str {
    let mut index = 0;
    let mut found: Option<&'static str> = None;
    while index < ENGINE_VERSIONS.len() {
        let candidate = &ENGINE_VERSIONS[index];
        if candidate.default_of.is_engine_default() {
            if found.is_some() {
                panic!("this catalog designates one engine default version");
            }
            found = Some(candidate.version);
        }
        index += 1;
    }
    match found {
        Some(version) => version,
        None => panic!("this catalog designates an engine default version"),
    }
}

/// Every published engine version, oldest first.
pub fn engine_versions() -> impl Iterator<Item = &'static EngineVersion> {
    ENGINE_VERSIONS.iter()
}

/// The published row of `version`, or `None` when this engine publishes no such release.
/// Matching is case-insensitive, as every version member of these models is.
pub fn engine_version(version: &str) -> Option<&'static EngineVersion> {
    ENGINE_VERSIONS
        .iter()
        .find(|published| published.version.eq_ignore_ascii_case(version))
}

/// The published row of `version`, in a CONST context, so a table of another view of this
/// front door can be keyed by the version STRING rather than by a position in this list — a
/// row inserted here then cannot silently re-assign another version's column.
///
/// A version this engine does not publish is a typo in that table rather than a value a caller
/// can send, so it fails the compile instead of being handled.
pub const fn published_row(version: &str) -> &'static EngineVersion {
    let mut index = 0;
    while index < ENGINE_VERSIONS.len() {
        let candidate = &ENGINE_VERSIONS[index];
        if crate::const_str::eq(candidate.version, version) {
            return candidate;
        }
        index += 1;
    }
    panic!("every version a table of this catalog names is one the catalog publishes")
}

/// Every DB parameter group family this catalog names, in the order its lines publish them and
/// each named once.
///
/// This is what says whether a `DBParameterGroupFamily` a request carries is a family of this
/// engine at all: a family exists exactly for a line this catalog publishes releases of, so
/// the two answers come from one table.
pub fn parameter_group_families() -> Vec<&'static str> {
    let mut families: Vec<&'static str> = Vec::new();
    for row in ENGINE_VERSIONS {
        if !families.contains(&row.family) {
            families.push(row.family);
        }
    }
    families
}

/// Whether `family` names a DB parameter group family this engine publishes; see
/// [`parameter_group_families`]. Read without regard to case, as every published name this
/// front door resolves is.
pub fn publishes_parameter_group_family(family: &str) -> bool {
    ENGINE_VERSIONS
        .iter()
        .any(|row| row.family.eq_ignore_ascii_case(family))
}

/// `DBEngineVersion$DBEngineVersionDescription` for `version`: the product's name and the
/// RELEASE that version ships.
///
/// The engine numbers a version (`1.4.8.0`) and ships builds of it (`1.4.8.0.R1`, a later
/// build for a version patched after it shipped), so the description names the release rather
/// than the version alone — read from the one shared table of published builds
/// ([`crate::neptune_engine_releases`]), which the engine's own status report reads too, so
/// the control plane and the data plane cannot name different releases of one version.
pub fn version_description(version: &str) -> String {
    format!(
        "{PRODUCT} {}",
        crate::neptune_engine_releases::release(version)
    )
}

/// The log types the release `version` can export to CloudWatch Logs —
/// `DBEngineVersion$ExportableLogTypes`, "the types of logs that the database engine has
/// available for export to CloudWatch Logs".
///
/// The audit log is exported by every published release and the slow-query log from the
/// release that introduced slow-query logging on ([`SLOW_QUERY_LOG_FIRST_VERSION`]). The
/// comparison is the shared numeric one every version-scoped capability of this front door is
/// answered with, never a text comparison: `1.2.9.0` does not precede `1.2.10.0` the way its
/// text would.
pub fn exportable_log_types(version: &str) -> Vec<&'static str> {
    let mut log_types = vec![AUDIT_LOG];
    if !precedes(version, SLOW_QUERY_LOG_FIRST_VERSION) {
        log_types.push(SLOW_QUERY_LOG);
    }
    log_types
}

/// Whether the release `version` can be joined into a global database
/// (`DBEngineVersion$SupportsGlobalDatabases`); see [`GLOBAL_DATABASE_FIRST_VERSION`].
pub fn supports_global_databases(version: &str) -> bool {
    !precedes(version, GLOBAL_DATABASE_FIRST_VERSION)
}

/// Whether release `left` was published before release `right`, comparing the numeric parts of
/// the two versions — the one comparison this front door answers a version-scoped capability
/// with ([`crate::rds_cluster_parameters::engine_version_precedes`]).
fn precedes(left: &str, right: &str) -> bool {
    crate::rds_cluster_parameters::engine_version_precedes(left, right)
}

/// The releases `version` can be upgraded to — `DBEngineVersion$ValidUpgradeTarget`, "a list
/// of engine versions that this database engine version can be upgraded to" — in the order the
/// report publishes them.
///
/// Every LATER release this catalog publishes is a destination: a later release of the line the
/// version already runs (a minor upgrade) and every release of a line published after it (a
/// major upgrade). A client reads this list to name the version it upgrades to, so it names
/// each release the control plane will move a cluster onto rather than only the next step of
/// the chain, and the newest release of the newest line, which has nothing after it, publishes
/// an empty list.
///
/// Source: the recorded engine-version record of the oldest published release, whose
/// `ValidUpgradeTarget` names the next release of its own line and then releases of the line
/// after it beyond that line's first — and the same rule the other two views of this one front
/// door publish for their engines
/// ([`crate::docdb_engine_catalog::upgrade_targets`]). Both halves are read off the table
/// itself, so a release or a line added to it moves the chain with it.
pub fn upgrade_targets(version: &str) -> Vec<&'static EngineVersion> {
    let Some(row) = engine_version(version) else {
        return Vec::new();
    };
    ENGINE_VERSIONS
        .iter()
        .filter(|target| match target.line == row.line {
            // A later release of the line this version already runs. The comparison is the
            // shared numeric one, never a text one.
            true => precedes(row.version, target.version),
            // Every release of a line published after this one.
            false => precedes(row.line, target.line),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row's line is the first two parts of its version, its family is that line's
    /// family, and every line publishes exactly one default release.
    #[test]
    fn every_line_publishes_one_default_and_names_its_own_family() {
        for row in ENGINE_VERSIONS {
            let line =
                crate::neptune_engine_releases::version_line_and_release(row.version)
                    .map(|(line, _)| line);
            assert_eq!(
                line,
                Some(row.line),
                "case {:?}: a row's line is the first two parts of its version, got {line:?}",
                row.version
            );
            let family_of_the_line: Vec<&str> = ENGINE_VERSIONS
                .iter()
                .filter(|other| other.line == row.line)
                .map(|other| other.family)
                .collect();
            assert!(
                family_of_the_line.iter().all(|family| *family == row.family),
                "case {:?}: every release of a line names that line's own family, got \
                 {family_of_the_line:?}",
                row.version
            );
        }
        for line in ENGINE_VERSIONS.iter().map(|row| row.line) {
            let defaults: Vec<&str> = ENGINE_VERSIONS
                .iter()
                .filter(|row| row.line == line && row.default_of.is_line_default())
                .map(|row| row.version)
                .collect();
            assert_eq!(
                defaults.len(),
                1,
                "case {line:?}: a line publishes exactly one default release, got {defaults:?}"
            );
        }
        assert_eq!(
            DEFAULT_ENGINE_VERSION,
            ENGINE_VERSIONS
                .iter()
                .find(|row| row.default_of.is_engine_default())
                .map(|row| row.version)
                .unwrap_or_default(),
            "the engine default is the row the table designates"
        );
    }

    /// The chain names every later release the catalog publishes: the later releases of the
    /// line the version runs, and every release of a later line.
    #[test]
    fn the_upgrade_chain_names_every_later_published_release() {
        // Rows differ along what the rule generalises over: the oldest release of the oldest
        // line, a line's last release, a release inside a later line, the engine's own latest
        // release, and a value naming no release.
        let cases: &[(&str, &[&str])] = &[
            (
                "1.1.2.0",
                &[
                    "1.2.0.0", "1.2.0.1", "1.2.0.2", "1.2.1.0", "1.2.1.1", "1.2.1.2", "1.3.0.0",
                    "1.3.1.0", "1.3.2.0", "1.3.2.1", "1.3.3.0", "1.3.4.0", "1.4.0.0", "1.4.1.0",
                    "1.4.2.0", "1.4.3.0", "1.4.4.0", "1.4.5.0", "1.4.6.0", "1.4.7.0", "1.4.8.0",
                ],
            ),
            ("1.4.6.0", &["1.4.7.0", "1.4.8.0"]),
            ("1.4.8.0", &[]),
            ("9.9.9.9", &[]),
        ];
        for (version, expected) in cases {
            let named: Vec<&str> = upgrade_targets(version)
                .into_iter()
                .map(|target| target.version)
                .collect();
            assert_eq!(
                named, *expected,
                "case {version:?}: expected the chain {expected:?}, got {named:?}"
            );
        }

        // The rule over the WHOLE table: a target is a release published after the version,
        // every such release is named, and the list is in the catalog's own order.
        for row in ENGINE_VERSIONS {
            let named: Vec<&str> = upgrade_targets(row.version)
                .into_iter()
                .map(|target| target.version)
                .collect();
            let later: Vec<&str> = ENGINE_VERSIONS
                .iter()
                .skip_while(|target| target.version != row.version)
                .skip(1)
                .map(|target| target.version)
                .collect();
            assert_eq!(
                named, later,
                "case {:?}: expected every later published release {later:?}, got {named:?}",
                row.version
            );
        }
    }

    /// The log types and the global-database capability are the RELEASE's own, read by the
    /// numeric comparison rather than by the text of a version.
    #[test]
    fn a_releases_capabilities_are_scoped_to_that_release() {
        // Rows differ along what the rule generalises over: a release before each published
        // threshold, the threshold release itself, and a later one.
        let cases: &[(&str, &[&str], bool)] = &[
            ("1.1.1.0", &[AUDIT_LOG], false),
            ("1.1.2.0", &[AUDIT_LOG], false),
            ("1.2.0.0", &[AUDIT_LOG], true),
            ("1.2.0.2", &[AUDIT_LOG], true),
            ("1.2.1.0", &[AUDIT_LOG, SLOW_QUERY_LOG], true),
            ("1.3.0.0", &[AUDIT_LOG, SLOW_QUERY_LOG], true),
            ("1.4.8.0", &[AUDIT_LOG, SLOW_QUERY_LOG], true),
        ];
        for (version, log_types, global_databases) in cases {
            assert_eq!(
                exportable_log_types(version),
                *log_types,
                "case {version:?}: expected the log types {log_types:?}"
            );
            assert_eq!(
                supports_global_databases(version),
                *global_databases,
                "case {version:?}: expected global databases {global_databases}"
            );
        }
    }

    /// A family is published exactly for a line this catalog publishes releases of, named once
    /// and resolved whatever the case of the value.
    #[test]
    fn the_published_families_are_the_lines_own() {
        let families = parameter_group_families();
        assert_eq!(
            families,
            vec!["neptune1", "neptune1.2", "neptune1.3", "neptune1.4"],
            "expected one family per published line, got {families:?}"
        );
        for family in &families {
            assert!(
                publishes_parameter_group_family(family)
                    && publishes_parameter_group_family(&family.to_ascii_uppercase()),
                "case {family:?}: a published family resolves whatever its case"
            );
        }
        for absent in ["neptune", "neptune1.1", "neptune9", "docdb5.0", ""] {
            assert!(
                !publishes_parameter_group_family(absent),
                "case {absent:?}: no line of this engine publishes it"
            );
        }
    }
}
