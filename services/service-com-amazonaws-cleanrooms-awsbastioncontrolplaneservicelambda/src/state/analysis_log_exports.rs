// SPDX-License-Identifier: CC0-1.0

//! The ANALYSIS LOG EXPORTS a membership started: the export record each one is addressed
//! through, and the WRITE the clock owes it into the caller's own bucket.
//!
//! An export is stored once, as the modelled `AnalysisLogExport` with what the clock owes it
//! beside it ([`AnalysisLogExportRecord`]), in `CleanRoomsState::analysis_log_exports` — the
//! shape itself, like the modelled [`Membership`], because every one of its members is
//! absolute: nothing about an export depends on who is asking. Which membership started it
//! is on the record itself (`AnalysisLogExport$membershipId`), so a read is scoped by that
//! rather than by a second index, and `analysis_log_export_order` keeps the order they were
//! started in so a listing pages deterministically.
//!
//! An export is reported IN_PROGRESS by the call that starts it and settles a span later
//! ([`ANALYSIS_LOG_EXPORT_SETTLE_DELAY`]) in the outcome of its own WRITE: SUCCESS once its
//! objects really sit in the destination bucket, FAILED with the reason the object store
//! refused them otherwise. The write is the one thing that makes a SUCCESS mean anything —
//! the objects are written through the object store's own write
//! ([`store_result_object`]), so a later `GetObject` or `ListObjectsV2` on the
//! destination serves exactly what the export says it wrote.
//!
//! A delivery is TWO objects: the zero-length destination probe at the configured key prefix
//! ([`ANALYSIS_LOG_EXPORT_VALIDATION_OBJECT_NAME`]), written first because it is what proves the
//! export could write where it was told to, and the log payload under the analysis's own folder
//! ([`analysis_log_export_object_key`]).
//!
//! What those bytes hold is the RUN RECORD this emulator keeps for the exported query — its
//! identity, the status its run reached, how long it took and what it failed with — with the
//! statement text and its parameters left OUT, which is the redaction the operation
//! documents ("Clean Rooms exports a redacted copy of the Spark logs instead of the raw
//! logs"). Nothing is invented: every value in the object is read off the stored query.

use super::*;

use crate::ops::types::{
    AnalysisLogExport, AnalysisLogExportError, AnalysisLogExportResultConfiguration,
    AnalysisLogExportSummary,
};

/// The `AnalysisLogExportStatus` values this slice produces (model shape
/// `AnalysisLogExportStatus`: IN_PROGRESS | SUCCESS | FAILED). "The export runs
/// asynchronously and returns with a status of IN_PROGRESS"
/// (`StartAnalysisLogExport`), so an export is IN_PROGRESS until the clock settles it in
/// the outcome of its write.
pub const ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";
/// See [`ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS`]. "The export completed successfully"
/// (`AnalysisLogExport$status`).
pub const ANALYSIS_LOG_EXPORT_STATUS_SUCCESS: &str = "SUCCESS";
/// See [`ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS`]. "The export failed. See the `error` field
/// for details" (`AnalysisLogExport$status`).
pub const ANALYSIS_LOG_EXPORT_STATUS_FAILED: &str = "FAILED";

/// The one `LogExportAnalysisType` the model declares (shape `LogExportAnalysisType`:
/// PROTECTED_QUERY), so the analysis an export is started for is a protected query and
/// nothing else.
pub const LOG_EXPORT_ANALYSIS_TYPE_PROTECTED_QUERY: &str = "PROTECTED_QUERY";

/// How long after the call that started an export the clock owes it its terminal status —
/// the write of the log object.
///
/// AWS publishes no duration for a log export, so this span is CHOSEN: 500 ms, the same span
/// this service owes a protected query's run ([`PROTECTED_QUERY_SETTLE_DELAY`]). It is
/// deliberately non-zero, so a caller that reads the export straight after starting it still
/// sees it IN_PROGRESS, as the operation documents; the due instant is stored rather than
/// slept on.
pub const ANALYSIS_LOG_EXPORT_SETTLE_DELAY: Duration = PROTECTED_QUERY_SETTLE_DELAY;

/// How many analysis log exports this emulator holds, after which a further start is refused
/// with the quota error `StartAnalysisLogExport` models.
///
/// CHOSEN, like every other store bound here ([`MAX_PROTECTED_QUERIES`]): the store grows by
/// one export per call and holds it for the life of the process.
pub const MAX_ANALYSIS_LOG_EXPORTS: usize = 5_000;

