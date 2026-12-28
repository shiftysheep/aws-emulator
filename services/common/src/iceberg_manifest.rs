// SPDX-License-Identifier: CC0-1.0

//! The writing of the two Avro containers an Apache Iceberg snapshot records its data files
//! in, for a service that commits data to such a table.
//!
//! A snapshot of an Iceberg table names a MANIFEST LIST, that list names one or more
//! MANIFESTS, and each manifest names the data files the snapshot reaches — so a reader that
//! resolves a table through its metadata document walks those two containers to find the
//! objects holding the rows. Both are Avro object container files whose entry schemas the
//! Iceberg table specification declares, so a writer that states a member differently writes
//! a table nothing can read.
//!
//! The SCHEMAS below are the workspace's one declaration of those two entry shapes — the Data
//! Catalog's own constants are these, so a service that writes such a container and the
//! readers that resolve a table through one cannot disagree about them — and the writers
//! beside them are the shared way to produce a container: a service hands over what its commit
//! holds ([`DataFileEntry`], [`ManifestFileEntry`]) and gets the bytes back. (The two services
//! that built these containers before this module existed still carry their own writers of the
//! same entries; each is theirs to move onto these in its own change.) Neither container
//! declares a collection, which is what lets a reader bound what one entry of a container
//! written with it holds ([`super::avro_container::bounded_read`]).

/// The Avro schema of a MANIFEST, as the Iceberg table specification's manifest-entry schema
/// declares it: one entry per data file, with the status the commit writing it gave the
/// entry, the snapshot and sequence number the file was added at, and the file itself.
///
/// The schema of a manifest holding the files of a PARTITIONED table carries that table's
/// partition fields inside the entry's `partition` record ([`manifest_entry_schema`]); this is
/// the schema of a manifest whose table partitions nothing, whose `partition` record is empty.
pub const MANIFEST_ENTRY_SCHEMA: &str = r#"{
  "type": "record",
  "name": "manifest_entry",
  "fields": [
    { "name": "status", "type": "int", "field-id": 0 },
    { "name": "snapshot_id", "type": ["null", "long"], "default": null, "field-id": 1 },
    { "name": "sequence_number", "type": ["null", "long"], "default": null, "field-id": 3 },
    { "name": "file_sequence_number", "type": ["null", "long"], "default": null, "field-id": 4 },
    { "name": "data_file", "field-id": 2, "type": {
        "type": "record",
        "name": "r2",
        "fields": [
          { "name": "content", "type": "int", "field-id": 134 },
          { "name": "file_path", "type": "string", "field-id": 100 },
          { "name": "file_format", "type": "string", "field-id": 101 },
          { "name": "partition", "field-id": 102, "type": {
              "type": "record", "name": "r102", "fields": []
          } },
          { "name": "record_count", "type": "long", "field-id": 103 },
          { "name": "file_size_in_bytes", "type": "long", "field-id": 104 }
        ]
    } }
  ]
}"#;

/// The member of the entry whose record carries WHICH PARTITION the data file holds, and the
/// member of the data file that carries that record — the two names a generated schema puts a
/// table's own partition fields under ([`manifest_entry_schema`]).
const DATA_FILE_MEMBER: &str = "data_file";

/// See [`DATA_FILE_MEMBER`].
const PARTITION_MEMBER: &str = "partition";

/// The manifest-entry schema of a table partitioned by `partition_fields` — each as the field's
/// name and the storage its values are held in — which is [`MANIFEST_ENTRY_SCHEMA`] with those
/// fields declared inside the entry's `partition` record.
///
/// A manifest entry records WHICH PARTITION its data file holds, as a record whose fields are
/// the table's partition spec, so the schema of a manifest is the table's own: a reader of the
/// container reads the fields out of the schema the container declares. Every field is optional,
/// because a transform answers no value for a row whose source column holds none, and each
/// carries the partition field id Iceberg assigns a spec's fields from. A table that partitions
/// nothing gets the schema above, whose partition record is empty.
///
/// The declaration is written through the JSON writer, into the document the schema above
/// PARSES to: the fields are placed by the member names they live under rather than by editing
/// that text, so no spelling of the constant decides whether they are placed at all, and neither
/// a field's name nor its type can splice anything of its own into the document.
#[must_use]
pub fn manifest_entry_schema(
    partition_fields: &[(String, super::iceberg_partitioning::Kind)],
) -> String {
    if partition_fields.is_empty() {
        return MANIFEST_ENTRY_SCHEMA.to_string();
    }
    let declared: Vec<::serde_json::Value> = partition_fields
        .iter()
        .enumerate()
        .map(|(position, (name, kind))| {
            let id = super::iceberg_partitioning::FIRST_PARTITION_FIELD_ID
                + i64::try_from(position).unwrap_or_default();
            ::serde_json::json!({
                "name": name,
                // The field is OPTIONAL, which Avro declares as a union of the null type and the
                // value's own — the branch a value is written in ([`partition_record`]).
                "type": ["null", kind.avro_type()],
                "default": ::serde_json::Value::Null,
                "field-id": id,
            })
        })
        .collect();
    let written = partitioned_entry_document(declared)
        .as_ref()
        .map(::serde_json::Value::to_string);
    written.unwrap_or_else(|| MANIFEST_ENTRY_SCHEMA.to_string())
}

