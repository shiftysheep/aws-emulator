// SPDX-License-Identifier: CC0-1.0

//! The segment snapshots a domain holds: the export `CreateSegmentSnapshot` commissioned,
//! the file that export left at the destination, and the completion the clock owes the job
//! afterwards.
//!
//! `CreateSegmentSnapshot` "triggers a job to export a segment to a specified destination",
//! so the work a create commissions is a real EXPORT: the profiles whose membership the
//! named segment definition's criteria hold ([`super::profile_membership`], the same reading
//! `GetSegmentMembership` answers from) are serialized in the `DataFormat` the request asked
//! for and written into the Amazon S3 location its `DestinationUri` names, through the
//! in-process object-store hop (`::service_common::s3_client`). A client therefore reads the
//! exported file back out of the service that OWNS it.
//!
//! The snapshot is a resource OF its segment definition — every snapshot operation is bound
//! to `/domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots` — so the records
//! live on [`super::Domain`], keyed by the `SnapshotId` the create minted, each carrying the
//! definition it was taken of, and are dropped with the domain.
//!
//! What the CLOCK owes a created snapshot is its COMPLETION. A snapshot reports
//! `IN_PROGRESS` until [`SNAPSHOT_EXPORT_SPAN`] after the call that created it, and its
//! terminal status from that instant on, so a caller that reads one back immediately still
//! observes the state the create reported. The outcome is computed once, by the create call
//! that performed the export, and the instant it falls due is stored, so no handler ever
//! sleeps and two reads of one snapshot at the same instant agree.
//!
//! A snapshot whose export NOTHING answered — this assembly has no object store to write
//! into — is owed its export still: it keeps reporting `IN_PROGRESS`, because no outcome was
//! established, exactly as a delivery nobody answered is left owed rather than recorded as a
//! failure. A snapshot asked for in `ORC`, a columnar format no maintained Rust writer is
//! available for here, is a different case: nothing is written in a format the request did not
//! ask for, and the snapshot reports the modelled `FAILED` status with a `StatusMessage`
//! naming the format — a job nothing can perform is not a job still under way.

use std::time::{Duration, SystemTime};

use crate::ops::types::Profile;

/// Emulator resource guard, NOT an AWS quota: the most segment snapshots this emulator keeps
/// for one domain. Set well above any realistic emulator workload, and checked before the
/// insert so repeated `CreateSegmentSnapshot` calls cannot grow the store without bound.
pub const MAX_SEGMENT_SNAPSHOTS_PER_DOMAIN: usize = 1_000;

/// Emulator resource guard, NOT an AWS quota: the most member profiles one export serializes.
/// A domain holds at most [`super::MAX_PROFILES_PER_DOMAIN`] profiles, so this bounds the
/// file one call can build out of them.
pub const MAX_EXPORTED_PROFILES: usize = 10_000;

/// The `SegmentSnapshotStatus` of an export that is under way — the status every snapshot is
/// created in.
pub const SEGMENT_SNAPSHOT_IN_PROGRESS: &str = "IN_PROGRESS";

/// The `SegmentSnapshotStatus` of an export that wrote its file to the destination.
pub const SEGMENT_SNAPSHOT_COMPLETED: &str = "COMPLETED";

/// The `SegmentSnapshotStatus` of an export the destination refused.
pub const SEGMENT_SNAPSHOT_FAILED: &str = "FAILED";

/// The `DataFormat` value asking for comma-separated rows.
pub const DATA_FORMAT_CSV: &str = "CSV";

/// The `DataFormat` value asking for one JSON document per line.
pub const DATA_FORMAT_JSONL: &str = "JSONL";

/// The `DataFormat` value asking for the Apache ORC columnar format.
pub const DATA_FORMAT_ORC: &str = "ORC";

/// How long after the call that created it a snapshot's export is treated as finished, which
/// is when the snapshot reports its terminal status.
///
/// AWS documents no duration for a segment snapshot's export, so this is a CHOSEN span. It is
/// deliberately non-zero: a caller that reads the snapshot back immediately after creating it
/// must still observe the `IN_PROGRESS` state the create reported.
pub const SNAPSHOT_EXPORT_SPAN: Duration = Duration::from_secs(3);

/// What one export of a segment came to: the terminal status the snapshot reports once the
/// span falls due, and the sentence that status carries.
#[derive(Debug, Clone)]
pub struct SnapshotOutcome {
    /// The terminal `SegmentSnapshotStatus`.
    pub status: String,
    /// `StatusMessage`, set only by a status that has one.
    pub status_message: Option<String>,
}

