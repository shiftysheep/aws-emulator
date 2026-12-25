// SPDX-License-Identifier: CC0-1.0

//! The report OBJECTS a migration writes: where each report is written, what it
//! holds, and the object the general purpose bucket ends up holding for it.
//!
//! A migration's `migrationOutput` names a bucket and a prefix per report, and
//! each report overview reports "its key, its checksum" once the report is
//! written (`ReportOverview`). So a report this emulator reports a key for is a
//! report it really WROTE: the object stands in the bucket the migration named,
//! at the key reported, and the checksum reported is the one the object store
//! computed over the bytes it stored — never a value made up here. A client told
//! to review a compatibility report can therefore fetch it and verify it.
//!
//! WHICH reports are written is what the migration knows the content of:
//!
//! * the table compatibility report — "the sample object that the schema is
//!   inferred from ... and one row for each destination column", written "when
//!   planning finishes" — and the object compatibility report — "one row for each
//!   source object under the source table's location, with whether the migration
//!   includes the object", written "when planning finishes" — are both read off
//!   the scan of the source ([`super::SourceScan`]), so both are written by the
//!   call that plans the migration: the one that reads the source table and the
//!   objects standing under its location.
//! * the object migration report, "one row for each source object that the
//!   migration tried to migrate, with whether it migrated, how it was
//!   transformed, and why it failed", is written "once, when the migration
//!   ends". Its rows are the outcome of MOVING the data, which the migration of
//!   this store really does ([`super::migration_commit`]): the objects it tried
//!   to migrate are the ones its plan covered
//!   ([`Migration::scanned_objects`]), and whether each migrated is what the
//!   state the migration ended in says of them. The migration ends at an instant
//!   the CLOCK owes rather than in the call that started it, so the report is
//!   written when that end is materialised
//!   ([`write_due_object_migration_reports`]). A migration that never ran its
//!   plan tried to migrate nothing, so nothing is written for it — the model's
//!   own "It isn't written if planning fails or if a sync has nothing to
//!   migrate".
//!
//! WHEN a written report is reported is the model's own instant: "This value is
//! returned after the migration writes the report", and the compatibility reports
//! are written when planning finishes — so [`Migration::written_report`] answers
//! nothing until the migration's planning has finished, and a migration cancelled
//! while it was still planning reports no report location at all.

use ::aws_sdk_s3::primitives::ByteStream;
use ::aws_sdk_s3::Client;
use ::smithy_server_runtime::OperationContext;

use super::*;

/// The layout segment the reports of one migration stand under, between the
/// report's own folder and the object: the reports carry a version of their own
/// layout, so a later layout can stand beside this one rather than replace it.
const REPORT_LAYOUT_VERSION: &str = "v1";

/// The object a report's ROWS are written to.
const REPORT_FILE_NAME: &str = "report.csv";

/// The object that NAMES a report's files and their checksums: "For the object
/// compatibility and object migration reports, this is the report's manifest"
/// (`ReportOverview$key`).
const REPORT_MANIFEST_NAME: &str = "manifest.json";

/// The version a manifest declares of its own document layout.
const REPORT_MANIFEST_VERSION: u64 = 1;

/// The header row of the object compatibility report: one row for each source
/// object, with whether the plan includes it and its most severe blocking
/// finding (`MigrationOutputOverview$objectCompatibilityReport`).
const OBJECT_COMPATIBILITY_COLUMNS: [&str; 3] =
    ["sourceObject", "includedInPlan", "blockingFinding"];

/// The header row of the object migration report: one row for each source object
/// the migration tried to migrate, "with whether it migrated, how it was
/// transformed, and why it failed"
/// (`MigrationOutputOverview$objectMigrationReport`) — the transformation being
/// the migration policies the object's records were written into the destination
/// table under, the same two the table compatibility report states per column.
const OBJECT_MIGRATION_COLUMNS: [&str; 5] = [
    "sourceObject",
    "migrated",
    "unmatchedSourceFieldsPolicy",
    "incompatibleValuesPolicy",
    "failureReason",
];

/// The header row of the table compatibility report: the sample object the
/// schema is inferred from, and one row per destination column with the policies
/// that apply to it and its blocking finding
/// (`MigrationOutputOverview$tableCompatibilityReport`).
const TABLE_COMPATIBILITY_COLUMNS: [&str; 6] = [
    "sourceObjectSampled",
    "destinationColumn",
    "sourceType",
    "unmatchedSourceFieldsPolicy",
    "incompatibleValuesPolicy",
    "blockingFinding",
];

