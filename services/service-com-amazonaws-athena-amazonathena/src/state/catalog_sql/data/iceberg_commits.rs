// SPDX-License-Identifier: CC0-1.0

//! The metadata tree of an ICEBERG table that Athena's own statements WRITE.
//!
//! A table of that open table format is not read through the objects at its location
//! ([`super::iceberg_tables`]): the catalog entry carries a pointer to the table's METADATA
//! document, and that document — the schema, the snapshots and the manifests of each — is
//! what says what the table holds. So a statement that CREATES such a table has to
//! materialise that tree under the table's location and record the pointer on the entry it
//! registers, and a statement that WRITES to it has to COMMIT a snapshot: the data file it
//! wrote, the manifest naming it, the manifest list naming that manifest, and a new metadata
//! document whose current snapshot is the one just committed.
//!
//! This module writes exactly what [`super::iceberg_tables`] reads, so a table this emulator
//! created and wrote is one its own reads — and any other reader handed the objects — resolve
//! through the metadata rather than through the prefix. Every object is written as the Iceberg
//! table specification lays it out: the metadata document as JSON, the manifest list and the
//! manifests as Avro containers stored as they stand.

use ::std::time::SystemTime;

use ::service_com_amazonaws_glue_awsglue::state as glue_state;
use ::service_com_amazonaws_s3_amazons3::state as s3_state;

use crate::state::catalog_sql::query_output::{self, WrittenObject};
use crate::state::query_results::ResultEncryption;

use super::iceberg_tables::{self, DataFile};
use super::{Budget, Failure, Relation};
use crate::state::catalog_sql::iceberg_partition_transforms;

/// One value a data file's partition tuple holds, as the workspace states one.
pub use ::service_common::iceberg_partitioning::Value as PartitionValue;

/// The directory, under an Iceberg table's own location, that its metadata objects live in:
/// the metadata documents, the manifest lists and the manifests, as Iceberg lays a table out.
const METADATA_DIRECTORY: &str = "metadata";

/// The directory, under that same location, that its DATA FILES live in.
const DATA_DIRECTORY: &str = "data";

/// The `current-snapshot-id` of a table that has committed nothing: Iceberg's own "no current
/// snapshot" value, which is what the FIRST commit of a table finds in place of a parent.
const NO_CURRENT_SNAPSHOT: i64 = -1;

/// The file format this writer stores a table's data files in, as a manifest entry names one.
///
/// Read through the catalog, which is where every writer of such a table in this emulator
/// takes it from: it is the format Iceberg writes a data file in by default, and the one format
/// this emulator both writes and reads a data file of ([`DataFile::decoder`]).
pub const DATA_FILE_FORMAT: &str = glue_state::ICEBERG_DATA_FILE_FORMAT;

/// The spec id of an UNPARTITIONED layout, and the schema id of the one schema a table this
/// writer creates declares: Iceberg numbers each from zero.
const FIRST_SPEC_ID: i32 = 0;

/// How many snapshots one table's metadata document may hold here.
///
/// A CHOSEN bound: every write to a table adds a snapshot to the document, and how many
/// writes a caller makes is the caller's own, so this is what keeps the one object every read
/// of the table goes through from growing without end. Far above the handful of commits a
/// client makes to one table.
const MAX_SNAPSHOTS: usize = 1_000;

/// The media type a metadata document is stored with: the document is JSON, which is what a
/// reader handed the object parses it as.
const METADATA_CONTENT_TYPE: &str = "application/json";

/// The media type an Avro container is stored with.
const AVRO_CONTENT_TYPE: &str = "avro/binary";

/// The ICEBERG metadata a `CREATE TABLE` of that open table format MINTS for the table: the
/// pointer the catalog entry records, and the metadata document that pointer names.
#[derive(Debug, Clone)]
pub struct Minted {
    /// What the stored entry records about the table: its `table_type`, the
    /// `metadata_location` below and the format version — through
    /// [`glue_state::IcebergTableMarker`], which is what a Glue-authored create of such a
    /// table records too, so an Iceberg table is ONE record whichever statement wrote it.
    pub marker: glue_state::IcebergTableMarker,
    /// The metadata document itself, at exactly the location the marker points at.
    pub object: WrittenObject,
}