impl SnapshotOutcome {
    /// The outcome of an export the destination took: the file is at the location the request
    /// named, so the snapshot completed and there is nothing to report about it.
    pub fn exported() -> Self {
        Self {
            status: SEGMENT_SNAPSHOT_COMPLETED.to_string(),
            status_message: None,
        }
    }

    /// The outcome of an export the destination REFUSED, carrying the sentence that names the
    /// destination it could not be written to.
    pub fn refused(destination_uri: &str) -> Self {
        Self {
            status: SEGMENT_SNAPSHOT_FAILED.to_string(),
            status_message: Some(export_failed(destination_uri)),
        }
    }

    /// The outcome of an export asked for in a format this emulator has no writer for: the
    /// job failed, and its message names the format that is the reason — the modelled failure
    /// state with a reason, rather than a job left running that nothing will ever perform.
    pub fn unsupported_format(data_format: &str) -> Self {
        Self {
            status: SEGMENT_SNAPSHOT_FAILED.to_string(),
            status_message: Some(export_format_unsupported(data_format)),
        }
    }
}

/// The export one `CreateSegmentSnapshot` call performed: when it ran, when its completion
/// falls due, and what it came to.
#[derive(Debug, Clone)]
pub struct SnapshotExportRun {
    /// The instant the call that performed the export ran.
    pub started_at: SystemTime,
    /// The instant the completion falls due, one [`SNAPSHOT_EXPORT_SPAN`] later.
    pub due_at: SystemTime,
    /// What the export came to, reported from `due_at` on.
    pub outcome: SnapshotOutcome,
}

impl SnapshotExportRun {
    /// The run an export made at `now` records.
    pub fn new(now: SystemTime, outcome: SnapshotOutcome) -> Self {
        Self {
            started_at: now,
            due_at: now + SNAPSHOT_EXPORT_SPAN,
            outcome,
        }
    }

    /// Whether this run has fallen due as of `now`.
    pub fn is_due(&self, now: SystemTime) -> bool {
        now >= self.due_at
    }
}

/// One stored segment snapshot: the export `CreateSegmentSnapshot` was asked for, the
/// identifier it minted, and the run it performed.
#[derive(Debug, Clone)]
pub struct StoredSegmentSnapshot {
    /// `SnapshotId`, as minted (also this record's key in
    /// [`super::Domain::segment_snapshots`]).
    pub snapshot_id: String,
    /// The `SegmentDefinitionName` the snapshot was taken of: the label the read of a
    /// snapshot is addressed by, so a snapshot is reachable only under the definition it
    /// belongs to.
    pub segment_definition_name: String,
    /// `DataFormat`, as stored: "the format in which the segment will be exported". The
    /// member is required of a create, so every stored snapshot carries one.
    pub data_format: String,
    /// `DestinationUri`, as stored.
    pub destination_uri: Option<String>,
    /// `EncryptionKey`, as stored. It names a key of another service, so it is persisted as
    /// the request stated it and reported back unchanged.
    pub encryption_key: Option<String>,
    /// `RoleArn`, as stored. Another service's resource too, so also stored and reported
    /// verbatim.
    pub role_arn: Option<String>,
    /// `CreatedAt` is not a member of this surface; the instant is kept so the run the
    /// create commissioned is anchored to the call that made it.
    pub created_at: SystemTime,
    /// The export the create performed, or `None` for a snapshot whose export nothing
    /// answered — which is a snapshot still owed its export, and so still `IN_PROGRESS`. An
    /// export that was ATTEMPTED and came to something, a failure included, carries a run.
    pub run: Option<SnapshotExportRun>,
}

/// One snapshot as the wire reports it at an instant: the two members whose value depends on
/// how far the export has got.
#[derive(Debug, Clone)]
pub struct ReportedSegmentSnapshot {
    /// `Status`.
    pub status: String,
    /// `StatusMessage`.
    pub status_message: Option<String>,
}

impl StoredSegmentSnapshot {
    /// This snapshot as the wire reports it at `now`: `IN_PROGRESS` until the export's
    /// completion falls due, and the outcome of the export from then on.
    pub fn reported(&self, now: SystemTime) -> ReportedSegmentSnapshot {
        match &self.run {
            Some(run) if run.is_due(now) => ReportedSegmentSnapshot {
                status: run.outcome.status.clone(),
                status_message: run.outcome.status_message.clone(),
            },
            _ => ReportedSegmentSnapshot {
                status: SEGMENT_SNAPSHOT_IN_PROGRESS.to_string(),
                status_message: None,
            },
        }
    }
}