/// One of the reports a migration writes — the three members of
/// `MigrationOutputOverview`, each written under its own prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MigrationReport {
    /// "The table compatibility report".
    TableCompatibility,
    /// "The object compatibility report".
    ObjectCompatibility,
    /// "The object migration report".
    ObjectMigration,
}

impl MigrationReport {
    /// Every report `MigrationOutputOverview` names, for exhaustiveness checks.
    pub const ALL: &'static [Self] = &[
        Self::TableCompatibility,
        Self::ObjectCompatibility,
        Self::ObjectMigration,
    ];

    /// The prefix the migration was started with for this report, or `None` when
    /// the request named none for it — "If you don't specify a prefix for a
    /// report, its keys start at the root of the bucket".
    pub fn configured_prefix(self, reports: &MigrationReports) -> Option<&str> {
        match self {
            Self::TableCompatibility => reports.table_compatibility_prefix.as_deref(),
            Self::ObjectCompatibility => reports.object_compatibility_prefix.as_deref(),
            Self::ObjectMigration => reports.object_migration_prefix.as_deref(),
        }
    }

    /// The folder this report's objects stand in, under its prefix and the
    /// migration's own id.
    fn folder(self) -> &'static str {
        match self {
            Self::TableCompatibility => "table-compatibility-report",
            Self::ObjectCompatibility => "object-compatibility-report",
            Self::ObjectMigration => "object-migration-report",
        }
    }
}

/// A report a migration WROTE: the object it stands in, and the checksum the
/// object store computed over the bytes it holds.
///
/// Both members are facts about an object that really exists in the bucket the
/// migration named, so a read of the migration reports a location a client can
/// fetch and a checksum it can verify what it fetched against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenReport {
    /// "The key of the report object in the bucket" (`ReportOverview$key`).
    pub key: String,
    /// "The Base64-encoded CRC64NVME checksum of the object that `key` names"
    /// (`ReportOverview$checksumCRC64NVME`), as the object store answered it for
    /// the write that stored the object.
    pub checksum_crc64_nvme: String,
}

/// The report objects ONE migration has written: one slot per report the model
/// names, filled for a report whose object really stands in the bucket.
///
/// A record rather than a map keyed by the report, so the three slots a migration
/// has are the three reports the model declares and no lookup can ask for a
/// fourth.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WrittenReports {
    /// The table compatibility report's object, once written.
    pub table_compatibility: Option<WrittenReport>,
    /// The object compatibility report's manifest, once written.
    pub object_compatibility: Option<WrittenReport>,
    /// The object migration report's manifest, once written.
    pub object_migration: Option<WrittenReport>,
}

impl WrittenReports {
    /// The object the report `report` stands in, or `None` for one that has not
    /// been written.
    pub fn get(&self, report: MigrationReport) -> Option<&WrittenReport> {
        match report {
            MigrationReport::TableCompatibility => self.table_compatibility.as_ref(),
            MigrationReport::ObjectCompatibility => self.object_compatibility.as_ref(),
            MigrationReport::ObjectMigration => self.object_migration.as_ref(),
        }
    }

    /// Record `written` as the object the report `report` stands in.
    pub fn set(&mut self, report: MigrationReport, written: WrittenReport) {
        let slot = match report {
            MigrationReport::TableCompatibility => &mut self.table_compatibility,
            MigrationReport::ObjectCompatibility => &mut self.object_compatibility,
            MigrationReport::ObjectMigration => &mut self.object_migration,
        };
        *slot = Some(written);
    }

    /// Whether no report of this migration has been written.
    pub fn is_empty(&self) -> bool {
        MigrationReport::ALL
            .iter()
            .all(|report| self.get(*report).is_none())
    }

    /// Take every report `written` holds into this record, leaving the slots it
    /// fills none of alone.
    fn merge(&mut self, written: WrittenReports) {
        for report in MigrationReport::ALL {
            if let Some(stored) = written.get(*report) {
                self.set(*report, stored.clone());
            }
        }
    }
}

impl Migration {
    /// The object this migration's report `report` stands in, as a read reports
    /// it — and `None` for a report the migration has not written.
    ///
    /// "This value is returned after the migration writes the report"
    /// (`ReportOverview$key`), and the compatibility reports are written when
    /// planning finishes, which is the same instant
    /// [`Migration::has_valid_plan`] becomes answerable: so a migration whose
    /// planning has not finished — and one cancelled while it was still planning
    /// — reports no report location, even though the planning that was running
    /// had already stored the object.
    pub fn written_report(&self, report: MigrationReport) -> Option<&WrittenReport> {
        self.has_valid_plan
            .is_some()
            .then(|| self.report_objects.get(report))
            .flatten()
    }
}

