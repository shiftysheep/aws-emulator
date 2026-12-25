// SPDX-License-Identifier: CC0-1.0

//! The populated VERSIONS of an intermediate table: what `PopulateIntermediateTable` starts,
//! and the data the analysis it started left behind.
//!
//! `PopulateIntermediateTable` "runs the stored query of an intermediate table and makes the
//! results available for querying. Each call creates a new version"
//! (`smithy_query(query="doc",shape="PopulateIntermediateTable")`), and the call reports the
//! ANALYSIS that run is tracked by: "use GetProtectedQuery with the returned analysis ID to track
//! progress". So a populate does two things here, and neither invents an outcome:
//!
//! * it starts the analysis the table's stored `populationAnalysisConfiguration` names — a
//!   protected QUERY for its `sqlParameters` variant and a protected JOB for its `jobParameters`
//!   variant, recorded in the very store `GetProtectedQuery` and `GetProtectedJob` read, so the
//!   `analysisId` it reports resolves to a real analysis whose own run the clock owes; and
//! * it records the VERSION that run is populating ([`IntermediateTableVersionRecord`]), in
//!   `POPULATE_STARTED` — the status of the version the model's
//!   `IntermediateTableVersionStatus` catalog (POPULATE_STARTED | POPULATE_SUCCESS |
//!   POPULATE_FAILED | RETENTION_PERIOD_EXPIRED) opens with.
//!
//! What the run PRODUCES is written onto the version by the run itself
//! ([`CleanRoomsState::apply_populated_version`], called from the write of the analysis's
//! results): the columns the statement answered with and the rows it computed. Nothing else
//! fills them in, so a version only ever holds data an analysis really produced.
//!
//! The version's own status, and its table's, follow the analysis: a version is POPULATE_STARTED
//! while the analysis is still being processed, POPULATE_SUCCESS once it succeeded and
//! POPULATE_FAILED once it failed, and the table reports the same about its latest version, with
//! the SCHEMA and the active version that a successful population gives it
//! (`IntermediateTable$schema` is "available after the table has been successfully populated").
//! That write-back is [`CleanRoomsState::apply_intermediate_table_populations`], which the
//! reporting operations of this slice materialise before they answer — the transition is owed by
//! the clock that made the analysis's own run due, not by the call that observes it.
//!
//! RETENTION is the other transition the clock owes: `IntermediateTable$retentionInDays` is "the
//! number of days that populated data is retained before expiring", so a populated version past
//! its own `expirationTime` holds no data any more and is reported
//! `RETENTION_PERIOD_EXPIRED` — the catalog's last version status — with its rows dropped.

use super::*;

use ::service_common::sql_wire_planes::sql_engine::{Cell, ResultSet};

use crate::ops::types::{
    Column, IntermediateTable, IntermediateTableActiveVersion, IntermediateTableDependency,
    IntermediateTableInheritedConstraints, IntermediateTableSchema,
    IntermediateTableVersionSummary,
};

/// `IntermediateTableVersionStatus` values this slice produces (model shape
/// `IntermediateTableVersionStatus`: POPULATE_STARTED | POPULATE_SUCCESS | POPULATE_FAILED |
/// RETENTION_PERIOD_EXPIRED). A version a populate has just recorded is POPULATE_STARTED until
/// the analysis it follows settles.
pub const VERSION_STATUS_POPULATE_STARTED: &str = "POPULATE_STARTED";
/// See [`VERSION_STATUS_POPULATE_STARTED`]: the status of a version whose analysis succeeded,
/// which is the version the table then reports as its active one.
pub const VERSION_STATUS_POPULATE_SUCCESS: &str = "POPULATE_SUCCESS";
/// See [`VERSION_STATUS_POPULATE_STARTED`]: the status of a version whose analysis did not
/// succeed, which populated no data at all.
pub const VERSION_STATUS_POPULATE_FAILED: &str = "POPULATE_FAILED";
/// See [`VERSION_STATUS_POPULATE_STARTED`]: the status of a version whose populated data has been
/// retained for the table's retention period and has expired.
pub const VERSION_STATUS_RETENTION_PERIOD_EXPIRED: &str = "RETENTION_PERIOD_EXPIRED";