/// The quota an export start names when [`MAX_ANALYSIS_LOG_EXPORTS`] is reached.
pub const ANALYSIS_LOG_EXPORT_QUOTA_NAME: &str = "AnalysisLogExports";

/// How many log-object WRITES one call materialises, for the same reason
/// [`MAX_PROTECTED_QUERY_RUNS_PER_CALL`] bounds a call's runs: the work one request performs
/// stays bounded however many exports are due at once, and every write still owed stays due
/// for the next call.
pub const MAX_ANALYSIS_LOG_EXPORT_WRITES_PER_CALL: usize = 1;

/// The object one export writes under the folder it was given, named for what it holds.
pub const ANALYSIS_LOG_EXPORT_OBJECT_NAME: &str = "analysis-log.json";

/// The zero-length object a SUCCESS export leaves at the configured key prefix itself: the
/// DESTINATION PROBE that says the export could write where it was told to.
///
/// "You don't need to create an IAM role for log export. Clean Rooms writes the exported logs
/// using your own identity, so Clean Rooms writes the exported logs only where your existing
/// permissions allow" (`StartAnalysisLogExport$resultConfiguration`) — so an export proves it
/// can write to the destination before it writes any logs there, and the recorded delivery of a
/// successful export carries that marker beside the log payload. Its name and its length (zero)
/// are fixed; where it sits is the caller's own key prefix.
pub const ANALYSIS_LOG_EXPORT_VALIDATION_OBJECT_NAME: &str = "validationSuccess";

/// The PARTITION TOKEN the folder of one analysis's logs is named with, before the id of the
/// analysis itself — the Hive-style `analysis=<id>` segment the delivered keys carry, which is
/// what lets a listing of the destination be filtered by the analysis it holds the logs of.
pub const ANALYSIS_LOG_EXPORT_ANALYSIS_PARTITION: &str = "analysis=";

/// The `AnalysisLogExportError$code` an export that could not be written reports: the
/// destination bucket is one the object store does not hold. The member is a free-form
/// `String` in the model, so these are worded as this service's other failure codes are
/// ([`PROTECTED_QUERY_ERROR_CODE_RESOURCE_NOT_FOUND`]).
pub const ANALYSIS_LOG_EXPORT_ERROR_CODE_RESOURCE_NOT_FOUND: &str = "RESOURCE_NOT_FOUND";
/// See [`ANALYSIS_LOG_EXPORT_ERROR_CODE_RESOURCE_NOT_FOUND`]. The bucket is there and the
/// write still did not happen, so what refused it is on this side.
pub const ANALYSIS_LOG_EXPORT_ERROR_CODE_INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// The `ProtectedQueryStatus` values whose query produced Spark logs there is something to
/// export: the statuses a query reaches by RUNNING.
///
/// "The query must have reached a terminal state, and it must have reached the execution
/// stage. A query that failed validation or that was canceled before it started produces no
/// Spark logs" (`StartAnalysisLogExport`) — so of the four terminal statuses
/// ([`PROTECTED_QUERY_TERMINAL_STATUSES`]) the three a run reaches qualify, and CANCELLED,
/// which this service only ever reaches by abandoning a query before its run, does not.
pub const EXPORTABLE_PROTECTED_QUERY_STATUSES: [&str; 3] = [
    PROTECTED_QUERY_STATUS_SUCCESS,
    PROTECTED_QUERY_STATUS_FAILED,
    PROTECTED_QUERY_STATUS_TIMED_OUT,
];

/// Whether `status` is one of [`EXPORTABLE_PROTECTED_QUERY_STATUSES`].
pub fn protected_query_produced_analysis_logs(status: &str) -> bool {
    EXPORTABLE_PROTECTED_QUERY_STATUSES.contains(&status)
}

/// Whether an export has settled: its write is over, so nothing moves it again.
pub fn analysis_log_export_is_terminal(status: &str) -> bool {
    matches!(
        status,
        ANALYSIS_LOG_EXPORT_STATUS_SUCCESS | ANALYSIS_LOG_EXPORT_STATUS_FAILED
    )
}

/// An analysis log export as `StartAnalysisLogExport` recorded it, plus the write the clock
/// owes it.
#[derive(Debug, Clone)]
pub struct AnalysisLogExportRecord {
    /// The modelled shape, stored as-is: every one of its members is absolute, so a read
    /// reports it without deriving anything.
    pub export: AnalysisLogExport,
    /// When the clock owes this export its log object, or `None` once that write has been
    /// claimed or materialized. See [`ANALYSIS_LOG_EXPORT_SETTLE_DELAY`].
    pub write_due: Option<SystemTime>,
}