/// The entry schema above as the document it parses to, with `declared` as the fields of its
/// `partition` record — or `None` where that document holds no such record to place them in,
/// which is a schema this writer does not produce.
fn partitioned_entry_document(
    declared: Vec<::serde_json::Value>,
) -> Option<::serde_json::Value> {
    let mut document: ::serde_json::Value = ::serde_json::from_str(MANIFEST_ENTRY_SCHEMA).ok()?;
    let named = |fields: &mut ::serde_json::Value, name: &str| -> Option<usize> {
        fields.as_array()?.iter().position(|field| {
            field.get("name").and_then(::serde_json::Value::as_str) == Some(name)
        })
    };
    let entry_fields = document.get_mut("fields")?;
    let at = named(entry_fields, DATA_FILE_MEMBER)?;
    let data_file = entry_fields.get_mut(at)?.get_mut("type")?;
    let file_fields = data_file.get_mut("fields")?;
    let at = named(file_fields, PARTITION_MEMBER)?;
    let partition = file_fields.get_mut(at)?.get_mut("type")?;
    *partition.get_mut("fields")? = ::serde_json::Value::Array(declared);
    Some(document)
}

/// The Avro schema of a MANIFEST LIST, as that specification's manifest-file schema declares
/// it: one entry per manifest a snapshot names, with the counts that manifest holds.
pub const MANIFEST_FILE_SCHEMA: &str = r#"{
  "type": "record",
  "name": "manifest_file",
  "fields": [
    { "name": "manifest_path", "type": "string", "field-id": 500 },
    { "name": "manifest_length", "type": "long", "field-id": 501 },
    { "name": "partition_spec_id", "type": "int", "field-id": 502 },
    { "name": "content", "type": "int", "field-id": 517 },
    { "name": "sequence_number", "type": "long", "field-id": 515 },
    { "name": "min_sequence_number", "type": "long", "field-id": 516 },
    { "name": "added_snapshot_id", "type": "long", "field-id": 503 },
    { "name": "added_files_count", "type": "int", "field-id": 504 },
    { "name": "existing_files_count", "type": "int", "field-id": 505 },
    { "name": "deleted_files_count", "type": "int", "field-id": 506 },
    { "name": "added_rows_count", "type": "long", "field-id": 512 },
    { "name": "existing_rows_count", "type": "long", "field-id": 513 },
    { "name": "deleted_rows_count", "type": "long", "field-id": 514 }
  ]
}"#;

/// The `content` of a DATA file, and of a manifest holding data files: Iceberg's own
/// file-content enumeration, in which zero is DATA — as against the delete files the other
/// values name.
pub const CONTENT_DATA: i32 = 0;

/// The `status` of a manifest entry whose file the commit writing it ADDED: Iceberg's own
/// manifest-entry status enumeration.
pub const STATUS_ADDED: i32 = 1;

/// The file format the writers of such a table in this emulator store a table's data files
/// in, as a manifest entry names one: Iceberg's own default (`write.format.default`).
pub const DATA_FILE_FORMAT: &str = "PARQUET";

/// The partition spec an entry written here belongs to: the unpartitioned spec, which is the
/// first spec of a table that partitions nothing.
const UNPARTITIONED_SPEC_ID: i32 = 0;

/// One data file a commit adds, as the manifest entry naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataFileEntry {
    /// Where the data object stands, as the location a reader fetches it by.
    pub file_path: String,
    /// How many rows it holds.
    pub record_count: i64,
    /// How many bytes it holds.
    pub file_size_in_bytes: i64,
    /// The snapshot the commit writing it made.
    pub snapshot_id: i64,
    /// The sequence number that commit reached.
    pub sequence_number: i64,
}