/// The `IntermediateTableStatus` values a POPULATION puts a table in (model shape
/// `IntermediateTableStatus`: CREATED | POPULATE_STARTED | POPULATE_SUCCESS | POPULATE_FAILED |
/// DISALLOWED_BY_DATA_PROVIDER | BASE_TABLE_REMOVED | RETENTION_PERIOD_EXPIRED) — the statuses
/// beside [`INTERMEDIATE_TABLE_STATUS_CREATED`] that a table reaches by its stored query being
/// run over it. A table reports what its LATEST version reached, because that version is the
/// data the table holds.
pub const INTERMEDIATE_TABLE_STATUS_POPULATE_STARTED: &str = VERSION_STATUS_POPULATE_STARTED;
/// See [`INTERMEDIATE_TABLE_STATUS_POPULATE_STARTED`].
pub const INTERMEDIATE_TABLE_STATUS_POPULATE_SUCCESS: &str = VERSION_STATUS_POPULATE_SUCCESS;
/// See [`INTERMEDIATE_TABLE_STATUS_POPULATE_STARTED`].
pub const INTERMEDIATE_TABLE_STATUS_POPULATE_FAILED: &str = VERSION_STATUS_POPULATE_FAILED;
/// See [`INTERMEDIATE_TABLE_STATUS_POPULATE_STARTED`].
pub const INTERMEDIATE_TABLE_STATUS_RETENTION_PERIOD_EXPIRED: &str =
    VERSION_STATUS_RETENTION_PERIOD_EXPIRED;

/// `PopulateIntermediateTableAnalysisType` values (model shape
/// `PopulateIntermediateTableAnalysisType`: QUERY | JOB) — one per member of the
/// `PopulationAnalysisConfiguration` union the table stores, so the analysis a populate starts is
/// the kind that configuration names: a protected QUERY for `sqlParameters` and a protected JOB
/// for `jobParameters`, which "you use instead of `sqlParameters` when you populate the
/// intermediate table with results from a PySpark job".
pub const POPULATE_ANALYSIS_TYPE_QUERY: &str = "QUERY";
/// See [`POPULATE_ANALYSIS_TYPE_QUERY`].
pub const POPULATE_ANALYSIS_TYPE_JOB: &str = "JOB";

/// `BaseTableDependencyType` values (model shape `BaseTableDependencyType`: TABLE |
/// INTERMEDIATE_TABLE | ID_MAPPING_TABLE) — what kind of relation one base table of a populated
/// version is.
pub const BASE_TABLE_DEPENDENCY_TYPE_TABLE: &str = "TABLE";
/// See [`BASE_TABLE_DEPENDENCY_TYPE_TABLE`].
pub const BASE_TABLE_DEPENDENCY_TYPE_INTERMEDIATE_TABLE: &str = "INTERMEDIATE_TABLE";

/// `BaseTableParentType` values (model shape `BaseTableParentType`: DIRECT | INDIRECT), which
/// `IntermediateTableDependency$parentType` documents: "a direct dependency is a table explicitly
/// referenced in the stored query. An indirect dependency is a table referenced through another
/// intermediate table."
pub const BASE_TABLE_PARENT_TYPE_DIRECT: &str = "DIRECT";
/// See [`BASE_TABLE_PARENT_TYPE_DIRECT`].
pub const BASE_TABLE_PARENT_TYPE_INDIRECT: &str = "INDIRECT";