/// A fresh `SnapshotId`: the 32 lowercase hex characters the modelled pattern
/// `^[a-f0-9]{32}$` requires, taken from a v4 UUID's simple (undashed) form — the same minter
/// shape every identifier of this service takes ([`super::new_profile_id`]).
pub fn new_snapshot_id() -> String {
    ::uuid::Uuid::new_v4().simple().to_string()
}

/// The `BadRequestException` message a create is refused with when the role it names is one
/// this account's IAM holds and whose trust policy does not let this service assume it, as the
/// service words that refusal: one fixed sentence, interpolating neither the role nor the
/// segment it was named for.
pub fn role_assume_failed() -> String {
    "Failed to assume the provided role".to_string()
}

/// The `BadRequestException` message a create that leaves out a member the export cannot be
/// commissioned without is refused with. `RoleArn` and `DestinationUri` are optional in the
/// model but required of a request made through the API — `DestinationUri` "must be provided
/// if the request is not submitted from the Connect Customer Admin Website" and the export is
/// performed under the role `RoleArn` names — and the service words each absence with one
/// fixed sentence whose ONLY variable part is the name of the member that is missing: nothing
/// of the request's values and nothing of the store is restated.
pub fn snapshot_member_required(member: &str) -> String {
    format!("{member} is required parameter")
}

/// The `RoleArn` member, the first of the two the create requires and so the one an absence is
/// reported for when both are left out.
pub const SNAPSHOT_ROLE_ARN_MEMBER: &str = "RoleArn";

/// The `DestinationUri` member, required of every create this emulator serves: each arrives
/// over the API, so a snapshot names where its file is to go.
pub const SNAPSHOT_DESTINATION_URI_MEMBER: &str = "DestinationUri";

/// The `BadRequestException` message a create whose `DestinationUri` names no Amazon S3
/// location at all is refused with: the fixed sentence naming the member, with the value the
/// request carried as its only variable part.
pub fn snapshot_destination_invalid(destination_uri: &str) -> String {
    format!("DestinationUri {destination_uri} is not a valid Amazon S3 location")
}

/// The `ResourceNotFoundException` message for a snapshot the segment definition does not
/// hold, as the service words that refusal: the resource named in prose, with the id the
/// request's `{SnapshotId}` label carried as its only variable part.
pub fn segment_snapshot_not_found(snapshot_id: &str) -> String {
    format!("Segment snapshot {snapshot_id} not found")
}

/// The `ResourceNotFoundException` message the SNAPSHOT surface reports an absent segment
/// definition with: the resource named in prose, with the name the request's
/// `{SegmentDefinitionName}` label carried as its only variable part. The operations that
/// address a definition directly word that absence their own way
/// ([`super::segment_definition_not_found`]), so the snapshot operations keep this sentence of
/// their own rather than borrowing one of theirs.
pub fn snapshot_segment_definition_not_found(segment_definition_name: &str) -> String {
    format!("Segment definition with name {segment_definition_name} not found")
}

/// The `StatusMessage` a snapshot whose export the destination refused reports: fixed text
/// whose one variable part is the `DestinationUri` the request carried.
pub fn export_failed(destination_uri: &str) -> String {
    format!("Failed to export the segment to {destination_uri}")
}

/// The `StatusMessage` a snapshot asked for in a format no writer here can produce reports:
/// fixed text whose one variable part is the `DataFormat` the request carried.
pub fn export_format_unsupported(data_format: &str) -> String {
    format!("Failed to export the segment in the {data_format} data format: it is not supported")
}

/// The CANONICAL Amazon S3 location a `DestinationUri` names — the place the export is
/// actually written under — or `None` when the value names no location at all.
///
/// What a snapshot RECORDS as its destination is that place, not the text a request spelled it
/// with: a trailing key separator divides a prefix from what goes under it rather than naming
/// anything itself, so a prefix written with one and the same prefix written without it are the
/// one location, the one [`export_key`] writes the object below. The destination is therefore
/// canonicalized once, where it is persisted, and every later read serves the stored value — so
/// a client that joins the destination it reads back with a key gets the path the object really
/// has, and one that compares it with its own canonical spelling finds them equal.
///
/// The URI is read through the tree's one reading of an `s3://` location
/// ([`::service_common::s3_uri::bucket_and_prefix`]), so the place recorded is resolved exactly
/// as the place written to is.
pub fn canonical_destination_uri(destination_uri: &str) -> Option<String> {
    let (bucket, prefix) = ::service_common::s3_uri::bucket_and_prefix(destination_uri)?;
    let scheme = ::service_common::s3_uri::S3_SCHEME;
    Some(match prefix.trim_end_matches('/') {
        // Nothing under the bucket: the location is the bucket root, which is the bucket.
        "" => format!("{scheme}://{bucket}"),
        prefix => format!("{scheme}://{bucket}/{prefix}"),
    })
}