/// One manifest a snapshot names, as the manifest-list entry naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFileEntry {
    /// Where the manifest object stands.
    pub manifest_path: String,
    /// How many bytes that object holds.
    pub manifest_length: i64,
    /// How many data files it added, and the rows in them.
    pub added_files_count: i32,
    /// See [`Self::added_files_count`].
    pub added_rows_count: i64,
    /// The snapshot the commit that wrote the manifest made.
    pub added_snapshot_id: i64,
    /// The sequence number that commit reached.
    pub sequence_number: i64,
}

/// The MANIFEST container holding `entries`, or `None` when the Avro implementation refused
/// to write it.
///
/// UNPARTITIONED tables only: the entries are written under [`MANIFEST_ENTRY_SCHEMA`], whose
/// partition record holds no field, and a [`DataFileEntry`] states no partition. A writer of a
/// PARTITIONED table declares the table's own fields ([`manifest_entry_schema`]) and records each
/// file's partition ([`partition_record`]), which is what a reader resolves a file's partition
/// through.
#[must_use]
pub fn manifest(entries: &[DataFileEntry]) -> Option<Vec<u8>> {
    use ::apache_avro::types::Value;

    let schema = parsed(MANIFEST_ENTRY_SCHEMA)?;
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for entry in entries {
        let data_file = Value::Record(vec![
            ("content".to_string(), Value::Int(CONTENT_DATA)),
            (
                "file_path".to_string(),
                Value::String(entry.file_path.clone()),
            ),
            (
                "file_format".to_string(),
                Value::String(DATA_FILE_FORMAT.to_string()),
            ),
            ("partition".to_string(), Value::Record(Vec::new())),
            ("record_count".to_string(), Value::Long(entry.record_count)),
            (
                "file_size_in_bytes".to_string(),
                Value::Long(entry.file_size_in_bytes),
            ),
        ]);
        let written = Value::Record(vec![
            ("status".to_string(), Value::Int(STATUS_ADDED)),
            (
                "snapshot_id".to_string(),
                Value::Union(1, Box::new(Value::Long(entry.snapshot_id))),
            ),
            (
                "sequence_number".to_string(),
                Value::Union(1, Box::new(Value::Long(entry.sequence_number))),
            ),
            (
                "file_sequence_number".to_string(),
                Value::Union(1, Box::new(Value::Long(entry.sequence_number))),
            ),
            ("data_file".to_string(), data_file),
        ]);
        writer.append(written).ok()?;
    }
    writer.into_inner().ok()
}

/// The MANIFEST LIST container holding `entries` — every manifest the snapshot reaches, since
/// the list is the whole of the table's state and not the delta of one commit — or `None`
/// when the Avro implementation refused to write it.
#[must_use]
pub fn manifest_list(entries: &[ManifestFileEntry]) -> Option<Vec<u8>> {
    use ::apache_avro::types::Value;

    let schema = parsed(MANIFEST_FILE_SCHEMA)?;
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for entry in entries {
        let written = Value::Record(vec![
            (
                "manifest_path".to_string(),
                Value::String(entry.manifest_path.clone()),
            ),
            (
                "manifest_length".to_string(),
                Value::Long(entry.manifest_length),
            ),
            (
                "partition_spec_id".to_string(),
                Value::Int(UNPARTITIONED_SPEC_ID),
            ),
            ("content".to_string(), Value::Int(CONTENT_DATA)),
            (
                "sequence_number".to_string(),
                Value::Long(entry.sequence_number),
            ),
            (
                "min_sequence_number".to_string(),
                Value::Long(entry.sequence_number),
            ),
            (
                "added_snapshot_id".to_string(),
                Value::Long(entry.added_snapshot_id),
            ),
            (
                "added_files_count".to_string(),
                Value::Int(entry.added_files_count),
            ),
            ("existing_files_count".to_string(), Value::Int(0)),
            ("deleted_files_count".to_string(), Value::Int(0)),
            (
                "added_rows_count".to_string(),
                Value::Long(entry.added_rows_count),
            ),
            ("existing_rows_count".to_string(), Value::Long(0)),
            ("deleted_rows_count".to_string(), Value::Long(0)),
        ]);
        writer.append(written).ok()?;
    }
    writer.into_inner().ok()
}