/// The largest number of populated versions the store holds, for the same reason as
/// [`MAX_INTERMEDIATE_TABLES`]: every `PopulateIntermediateTable` call adds one, each lives for
/// the life of the process so a listing can still report it, and past the cap the service answers
/// the `ServiceQuotaExceededException` (HTTP 402) that operation declares. The number is the
/// EMULATOR's own bound, not a published AWS default.
pub const MAX_INTERMEDIATE_TABLE_VERSIONS: usize = 5_000;

/// The most bytes of populated DATA every version of this store holds together.
///
/// CHOSEN, and the bound on what populating costs this process: a version's rows are held in
/// memory for as long as the version is, and nothing bounds how many populations a caller
/// performs, so the rows of one answer (which the engine bounds on its own) multiplied by the
/// version cap is not a bound this emulator can hold. A population whose rows would not fit in
/// what is left reports that it went past the compute there was to run it with, and holds no
/// data — rather than holding part of what the statement answered.
pub const MAX_POPULATED_BYTES: usize = 64 * 1024 * 1024;

/// How many seconds one day of a table's retention period holds, for the instant a populated
/// version expires at (`IntermediateTable$retentionInDays`, "the number of days that populated
/// data is retained before expiring").
const SECONDS_PER_RETENTION_DAY: u64 = 24 * 60 * 60;

/// How a populated version's identifier states the instant it was created at: the UTC calendar
/// instant, to the millisecond, as every instant this service reports is stated
/// ([`to_timestamp`]).
const VERSION_ID_FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.3fZ";

/// How many instants a populate tries before it reports that it could not mint an identifier for
/// the version. See [`CleanRoomsState::new_intermediate_table_version_at`]: one step is a
/// millisecond, so this is the longest run of versions that can share one millisecond.
const MAX_VERSION_ID_ATTEMPTS: u32 = 1_000;

/// The identifier a version populated at `created` carries: that instant itself, as
/// [`VERSION_ID_FORMAT`] states it. `None` for an instant the calendar cannot place.
///
/// NOT a UUID: the recorded service answers a `versionId` that is the UTC instant the version was
/// populated at, so that is what a version of this emulator is identified by — the member's
/// `UUID` target states the form the ids of this service's other resources carry, and the
/// recorded behaviour of this one is what identifies a version. It stays UNIQUE: a populate takes
/// the first instant from the call's own on that no version is already held under
/// ([`CleanRoomsState::new_intermediate_table_version_at`]), so two populations never share an
/// id, and it stays STABLE, because it is stored with the version rather than recomputed.
pub fn intermediate_table_version_id(created: SystemTime) -> Option<String> {
    let stamp = to_timestamp(created);
    let placed = ::chrono::DateTime::from_timestamp(stamp.secs(), stamp.subsec_nanos())?;
    Some(placed.format(VERSION_ID_FORMAT).to_string())
}