/// One export whose write has fallen due, with everything that write needs — assembled under
/// the store's guard so the write itself holds none.
#[derive(Debug, Clone)]
pub struct DueAnalysisLogExport {
    /// The export the outcome is written back onto.
    pub export_id: String,
    /// The destination bucket the caller named.
    pub bucket: String,
    /// The key the zero-length destination probe goes at
    /// ([`analysis_log_export_validation_object_key`]), written BEFORE the logs because it is
    /// what proves the destination can be written to at all.
    pub validation_key: String,
    /// The key the log object goes at ([`analysis_log_export_object_key`]).
    pub key: String,
    /// The bytes of that object ([`analysis_log_export_log_object`]).
    pub body: Vec<u8>,
}

/// The folder ONE export's objects are written under, and the key of the object in it: the
/// configured key prefix, then the collaboration, the analysis partition of the protected
/// query, and the export itself.
///
/// "The exported logs are written under the bucket and key prefix that you specify. The path
/// includes the collaboration ID, the protected query ID, and the analysis log export ID.
/// Because the path includes the export ID, exporting the same query more than once doesn't
/// overwrite the logs from an earlier export"
/// (`AnalysisLogExportS3OutputConfiguration`) — and the segment naming the protected query is
/// the partition token [`ANALYSIS_LOG_EXPORT_ANALYSIS_PARTITION`] followed by its id, as the
/// recorded delivery shows, so the export id is the segment under it.
///
/// The key prefix is a PREFIX: it is concatenated VERBATIM, nothing added and nothing trimmed,
/// so a caller that reads the delivery back by putting its own prefix in front of a path finds
/// the objects whatever that prefix ends with (the member's pattern `^[\w!.=*/-]*$` admits the
/// separator, so a prefix meant as a folder carries it).
pub fn analysis_log_export_object_key(
    key_prefix: Option<&str>,
    collaboration_id: &str,
    analysis_id: &str,
    export_id: &str,
) -> String {
    format!(
        "{prefix}{collaboration_id}/{ANALYSIS_LOG_EXPORT_ANALYSIS_PARTITION}{analysis_id}/\
         {export_id}/{ANALYSIS_LOG_EXPORT_OBJECT_NAME}",
        prefix = key_prefix.unwrap_or_default(),
    )
}

/// The key of the zero-length destination probe one export leaves
/// ([`ANALYSIS_LOG_EXPORT_VALIDATION_OBJECT_NAME`]): the configured key prefix itself, followed
/// by that name.
///
/// The prefix is concatenated verbatim for the same reason the log object's key concatenates it
/// verbatim (see [`analysis_log_export_object_key`]), which is what puts the marker at the
/// prefix a caller lists rather than one segment below it.
pub fn analysis_log_export_validation_object_key(key_prefix: Option<&str>) -> String {
    format!(
        "{prefix}{ANALYSIS_LOG_EXPORT_VALIDATION_OBJECT_NAME}",
        prefix = key_prefix.unwrap_or_default(),
    )
}