/// The metadata of an Iceberg table at `location` whose columns are `columns` — each as its
/// name and the Hive type the statement declared it with — at the format version the
/// statement asked for.
///
/// `fields` are the partition fields the statement's own `PARTITIONED BY` clause declared, each a
/// TRANSFORM of one of those columns: a table of this format is partitioned by such a transform
/// rather than by a column of its own, so what it is partitioned by is stated in its metadata
/// (the partition spec) and nowhere else.
///
/// The table a create has just minted has committed NOTHING: its document names no current
/// snapshot, so a read of it goes through no data file and answers no row, which is what makes
/// such a table immediately readable rather than refused.
pub fn minted(
    location: &str,
    columns: &[(String, String)],
    fields: &[iceberg_partition_transforms::PartitionField],
    format_version: Option<&str>,
    now: SystemTime,
) -> Result<Minted, Failure> {
    let marker = glue_state::IcebergTableMarker::mint(location, format_version);
    let mut document = glue_state::initial_table_metadata(
        location,
        &marker.format_version,
        &glue_state::new_table_uuid(),
        columns,
        // The statement states no table property of its own, so the table carries the ones
        // every created Iceberg table starts with.
        None,
        now,
    );
    declare_partition_spec(&mut document, columns, fields);
    let object = json_object(&marker.metadata_location, &document)?;
    Ok(Minted { marker, object })
}

/// State `fields` as the PARTITION SPEC of the metadata document `document`, whose schema holds
/// `columns`.
///
/// Iceberg states what a table is partitioned by as a spec whose fields each name the field's
/// own name, the transform it applies and the SOURCE COLUMN it reads — by that column's own field
/// id in the table's schema, which is the column's place in the schema's field list. The fields
/// are numbered from the id Iceberg assigns partition fields from, and the document's
/// "last assigned partition field ID" is the last of them.
///
/// A create that declares no transform leaves the document exactly as it was minted: its table is
/// unpartitioned, which the document already states.
fn declare_partition_spec(
    document: &mut ::serde_json::Value,
    columns: &[(String, String)],
    fields: &[iceberg_partition_transforms::PartitionField],
) {
    if fields.is_empty() {
        return;
    }
    let source_id = |column: &str| -> Option<i64> {
        columns
            .iter()
            .position(|(name, _)| glue_state::fold_name(name) == column)
            .map(|at| i64::try_from(at).unwrap_or(i64::MAX).saturating_add(1))
    };
    let stated: Vec<::serde_json::Value> = fields
        .iter()
        .enumerate()
        .filter_map(|(position, field)| {
            let source = source_id(&field.column)?;
            Some(::serde_json::json!({
                "name": field.name,
                "transform": field.transform,
                "source-id": source,
                "field-id":
                    iceberg_partition_transforms::PartitionField::field_id(position),
            }))
        })
        .collect();
    if stated.is_empty() {
        return;
    }
    let last = iceberg_partition_transforms::PartitionField::field_id(stated.len() - 1);
    let spec = ::serde_json::json!({ "spec-id": FIRST_SPEC_ID, "fields": stated });
    let Some(members) = document.as_object_mut() else {
        return;
    };
    members.insert(
        "partition-specs".to_string(),
        ::serde_json::Value::Array(vec![spec.clone()]),
    );
    members.insert("default-spec-id".to_string(), FIRST_SPEC_ID.into());
    members.insert("last-partition-id".to_string(), last.into());
    // Version 1 of the format states the current spec in a singular field beside the list, so a
    // document carrying one keeps it in step with the spec above.
    if members.contains_key("partition-spec") {
        members.insert("partition-spec".to_string(), spec["fields"].clone());
    }
}