/// The key the exported file is written under, below the path the destination names: the
/// snapshot is addressed by (domain, segment definition, snapshot id), so the object it left
/// behind is named by the same three values and the extension of the format it was written
/// in, and two snapshots of one segment never write over each other.
pub fn export_key(
    prefix: &str,
    domain_name: &str,
    segment_definition_name: &str,
    snapshot_id: &str,
    data_format: &str,
) -> String {
    let extension = file_extension(data_format);
    let tail = format!(
        "{domain_name}/{segment_definition_name}/{snapshot_id}/segment-snapshot.{extension}"
    );
    match prefix.trim_end_matches('/') {
        "" => tail,
        prefix => format!("{prefix}/{tail}"),
    }
}

/// The file extension one `DataFormat` is written with, so a consumer of the destination
/// reads the format off the object it finds.
fn file_extension(data_format: &str) -> &'static str {
    match data_format {
        DATA_FORMAT_JSONL => "jsonl",
        DATA_FORMAT_ORC => "orc",
        _ => "csv",
    }
}

/// The media type the exported object is stored with, which is what Amazon S3 records for it
/// and reports on a later read.
pub fn export_content_type(data_format: &str) -> &'static str {
    match data_format {
        // One JSON document per line: the media type the JSON Lines format publishes.
        DATA_FORMAT_JSONL => "application/jsonl",
        DATA_FORMAT_ORC => "application/octet-stream",
        _ => "text/csv",
    }
}

/// Why the file one export would write could not be produced at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileNotWritten {
    /// `DataFormat` names a format this emulator has no writer for, so no bytes are
    /// assembled: the job FAILED, and its message says which format
    /// ([`SnapshotOutcome::unsupported_format`]).
    UnsupportedFormat,
    /// The records could not be serialized in the format asked for.
    NotSerialized,
}

/// The bytes the export of `profiles` writes in `data_format`, or why no file could be
/// produced.
///
/// Each member profile is rendered through the ONE rendering of a profile this service
/// already has ([`super::profile_content`], the stringified JSON a history record carries),
/// so the exported file names a profile's data under the member names the rest of the API
/// uses:
///
/// * `JSONL` — one such document per line, in the order the domain holds the profiles;
/// * `CSV` — a header row naming every member any exported profile carries, then one row per
///   profile, with a cell left empty for a member that profile does not carry and a nested
///   member (an address, the attribute map) written as its own JSON document.
///
/// `ORC` is the format with no writer: it is a columnar encoding, and no maintained Rust
/// writer for it is available here, so nothing is written rather than bytes assembled to look
/// like an ORC file — the same choice Amazon Data Firehose's format conversion makes. The
/// snapshot then reports the modelled FAILED status naming the format, because an export
/// nothing can perform is not an export still under way.
pub fn exported_file(data_format: &str, profiles: &[Profile]) -> Result<Vec<u8>, FileNotWritten> {
    let rendered: Vec<::serde_json::Map<String, ::serde_json::Value>> = profiles
        .iter()
        .take(MAX_EXPORTED_PROFILES)
        .map(|profile| match ::serde_json::from_str(&super::profile_content(profile)) {
            Ok(::serde_json::Value::Object(document)) => document,
            _ => ::serde_json::Map::new(),
        })
        .collect();
    match data_format {
        DATA_FORMAT_JSONL => Ok(jsonl_file(&rendered)),
        DATA_FORMAT_CSV => csv_file(&rendered).ok_or(FileNotWritten::NotSerialized),
        // `ORC`, and any value this writer does not know.
        _ => Err(FileNotWritten::UnsupportedFormat),
    }
}

/// The snapshot one export is made for: where it goes, and the three values the object it
/// leaves behind is named by.
#[derive(Debug, Clone, Copy)]
pub struct SegmentExport<'a> {
    /// `DestinationUri`, as the request carried it.
    pub destination_uri: &'a str,
    /// The domain the snapshot was taken in.
    pub domain_name: &'a str,
    /// The segment definition it was taken of.
    pub segment_definition_name: &'a str,
    /// The `SnapshotId` the create minted.
    pub snapshot_id: &'a str,
    /// `DataFormat`, as the request carried it.
    pub data_format: &'a str,
}