/// One of the two schemas above, parsed by the Avro implementation itself.
fn parsed(document: &str) -> Option<::apache_avro::Schema> {
    ::apache_avro::Schema::parse_str(document).ok()
}

/// The `partition` record of a manifest entry whose data file holds the partition `values`,
/// each as the spec field's name and the value that field gives the file's rows.
///
/// Every field of the record is declared optional ([`manifest_entry_schema`]), so a value is
/// written in the branch of that union it belongs to: the null branch for a field whose
/// transform answered no value, and the value's own branch otherwise.
#[must_use]
pub fn partition_record(
    values: &[(String, super::iceberg_partitioning::Value)],
) -> ::apache_avro::types::Value {
    use super::iceberg_partitioning::Value as PartitionValue;
    use ::apache_avro::types::Value;

    let fields = values
        .iter()
        .map(|(name, value)| {
            let held = match value {
                PartitionValue::Null => Value::Union(0, Box::new(Value::Null)),
                PartitionValue::Int(number) => Value::Union(1, Box::new(Value::Int(*number))),
                PartitionValue::Long(number) => Value::Union(1, Box::new(Value::Long(*number))),
                PartitionValue::Boolean(flag) => Value::Union(1, Box::new(Value::Boolean(*flag))),
                PartitionValue::Text(text) => {
                    Value::Union(1, Box::new(Value::String(text.clone())))
                }
            };
            (name.clone(), held)
        })
        .collect();
    Value::Record(fields)
}