impl ComAmazonawsS3tablesS3tablebucketsState {
    /// Record the report objects the migration `migration_id` wrote.
    ///
    /// The one place a written report is recorded, so the key and checksum a
    /// read reports always belong together and name one stored object. A
    /// migration the store no longer holds records nothing.
    pub fn record_written_reports(&mut self, migration_id: &str, written: WrittenReports) {
        if let Some(migration) = self.migrations.get_mut(migration_id) {
            migration.report_objects.merge(written);
        }
    }
}

/// The key one object of a migration's report `report` is written at: the prefix
/// the request named for that report, then the migration's own id, the report's
/// folder, the layout version and the object's name.
///
/// A report the request named no prefix for starts at the root of the bucket, and
/// a prefix the request spelled with the layout's own separator at its end names
/// the same place as one without it.
fn report_object_key(
    prefix: Option<&str>,
    migration_id: &str,
    report: MigrationReport,
    file: &str,
) -> String {
    let folder = report.folder();
    let under = prefix.unwrap_or_default().trim_end_matches('/');
    if under.is_empty() {
        format!("{migration_id}/{folder}/{REPORT_LAYOUT_VERSION}/{file}")
    } else {
        format!("{under}/{migration_id}/{folder}/{REPORT_LAYOUT_VERSION}/{file}")
    }
}

/// The compatibility reports of the migration `migration_id`, WRITTEN into the
/// bucket its `migrationOutput` names: each one stored as an object of that
/// bucket and answered as the location and checksum a read of the migration
/// reports for it.
///
/// A report the object store did not accept is absent from the answer rather than
/// recorded, so a read reports a key only for an object that is really there: the
/// bucket "must be a general purpose bucket in your account ... and the migration
/// role must be able to write objects to it"
/// (`StartTableMigration$migrationOutput`), and a migration whose reports could
/// not be written is a migration that wrote none.
///
/// Call it with NO guard on this service's store held: it awaits the object
/// store.
pub async fn written_planning_reports(
    ctx: &OperationContext<'_>,
    region: &str,
    migration_id: &str,
    reports: &MigrationReports,
    scan: &SourceScan,
    settings: DataMigration,
) -> WrittenReports {
    let mut written = WrittenReports::default();
    let Some((client, bucket)) = report_object_store(ctx, region, reports) else {
        return written;
    };

    // The table compatibility report is the report ITSELF: "for the table
    // compatibility report, it is the report itself" (`ReportOverview$key`), so
    // the object the key names carries the rows and there is no manifest.
    let report = MigrationReport::TableCompatibility;
    if let Some(document) = csv_document(&table_compatibility_rows(scan, settings)) {
        let key = report_object_key(
            report.configured_prefix(reports),
            migration_id,
            report,
            REPORT_FILE_NAME,
        );
        if let Some(stored) = stored_report_object(&client, &bucket, key, document).await {
            written.set(report, stored);
        }
    }

    // The object compatibility report has a MANIFEST: the rows go in a report
    // file, and the key reported names the manifest that lists that file and its
    // checksum ("For a report that has a manifest, the manifest lists the
    // checksum of each report file", `ReportOverview$checksumCRC64NVME`).
    let report = MigrationReport::ObjectCompatibility;
    if let Some(stored) = stored_manifested_report(
        &client,
        &bucket,
        migration_id,
        report,
        reports,
        &object_compatibility_rows(scan),
    )
    .await
    {
        written.set(report, stored);
    }
    written
}

/// The OBJECT MIGRATION report of every migration whose ending has made it due,
/// written into the bucket each migration named and recorded against it.
///
/// "The migration writes it once, when the migration ends"
/// (`MigrationOutputOverview$objectMigrationReport`): the ending falls due on the
/// clock, so the report is written where that ending is materialised, at the
/// instant it was owed, and once — a migration whose report already stands in the
/// bucket is no longer due ([`Migration::owes_an_object_migration_report`]), so
/// two reads of a migration nobody updated answer the same location.
///
/// Call it with NO guard on this service's store held: it awaits the object
/// store.
pub async fn write_due_object_migration_reports(
    ctx: &OperationContext<'_>,
    region: &str,
    state: &::engine::ServiceState<ComAmazonawsS3tablesS3tablebucketsState>,
) {
    let due = state.lock().object_migration_reports_due();
    for report in due {
        let written = written_object_migration_report(ctx, region, &report).await;
        if !written.is_empty() {
            state
                .lock()
                .record_written_reports(&report.migration_id, written);
        }
    }
}