/// Export `profiles` — the member profiles of one segment — as `export` describes, and report
/// what came of it.
///
/// `Some(outcome)` whenever something was established: the file is at the destination, the
/// object store refused the write, or no file could be produced at all ([`exported_file`]) —
/// each of which is the outcome the snapshot reports once its span falls due. `None` ONLY when
/// nothing answered the write, which establishes nothing about the destination: this assembly
/// has no object store to write into, so the export stays owed and the snapshot keeps
/// reporting `IN_PROGRESS`.
///
/// The destination is resolved as the tree's one reading of an `s3://` location
/// ([`::service_common::s3_uri::bucket_and_prefix`]) and the write is made over the in-process
/// hop ([`::service_common::s3_client`]), whose address is built from the Region alone — so
/// no part of the value a caller sent is a destination this process connects to.
///
/// Call it with NO state guard held — it awaits.
pub async fn export_segment(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    export: &SegmentExport<'_>,
    profiles: &[Profile],
) -> Option<SnapshotOutcome> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let data_format = export.data_format;
    let destination_uri = export.destination_uri;
    // The create refuses a destination that names no place before it commissions anything, so
    // reaching here with one means the value could not be read as a location at all: there is
    // nowhere to write, which is a failed export rather than one still owed.
    let Some((bucket, prefix)) = ::service_common::s3_uri::bucket_and_prefix(destination_uri)
    else {
        return Some(SnapshotOutcome::refused(destination_uri));
    };
    let file = match exported_file(data_format, profiles) {
        Ok(file) => file,
        Err(FileNotWritten::UnsupportedFormat) => {
            return Some(SnapshotOutcome::unsupported_format(data_format))
        }
        Err(FileNotWritten::NotSerialized) => {
            return Some(SnapshotOutcome::refused(destination_uri))
        }
    };
    let key = export_key(
        &prefix,
        export.domain_name,
        export.segment_definition_name,
        export.snapshot_id,
        data_format,
    );
    let written = ::service_common::s3_client::s3_client(callback, region)
        .put_object()
        .bucket(&bucket)
        .key(&key)
        .content_type(export_content_type(data_format))
        .body(::aws_sdk_s3::primitives::ByteStream::from(file))
        .send()
        .await;
    match written {
        Ok(_) => Some(SnapshotOutcome::exported()),
        Err(error) => match error.code() {
            // The STORE answered: the export could not be written where the request named.
            Some(code) if code != super::dead_letter_queue::UNKNOWN_SERVICE_CODE => {
                ::tracing::warn!(
                    bucket = %bucket,
                    code = %code,
                    "a segment snapshot's export was refused by the emulator's Amazon S3"
                );
                Some(SnapshotOutcome::refused(destination_uri))
            }
            // No Amazon S3 answered the write at all, so nothing is established about the
            // destination — the same reading this service gives a dead-letter publish nobody
            // answered.
            _ => {
                ::tracing::warn!(
                    bucket = %bucket,
                    "nothing answered a segment snapshot's export: this emulator has no \
                     Amazon S3 to write it into"
                );
                None
            }
        },
    }
}

/// One JSON document per line, each line one exported profile.
fn jsonl_file(rendered: &[::serde_json::Map<String, ::serde_json::Value>]) -> Vec<u8> {
    let mut file = Vec::new();
    for document in rendered {
        file.extend_from_slice(::serde_json::Value::Object(document.clone()).to_string().as_bytes());
        file.push(b'\n');
    }
    file
}