/// One populated version of an intermediate table: what a listing reports about it, what the
/// analysis that produced it was given, and the data that analysis left behind.
#[derive(Debug, Clone)]
pub struct IntermediateTableVersionRecord {
    /// The modelled `IntermediateTableVersionSummary`, stored as-is like every other resource of
    /// this service: every one of its members is absolute, so a listing reports it without
    /// deriving anything per caller. Its `status` is the one member another call moves — the
    /// write-back of the analysis's outcome ([`CleanRoomsState::apply_intermediate_table_populations`]).
    pub summary: IntermediateTableVersionSummary,
    /// The membership the version's table belongs to, which is what scopes a listing to one
    /// membership's own versions without resolving the table first.
    pub membership_id: String,
    /// "The runtime parameters that were used when populating this version"
    /// (`IntermediateTableActiveVersion$parameters`) — the values the populate carried, which
    /// override the defaults in the stored query.
    pub parameters: Option<HashMap<String, String>>,
    /// "The privacy constraints inherited from parent tables at the time this version was
    /// populated" (`IntermediateTableActiveVersion$inheritedConstraints`): what the analysis rules
    /// of the relations the population read state about the columns this version holds. The one
    /// such constraint a configured table's analysis rule states per COLUMN is the set its
    /// `custom` rule disallows in output, and a population is not exposed to those columns at all
    /// (a run loads only the columns a rule allows a query to read), so no column a version of
    /// this emulator holds carries one.
    pub inherited_constraints: IntermediateTableInheritedConstraints,
    /// "The list of base tables that this intermediate table depends on"
    /// (`IntermediateTable$tableDependencies`): the relations the analysis RESOLVED, reported by
    /// the run itself. `None` for an analysis whose relations this service does not resolve — a
    /// PySpark job reads through its own session rather than through a statement this service
    /// plans — so the member stays absent rather than asserting the table depends on nothing.
    pub dependencies: Option<Vec<IntermediateTableDependency>>,
    /// The columns the analysis answered with, which become the table's
    /// `IntermediateTableSchema` once the population succeeds.
    pub columns: Vec<Column>,
    /// The rows the analysis computed, one value per column above; `None` is a field that
    /// carries no value. This is the DATA the version holds: a later analysis of the same
    /// membership that reads the table reads these rows.
    pub rows: Vec<Vec<Option<String>>>,
    /// How many bytes of this process's memory those rows hold, charged against
    /// [`MAX_POPULATED_BYTES`] — zero for a version that holds none (one still being populated,
    /// one whose population failed, and one whose data has expired).
    pub bytes: usize,
}

/// What a write of a population's data into its version did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopulatedVersionWrite {
    /// The rows are the version's data.
    Written,
    /// No version of this store is being populated by that analysis, so there was nothing to
    /// write the rows into.
    NoVersion,
    /// The rows would take more room than [`MAX_POPULATED_BYTES`] leaves, so none was written.
    PastTheRoomItHad,
}

/// How many bytes of this process's memory `rows` hold.
fn rows_cost(rows: &[Vec<Option<String>>]) -> usize {
    rows.iter()
        .flatten()
        .flatten()
        .map(String::len)
        .fold(0usize, |held, value| held.saturating_add(value))
}

/// The columns an answered result set defines, as the modelled `Column` of an intermediate
/// table's schema.
///
/// The TYPE of a column is the type the engine that answered it declares, and for a computed
/// column — which has no declaration — the storage class of the first value it answered, so what
/// a populated schema reports about a column is what the data behind it really is rather than a
/// type nothing determined. A column that answered only empty values has no storage class to
/// report, and carries the engine's class for text.
pub fn populated_columns(answered: &ResultSet) -> Vec<Column> {
    answered
        .columns
        .iter()
        .enumerate()
        .map(|(position, column)| Column {
            name: column.name.clone(),
            r#type: match column.declared_type.as_deref() {
                Some(declared) if !declared.is_empty() => declared.to_ascii_uppercase(),
                _ => answered
                    .rows
                    .iter()
                    .filter_map(|row| row.get(position))
                    .find(|cell| !matches!(cell, Cell::Null))
                    .map_or(STORAGE_CLASS_TEXT, storage_class_of)
                    .to_string(),
            },
        })
        .collect()
}

/// The rows an answered result set holds, as the version stores them: one value per column, and
/// `None` for a field that carries no value — the same shape a relation's rows are read in, so a
/// later analysis loads a populated version exactly as it loads a catalog table.
pub fn populated_rows(answered: &ResultSet) -> Vec<Vec<Option<String>>> {
    answered
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Cell::Null => None,
                    held => Some(cell_text(held)),
                })
                .collect()
        })
        .collect()
}

/// The engine storage class one answered value is held in, named as the engine's own type
/// declarations name it ([`::service_common::catalog_table_rows`] declares a loaded relation's
/// columns in these classes).
fn storage_class_of(cell: &Cell) -> &'static str {
    match cell {
        Cell::Integer(_) => "INTEGER",
        Cell::Real(_) => "REAL",
        Cell::Null | Cell::Text(_) | Cell::Blob(_) => STORAGE_CLASS_TEXT,
    }
}