/// The bytes one export writes: the run record this emulator holds for the exported query.
///
/// REDACTED, as the operation documents: the statement the member submitted and the
/// parameters it was run with are left out, so what the object carries is the run's own
/// metadata — the identities it ran under, the status it reached, how long it took and what
/// it failed with. Every value is read off the stored query, so the object cannot report a
/// run that did not happen.
pub fn analysis_log_export_log_object(
    export: &AnalysisLogExport,
    query: &ProtectedQuery,
    collaboration_id: &str,
) -> Vec<u8> {
    let mut document = ::serde_json::json!({
        "analysisLogExportId": export.analysis_log_export_id,
        "analysisType": export.analysis_type,
        "collaborationId": collaboration_id,
        "membershipId": query.membership_id,
        "protectedQueryId": query.id,
        "status": query.status,
        "createTime": query.create_time.as_secs_f64(),
    });
    if let Some(statistics) = query
        .statistics
        .as_ref()
        .and_then(|statistics| statistics.total_duration_in_millis)
    {
        document["totalDurationInMillis"] = ::serde_json::json!(statistics);
    }
    if let Some(error) = query.error.as_ref() {
        document["error"] = ::serde_json::json!({
            "code": error.code,
            "message": error.message,
        });
    }
    if let Some(ComputeConfiguration::Worker(worker)) = query.compute_configuration.as_ref() {
        document["worker"] = ::serde_json::json!({
            "type": worker.r#type,
            "number": worker.number,
        });
    }
    let mut bytes = ::serde_json::to_vec_pretty(&document).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// The message `StartAnalysisLogExport` reports when the query it addresses produced no Spark
/// logs to export.
///
/// Stated in the frame this service states its other state refusals in
/// ([`protected_query_not_updatable_message`]): the resource that was refused, the status it
/// is stored in, and the rule those two fail.
pub fn analysis_logs_not_exportable_message(analysis_id: &str, status: &str) -> String {
    format!(
        "You can't export the analysis logs for protected query {analysis_id} because it's in \
         {status} status. Only a protected query that reached the execution stage produces \
         Spark logs."
    )
}

/// The message `StartAnalysisLogExport` reports when an export of the same query to the same
/// destination is still running.
///
/// "Only one export can be in progress at a time for a given query and destination. To export
/// the same query twice at once, use a different key prefix for the second export"
/// (`AnalysisLogExportS3OutputConfiguration$keyPrefix`) — so the refusal names the export
/// already under way and the way out that member documents.
pub fn analysis_log_export_destination_busy_message(analysis_id: &str, export_id: &str) -> String {
    format!(
        "Analysis log export {export_id} of protected query {analysis_id} is already in progress \
         to the same destination. Use a different key prefix to export one query twice at once."
    )
}

/// The message every operation that addresses a stored analysis log export reports when the
/// identifier names none under the membership in the path.
///
/// The service words this refusal as the export class, the identifier that resolved to
/// nothing, the membership the lookup was scoped to — both quoted and in that order — and the
/// remediation clause that tells the caller which of the two to check. An export is a
/// sub-resource of ONE membership
/// (`/memberships/{membershipIdentifier}/analysislogexports/{analysisLogExportIdentifier}`),
/// so naming the membership is what says the lookup failed in that membership's namespace
/// rather than that the id exists nowhere; both variable parts are the request's own path
/// labels.
pub fn analysis_log_export_not_found_message(export_id: &str, membership_id: &str) -> String {
    format!(
        "Query analysis log export '{export_id}' not found for membership '{membership_id}'. \
         Verify that the export ID is correct and try again."
    )
}

/// The modelled `AnalysisLogExportSummary` projection of a stored export — the same record,
/// narrowed to the members the summary shape declares (it carries neither the membership, the
/// result configuration, the update instant nor the error).
pub fn analysis_log_export_summary(export: &AnalysisLogExport) -> AnalysisLogExportSummary {
    AnalysisLogExportSummary {
        analysis_log_export_id: export.analysis_log_export_id.clone(),
        analysis_id: export.analysis_id.clone(),
        analysis_type: export.analysis_type.clone(),
        status: export.status.clone(),
        create_time: export.create_time,
    }
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The exports `membership_id` started, MOST RECENT FIRST.
    ///
    /// "Lists analysis log exports, sorted by the most recent export"
    /// (`ListAnalysisLogExports`), so the order they were started in is walked backwards; one
    /// export is started per call, so that order is their order by create instant. An export
    /// is a sub-resource of the ONE membership that started it
    /// (`AnalysisLogExport$membershipId`), so no other membership's export is reachable here.
    pub fn analysis_log_exports_of_membership(
        &self,
        membership_id: &str,
    ) -> Vec<&AnalysisLogExport> {
        self.analysis_log_export_order
            .iter()
            .rev()
            .filter_map(|id| self.analysis_log_exports.get(id))
            .map(|record| &record.export)
            .filter(|export| export.membership_id == membership_id)
            .collect()
    }

    /// Record an export of `analysis_id` under `membership_id`, IN_PROGRESS with its write
    /// owed a span later, and answer its id.
    pub fn start_analysis_log_export(
        &mut self,
        membership_id: &str,
        analysis_id: &str,
        analysis_type: &str,
        result_configuration: AnalysisLogExportResultConfiguration,
        at: SystemTime,
    ) -> String {
        let id = new_uuid();
        let stamp = to_timestamp(at);
        self.analysis_log_exports.insert(
            id.clone(),
            AnalysisLogExportRecord {
                export: AnalysisLogExport {
                    analysis_log_export_id: id.clone(),
                    analysis_id: analysis_id.to_string(),
                    analysis_type: analysis_type.to_string(),
                    membership_id: membership_id.to_string(),
                    status: ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS.to_string(),
                    result_configuration,
                    create_time: stamp,
                    // Nothing has moved it since it was created, so the two instants are
                    // the one instant this call fell in.
                    update_time: stamp,
                    // Only a FAILED export carries one
                    // (`AnalysisLogExport$error`: "present only when the export status is
                    // FAILED").
                    error: None,
                },
                write_due: Some(at + ANALYSIS_LOG_EXPORT_SETTLE_DELAY),
            },
        );
        self.analysis_log_export_order.push(id.clone());
        id
    }

    /// The analysis log export `export_id`, but only when the membership that started it is
    /// `membership_id`: an export is addressed under its own membership, so one membership
    /// never reads another's export.
    pub fn analysis_log_export(
        &self,
        membership_id: &str,
        export_id: &str,
    ) -> Option<&AnalysisLogExportRecord> {
        self.analysis_log_exports
            .get(export_id)
            .filter(|record| record.export.membership_id == membership_id)
    }

    /// The export of `analysis_id` that is still running to the destination
    /// `(bucket, key_prefix)` names, if one is.
    ///
    /// The destination is the bucket AND the key prefix, because that pair is what the
    /// exported logs are written under and what
    /// `AnalysisLogExportS3OutputConfiguration$keyPrefix` says a second concurrent export of
    /// one query has to differ in.
    pub fn analysis_log_export_in_progress_to(
        &self,
        analysis_id: &str,
        bucket: &str,
        key_prefix: Option<&str>,
    ) -> Option<&AnalysisLogExport> {
        self.analysis_log_export_order
            .iter()
            .filter_map(|id| self.analysis_log_exports.get(id))
            .map(|record| &record.export)
            .find(|export| {
                let target = &export.result_configuration.output_configuration.s3;
                export.analysis_id == analysis_id
                    && export.status == ANALYSIS_LOG_EXPORT_STATUS_IN_PROGRESS
                    && target.bucket == bucket
                    && target.key_prefix.as_deref() == key_prefix
            })
    }

    /// Materialize the export transitions the clock owes at `now`, CLAIMING the write of each
    /// export that has fallen due, and answer what those writes need.
    ///
    /// An export's write falls due [`ANALYSIS_LOG_EXPORT_SETTLE_DELAY`] after the call that
    /// started it, whether or not anybody calls again, so a reporting operation of this slice
    /// applies the ones already owed before it answers. The write itself is work no guard is
    /// held for, so it is CLAIMED here — the export is owed nothing further, so exactly one
    /// caller performs it — and its outcome is written back through
    /// [`Self::apply_analysis_log_export_write`]. An export whose query or membership the
    /// store no longer holds has nothing to copy, so it settles FAILED here instead of being
    /// claimed.
    ///
    /// At most [`MAX_ANALYSIS_LOG_EXPORT_WRITES_PER_CALL`] writes are claimed, in the order
    /// the exports were started; the rest stay due and the next call claims them. It changes
    /// nothing that is not yet due: a caller reading an export inside that span sees it
    /// IN_PROGRESS.
    pub fn claim_due_analysis_log_exports(&mut self, now: SystemTime) -> Vec<DueAnalysisLogExport> {
        let due: Vec<String> = self
            .analysis_log_export_order
            .iter()
            .filter(|id| {
                self.analysis_log_exports
                    .get(*id)
                    .is_some_and(|record| record.write_due.is_some_and(|due| due <= now))
            })
            .take(MAX_ANALYSIS_LOG_EXPORT_WRITES_PER_CALL)
            .cloned()
            .collect();

        let mut claimed = Vec::new();
        for id in due {
            let Some(record) = self.analysis_log_exports.get_mut(&id) else {
                continue;
            };
            record.write_due = None;
            let export = record.export.clone();
            let collaboration_id = self
                .memberships
                .get(&export.membership_id)
                .map(|membership| membership.collaboration_id.clone());
            let query = self
                .protected_queries
                .get(&export.analysis_id)
                .map(|record| record.query.clone());
            match (collaboration_id, query) {
                (Some(collaboration_id), Some(query)) => {
                    let target = &export.result_configuration.output_configuration.s3;
                    claimed.push(DueAnalysisLogExport {
                        export_id: id,
                        bucket: target.bucket.clone(),
                        validation_key: analysis_log_export_validation_object_key(
                            target.key_prefix.as_deref(),
                        ),
                        key: analysis_log_export_object_key(
                            target.key_prefix.as_deref(),
                            &collaboration_id,
                            &export.analysis_id,
                            &export.analysis_log_export_id,
                        ),
                        body: analysis_log_export_log_object(&export, &query, &collaboration_id),
                    });
                }
                _ => self.apply_analysis_log_export_write(
                    &id,
                    Err(AnalysisLogExportError {
                        code: ANALYSIS_LOG_EXPORT_ERROR_CODE_RESOURCE_NOT_FOUND.to_string(),
                        message: format!(
                            "The protected query {} the analysis logs were exported for no longer \
                             exists.",
                            export.analysis_id
                        ),
                    }),
                    now,
                ),
            }
        }
        claimed
    }

    /// Write the outcome of `export_id`'s log-object write back onto the stored export: the
    /// status it settles in, the instant it settled, and what the write failed with.
    pub fn apply_analysis_log_export_write(
        &mut self,
        export_id: &str,
        outcome: Result<(), AnalysisLogExportError>,
        at: SystemTime,
    ) {
        let Some(record) = self.analysis_log_exports.get_mut(export_id) else {
            return;
        };
        // An export that has already settled is left where it is: "An export can't be
        // canceled after it starts" (`GetAnalysisLogExport`), and nothing moves a settled one
        // a second time.
        if analysis_log_export_is_terminal(&record.export.status) {
            return;
        }
        record.export.update_time = to_timestamp(at);
        match outcome {
            Ok(()) => record.export.status = ANALYSIS_LOG_EXPORT_STATUS_SUCCESS.to_string(),
            Err(error) => {
                record.export.status = ANALYSIS_LOG_EXPORT_STATUS_FAILED.to_string();
                record.export.error = Some(error);
            }
        }
    }
}

/// Materialize every analysis-log-export write the clock owes at `now`, WRITING the objects of
/// each export whose write has fallen due — at most
/// [`MAX_ANALYSIS_LOG_EXPORT_WRITES_PER_CALL`] of them.
///
/// One export delivers TWO objects, in this order: the zero-length destination probe at the
/// configured key prefix ([`ANALYSIS_LOG_EXPORT_VALIDATION_OBJECT_NAME`]), which is what proves
/// the export could write where it was told to, and then the log payload under the analysis's
/// own folder. The probe goes first, so an export whose destination refuses a write settles
/// FAILED without leaving a log object behind, and a SUCCESS means both objects really sit in
/// the bucket.
///
/// This is what an operation of this slice calls BEFORE it takes the store's guard: the due
/// writes are claimed under the guard ([`CleanRoomsState::claim_due_analysis_log_exports`]),
/// the guard is released, each object is written through the object store's own write
/// ([`store_result_object`]), and the outcome is written back under the guard again
/// ([`CleanRoomsState::apply_analysis_log_export_write`]).
pub async fn settle_analysis_log_exports<Eng: Send + Sync + 'static>(
    engine: &::std::sync::Arc<Eng>,
    now: SystemTime,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let claimed = state.lock().claim_due_analysis_log_exports(now);
    for due in claimed {
        let outcome = store_result_object(
            &**engine,
            &due.bucket,
            &due.validation_key,
            // Zero-length: the marker carries no content, it carries the fact that the write
            // happened.
            Vec::new(),
        )
        .and_then(|()| store_result_object(&**engine, &due.bucket, &due.key, due.body))
        .map_err(|refusal| match refusal {
            // A bucket the result configuration names that nothing holds is a resource the
            // export referenced and that does not exist.
            ResultObjectRefusal::NoSuchBucket => AnalysisLogExportError {
                code: ANALYSIS_LOG_EXPORT_ERROR_CODE_RESOURCE_NOT_FOUND.to_string(),
                message: format!(
                    "The bucket {} the analysis logs are exported to does not exist.",
                    due.bucket
                ),
            },
            ResultObjectRefusal::NoObjectStore | ResultObjectRefusal::PastTheRoomItHad => {
                AnalysisLogExportError {
                    code: ANALYSIS_LOG_EXPORT_ERROR_CODE_INTERNAL_ERROR.to_string(),
                    message: format!(
                        "The analysis logs could not be written to the bucket {}.",
                        due.bucket
                    ),
                }
            }
        });
        state
            .lock()
            .apply_analysis_log_export_write(&due.export_id, outcome, SystemTime::now());
    }
}

#[cfg(test)]
mod tests;