/// The object migration report one migration owes, and everything the report is
/// written from: read out of the record under the store's guard, so the write
/// itself awaits the object store with nothing held.
#[derive(Debug, Clone)]
pub struct DueObjectMigrationReport {
    /// The migration the report belongs to, which is also the path segment its
    /// objects stand under.
    migration_id: String,
    /// Where that migration's reports go: the bucket and the prefix of each one.
    reports: MigrationReports,
    /// The objects the scan of the source found, which the rows of the report
    /// are the planned ones of.
    objects: Vec<ScannedSourceObject>,
    /// The migration policies the objects' records were written under.
    settings: DataMigration,
    /// Whether the objects the plan covered MIGRATED: "succeeded - Every planned
    /// object migrated" (`GetTableMigrationResponse$state`), and a migration that
    /// ended any other way wrote none of them to the destination table.
    migrated: bool,
}

impl ComAmazonawsS3tablesS3tablebucketsState {
    /// The object migration report every resident migration owes, as of the state
    /// each migration now stands in.
    ///
    /// A migration whose `migrationOutput` names no bucket this emulator can
    /// address is left out by the write itself, not here: this answers what is
    /// OWED, and what could be stored is what the object store accepted.
    pub fn object_migration_reports_due(&self) -> Vec<DueObjectMigrationReport> {
        self.migrations
            .values()
            .filter(|migration| migration.owes_an_object_migration_report())
            .map(|migration| DueObjectMigrationReport {
                migration_id: migration.id.clone(),
                reports: migration.reports.clone(),
                objects: migration.scanned_objects.clone(),
                settings: migration.data_migration,
                migrated: migration.state == MigrationState::Succeeded,
            })
            .collect()
    }
}

/// The object migration report of one migration, WRITTEN into the bucket its
/// `migrationOutput` names: the rows in a report file and the manifest that names
/// that file, answered as the location and checksum a read of the migration
/// reports for it.
///
/// A migration whose plan covered no object tried to migrate none, so there are no
/// rows to state and nothing is written — the report "isn't written if planning
/// fails or if a sync has nothing to migrate".
async fn written_object_migration_report(
    ctx: &OperationContext<'_>,
    region: &str,
    due: &DueObjectMigrationReport,
) -> WrittenReports {
    let mut written = WrittenReports::default();
    let rows = object_migration_rows(&due.objects, due.settings, due.migrated);
    // The header alone is no report: a migration that tried to migrate no object
    // writes none.
    if rows.len() < 2 {
        return written;
    }
    let Some((client, bucket)) = report_object_store(ctx, region, &due.reports) else {
        return written;
    };
    let report = MigrationReport::ObjectMigration;
    if let Some(stored) = stored_manifested_report(
        &client,
        &bucket,
        &due.migration_id,
        report,
        &due.reports,
        &rows,
    )
    .await
    {
        written.set(report, stored);
    }
    written
}

/// The object store the reports of a migration go to: a client addressed in the
/// migration's own Region, and the bucket its `migrationOutput` names.
///
/// `None` when neither addresses anything — a value that is no Region label, or a
/// bucket ARN naming no resource — so a migration whose reports could not be
/// written is a migration that wrote none.
fn report_object_store(
    ctx: &OperationContext<'_>,
    region: &str,
    reports: &MigrationReports,
) -> Option<(Client, String)> {
    // The Region reaches the AUTHORITY of the in-process endpoint, which is the
    // one place a Region is not just data, so a value that is no Region label
    // addresses no object store and nothing is written for it.
    let region = ::service_common::arn::region_label(region)?;
    // "Specify the ARN, not the bucket name" (`MigrationOutputConfiguration$bucket`):
    // the bucket the reports go to is the resource that ARN names.
    let bucket = ::service_common::arn::resource(&reports.bucket).filter(|name| !name.is_empty())?;
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    Some((client, bucket.to_string()))
}