/// The partition the `partition` record of a manifest entry states, as the fields it holds in
/// the order the manifest's own schema declares them.
///
/// The inverse of [`partition_record`]: a reader of such a container is handed the record the
/// entry carries, and what each field holds is read out of the union branch it was written in.
/// A field holding a value of no storage a partition value has carries none.
#[must_use]
pub fn partition_values(
    record: &::apache_avro::types::Value,
) -> Vec<(String, super::iceberg_partitioning::Value)> {
    use super::iceberg_partitioning::Value as PartitionValue;
    use ::apache_avro::types::Value;

    let Value::Record(fields) = record else {
        return Vec::new();
    };
    fields
        .iter()
        .map(|(name, held)| {
            let mut value = held;
            // An optional field is carried in a union, which the format hands back as the
            // branch it was written in.
            while let Value::Union(_, inner) = value {
                value = inner.as_ref();
            }
            let read = match value {
                Value::Int(number) => PartitionValue::Int(*number),
                Value::Long(number) => PartitionValue::Long(*number),
                Value::Boolean(flag) => PartitionValue::Boolean(*flag),
                Value::String(text) | Value::Enum(_, text) => PartitionValue::Text(text.clone()),
                Value::Date(days) => PartitionValue::Int(*days),
                _ => PartitionValue::Null,
            };
            (name.clone(), read)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of `member` in an Avro record, as the reader hands it back.
    fn member(entry: &::apache_avro::types::Value, name: &str) -> ::apache_avro::types::Value {
        let ::apache_avro::types::Value::Record(fields) = entry else {
            panic!("an entry of either container is a record, got {entry:?}");
        };
        fields
            .iter()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| panic!("the entry carries no member {name}: {entry:?}"))
    }

    /// Every entry of the container `body`, read back by the Avro implementation.
    fn entries(body: &[u8], case: &str) -> Vec<::apache_avro::types::Value> {
        ::apache_avro::Reader::new(body)
            .unwrap_or_else(|error| panic!("case {case:?}: the container reads back: {error}"))
            .map(|entry| {
                entry.unwrap_or_else(|error| {
                    panic!("case {case:?}: every entry reads back: {error}")
                })
            })
            .collect()
    }

    /// One row of the manifest table below: what the row is, the fields the table's partition
    /// spec holds, and the partition one data file of it holds.
    type PartitionedManifestCase = (
        &'static str,
        Vec<(String, super::super::iceberg_partitioning::Kind)>,
        Vec<(String, super::super::iceberg_partitioning::Value)>,
    );

    /// RULE: the manifest schema of a partitioned table declares that table's partition fields
    /// inside the entry's partition record, and a partition written under it reads back as the
    /// values it was written with.
    ///
    /// The rows differ along what the rule generalises over: how many fields the spec holds,
    /// the storage each one is held in, and a field that holds no value at all.
    #[test]
    fn a_manifest_entry_records_the_partition_its_data_file_holds() {
        use super::super::iceberg_partitioning::{Kind, Value as PartitionValue};

        // (case, the spec's fields, the partition one data file holds)
        let cases: Vec<PartitionedManifestCase> = vec![
            ("a table that partitions nothing", Vec::new(), Vec::new()),
            (
                "one field, the day of a timestamp",
                vec![("ts_day".to_string(), Kind::Int)],
                vec![("ts_day".to_string(), PartitionValue::Int(19_832))],
            ),
            (
                "two fields of different storage",
                vec![
                    ("id".to_string(), Kind::String),
                    ("ts_day".to_string(), Kind::Int),
                ],
                vec![
                    ("id".to_string(), PartitionValue::Text("r-1".to_string())),
                    ("ts_day".to_string(), PartitionValue::Int(19_832)),
                ],
            ),
            (
                "a field whose transform answered no value",
                vec![("ts_day".to_string(), Kind::Int)],
                vec![("ts_day".to_string(), PartitionValue::Null)],
            ),
        ];
        for (case, spec, partition) in cases {
            let declared: Vec<(String, Kind)> = spec
                .iter()
                .map(|(name, kind)| (name.clone(), *kind))
                .collect();
            let schema = manifest_entry_schema(&declared);
            let parsed_schema = parsed(&schema)
                .unwrap_or_else(|| panic!("case {case:?}: the schema parses: {schema}"));
            let mut writer = ::apache_avro::Writer::new(&parsed_schema, Vec::new());
            let data_file = ::apache_avro::types::Value::Record(vec![
                (
                    "content".to_string(),
                    ::apache_avro::types::Value::Int(CONTENT_DATA),
                ),
                (
                    "file_path".to_string(),
                    ::apache_avro::types::Value::String("s3://b/t/data/0.parquet".to_string()),
                ),
                (
                    "file_format".to_string(),
                    ::apache_avro::types::Value::String(DATA_FILE_FORMAT.to_string()),
                ),
                ("partition".to_string(), partition_record(&partition)),
                ("record_count".to_string(), ::apache_avro::types::Value::Long(2)),
                (
                    "file_size_in_bytes".to_string(),
                    ::apache_avro::types::Value::Long(512),
                ),
            ]);
            let entry = ::apache_avro::types::Value::Record(vec![
                (
                    "status".to_string(),
                    ::apache_avro::types::Value::Int(STATUS_ADDED),
                ),
                (
                    "snapshot_id".to_string(),
                    ::apache_avro::types::Value::Union(
                        1,
                        Box::new(::apache_avro::types::Value::Long(7)),
                    ),
                ),
                (
                    "sequence_number".to_string(),
                    ::apache_avro::types::Value::Union(
                        1,
                        Box::new(::apache_avro::types::Value::Long(1)),
                    ),
                ),
                (
                    "file_sequence_number".to_string(),
                    ::apache_avro::types::Value::Union(
                        1,
                        Box::new(::apache_avro::types::Value::Long(1)),
                    ),
                ),
                ("data_file".to_string(), data_file),
            ]);
            writer
                .append(entry)
                .unwrap_or_else(|error| panic!("case {case:?}: the entry is written: {error}"));
            let body = writer
                .into_inner()
                .unwrap_or_else(|error| panic!("case {case:?}: the container closes: {error}"));
            let read = entries(&body, case);
            let [entry] = read.as_slice() else {
                panic!("case {case:?}: one entry was written, got {read:?}");
            };
            let held = member(&member(entry, "data_file"), "partition");
            let actual = partition_values(&held);
            assert_eq!(
                actual, partition,
                "case {case:?}: expected the partition {partition:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a manifest holds one entry per data file the commit added, each naming that
    /// file, its counts and the commit that added it, and the container reads back through
    /// the Avro implementation.
    #[test]
    fn a_manifest_holds_one_entry_per_data_file() {
        // (case, the files the commit added)
        let rows: Vec<(&str, Vec<DataFileEntry>)> = vec![
            ("a commit that added no file", Vec::new()),
            (
                "a commit that added one file",
                vec![DataFileEntry {
                    file_path: "s3://warehouse/data/00000-1.parquet".to_string(),
                    record_count: 3,
                    file_size_in_bytes: 640,
                    snapshot_id: 11,
                    sequence_number: 1,
                }],
            ),
            (
                "a commit that added several files",
                vec![
                    DataFileEntry {
                        file_path: "s3://warehouse/data/00000-2.parquet".to_string(),
                        record_count: 1,
                        file_size_in_bytes: 512,
                        snapshot_id: 12,
                        sequence_number: 2,
                    },
                    DataFileEntry {
                        file_path: "s3://warehouse/data/00001-2.parquet".to_string(),
                        record_count: 500_000,
                        file_size_in_bytes: 9_000_000,
                        snapshot_id: 12,
                        sequence_number: 2,
                    },
                ],
            ),
        ];
        for (case, files) in rows {
            let body = manifest(&files)
                .unwrap_or_else(|| panic!("case {case:?}: the manifest is written"));
            let read = entries(&body, case);
            assert_eq!(
                read.len(),
                files.len(),
                "case {case:?}: expected {expected} entries, got {actual}",
                expected = files.len(),
                actual = read.len()
            );
            for (entry, file) in read.iter().zip(&files) {
                assert_eq!(
                    member(entry, "status"),
                    ::apache_avro::types::Value::Int(STATUS_ADDED),
                    "case {case:?}: expected the added status on {path}",
                    path = file.file_path
                );
                let data_file = member(entry, "data_file");
                assert_eq!(
                    member(&data_file, "file_path"),
                    ::apache_avro::types::Value::String(file.file_path.clone()),
                    "case {case:?}: expected the entry to name {path}",
                    path = file.file_path
                );
                assert_eq!(
                    member(&data_file, "record_count"),
                    ::apache_avro::types::Value::Long(file.record_count),
                    "case {case:?}: expected {records} records on {path}",
                    records = file.record_count,
                    path = file.file_path
                );
                assert_eq!(
                    member(&data_file, "file_format"),
                    ::apache_avro::types::Value::String(DATA_FILE_FORMAT.to_string()),
                    "case {case:?}: expected the format this emulator writes data files in"
                );
            }
        }
    }

    /// RULE: a manifest list holds one entry per manifest the snapshot reaches, carrying that
    /// manifest's own counts, and the container reads back through the Avro implementation.
    #[test]
    fn a_manifest_list_holds_one_entry_per_manifest() {
        // (case, the manifests the snapshot reaches)
        let rows: Vec<(&str, Vec<ManifestFileEntry>)> = vec![
            ("a snapshot reaching no manifest", Vec::new()),
            (
                "a snapshot reaching one manifest",
                vec![ManifestFileEntry {
                    manifest_path: "s3://warehouse/metadata/m0.avro".to_string(),
                    manifest_length: 1_024,
                    added_files_count: 1,
                    added_rows_count: 3,
                    added_snapshot_id: 11,
                    sequence_number: 1,
                }],
            ),
            (
                "a snapshot reaching the manifests of two commits",
                vec![
                    ManifestFileEntry {
                        manifest_path: "s3://warehouse/metadata/m0.avro".to_string(),
                        manifest_length: 1_024,
                        added_files_count: 1,
                        added_rows_count: 3,
                        added_snapshot_id: 11,
                        sequence_number: 1,
                    },
                    ManifestFileEntry {
                        manifest_path: "s3://warehouse/metadata/m1.avro".to_string(),
                        manifest_length: 2_048,
                        added_files_count: 2,
                        added_rows_count: 7,
                        added_snapshot_id: 12,
                        sequence_number: 2,
                    },
                ],
            ),
        ];
        for (case, manifests) in rows {
            let body = manifest_list(&manifests)
                .unwrap_or_else(|| panic!("case {case:?}: the manifest list is written"));
            let read = entries(&body, case);
            assert_eq!(
                read.len(),
                manifests.len(),
                "case {case:?}: expected {expected} entries, got {actual}",
                expected = manifests.len(),
                actual = read.len()
            );
            for (entry, held) in read.iter().zip(&manifests) {
                assert_eq!(
                    member(entry, "manifest_path"),
                    ::apache_avro::types::Value::String(held.manifest_path.clone()),
                    "case {case:?}: expected the entry to name {path}",
                    path = held.manifest_path
                );
                assert_eq!(
                    member(entry, "added_rows_count"),
                    ::apache_avro::types::Value::Long(held.added_rows_count),
                    "case {case:?}: expected {rows} rows on {path}",
                    rows = held.added_rows_count,
                    path = held.manifest_path
                );
                assert_eq!(
                    member(entry, "sequence_number"),
                    ::apache_avro::types::Value::Long(held.sequence_number),
                    "case {case:?}: expected sequence number {sequence} on {path}",
                    sequence = held.sequence_number,
                    path = held.manifest_path
                );
            }
        }
    }
}