/// The DATA FILE one commit adds to a table: the object it is written as, how many records it
/// holds and WHICH PARTITION of the table those records belong to.
#[derive(Debug, Clone)]
pub struct DataObject {
    /// The object itself, written where a data file of the table lives
    /// ([`data_file_location`]).
    pub object: WrittenObject,
    /// How many records its bytes hold, which is what the manifest entry naming it records.
    pub records: usize,
    /// The partition every record it holds belongs to, as the fields of the table's partition
    /// spec ([`::service_common::iceberg_partitioning`]). EMPTY for a table that partitions
    /// nothing, whose one data file per commit holds every row of that write.
    pub partition: Vec<(String, PartitionValue)>,
}

/// What one write to an Iceberg table does to the data files its current snapshot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// `INSERT INTO`: the rows are APPENDED, so every data file the current snapshot holds
    /// stays part of the table and the commit adds one.
    Appended,
    /// A row-level `UPDATE` or `DELETE`: the data file this commit adds carries the rows the
    /// table holds AFTER the statement, so every data file the current snapshot held is
    /// removed by the same commit.
    Replaced,
}

impl Change {
    /// The `operation` the snapshot's summary states, from Iceberg's own operation
    /// vocabulary: an APPEND for a commit that only adds files, and an OVERWRITE for one that
    /// replaces the files it rewrote.
    fn operation(self) -> &'static str {
        match self {
            Self::Appended => glue_state::ICEBERG_APPEND_OPERATION,
            Self::Replaced => glue_state::ICEBERG_OVERWRITE_OPERATION,
        }
    }

    /// The status a manifest entry for a file the PARENT snapshot held carries after this
    /// change: the file is still part of the table, or it is one this commit removed.
    fn carried_status(self) -> i32 {
        match self {
            Self::Appended => glue_state::ICEBERG_STATUS_EXISTING,
            Self::Replaced => glue_state::ICEBERG_STATUS_DELETED,
        }
    }
}

/// What one commit established: where the table's metadata now lives, and the data files it
/// wrote.
#[derive(Debug, Clone)]
pub struct Committed {
    /// The new `metadata_location` of the table, which the catalog entry is pointed at so
    /// every later read resolves this commit.
    pub metadata_location: String,
    /// The DATA FILES this commit wrote, by their `s3://` URIs — what the statement's own
    /// data manifest lists.
    pub data_files: Vec<String>,
}