/// One report that has a MANIFEST, stored: the rows go in a report file, and the
/// object the key names is the manifest that lists that file, its checksum and
/// how many rows it carries ("For a report that has a manifest, the manifest
/// lists the checksum of each report file",
/// `ReportOverview$checksumCRC64NVME`).
///
/// `None` when the object store did not accept either object: a report whose rows
/// are not standing in the bucket has no manifest to report.
async fn stored_manifested_report(
    client: &Client,
    bucket: &str,
    migration_id: &str,
    report: MigrationReport,
    reports: &MigrationReports,
    rows: &[Vec<String>],
) -> Option<WrittenReport> {
    let prefix = report.configured_prefix(reports);
    // The rows of the report are its objects; the header is not one of them.
    let counted = rows.len().saturating_sub(1);
    let document = csv_document(rows)?;
    let file_key = report_object_key(prefix, migration_id, report, REPORT_FILE_NAME);
    let file = stored_report_object(client, bucket, file_key, document).await?;
    let manifest = report_manifest(migration_id, &file, counted)?;
    let key = report_object_key(prefix, migration_id, report, REPORT_MANIFEST_NAME);
    stored_report_object(client, bucket, key, manifest).await
}

/// One report object, STORED: the bytes written to `key` of `bucket`, answered
/// with the checksum the object store computed for them.
///
/// `None` when the store did not accept the write, or did not answer a CRC64NVME
/// checksum for it — a key with no checksum beside it would be a location this
/// service claims without being able to say what stands there.
async fn stored_report_object(
    client: &Client,
    bucket: &str,
    key: String,
    body: Vec<u8>,
) -> Option<WrittenReport> {
    let stored = client
        .put_object()
        .bucket(bucket)
        .key(&key)
        // What the object IS, declared by the service that writes it rather than
        // left for the transport to invent
        // ([`::service_common::web_media_type`]).
        .content_type(::service_common::web_media_type::media_type_of_path(&key))
        .body(ByteStream::from(body))
        .send()
        .await
        .ok()?;
    Some(WrittenReport {
        checksum_crc64_nvme: stored.checksum_crc64_nvme()?.to_string(),
        key,
    })
}

/// The rows of the object compatibility report: the header, then one row for each
/// source object the scan found under the source table's location, with whether
/// the migration's plan includes it.
///
/// "Categories with no blocking findings are left out"
/// (`ReportOverview$invalidFindings`): a migration of this store blocks no
/// object, so every row's finding column is empty.
fn object_compatibility_rows(scan: &SourceScan) -> Vec<Vec<String>> {
    let mut rows = vec![OBJECT_COMPATIBILITY_COLUMNS
        .iter()
        .map(|column| (*column).to_string())
        .collect()];
    for object in &scan.objects {
        rows.push(vec![
            object.key.clone(),
            object.planned.to_string(),
            String::new(),
        ]);
    }
    rows
}

/// The rows of the object migration report: the header, then one row for each
/// source object the migration TRIED to migrate — the objects its plan covered —
/// with whether it migrated, the policies its records were written under, and why
/// it failed.
///
/// `migrated` is the answer for every planned object alike: "succeeded - Every
/// planned object migrated" (`GetTableMigrationResponse$state`), and a migration
/// that ended any other way wrote none of them. No object of a migration of this
/// store fails on its own, so no row states a failure.
fn object_migration_rows(
    objects: &[ScannedSourceObject],
    settings: DataMigration,
    migrated: bool,
) -> Vec<Vec<String>> {
    let mut rows = vec![OBJECT_MIGRATION_COLUMNS
        .iter()
        .map(|column| (*column).to_string())
        .collect()];
    for object in objects.iter().filter(|object| object.planned) {
        rows.push(vec![
            object.key.clone(),
            migrated.to_string(),
            settings.unmatched_source_fields.as_wire().to_string(),
            settings.incompatible_values.as_wire().to_string(),
            String::new(),
        ]);
    }
    rows
}

/// The rows of the table compatibility report: the header, then one row for each
/// column of the schema the migration infers for its destination table, naming
/// the source object the schema was inferred from and the migration policies in
/// force for that column.
///
/// The sample object is the first object the plan covers, since the schema is
/// inferred from an object the migration migrates; a plan that covers none names
/// no sample.
fn table_compatibility_rows(scan: &SourceScan, settings: DataMigration) -> Vec<Vec<String>> {
    let sampled = scan
        .objects
        .iter()
        .find(|object| object.planned)
        .map(|object| object.key.clone())
        .unwrap_or_default();
    let mut rows = vec![TABLE_COMPATIBILITY_COLUMNS
        .iter()
        .map(|column| (*column).to_string())
        .collect()];
    for column in &scan.columns {
        rows.push(vec![
            sampled.clone(),
            column.name.clone(),
            column.data_type.clone(),
            settings.unmatched_source_fields.as_wire().to_string(),
            settings.incompatible_values.as_wire().to_string(),
            String::new(),
        ]);
    }
    rows
}