/// See [`storage_class_of`]: the class every value that is not a number is held in.
const STORAGE_CLASS_TEXT: &str = "TEXT";

/// When the populated data of a version created at `created` expires, for a table retained
/// `retention_in_days` days — `None` for a table that states no retention at all, which has no
/// expiry to report.
pub fn version_expiration(created: SystemTime, retention_in_days: Option<i32>) -> Option<DateTime> {
    let days = u64::try_from(retention_in_days?).ok()?;
    let retained = Duration::from_secs(days.checked_mul(SECONDS_PER_RETENTION_DAY)?);
    Some(to_timestamp(created.checked_add(retained)?))
}

/// Whether `instant` has already passed at `now`, stated the way this service states an instant:
/// to the millisecond, so a comparison reads the same values a response carries.
fn has_passed(instant: &DateTime, now: SystemTime) -> bool {
    let now = to_timestamp(now);
    (instant.secs(), instant.subsec_nanos()) <= (now.secs(), now.subsec_nanos())
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The identifier and the instant a version recorded at `created` is minted with: the first
    /// instant from `created` on that no version is already held under, so a version identified
    /// by the instant it was populated at ([`intermediate_table_version_id`]) is still an
    /// identifier of exactly one version. `None` when no instant inside
    /// [`MAX_VERSION_ID_ATTEMPTS`] of `created` is free, in which case nothing is recorded.
    pub fn new_intermediate_table_version_at(
        &self,
        created: SystemTime,
    ) -> Option<(String, SystemTime)> {
        let mut at = created;
        for _ in 0..MAX_VERSION_ID_ATTEMPTS {
            let id = intermediate_table_version_id(at)?;
            if !self.intermediate_table_versions.contains_key(&id) {
                return Some((id, at));
            }
            at = at.checked_add(Duration::from_millis(1))?;
        }
        None
    }

    /// Store `record` as a version of the table it names.
    pub fn insert_intermediate_table_version(&mut self, record: IntermediateTableVersionRecord) {
        let id = record.summary.version_id.clone();
        self.intermediate_table_versions.insert(id.clone(), record);
        self.intermediate_table_version_order.push(id);
    }

    /// Every version of `table_id` in creation order — the order a listing pages in.
    pub fn intermediate_table_versions_of(
        &self,
        table_id: &str,
    ) -> Vec<&IntermediateTableVersionRecord> {
        self.intermediate_table_version_order
            .iter()
            .filter_map(|id| self.intermediate_table_versions.get(id))
            .filter(|record| record.summary.table_id == table_id)
            .collect()
    }

    /// Write the data `analysis_id`'s run produced onto the version that analysis is populating.
    ///
    /// Called by the WRITE of the analysis's results, which is where the answered columns and
    /// rows are: a populate's analysis writes its results into the intermediate table rather than
    /// to a location of the caller's (`IntermediateTableOutputConfiguration` is "the intermediate
    /// table output configuration, present when the protected query was triggered by a populate
    /// operation"), and this is that write. The version's STATUS is not moved here: it follows
    /// the analysis's own outcome, which the analysis settles after its results are written.
    pub fn apply_populated_version(
        &mut self,
        analysis_id: &str,
        columns: Vec<Column>,
        rows: Vec<Vec<Option<String>>>,
    ) -> PopulatedVersionWrite {
        let cost = rows_cost(&rows);
        let held: usize = self
            .intermediate_table_versions
            .values()
            .map(|record| record.bytes)
            .fold(0usize, |held, version| held.saturating_add(version));
        if held.saturating_add(cost) > MAX_POPULATED_BYTES {
            return PopulatedVersionWrite::PastTheRoomItHad;
        }
        let Some(record) = self
            .intermediate_table_versions
            .values_mut()
            .find(|record| record.summary.analysis_id == analysis_id)
        else {
            return PopulatedVersionWrite::NoVersion;
        };
        record.columns = columns;
        record.rows = rows;
        record.bytes = cost;
        PopulatedVersionWrite::Written
    }

    /// Note the base tables `analysis_id`'s run resolved, as the version it populates depends on
    /// them. See [`IntermediateTableVersionRecord::dependencies`].
    pub fn apply_populated_dependencies(
        &mut self,
        analysis_id: &str,
        dependencies: Vec<IntermediateTableDependency>,
    ) {
        if let Some(record) = self
            .intermediate_table_versions
            .values_mut()
            .find(|record| record.summary.analysis_id == analysis_id)
        {
            record.dependencies = Some(dependencies);
        }
    }

    /// Materialize every intermediate-table population transition the CLOCK already owes at
    /// `now`: the outcome each started version's analysis has reached, and the expiry of every
    /// populated version whose retention period has run out.
    ///
    /// This is what a reporting operation of this slice applies before it answers, AFTER the
    /// analyses' own due runs have been materialized
    /// ([`settle_intermediate_table_populations`]): a population's outcome falls due when the
    /// analysis behind it settles, whether or not anybody calls again, so a read reports the
    /// table as the clock has already left it. It changes nothing that is not yet due — a version
    /// whose analysis is still being processed stays POPULATE_STARTED.
    pub fn apply_intermediate_table_populations(&mut self, now: SystemTime) {
        // Which started versions have an analysis that settled, in creation order, so a table
        // populated more than once ends up reporting its LATEST population.
        let settled: Vec<(String, Option<String>)> = self
            .intermediate_table_version_order
            .iter()
            .filter_map(|version_id| {
                let record = self.intermediate_table_versions.get(version_id)?;
                if record.summary.status != VERSION_STATUS_POPULATE_STARTED {
                    return None;
                }
                let outcome = self.population_analysis_outcome(
                    &record.summary.analysis_type,
                    &record.summary.analysis_id,
                )?;
                Some((version_id.clone(), outcome))
            })
            .collect();
        for (version_id, failure) in settled {
            match failure {
                None => self.apply_populate_success(&version_id, now),
                Some(reason) => self.apply_populate_failure(&version_id, reason, now),
            }
        }
        // The retention period is the lifetime of the DATA, so a populated version past its
        // expiry holds none any more; the table it was the active version of holds none either.
        let expired: Vec<String> = self
            .intermediate_table_version_order
            .iter()
            .filter(|version_id| {
                self.intermediate_table_versions
                    .get(*version_id)
                    .is_some_and(|record| {
                        record.summary.status == VERSION_STATUS_POPULATE_SUCCESS
                            && record
                                .summary
                                .expiration_time
                                .as_ref()
                                .is_some_and(|expires| has_passed(expires, now))
                    })
            })
            .cloned()
            .collect();
        for version_id in expired {
            self.apply_version_expiry(&version_id, now);
        }
    }

    /// What the analysis `analysis_id` of kind `analysis_type` has reached: `None` while it is
    /// still being processed, `Some(None)` once it succeeded, and `Some(Some(reason))` once it
    /// failed — carrying the analysis's OWN sentence about the failure, which is what the table
    /// then reports as the reason for its status.
    ///
    /// An analysis this store no longer holds at all is a FAILED population rather than one
    /// still being processed: nothing will ever run it, so the version it was populating is owed
    /// no outcome but that one, and is not left in `POPULATE_STARTED` for ever.
    fn population_analysis_outcome(
        &self,
        analysis_type: &str,
        analysis_id: &str,
    ) -> Option<Option<String>> {
        if analysis_type == POPULATE_ANALYSIS_TYPE_JOB {
            let Some(record) = self.protected_jobs.get(analysis_id) else {
                return Some(Some(population_analysis_gone_message(analysis_id)));
            };
            return match record.job.status.as_str() {
                PROTECTED_JOB_STATUS_SUCCESS => Some(None),
                status if PROTECTED_JOB_TERMINAL_STATUSES.contains(&status) => Some(Some(
                    record.job.error.as_ref().map_or_else(
                        || population_not_run_message(analysis_id, status),
                        |error| error.message.clone(),
                    ),
                )),
                _ => None,
            };
        }
        let Some(record) = self.protected_queries.get(analysis_id) else {
            return Some(Some(population_analysis_gone_message(analysis_id)));
        };
        match record.query.status.as_str() {
            PROTECTED_QUERY_STATUS_SUCCESS => Some(None),
            status if PROTECTED_QUERY_TERMINAL_STATUSES.contains(&status) => Some(Some(
                record.query.error.as_ref().map_or_else(
                    || population_not_run_message(analysis_id, status),
                    |error| error.message.clone(),
                ),
            )),
            _ => None,
        }
    }

    /// Report the version `version_id`, and the table it populated, as the population it ran
    /// left them: the table holds the columns the analysis answered with and points at this
    /// version as its active one.
    fn apply_populate_success(&mut self, version_id: &str, now: SystemTime) {
        let Some(record) = self.intermediate_table_versions.get_mut(version_id) else {
            return;
        };
        record.summary.status = VERSION_STATUS_POPULATE_SUCCESS.to_string();
        let record = record.clone();
        let Some(table) = self.intermediate_tables.get_mut(&record.summary.table_id) else {
            return;
        };
        table.status = INTERMEDIATE_TABLE_STATUS_POPULATE_SUCCESS.to_string();
        // The population succeeded, so there is nothing left to explain about the status.
        table.status_reason = None;
        // "Available after the table has been successfully populated"
        // (`IntermediateTable$schema`).
        table.schema = Some(IntermediateTableSchema {
            columns: record.columns.clone(),
        });
        table.intermediate_table_version = Some(IntermediateTableActiveVersion {
            version_id: record.summary.version_id.clone(),
            analysis_id: record.summary.analysis_id.clone(),
            analysis_type: record.summary.analysis_type.clone(),
            kms_key_arn: record.summary.kms_key_arn.clone(),
            parameters: record.parameters.clone(),
            inherited_constraints: record.inherited_constraints.clone(),
            expiration_time: record.summary.expiration_time,
        });
        if let Some(dependencies) = record.dependencies.clone() {
            table.table_dependencies = Some(dependencies);
        }
        table.update_time = to_timestamp(now);
    }

    /// Report the version `version_id`, and the table it was populating, as the population that
    /// failed left them: no data, and the analysis's own sentence as the reason.
    fn apply_populate_failure(&mut self, version_id: &str, reason: String, now: SystemTime) {
        let Some(record) = self.intermediate_table_versions.get_mut(version_id) else {
            return;
        };
        record.summary.status = VERSION_STATUS_POPULATE_FAILED.to_string();
        let table_id = record.summary.table_id.clone();
        let Some(table) = self.intermediate_tables.get_mut(&table_id) else {
            return;
        };
        table.status = INTERMEDIATE_TABLE_STATUS_POPULATE_FAILED.to_string();
        // "The reason for the current status of the intermediate table"
        // (`IntermediateTable$statusReason`): the analysis's own sentence about what it could not
        // run, never one written here.
        table.status_reason = Some(reason);
        table.update_time = to_timestamp(now);
    }

    /// Report the version `version_id` as the retention period has left it: its data is gone, and
    /// a table whose active version it was holds none.
    fn apply_version_expiry(&mut self, version_id: &str, now: SystemTime) {
        let Some(record) = self.intermediate_table_versions.get_mut(version_id) else {
            return;
        };
        record.summary.status = VERSION_STATUS_RETENTION_PERIOD_EXPIRED.to_string();
        // The data was retained for the retention period and is no longer held, so it is dropped
        // rather than left readable past the lifetime the table states for it.
        record.rows = Vec::new();
        record.bytes = 0;
        let table_id = record.summary.table_id.clone();
        let Some(table) = self.intermediate_tables.get_mut(&table_id) else {
            return;
        };
        // Only the table's ACTIVE version is the data the table holds: an older version expiring
        // says nothing about the table.
        if table
            .intermediate_table_version
            .as_ref()
            .is_none_or(|active| active.version_id != version_id)
        {
            return;
        }
        table.status = INTERMEDIATE_TABLE_STATUS_RETENTION_PERIOD_EXPIRED.to_string();
        table.intermediate_table_version = None;
        table.update_time = to_timestamp(now);
    }

    /// The table `membership_id` holds under `name` together with the version that is its DATA,
    /// where one is populated: what a later analysis of that membership reads when its statement
    /// names the table.
    pub fn populated_intermediate_table(
        &self,
        membership_id: &str,
        name: &str,
    ) -> Option<(&IntermediateTable, &IntermediateTableVersionRecord)> {
        let table = self.intermediate_table_named(membership_id, name)?;
        let active = table.intermediate_table_version.as_ref()?;
        let record = self.intermediate_table_versions.get(&active.version_id)?;
        (record.summary.status == VERSION_STATUS_POPULATE_SUCCESS).then_some((table, record))
    }

    /// Drop every version of the intermediate table `table_id`: the records, their order entries
    /// and the data they hold.
    ///
    /// A version is a version OF one table (`IntermediateTableVersionSummary$tableId`), so it is
    /// not reachable once that table is gone: it goes with it rather than staying behind, holding
    /// its rows alive and counting against the store's cap.
    pub fn remove_intermediate_table_versions_of(&mut self, table_id: &str) {
        self.intermediate_table_versions
            .retain(|_, record| record.summary.table_id != table_id);
        self.intermediate_table_version_order
            .retain(|id| self.intermediate_table_versions.contains_key(id));
    }
}