/// COMMIT a snapshot to the Iceberg table `relation`, whose metadata lives at
/// `metadata_location` and whose data lives under `location`.
///
/// `added` are the data files this write produced — one per partition of the table the write
/// placed rows in, and none for a write that produced no record at all; `change` says what
/// becomes of the files the current snapshot holds.
///
/// The objects are written in the order an Iceberg commit writes them — the data file, the
/// manifest naming it, the manifest list naming that manifest, and the metadata document last
/// — so the pointer the caller then records never names a document whose own objects are not
/// there. A write that adds no record and removes no file commits NOTHING (`Ok(None)`): a
/// snapshot is a change to what the table holds, and that write made none.
#[allow(clippy::too_many_arguments)]
pub fn committed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    relation: &Relation,
    location: &str,
    metadata_location: &str,
    added: Vec<DataObject>,
    change: Change,
    now: SystemTime,
    encryption: &ResultEncryption,
) -> Result<Option<Committed>, Failure> {
    let mut budget = Budget::for_scan_cutoff(None);
    // What the table holds NOW: its metadata document, and the data files its current
    // snapshot names — read through the same reader every query of the table goes through, so
    // a commit is taken over exactly what a read of it would see. The object store's guard is
    // released before anything is written.
    let (mut document, held) = {
        let Some(state) = s3_state::service_state(engine) else {
            return Err(Failure::emulator(
                "the object store is not reachable on this engine, so no statement can \
                 commit to an Iceberg table",
            ));
        };
        let store = state.lock();
        let document =
            iceberg_tables::metadata_document(&store, metadata_location, relation, &mut budget)?;
        // The files the table holds NOW: a commit succeeds the snapshot the metadata reports
        // as current, whatever snapshot a read of the table may have asked for.
        let held = iceberg_tables::committed_data_files(
            &store,
            metadata_location,
            None,
            relation,
            &mut budget,
        )?;
        (document, held)
    };
    let added: Vec<DataObject> = added.into_iter().filter(|file| file.records > 0).collect();
    let adding = !added.is_empty();
    let removing = change == Change::Replaced && !held.is_empty();
    if !adding && !removing {
        return Ok(None);
    }
    // WHAT THE TABLE IS PARTITIONED BY, as its own metadata document states it: the manifest
    // this commit writes declares those fields inside each entry's partition record, so a
    // reader of the container reads a file's partition out of the schema it was written under.
    let spec = ::service_common::iceberg_partitioning::fields_of(&document);
    let partition_fields: Vec<(String, ::service_common::iceberg_partitioning::Kind)> = spec
        .iter()
        .map(|field| (field.name.clone(), field.kind()))
        .collect();
    let members = document.as_object_mut().ok_or_else(|| {
        Failure::emulator(format!(
            "the Iceberg metadata of {}.{} at {metadata_location} is not a metadata document, \
             so no statement can commit to it",
            relation.database, relation.table
        ))
    })?;
    let snapshots = members
        .get("snapshots")
        .and_then(::serde_json::Value::as_array)
        .map_or(0, Vec::len);
    if snapshots >= MAX_SNAPSHOTS {
        return Err(Failure::emulator(format!(
            "{}.{} already holds the {MAX_SNAPSHOTS} snapshots this emulator keeps for one \
             Iceberg table, so no further write can be committed to it",
            relation.database, relation.table
        )));
    }

    let base = location.trim_end_matches('/');
    let snapshot_id = new_snapshot_id();
    let commit = ::uuid::Uuid::new_v4().as_hyphenated().to_string();
    let sequence = number(members, "last-sequence-number")
        .unwrap_or_default()
        .saturating_add(1);
    let parent = number(members, "current-snapshot-id").filter(|id| *id != NO_CURRENT_SNAPSHOT);
    let committed_at = epoch_millis(now);

    // ONE manifest per commit, holding an entry for every data file the new snapshot reaches:
    // the files carried over from the parent snapshot with the status this change gives them,
    // and the files this commit added — one per partition it placed rows in. A carried entry
    // keeps the snapshot and sequence number of the commit that ADDED the file, and the
    // PARTITION that file holds, which is what those members of such an entry state. The
    // parent's own manifests are left where they are, so the snapshot that named them still
    // resolves its own files.
    let mut entries: Vec<::apache_avro::types::Value> =
        Vec::with_capacity(held.len().saturating_add(added.len()));
    let mut existing_files = 0i32;
    let mut existing_rows = 0i64;
    let mut deleted_files = 0i32;
    let mut deleted_rows = 0i64;
    for file in &held {
        entries.push(manifest_entry(change.carried_status(), file, &spec));
        match change {
            Change::Appended => {
                existing_files = existing_files.saturating_add(1);
                existing_rows = existing_rows.saturating_add(file.records);
            }
            Change::Replaced => {
                deleted_files = deleted_files.saturating_add(1);
                deleted_rows = deleted_rows.saturating_add(file.records);
            }
        }
    }
    let mut added_files = 0i32;
    let mut added_rows = 0i64;
    for file in &added {
        added_files = added_files.saturating_add(1);
        added_rows = added_rows.saturating_add(counted(file.records));
        entries.push(manifest_entry(
            glue_state::ICEBERG_STATUS_ADDED,
            &DataFile {
                path: file.object.uri.clone(),
                format: DATA_FILE_FORMAT.to_string(),
                records: counted(file.records),
                bytes: counted(file.object.body.len()),
                snapshot: Some(snapshot_id),
                sequence: Some(sequence),
                partition: file.partition.clone(),
            },
            &spec,
        ));
    }
    let manifest_path = format!("{base}/{METADATA_DIRECTORY}/{commit}-m0.avro");
    let manifest = avro_container(
        &::service_common::iceberg_manifest::manifest_entry_schema(&partition_fields),
        entries,
        &manifest_path,
    )?;

    let manifest_list_path =
        format!("{base}/{METADATA_DIRECTORY}/snap-{snapshot_id}-1-{commit}.avro");
    let manifest_list = avro_container(
        glue_state::ICEBERG_MANIFEST_FILE_SCHEMA,
        vec![manifest_file_entry(
            &manifest_path,
            manifest.len(),
            snapshot_id,
            sequence,
            [
                (added_files, added_rows),
                (existing_files, existing_rows),
                (deleted_files, deleted_rows),
            ],
        )],
        &manifest_list_path,
    )?;

    // The snapshot this commit wrote, as a metadata document states one: its id, the snapshot
    // it follows, the manifest list it reaches its files through, and a summary of what it did
    // to the table.
    let mut snapshot = ::serde_json::json!({
        "snapshot-id": snapshot_id,
        "sequence-number": sequence,
        "timestamp-ms": committed_at,
        "manifest-list": manifest_list_path,
        "schema-id": number(members, "current-schema-id")
            .unwrap_or_else(|| i64::from(FIRST_SPEC_ID)),
        "summary": {
            "operation": change.operation(),
            "added-data-files": added_files.to_string(),
            "added-records": added_rows.to_string(),
            "deleted-data-files": deleted_files.to_string(),
            "deleted-records": deleted_rows.to_string(),
            "total-data-files": added_files.saturating_add(existing_files).to_string(),
            "total-records": added_rows.saturating_add(existing_rows).to_string(),
        },
    });
    // The FIRST commit of a table follows no snapshot, so it states no parent at all rather
    // than naming the "no current snapshot" value as one.
    if let (Some(parent), Some(stated)) = (parent, snapshot.as_object_mut()) {
        stated.insert(
            "parent-snapshot-id".to_string(),
            ::serde_json::Value::from(parent),
        );
    }
    let previous_at = number(members, "last-updated-ms").unwrap_or(committed_at);
    members.insert("last-sequence-number".to_string(), sequence.into());
    members.insert("last-updated-ms".to_string(), committed_at.into());
    members.insert("current-snapshot-id".to_string(), snapshot_id.into());
    members.insert(
        "refs".to_string(),
        ::serde_json::json!({
            glue_state::ICEBERG_MAIN_BRANCH: { "snapshot-id": snapshot_id, "type": "branch" },
        }),
    );
    pushed(members, "snapshots", snapshot);
    pushed(
        members,
        "snapshot-log",
        ::serde_json::json!({ "timestamp-ms": committed_at, "snapshot-id": snapshot_id }),
    );
    // The document being written over is the one this commit succeeds, so it joins the
    // table's metadata log — which is what makes the new document's own version number the
    // number of metadata files the table has had.
    pushed(
        members,
        "metadata-log",
        ::serde_json::json!({
            "timestamp-ms": previous_at,
            "metadata-file": metadata_location,
        }),
    );
    let version = members
        .get("metadata-log")
        .and_then(::serde_json::Value::as_array)
        .map_or(1, Vec::len);
    let committed_metadata =
        format!("{base}/{METADATA_DIRECTORY}/{version:05}-{commit}.metadata.json");

    let mut objects: Vec<WrittenObject> = Vec::with_capacity(added.len().saturating_add(3));
    let mut data_files: Vec<String> = Vec::new();
    for file in added {
        data_files.push(file.object.uri.clone());
        objects.push(file.object);
    }
    objects.push(WrittenObject {
        uri: manifest_path,
        body: manifest,
        content_type: AVRO_CONTENT_TYPE,
    });
    objects.push(WrittenObject {
        uri: manifest_list_path,
        body: manifest_list,
        content_type: AVRO_CONTENT_TYPE,
    });
    objects.push(json_object(&committed_metadata, &document)?);
    query_output::store(engine, objects, encryption)?;
    Ok(Some(Committed {
        metadata_location: committed_metadata,
        data_files,
    }))
}