/// `rows` as one comma-separated-values document, written by the `csv`
/// implementation itself so a key carrying the separator or a quote is escaped
/// the way the format states rather than by a table written out here.
fn csv_document(rows: &[Vec<String>]) -> Option<Vec<u8>> {
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    for row in rows {
        writer.write_record(row).ok()?;
    }
    writer.flush().ok()?;
    writer.into_inner().ok()
}

/// The manifest of a report: the report file it is the manifest of, with the
/// checksum the object store computed for that file and how many rows it carries.
fn report_manifest(migration_id: &str, file: &WrittenReport, rows: usize) -> Option<Vec<u8>> {
    let document = ::serde_json::json!({
        "version": REPORT_MANIFEST_VERSION,
        "migrationId": migration_id,
        "reportFiles": [{
            "key": file.key,
            "checksumCRC64NVME": file.checksum_crc64_nvme,
            "rowCount": rows,
        }],
    });
    ::serde_json::to_vec(&document).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scan that found `objects` under a table declaring `columns`.
    fn scanned(objects: &[(&str, bool)], columns: &[(&str, &str)]) -> SourceScan {
        SourceScan {
            counts: SourceObjects {
                scanned: objects.len() as u64,
                planned: objects.iter().filter(|(_, planned)| *planned).count() as u64,
                partitions: 0,
                // The reports below carry a row per object and per column, not
                // the records those objects hold, so no case here counts any.
                records: 0,
            },
            objects: objects
                .iter()
                .map(|(key, planned)| ScannedSourceObject {
                    key: (*key).to_string(),
                    planned: *planned,
                    ..ScannedSourceObject::default()
                })
                .collect(),
            columns: columns
                .iter()
                .map(|(name, data_type)| SourceTableColumn {
                    name: (*name).to_string(),
                    data_type: (*data_type).to_string(),
                })
                .collect(),
        }
    }

    /// The rows of a document this module wrote, read back with the same
    /// implementation that wrote it.
    fn rows_of(document: &[u8]) -> Vec<Vec<String>> {
        ::csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(document)
            .records()
            .filter_map(Result::ok)
            .map(|record| record.iter().map(str::to_string).collect())
            .collect()
    }

    /// RULE: a report object stands under the prefix the request named for that
    /// report, then the migration's own id, the report's folder, the layout
    /// version and the object's name — and a report the request named no prefix
    /// for starts at the root of the bucket.
    #[test]
    fn a_report_object_stands_under_the_prefix_the_request_named_for_it() {
        /// (case, the prefix the request named, the report, the object, the key)
        type Row<'a> = (
            &'a str,
            Option<&'a str>,
            MigrationReport,
            &'a str,
            &'a str,
        );
        let rows: &[Row<'_>] = &[
            (
                "no prefix at all, so the keys start at the root of the bucket",
                None,
                MigrationReport::TableCompatibility,
                REPORT_FILE_NAME,
                "mig-1/table-compatibility-report/v1/report.csv",
            ),
            (
                "a prefix without the layout's own separator at its end",
                Some("reports"),
                MigrationReport::TableCompatibility,
                REPORT_FILE_NAME,
                "reports/mig-1/table-compatibility-report/v1/report.csv",
            ),
            (
                "a prefix spelled with that separator at its end",
                Some("reports/"),
                MigrationReport::ObjectCompatibility,
                REPORT_MANIFEST_NAME,
                "reports/mig-1/object-compatibility-report/v1/manifest.json",
            ),
            (
                "a nested prefix",
                Some("audit/2026/reports"),
                MigrationReport::ObjectCompatibility,
                REPORT_FILE_NAME,
                "audit/2026/reports/mig-1/object-compatibility-report/v1/report.csv",
            ),
            (
                "an empty prefix, which names the root as naming none does",
                Some(""),
                MigrationReport::ObjectMigration,
                REPORT_MANIFEST_NAME,
                "mig-1/object-migration-report/v1/manifest.json",
            ),
            (
                "the object migration report under its own prefix",
                Some("reports"),
                MigrationReport::ObjectMigration,
                REPORT_MANIFEST_NAME,
                "reports/mig-1/object-migration-report/v1/manifest.json",
            ),
        ];
        for (case, prefix, report, file, expected) in rows {
            let actual = report_object_key(*prefix, "mig-1", *report, file);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the key {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the object compatibility report carries one row for each source
    /// object the scan found, with whether the migration's plan includes it —
    /// whatever the key spells.
    #[test]
    fn the_object_compatibility_report_carries_one_row_for_each_scanned_object() {
        /// (case, the objects the scan found, the rows the report must carry)
        type Row<'a> = (&'a str, &'a [(&'a str, bool)], &'a [(&'a str, &'a str)]);
        let rows: &[Row<'_>] = &[
            ("a source nothing stands under", &[], &[]),
            (
                "one object the plan covers",
                &[("data/part-00000.parquet", true)],
                &[("data/part-00000.parquet", "true")],
            ),
            (
                "the markers beside the data, which the plan covers none of",
                &[
                    ("data/part-00000.parquet", true),
                    ("data/_SUCCESS", false),
                    ("data/.part-00001.parquet.crc", false),
                ],
                &[
                    ("data/part-00000.parquet", "true"),
                    ("data/_SUCCESS", "false"),
                    ("data/.part-00001.parquet.crc", "false"),
                ],
            ),
            (
                "a key carrying the separator the format states, and a quote",
                &[("data/odd,name \"quoted\".parquet", true)],
                &[("data/odd,name \"quoted\".parquet", "true")],
            ),
        ];
        for (case, objects, expected) in rows {
            let document = csv_document(&object_compatibility_rows(&scanned(objects, &[])))
                .unwrap_or_else(|| panic!("case {case:?}: the report is written"));
            let read = rows_of(&document);
            let header: Vec<String> = OBJECT_COMPATIBILITY_COLUMNS
                .iter()
                .map(|column| (*column).to_string())
                .collect();
            let mut wanted = vec![header];
            for (key, included) in *expected {
                wanted.push(vec![
                    (*key).to_string(),
                    (*included).to_string(),
                    String::new(),
                ]);
            }
            assert_eq!(
                read, wanted,
                "case {case:?}: expected the rows {wanted:?}, got {read:?}"
            );
        }
    }

    /// RULE: the table compatibility report carries one row for each column of
    /// the source table's schema, naming the object the schema is inferred from
    /// and the migration policies in force for that column.
    #[test]
    fn the_table_compatibility_report_carries_one_row_for_each_source_column() {
        /// (case, the objects, the columns, the sample the rows must name)
        type Row<'a> = (&'a str, &'a [(&'a str, bool)], &'a [(&'a str, &'a str)], &'a str);
        let rows: &[Row<'_>] = &[
            (
                "a table declaring no columns at all",
                &[("data/part-00000.parquet", true)],
                &[],
                "data/part-00000.parquet",
            ),
            (
                "one column, sampled from the first object the plan covers",
                &[("data/_SUCCESS", false), ("data/part-00000.parquet", true)],
                &[("id", "bigint")],
                "data/part-00000.parquet",
            ),
            (
                "several columns",
                &[("data/part-00000.parquet", true)],
                &[("id", "bigint"), ("name", "string"), ("at", "timestamp")],
                "data/part-00000.parquet",
            ),
            (
                "a plan that covers no object, so no sample is named",
                &[("data/_SUCCESS", false)],
                &[("id", "bigint")],
                "",
            ),
        ];
        let settings = DataMigration::default();
        for (case, objects, columns, sampled) in rows {
            let document =
                csv_document(&table_compatibility_rows(&scanned(objects, columns), settings))
                    .unwrap_or_else(|| panic!("case {case:?}: the report is written"));
            let read = rows_of(&document);
            let header: Vec<String> = TABLE_COMPATIBILITY_COLUMNS
                .iter()
                .map(|column| (*column).to_string())
                .collect();
            let mut wanted = vec![header];
            for (name, data_type) in *columns {
                wanted.push(vec![
                    (*sampled).to_string(),
                    (*name).to_string(),
                    (*data_type).to_string(),
                    settings.unmatched_source_fields.as_wire().to_string(),
                    settings.incompatible_values.as_wire().to_string(),
                    String::new(),
                ]);
            }
            assert_eq!(
                read, wanted,
                "case {case:?}: expected the rows {wanted:?}, got {read:?}"
            );
        }
    }

    /// RULE: the object migration report carries one row for each source object
    /// the migration TRIED to migrate — the objects its plan covered, and no
    /// other — stating whether it migrated and the policies its records were
    /// written under; a migration whose plan covered no object writes no report
    /// at all.
    #[test]
    fn the_object_migration_report_carries_one_row_for_each_planned_object() {
        /// (case, the objects the scan found, whether the migration succeeded,
        /// the keys the rows must name)
        type Row<'a> = (&'a str, &'a [(&'a str, bool)], bool, &'a [&'a str]);
        let rows: &[Row<'_>] = &[
            ("a source nothing stands under", &[], true, &[]),
            (
                "a plan that covers no object of the ones found",
                &[("data/_SUCCESS", false)],
                true,
                &[],
            ),
            (
                "one object the plan covers, migrated",
                &[("data/part-00000.parquet", true)],
                true,
                &["data/part-00000.parquet"],
            ),
            (
                "the markers beside the data, which the migration tried none of",
                &[
                    ("data/part-00000.parquet", true),
                    ("data/part-00001.parquet", true),
                    ("data/_SUCCESS", false),
                ],
                true,
                &["data/part-00000.parquet", "data/part-00001.parquet"],
            ),
            (
                "a migration that ended without migrating its planned objects",
                &[("data/part-00000.parquet", true)],
                false,
                &["data/part-00000.parquet"],
            ),
            (
                "a key carrying the separator the format states, and a quote",
                &[("data/odd,name \"quoted\".parquet", true)],
                true,
                &["data/odd,name \"quoted\".parquet"],
            ),
        ];
        let settings = DataMigration::default();
        for (case, objects, migrated, expected) in rows {
            let scan = scanned(objects, &[]);
            let written = object_migration_rows(&scan.objects, settings, *migrated);
            let document = csv_document(&written)
                .unwrap_or_else(|| panic!("case {case:?}: the report is written"));
            let read = rows_of(&document);
            let header: Vec<String> = OBJECT_MIGRATION_COLUMNS
                .iter()
                .map(|column| (*column).to_string())
                .collect();
            let mut wanted = vec![header];
            for key in *expected {
                wanted.push(vec![
                    (*key).to_string(),
                    migrated.to_string(),
                    settings.unmatched_source_fields.as_wire().to_string(),
                    settings.incompatible_values.as_wire().to_string(),
                    String::new(),
                ]);
            }
            assert_eq!(
                read, wanted,
                "case {case:?}: expected the rows {wanted:?}, got {read:?}"
            );
            // A report with no row but the header is one the migration does not
            // write: it tried to migrate nothing.
            assert_eq!(
                written.len() < 2,
                expected.is_empty(),
                "case {case:?}: a report is written exactly when the migration tried to migrate \
                 an object, got {written:?}"
            );
        }
    }

    /// RULE: a manifest names the report file it is the manifest of, with the
    /// checksum the object store computed for that file and how many rows the
    /// file carries.
    #[test]
    fn a_manifest_names_the_report_file_and_its_checksum() {
        let file = WrittenReport {
            key: "reports/mig-1/object-compatibility-report/v1/report.csv".to_string(),
            checksum_crc64_nvme: "rosLhgp5mIg=".to_string(),
        };
        let document = report_manifest("mig-1", &file, 2)
            .unwrap_or_else(|| panic!("case {:?}: the manifest is written", "one report file"));
        let read: ::serde_json::Value =
            ::serde_json::from_slice(&document).unwrap_or(::serde_json::Value::Null);
        let expected = ::serde_json::json!({
            "version": REPORT_MANIFEST_VERSION,
            "migrationId": "mig-1",
            "reportFiles": [{
                "key": file.key,
                "checksumCRC64NVME": file.checksum_crc64_nvme,
                "rowCount": 2,
            }],
        });
        assert_eq!(
            read, expected,
            "case {:?}: expected the manifest {expected}, got {read}",
            "one report file"
        );
    }

    /// RULE: every report the model names has a prefix of its own, read off the
    /// migration's report configuration.
    #[test]
    fn each_report_is_configured_under_its_own_prefix() {
        let reports = MigrationReports {
            bucket: "arn:aws:s3:::reports".to_string(),
            table_compatibility_prefix: Some("tables".to_string()),
            object_compatibility_prefix: Some("objects".to_string()),
            object_migration_prefix: None,
        };
        let expected = [
            (MigrationReport::TableCompatibility, Some("tables")),
            (MigrationReport::ObjectCompatibility, Some("objects")),
            (MigrationReport::ObjectMigration, None),
        ];
        assert_eq!(
            MigrationReport::ALL.len(),
            expected.len(),
            "every report the model names is covered, got {:?}",
            MigrationReport::ALL
        );
        for (report, prefix) in expected {
            let actual = report.configured_prefix(&reports);
            assert_eq!(
                actual, prefix,
                "case {report:?}: expected the prefix {prefix:?}, got {actual:?}"
            );
        }
    }
}