/// The exported profiles as comma-separated rows under one header, written by the maintained
/// CSV writer this crate already reads upload files with, or `None` when that writer could not
/// produce the file — which is an export that was not made rather than an empty one.
fn csv_file(rendered: &[::serde_json::Map<String, ::serde_json::Value>]) -> Option<Vec<u8>> {
    // The columns are every member any exported profile carries, in one order: a serialized
    // profile is a sorted map, so the union of their keys is sorted too and the same set of
    // profiles writes the same header however the rows were walked.
    let columns: Vec<String> = rendered
        .iter()
        .flat_map(|document| document.keys().cloned())
        .collect::<::std::collections::BTreeSet<String>>()
        .into_iter()
        .collect();
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    if writer.write_record(&columns).is_err() {
        return None;
    }
    for document in rendered {
        let row: Vec<String> = columns
            .iter()
            .map(|column| match document.get(column) {
                // A text member is the text it carries; a nested one — an address, the
                // attribute map — is its own JSON document, which is what a cell can hold.
                Some(::serde_json::Value::String(text)) => text.clone(),
                Some(value) => value.to_string(),
                None => String::new(),
            })
            .collect();
        if writer.write_record(&row).is_err() {
            return None;
        }
    }
    writer.into_inner().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One profile carrying the members the rows below read: the text members, a nested
    /// address and the attribute map.
    fn profile(profile_id: &str, email: &str) -> Profile {
        Profile {
            profile_id: Some(profile_id.to_string()),
            first_name: Some("Ada".to_string()),
            email_address: Some(email.to_string()),
            address: Some(crate::ops::types::Address {
                city: Some("London".to_string()),
                ..crate::ops::types::Address::default()
            }),
            attributes: Some(
                [("LoyaltyTier".to_string(), "GOLD".to_string())]
                    .into_iter()
                    .collect(),
            ),
            ..Profile::default()
        }
    }

    /// One row of the table below: the case, the format asked for, the profiles exported, and
    /// the records the file carries — or the reason no file was written at all.
    type ExportedRow<'a> = (
        &'a str,
        &'a str,
        &'a [Profile],
        Result<usize, FileNotWritten>,
    );

    /// RULE: the exported file carries one record per member profile, serialized in the
    /// `DataFormat` the create asked for; a format this emulator has no writer for produces no
    /// file at all, and says so.
    ///
    /// The rows differ along what the rule generalises over: the format asked for, and how
    /// many profiles the segment holds (none, one, several).
    #[test]
    fn the_export_serializes_every_member_profile_in_the_format_asked_for() {
        let profiles = [
            profile("0e1b2c3d4e5f60718293a4b5c6d7e8f9", "ada@example.com"),
            profile("1f2a3b4c5d6e7f8091a2b3c4d5e6f708", "alan@example.net"),
        ];
        let rows: [ExportedRow<'_>; 7] = [
            ("one profile as JSON lines", DATA_FORMAT_JSONL, &profiles[..1], Ok(1)),
            ("two profiles as JSON lines", DATA_FORMAT_JSONL, &profiles[..], Ok(2)),
            ("no profile at all, as JSON lines", DATA_FORMAT_JSONL, &[], Ok(0)),
            // A CSV file carries its header row beside the records.
            ("one profile as CSV", DATA_FORMAT_CSV, &profiles[..1], Ok(2)),
            ("two profiles as CSV", DATA_FORMAT_CSV, &profiles[..], Ok(3)),
            ("no profile at all, as CSV", DATA_FORMAT_CSV, &[], Ok(1)),
            (
                "a format with no writer",
                DATA_FORMAT_ORC,
                &profiles[..],
                Err(FileNotWritten::UnsupportedFormat),
            ),
        ];
        for (case, data_format, profiles, expected_lines) in rows {
            let file = exported_file(data_format, profiles);
            let lines = match &file {
                Ok(bytes) => Ok(String::from_utf8_lossy(bytes)
                    .lines()
                    .filter(|line| !line.is_empty())
                    .count()),
                Err(not_written) => Err(*not_written),
            };
            assert_eq!(
                lines, expected_lines,
                "case {case:?}: expected {expected_lines:?} records, got {lines:?}"
            );
            let Ok(file) = file else {
                continue;
            };
            let text = String::from_utf8_lossy(&file).to_string();
            for profile in profiles {
                let profile_id = profile.profile_id.clone().unwrap_or_default();
                assert!(
                    text.contains(&profile_id),
                    "case {case:?}: expected the file to carry {profile_id:?}, got {text:?}"
                );
                let email = profile.email_address.clone().unwrap_or_default();
                assert!(
                    text.contains(&email),
                    "case {case:?}: expected the file to carry {email:?}, got {text:?}"
                );
                // The nested members are carried too, each as its own document.
                assert!(
                    text.contains("London") && text.contains("GOLD"),
                    "case {case:?}: expected the nested members in the file, got {text:?}"
                );
            }
        }
    }

    /// RULE: a CSV export names every member any exported profile carries in its header, and
    /// a profile that does not carry one leaves that cell empty.
    #[test]
    fn a_csv_export_carries_one_column_per_member_any_profile_holds() {
        let sparse = Profile {
            profile_id: Some("2a3b4c5d6e7f8091a2b3c4d5e6f70819".to_string()),
            ..Profile::default()
        };
        let profiles = [
            profile("0e1b2c3d4e5f60718293a4b5c6d7e8f9", "ada@example.com"),
            sparse,
        ];
        let file = exported_file(DATA_FORMAT_CSV, &profiles).expect("CSV has a writer");
        let text = String::from_utf8_lossy(&file).to_string();
        let mut lines = text.lines();
        let header = lines.next().unwrap_or_default();
        for column in ["ProfileId", "EmailAddress", "FirstName", "Address", "Attributes"] {
            assert!(
                header.split(',').any(|named| named == column),
                "case {column:?}: expected the header to name it, got {header:?}"
            );
        }
        let sparse_row = lines
            .next_back()
            .unwrap_or_else(|| panic!("expected a row per profile in {text:?}"));
        assert!(
            sparse_row.contains(",,"),
            "expected the profile carrying fewer members to leave cells empty, got \
             {sparse_row:?}"
        );
    }

    /// RULE: the destination a snapshot records is the canonical Amazon S3 location its
    /// `DestinationUri` names — the place the export's object is written under — so a trailing
    /// key separator is no part of it, and a value naming no location at all names none.
    ///
    /// The rows differ along what the rule generalises over: the shape of the path (a prefix, a
    /// nested one, one deeper still, the bucket root), how many trailing separators it carries,
    /// surrounding space, and the ways a value names no Amazon S3 location.
    #[test]
    fn the_recorded_destination_is_the_place_the_export_is_written_under() {
        let rows: [(&str, &str, Option<&str>); 12] = [
            ("a prefix as it is written", "s3://exports/out", Some("s3://exports/out")),
            (
                "the same prefix with a trailing separator",
                "s3://exports/out/",
                Some("s3://exports/out"),
            ),
            (
                "a nested prefix with a trailing separator",
                "s3://exports/out/2026/q1/",
                Some("s3://exports/out/2026/q1"),
            ),
            (
                "a path carrying more than one trailing separator",
                "s3://exports/out///",
                Some("s3://exports/out"),
            ),
            ("the bucket root", "s3://exports", Some("s3://exports")),
            ("the bucket root written with a separator", "s3://exports/", Some("s3://exports")),
            (
                "a key naming one object, which names itself",
                "s3://exports/out/segment.jsonl",
                Some("s3://exports/out/segment.jsonl"),
            ),
            (
                "a path written with space around it",
                "  s3://exports/out/  ",
                Some("s3://exports/out"),
            ),
            ("another scheme", "https://exports/out", None),
            (
                "an authority Amazon S3 holds no bucket under",
                "s3://Exports_Out/out",
                None,
            ),
            ("no bucket at all", "s3:///out", None),
            ("no location at all", "out", None),
        ];
        for (case, destination, expected) in rows {
            let actual = canonical_destination_uri(destination);
            let expected = expected.map(ToString::to_string);
            assert_eq!(
                actual, expected,
                "case {case:?} ({destination}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the object the export writes is named by the three values the snapshot is
    /// addressed by, under the path the destination names, and carries the extension of the
    /// format it was written in.
    ///
    /// The rows differ along the shape of the destination path: a prefix, a nested prefix, one
    /// with a trailing separator, and the bucket root.
    #[test]
    fn the_exported_object_is_named_under_the_destination_path() {
        let rows: [(&str, &str, &str, &str); 5] = [
            ("a prefix", "exports", DATA_FORMAT_CSV, "exports/sales/vip/abc/segment-snapshot.csv"),
            (
                "a nested prefix",
                "exports/2026/q1",
                DATA_FORMAT_CSV,
                "exports/2026/q1/sales/vip/abc/segment-snapshot.csv",
            ),
            (
                "a prefix with a trailing separator",
                "exports/",
                DATA_FORMAT_JSONL,
                "exports/sales/vip/abc/segment-snapshot.jsonl",
            ),
            ("the bucket root", "", DATA_FORMAT_JSONL, "sales/vip/abc/segment-snapshot.jsonl"),
            ("a bare separator", "/", DATA_FORMAT_ORC, "sales/vip/abc/segment-snapshot.orc"),
        ];
        for (case, prefix, data_format, expected) in rows {
            let actual = export_key(prefix, "sales", "vip", "abc", data_format);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a snapshot reports `IN_PROGRESS` until its export's completion falls due, and the
    /// outcome of that export from that instant on; a snapshot whose export nothing answered
    /// keeps reporting `IN_PROGRESS`.
    #[test]
    fn a_snapshot_reports_the_status_the_clock_owes_it() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let stored = |outcome: Option<SnapshotOutcome>| StoredSegmentSnapshot {
            snapshot_id: "abc".to_string(),
            segment_definition_name: "vip".to_string(),
            data_format: DATA_FORMAT_CSV.to_string(),
            destination_uri: Some("s3://exports/out".to_string()),
            encryption_key: None,
            role_arn: None,
            created_at: created,
            run: outcome.map(|outcome| SnapshotExportRun::new(created, outcome)),
        };
        let rows: [(&str, Option<SnapshotOutcome>, Duration, &str, bool); 7] = [
            (
                "an export that landed, read at the create",
                Some(SnapshotOutcome::exported()),
                Duration::ZERO,
                SEGMENT_SNAPSHOT_IN_PROGRESS,
                false,
            ),
            (
                "the same, one instant before it falls due",
                Some(SnapshotOutcome::exported()),
                SNAPSHOT_EXPORT_SPAN - Duration::from_millis(1),
                SEGMENT_SNAPSHOT_IN_PROGRESS,
                false,
            ),
            (
                "the same, at the instant it falls due",
                Some(SnapshotOutcome::exported()),
                SNAPSHOT_EXPORT_SPAN,
                SEGMENT_SNAPSHOT_COMPLETED,
                false,
            ),
            (
                "the same, well after",
                Some(SnapshotOutcome::exported()),
                SNAPSHOT_EXPORT_SPAN * 10,
                SEGMENT_SNAPSHOT_COMPLETED,
                false,
            ),
            (
                "an export the destination refused",
                Some(SnapshotOutcome::refused("s3://exports/out")),
                SNAPSHOT_EXPORT_SPAN,
                SEGMENT_SNAPSHOT_FAILED,
                true,
            ),
            (
                "an export asked for in a format no writer here can produce",
                Some(SnapshotOutcome::unsupported_format(DATA_FORMAT_ORC)),
                SNAPSHOT_EXPORT_SPAN,
                SEGMENT_SNAPSHOT_FAILED,
                true,
            ),
            (
                "an export nothing answered",
                None,
                SNAPSHOT_EXPORT_SPAN * 10,
                SEGMENT_SNAPSHOT_IN_PROGRESS,
                false,
            ),
        ];
        for (case, outcome, elapsed, expected, carries_message) in rows {
            let reported = stored(outcome).reported(created + elapsed);
            assert_eq!(
                reported.status, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reported.status
            );
            assert_eq!(
                reported.status_message.is_some(),
                carries_message,
                "case {case:?}: expected a status message {carries_message}, got {:?}",
                reported.status_message
            );
        }
    }

    /// RULE: the refusals of this surface are the service's fixed sentences, whose variable
    /// parts are the values the request carried.
    #[test]
    fn each_refusal_interpolates_only_what_the_request_carried() {
        assert_eq!(
            role_assume_failed(),
            "Failed to assume the provided role",
            "the role refusal is one fixed sentence"
        );
        // The two members a create made over the API cannot be served without, and a third
        // name, so what is pinned is the TEMPLATE and not one member's sentence.
        for member in [
            SNAPSHOT_ROLE_ARN_MEMBER,
            SNAPSHOT_DESTINATION_URI_MEMBER,
            "DataFormat",
        ] {
            let actual = snapshot_member_required(member);
            let expected = format!("{member} is required parameter");
            assert_eq!(
                actual, expected,
                "case {member:?}: expected {expected:?}, got {actual:?}"
            );
        }
        for snapshot_id in ["abc", "0e1b2c3d4e5f60718293a4b5c6d7e8f9"] {
            let actual = segment_snapshot_not_found(snapshot_id);
            let expected = format!("Segment snapshot {snapshot_id} not found");
            assert_eq!(
                actual, expected,
                "case {snapshot_id:?}: expected {expected:?}, got {actual:?}"
            );
        }
        for name in ["vip", "churn_risk"] {
            let actual = snapshot_segment_definition_not_found(name);
            let expected = format!("Segment definition with name {name} not found");
            assert_eq!(
                actual, expected,
                "case {name:?}: expected {expected:?}, got {actual:?}"
            );
        }
        for destination in ["s3://exports/out", "s3://other/place/"] {
            let actual = export_failed(destination);
            let expected = format!("Failed to export the segment to {destination}");
            assert_eq!(
                actual, expected,
                "case {destination:?}: expected {expected:?}, got {actual:?}"
            );
        }
        for data_format in [DATA_FORMAT_ORC, "SOMETHING_ELSE"] {
            let actual = export_format_unsupported(data_format);
            let expected = format!(
                "Failed to export the segment in the {data_format} data format: it is not \
                 supported"
            );
            assert_eq!(
                actual, expected,
                "case {data_format:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a minted `SnapshotId` is the 32 lowercase hex characters the modelled pattern
    /// requires, and two mints differ.
    #[test]
    fn a_minted_snapshot_id_matches_the_modelled_pattern() {
        let mut seen = ::std::collections::BTreeSet::new();
        for _ in 0..16 {
            let id = new_snapshot_id();
            assert_eq!(id.len(), 32, "expected 32 characters, got {id:?}");
            assert!(
                id.chars()
                    .all(|character| character.is_ascii_digit()
                        || ('a'..='f').contains(&character)),
                "expected lowercase hex, got {id:?}"
            );
            assert!(seen.insert(id.clone()), "expected a fresh id, got {id:?} twice");
        }
    }
}