/// Where one DATA FILE a write of the table at `location` produces lives: under the table's
/// own `data` directory, named after the execution that wrote it — so a second write adds a
/// second file and replaces none.
///
/// A file holding the rows of ONE PARTITION of the table lives under that partition's own
/// directory of it, named `<field>=<value>` per field of the spec, which is how Iceberg lays a
/// partitioned table's data out; a table that partitions nothing writes straight into the data
/// directory.
#[must_use]
pub fn data_file_directory(location: &str) -> String {
    format!("{}/{DATA_DIRECTORY}", location.trim_end_matches('/'))
}

/// See [`data_file_directory`]: the directory a data file of the partition `partition` lives
/// in, under the table's own data directory, as the workspace lays a partitioned table's data
/// out.
#[must_use]
pub fn partition_directory(
    location: &str,
    spec: &[::service_common::iceberg_partitioning::Field],
    partition: &[(String, PartitionValue)],
) -> String {
    let directory = data_file_directory(location);
    let path = ::service_common::iceberg_partitioning::partition_path(spec, partition);
    if path.is_empty() {
        directory
    } else {
        format!("{directory}/{path}")
    }
}

/// One MANIFEST ENTRY: the status the commit gives the file, and the file's own members.
///
/// `spec` is what the table is partitioned by: the entry's partition record carries one field
/// per field of that spec, in its order, so the record matches the schema the manifest declares
/// — a field the file states no value for carries none.
fn manifest_entry(
    status: i32,
    file: &DataFile,
    spec: &[::service_common::iceberg_partitioning::Field],
) -> ::apache_avro::types::Value {
    use ::apache_avro::types::Value;
    let data_file = Value::Record(vec![
        (
            "content".to_string(),
            Value::Int(glue_state::ICEBERG_CONTENT_DATA),
        ),
        ("file_path".to_string(), Value::String(file.path.clone())),
        ("file_format".to_string(), Value::String(file.format.clone())),
        ("partition".to_string(), partition_of(file, spec)),
        ("record_count".to_string(), Value::Long(file.records)),
        ("file_size_in_bytes".to_string(), Value::Long(file.bytes)),
    ]);
    Value::Record(vec![
        ("status".to_string(), Value::Int(status)),
        ("snapshot_id".to_string(), optional_number(file.snapshot)),
        ("sequence_number".to_string(), optional_number(file.sequence)),
        (
            "file_sequence_number".to_string(),
            optional_number(file.sequence),
        ),
        ("data_file".to_string(), data_file),
    ])
}