/// The sentence a population reports when the analysis behind it settled in a status that is not
/// a success and said nothing itself about why.
///
/// UNVERIFIED against the model: no documentation of `PopulateIntermediateTable` states this
/// sentence, so it is the wording this emulator reports such a population by rather than a quoted
/// published one. What it states is what is known: the analysis the populate started, and the
/// status it ended in — a cancelled or timed-out analysis carries no error of its own.
pub fn population_not_run_message(analysis_id: &str, status: &str) -> String {
    format!(
        "The analysis {analysis_id} that populates this intermediate table ended in status \
         {status}, so no data was populated."
    )
}

/// The sentence a population reports when the analysis behind it is no longer held at all, so
/// nothing will ever run it.
///
/// UNVERIFIED against the model, like [`population_not_run_message`]: it is the wording this
/// emulator reports such a population by. What it states is what is known — the analysis the
/// populate started, and that no data was populated.
pub fn population_analysis_gone_message(analysis_id: &str) -> String {
    format!(
        "The analysis {analysis_id} that populates this intermediate table is no longer held, so \
         no data was populated."
    )
}

/// Materialize the intermediate-table populations the clock owes at `now`.
///
/// The analyses' own runs come first and are performed with NO guard of this service held
/// ([`settle_protected_queries`] and [`settle_protected_jobs`] each claim, run and write back),
/// because a run is work no guard may be held for; the write-back onto the versions and their
/// tables is then a pure state transition under the guard
/// ([`CleanRoomsState::apply_intermediate_table_populations`]).
///
/// `ctx` is the calling request's own context, which a protected job's run reaches the rest of
/// this emulator through.
pub async fn settle_intermediate_table_populations<Eng: Send + Sync + 'static>(
    engine: &::std::sync::Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    now: SystemTime,
) {
    settle_protected_queries(engine, now).await;
    settle_protected_jobs(engine, ctx, now).await;
    let Some(state) = service_state(&**engine) else {
        return;
    };
    state.lock().apply_intermediate_table_populations(now);
}