/// The `partition` record one manifest entry carries: one field per field of the table's own
/// spec, in its order, holding what `file` states for that field.
///
/// The record has to match the schema the manifest declares ([`manifest_entry`]), so the FIELDS
/// are the spec's and not the file's: a file that states nothing for one of them — a file an
/// earlier commit wrote before the table was partitioned that way — carries no value for it
/// rather than a field the schema does not declare.
fn partition_of(
    file: &DataFile,
    spec: &[::service_common::iceberg_partitioning::Field],
) -> ::apache_avro::types::Value {
    let values: Vec<(String, PartitionValue)> = spec
        .iter()
        .map(|field| {
            let held = file
                .partition
                .iter()
                .find(|(name, _)| *name == field.name)
                .map_or(PartitionValue::Null, |(_, value)| value.clone());
            (field.name.clone(), held)
        })
        .collect();
    ::service_common::iceberg_manifest::partition_record(&values)
}

/// One entry of a MANIFEST LIST: the manifest the snapshot names, how long it is, and the
/// files and records it holds as `[(added, …), (existing, …), (deleted, …)]` counts.
fn manifest_file_entry(
    path: &str,
    length: usize,
    snapshot_id: i64,
    sequence: i64,
    counts: [(i32, i64); 3],
) -> ::apache_avro::types::Value {
    use ::apache_avro::types::Value;
    let [(added_files, added_rows), (existing_files, existing_rows), (deleted_files, deleted_rows)] =
        counts;
    Value::Record(vec![
        ("manifest_path".to_string(), Value::String(path.to_string())),
        ("manifest_length".to_string(), Value::Long(counted(length))),
        ("partition_spec_id".to_string(), Value::Int(FIRST_SPEC_ID)),
        (
            "content".to_string(),
            Value::Int(glue_state::ICEBERG_CONTENT_DATA),
        ),
        ("sequence_number".to_string(), Value::Long(sequence)),
        ("min_sequence_number".to_string(), Value::Long(sequence)),
        ("added_snapshot_id".to_string(), Value::Long(snapshot_id)),
        ("added_files_count".to_string(), Value::Int(added_files)),
        (
            "existing_files_count".to_string(),
            Value::Int(existing_files),
        ),
        ("deleted_files_count".to_string(), Value::Int(deleted_files)),
        ("added_rows_count".to_string(), Value::Long(added_rows)),
        (
            "existing_rows_count".to_string(),
            Value::Long(existing_rows),
        ),
        ("deleted_rows_count".to_string(), Value::Long(deleted_rows)),
    ])
}

/// An Avro value for a member declared as an optional number: the union branch holding the
/// number, and the null branch where the entry states none.
fn optional_number(value: Option<i64>) -> ::apache_avro::types::Value {
    use ::apache_avro::types::Value;
    match value {
        Some(value) => Value::Union(1, Box::new(Value::Long(value))),
        None => Value::Union(0, Box::new(Value::Null)),
    }
}

/// The Avro CONTAINER holding `entries` under the schema `declared`, written by the Apache
/// implementation of that format — the same one this crate reads such a container with, and
/// with its blocks stored as they stand.
fn avro_container(
    declared: &str,
    entries: Vec<::apache_avro::types::Value>,
    at: &str,
) -> Result<Vec<u8>, Failure> {
    let refused = |reason: String| {
        Failure::emulator(format!(
            "this emulator could not write the Iceberg metadata object {at}: {reason}"
        ))
    };
    let schema =
        ::apache_avro::Schema::parse_str(declared).map_err(|error| refused(error.to_string()))?;
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for entry in entries {
        writer
            .append(entry)
            .map_err(|error| refused(error.to_string()))?;
    }
    writer
        .into_inner()
        .map_err(|error| refused(error.to_string()))
}

/// The object a JSON `document` is stored as at `at`.
fn json_object(at: &str, document: &::serde_json::Value) -> Result<WrittenObject, Failure> {
    Ok(WrittenObject {
        uri: at.to_string(),
        body: ::serde_json::to_vec(document).map_err(|error| {
            Failure::emulator(format!(
                "this emulator could not write the Iceberg metadata document {at}: {error}"
            ))
        })?,
        content_type: METADATA_CONTENT_TYPE,
    })
}

/// Append `value` to the member `name` of a metadata document, which is a list that document
/// may not carry at all yet.
fn pushed(
    members: &mut ::serde_json::Map<String, ::serde_json::Value>,
    name: &str,
    value: ::serde_json::Value,
) {
    let mut held = match members.remove(name) {
        Some(::serde_json::Value::Array(held)) => held,
        _ => Vec::new(),
    };
    held.push(value);
    members.insert(name.to_string(), ::serde_json::Value::Array(held));
}

/// The number the member `name` of a metadata document carries, where it carries one.
fn number(
    members: &::serde_json::Map<String, ::serde_json::Value>,
    name: &str,
) -> Option<i64> {
    members.get(name).and_then(::serde_json::Value::as_i64)
}

/// A fresh SNAPSHOT ID: the identity of one commit of one table.
///
/// Iceberg states a snapshot id as a positive 64-bit number, so this is 63 bits of a
/// version-4 UUID — the same source every other id this service mints is drawn from — which
/// is what keeps two commits made in the same nanosecond from being given one id.
///
/// This names a RESOURCE, not a credential: a credential would come from the credential store,
/// never from here.
fn new_snapshot_id() -> i64 {
    i64::try_from(::uuid::Uuid::new_v4().as_u128() >> 65).unwrap_or(i64::MAX)
}

/// `at` as epoch milliseconds, which is how Iceberg states an instant.
fn epoch_millis(at: SystemTime) -> i64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

/// One count as the number Avro and Iceberg state one as.
fn counted(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}
