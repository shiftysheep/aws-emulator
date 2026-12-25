// SPDX-License-Identifier: CC0-1.0

//! What the SOURCE of a migration HOLDS: the Data Catalog table the migration
//! reads, and the objects that stand under that table's own location in the
//! object store.
//!
//! A migration reports statistics about its source — "the number of source
//! objects that the migration found under the source table's location"
//! (`PlanningStats$objectsScanned`), the objects its plan covers
//! (`PlanningStats$objectsPlanned`) and what became of them
//! (`MigrationStats`) — and its compatibility reports carry a row for each of
//! those objects and for each column of the table they stand under
//! ([`super::migration_report_objects`]), so all of it has to be READ at the
//! source.
//! Neither half of the source belongs to this service: the table is a record of
//! the Amazon Web Services Glue Data Catalog and the objects are Amazon S3's, so
//! both are ASKED FOR over the framework's in-process callback
//! ([`::smithy_server_runtime::OperationContext::callback`]) and this crate keeps
//! no copy of either that could drift. A migration therefore reports what the
//! account really holds, and a source neither service answers for is reported as
//! no counts at all rather than as counts nothing scanned.
//!
//! Nothing here opens a socket or leaves the host: the callback dispatches every
//! request back into this same emulator, the only values that reach a request are
//! the source the caller named and the emulator's own credential — which the
//! shared signer ([`::service_common::in_process_sigv4`]) puts in the
//! `Authorization` header and nowhere else — and nothing is written anywhere,
//! since a scan is a READ of two other services.
//!
//! Every walk is BOUNDED ([`MAX_SOURCE_OBJECTS`], [`MAX_CATALOG_ANSWER_BYTES`]):
//! a source holding more objects than one scan walks is counted as far as the
//! scan reached, so no caller can make one migration read without end.

use std::collections::BTreeSet;

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::serde_json::Value;
use ::smithy_server_runtime::OperationContext;

use super::{GlueTableSourceRecord, MigrationSource};

/// How many keys one listing page of a source scan asks for: `ListObjectsV2`
/// "returns up to 1,000 of the objects in a bucket with each request", so this is
/// the largest page and therefore the fewest pages a scan has to walk.
const SOURCE_LISTING_PAGE_SIZE: i32 = 1_000;

/// The most listing pages one scan of a source walks.
const MAX_SOURCE_LISTING_PAGES: usize = 10;

/// The most objects one scan of a source counts: [`MAX_SOURCE_LISTING_PAGES`]
/// pages of [`SOURCE_LISTING_PAGE_SIZE`] keys.
///
/// An EMULATOR ceiling, not an AWS quota: a scan walks a listing whose length the
/// account chooses, so the walk needs a declared end. A source holding more than
/// this is counted as far as the scan reached.
pub const MAX_SOURCE_OBJECTS: usize = 10_000;

/// How much of the Data Catalog's answer about one table a scan reads.
///
/// An EMULATOR ceiling, for the same reason: the members read out of that answer
/// are a location, a list of partition keys, the table's columns and how its
/// objects are written, so the bytes a read of it costs are fixed here rather
/// than by whatever the catalog answers.
const MAX_CATALOG_ANSWER_BYTES: usize = 256 * 1024;

/// The most objects of one source whose RECORDS a scan reads, and the most bytes
/// it reads in doing so — over all of them, and of any single one.
///
/// EMULATOR ceilings, for the reason [`MAX_SOURCE_OBJECTS`] states: counting the
/// records of an object means READING it, and how much a source holds is the
/// account's choice, so the reading has a declared end. A source holding more
/// than this is counted as far as the scan reached.
const MAX_RECORD_COUNTED_OBJECTS: usize = 1_000;
/// See [`MAX_RECORD_COUNTED_OBJECTS`].
const MAX_RECORD_COUNTED_BYTES: u64 = 256 * 1024 * 1024;
/// See [`MAX_RECORD_COUNTED_OBJECTS`].
const MAX_SOURCE_OBJECT_BYTES: u64 = 32 * 1024 * 1024;

/// The most bytes of one source ONE scan keeps to write into the destination
/// table ([`ScannedSourceObject::data`]).
///
/// An EMULATOR ceiling, for the reason [`MAX_SOURCE_OBJECTS`] states: the objects
/// a migration writes into its table stand in this process's memory until the
/// commit stores them, and how much a source holds is the account's choice, so
/// what one migration keeps has a declared end. A source holding more than this is
/// written into the table as far as the scan kept it.
const MAX_MIGRATED_DATA_BYTES: u64 = 32 * 1024 * 1024;

/// The most records one delimited-text object of a source is counted as holding,
/// bounded for the same reason: the rows of such an object are decoded to count
/// them, so how many are held at once is this reader's choice and not the
/// object's.
const MAX_TEXT_OBJECT_RECORDS: usize = 1_000_000;

/// The signing name the Data Catalog serves under, which is also its endpoint
/// prefix (`smithy_query(query="service_info")` of the Glue model:
/// `endpointPrefix` and `sigv4Name` are both `glue`).
const CATALOG_SIGNING_NAME: &str = "glue";

/// The operation the source table is read with, as the `awsJson1_1` protocol
/// addresses one: the service shape's name and the operation's
/// (`AWSGlue`/`GetTable` in that same model).
const CATALOG_GET_TABLE_TARGET: &str = "AWSGlue.GetTable";

/// The table property a crawler or a client records the data format of a catalog
/// table in (`Table$Parameters`), which is one of the three places the format of
/// the objects at its location is named ([`declared_record_format`]).
const CLASSIFICATION_PROPERTY: &str = "classification";

/// The format names whose records this emulator does not read, so an object of a
/// table declaring one of them is counted as holding none rather than decoded as
/// something it is not ([`SourceRecordFormat::Opaque`]).
const OPAQUE_FORMAT_NAMES: [&str; 3] = ["orc", "avro", "json"];

/// One object a scan of a migration's source found standing under the source
/// table's location, and whether the migration's plan covers it.
///
/// What the object compatibility report is written from — "one row for each
/// source object under the source table's location, with whether the migration
/// includes the object" (`MigrationOutputOverview$objectCompatibilityReport`) —
/// so the rows of that report are the objects this scan really found rather than
/// a count rendered as text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScannedSourceObject {
    /// The object's own key in the bucket the source table's location names.
    pub key: String,
    /// Whether the migration's plan covers the object, by the same reading
    /// [`SourceObjects::planned`] counts it under.
    pub planned: bool,
    /// How many records this one object holds, read where it stands in the
    /// format the catalog records for the table — zero for an object the scan
    /// did not read and for one whose records it cannot read.
    pub records: u64,
    /// The object's own BYTES, for an object the migration writes into the
    /// destination table as it stands ([`SourceRecordFormat::stores_a_data_object`]).
    ///
    /// A migration's source is "an external Apache Hive table whose data is
    /// stored as Parquet" (`GlueTableSource`), which is the format a table's data
    /// files are written in, so the object the migration writes into the table
    /// for this one is this one: the bytes travel on the record until the commit
    /// that stores them in the table's warehouse takes them
    /// ([`super::migration_commit`]). `None` for an object the scan did not read,
    /// one that is no data object of that format, and one past the bytes a scan
    /// keeps ([`MAX_MIGRATED_DATA_BYTES`]).
    pub data: Option<Vec<u8>>,
}

/// How the objects at a source table's location hold their RECORDS, as the Data
/// Catalog describes the table.
///
/// A Data Catalog table says how to read its data — `StorageDescriptor$SerdeInfo`
/// and `StorageDescriptor$InputFormat`, beside the `classification` a crawler or
/// a client records on the table — so how many records an object at that
/// location holds is read out of the object in the format the catalog recorded,
/// never guessed from the request or from the object's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceRecordFormat {
    /// Apache Parquet: every object STATES how many records it holds, in the
    /// footer the format's own reader reads.
    Parquet,
    /// Delimited text, decoded by the table's own SerDe parameters
    /// ([`::service_common::catalog_table_rows`], the workspace's one reading of
    /// what the objects at a catalog table's location hold).
    Text(::service_common::catalog_table_rows::TextFormat),
    /// A format whose records this emulator does not read (the columnar ORC
    /// layout, Avro containers, JSON documents): an object of such a table is
    /// counted as holding no records, rather than decoded as something it is not.
    Opaque,
}

impl SourceRecordFormat {
    /// How many records `body` holds, read as this format.
    ///
    /// Zero for an object this format cannot read at all — a Parquet object
    /// whose footer does not parse, text that does not decode — because what
    /// such an object holds was not established, which is the same answer a
    /// source the scan could not read gives.
    #[must_use]
    pub fn records_of(&self, body: &[u8]) -> u64 {
        match self {
            Self::Parquet => parquet_records(body).unwrap_or_default(),
            Self::Text(format) => ::service_common::catalog_table_rows::object_rows(
                body,
                format,
                &[],
                MAX_TEXT_OBJECT_RECORDS,
            )
            .map_or(0, |rows| u64::try_from(rows.len()).unwrap_or(u64::MAX)),
            Self::Opaque => 0,
        }
    }

    /// Whether an object of this format STANDS as a data object of the
    /// destination table, so the migration writes that object into the table as
    /// it is.
    ///
    /// A table's data files are written in the Apache Parquet format
    /// (`::service_common::iceberg_manifest::DATA_FILE_FORMAT`), which is also
    /// the format a migration's source holds its data in ("an external Apache
    /// Hive table whose data is stored as Parquet", `GlueTableSource`) — so a
    /// source object that really IS such a file is the data file the destination
    /// table holds for it, and bytes of any other format are not, since a
    /// manifest naming them would state a file the reader cannot read.
    #[must_use]
    pub fn stores_a_data_object(&self, body: &[u8]) -> bool {
        matches!(self, Self::Parquet) && parquet_records(body).is_some()
    }
}

/// How many records the Apache Parquet file `body` holds, as its own footer
/// states: the count is read by the format's maintained implementation rather
/// than by a reader written here, and `None` for bytes that are no such file.
fn parquet_records(body: &[u8]) -> Option<u64> {
    use ::parquet::file::reader::FileReader;

    let reader =
        ::parquet::file::reader::SerializedFileReader::new(::bytes::Bytes::copy_from_slice(body))
            .ok()?;
    Some(u64::try_from(reader.metadata().file_metadata().num_rows()).unwrap_or(0))
}

/// One column of the table a migration reads from, as the Data Catalog declares
/// it.
///
/// What the table compatibility report has "one row for each destination column"
/// of (`MigrationOutputOverview$tableCompatibilityReport`): the schema a
/// migration infers for its destination table is the source table's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceTableColumn {
    /// `Column$Name` — the column's name.
    pub name: String,
    /// `Column$Type` — the data type the catalog declares for it.
    pub data_type: String,
}

/// What one scan of a migration's SOURCE found there: the counts, the objects
/// those counts are of, and the columns of the table they stand under.
///
/// One scan answers every question a migration's planning asks of its source, so
/// the statistics a read reports and the compatibility reports the migration
/// writes are read off the same pass over it rather than off two that could
/// disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceScan {
    /// The counts a read of the migration reports.
    pub counts: SourceObjects,
    /// Every object the scan walked, in the order the listing answered them,
    /// BOUNDED by [`MAX_SOURCE_OBJECTS`].
    pub objects: Vec<ScannedSourceObject>,
    /// The columns the source table declares.
    pub columns: Vec<SourceTableColumn>,
}

/// What one scan of a migration's source COUNTED there.
///
/// The counts a migration reports are these: the objects found under the source
/// table's location, the ones the plan covers, and the partitions those stand
/// under.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceObjects {
    /// "The number of source objects that the migration found under the source
    /// table's location, whether or not it migrates them"
    /// (`PlanningStats$objectsScanned`).
    pub scanned: u64,
    /// The objects of those the migration MIGRATES: "the source objects in the
    /// Amazon Web Services Glue table's partitions, or under the table's location
    /// if the table isn't partitioned" (`PlanningStats$objectsPlanned`).
    pub planned: u64,
    /// How many RECORDS those planned objects hold, read out of the objects
    /// themselves in the format the catalog records for the table
    /// ([`SourceRecordFormat`]).
    ///
    /// Not one of the modelled statistics: it is what the migration COMMITS into
    /// the destination table, whose current snapshot summarises the records the
    /// migrated objects held. Counted as far as the scan read
    /// ([`MAX_RECORD_COUNTED_OBJECTS`]).
    pub records: u64,
    /// "The number of partitions in the destination table after this migration,
    /// or 0 if the source table isn't partitioned"
    /// (`PlanningStats$partitionCount`) — the distinct partitions the planned
    /// objects stand under.
    pub partitions: u64,
}

/// The table a migration reads from, as far as a scan of it needs: where its data
/// stands, how many partition keys it is partitioned by, the columns it declares
/// and how the objects at its location hold their records.
#[derive(Debug, Clone)]
struct SourceTable {
    /// `StorageDescriptor$Location` — "the physical location of the table".
    location: String,
    /// How many partition keys the table declares (`Table$PartitionKeys`), which
    /// is the depth its data stands at under that location.
    partition_keys: usize,
    /// The columns the table declares (`StorageDescriptor$Columns`).
    columns: Vec<SourceTableColumn>,
    /// How the objects at its location are written, which is how many records
    /// each of them is read as holding.
    record_format: SourceRecordFormat,
}

/// What the source `source` holds, as a scan of it counts: `None` when the source
/// could not be READ at all — no table is held under the name the migration
/// names, the table names no Amazon S3 location, or the object store did not
/// answer the listing — which establishes no count rather than a count of zero.
///
/// Call it with NO guard on this service's store held: it awaits two other
/// services.
pub async fn scanned_source(
    ctx: &OperationContext<'_>,
    region: &str,
    source: &MigrationSource,
) -> Option<SourceScan> {
    // The Region both calls are addressed in ends up in the AUTHORITY of the
    // in-process endpoint, which is the one place a Region is not just data, so
    // it is held to the Region-label grammar first: a value that is no Region
    // label addresses nothing, and the scan establishes no counts rather than
    // reaching an address read off a request.
    let region = ::service_common::arn::region_label(region)?;
    let table = match source {
        MigrationSource::GlueTable(named) => catalog_source_table(ctx, region, named).await?,
    };
    let (bucket, prefix) = ::service_common::s3_uri::bucket_and_prefix(&table.location)?;
    let (counts, objects) = counted_objects(
        ctx,
        region,
        &bucket,
        &prefix,
        table.partition_keys,
        &table.record_format,
    )
    .await?;
    Some(SourceScan {
        counts,
        objects,
        columns: table.columns,
    })
}

/// The source table the Data Catalog holds under the catalog, database and table
/// the migration names, or `None` when it holds none, answers no location for it,
/// or could not be asked at all.
async fn catalog_source_table(
    ctx: &OperationContext<'_>,
    region: &str,
    source: &GlueTableSourceRecord,
) -> Option<SourceTable> {
    let payload = ::serde_json::json!({
        "CatalogId": source.catalog_id,
        "DatabaseName": source.database_name,
        "Name": source.table_name,
    })
    .to_string()
    .into_bytes();
    let host = format!("{CATALOG_SIGNING_NAME}.{region}.amazonaws.com");
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        // The media type the catalog's own protocol trait implies, read from the
        // workspace's one statement of it
        // (`::service_common::response_media_type`).
        .header(
            "content-type",
            ::service_common::response_media_type::AWS_JSON_1_1,
        )
        .header("x-amz-target", CATALOG_GET_TABLE_TARGET)
        .body(payload)
        .ok()?;
    // The emulator verifies every request signature, so this read carries one
    // too: the credential the framework hands this handler, signed through the
    // tree's one in-process signer under the name the catalog authenticates.
    ::service_common::in_process_sigv4::sign_in_process_request(
        &mut request,
        CATALOG_SIGNING_NAME,
        region,
        ctx,
    )
    .await
    .ok()?;
    let (parts, body) = request.into_parts();
    let request = ::aws_smithy_runtime_api::http::Request::try_from(::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    ))
    .ok()?;
    let connector = ctx.callback().http_connector();
    let answered = HttpConnector::call(&connector, request).await.ok()?;
    if !(200..300).contains(&answered.status().as_u16()) {
        return None;
    }
    // Only the prefix one answer may occupy is read: everything past the cap is
    // dropped, which leaves a long answer one this reader cannot read rather than
    // an allocation the answer chose the size of.
    let payload: Vec<u8> = answered
        .body()
        .bytes()
        .unwrap_or_default()
        .iter()
        .take(MAX_CATALOG_ANSWER_BYTES)
        .copied()
        .collect();
    let document: Value = ::serde_json::from_slice(&payload).ok()?;
    let table = document.get("Table")?;
    let location = table
        .get("StorageDescriptor")?
        .get("Location")?
        .as_str()?
        .trim()
        .to_string();
    let partition_keys = table
        .get("PartitionKeys")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    // The columns the catalog declares for the table: each one's name and the
    // type beside it, which is what the table compatibility report has a row
    // for. A column the answer states no name for is no column of the schema.
    let columns: Vec<SourceTableColumn> = table
        .get("StorageDescriptor")
        .and_then(|storage| storage.get("Columns"))
        .and_then(Value::as_array)
        .map(|declared| {
            declared
                .iter()
                .filter_map(|column| {
                    Some(SourceTableColumn {
                        name: column.get("Name")?.as_str()?.to_string(),
                        data_type: column
                            .get("Type")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let record_format = declared_record_format(table);
    (!location.is_empty()).then_some(SourceTable {
        location,
        partition_keys,
        columns,
        record_format,
    })
}

/// How the objects at the location of the catalog table `table` hold their
/// records, read off the table's own description of its data.
///
/// The format is named three ways and a table may carry any of them: the SerDe
/// the catalog recorded for the table (`SerdeInfo$SerializationLibrary`), the
/// input format its splits are read through (`StorageDescriptor$InputFormat`),
/// and the `classification` property a crawler or a client records the data
/// format in — so all three are read, and a table naming none of them holds the
/// delimited text Hive's own default SerDe reads.
fn declared_record_format(table: &Value) -> SourceRecordFormat {
    let storage = table.get("StorageDescriptor");
    let serde = storage.and_then(|storage| storage.get("SerdeInfo"));
    let parameters = |owner: Option<&Value>| -> ::std::collections::HashMap<String, String> {
        owner
            .and_then(|owner| owner.get("Parameters"))
            .and_then(Value::as_object)
            .map(|held| {
                held.iter()
                    .filter_map(|(key, value)| {
                        Some((key.clone(), value.as_str()?.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let named: String = [
        serde
            .and_then(|serde| serde.get("SerializationLibrary"))
            .and_then(Value::as_str),
        storage
            .and_then(|storage| storage.get("InputFormat"))
            .and_then(Value::as_str),
        table
            .get("Parameters")
            .and_then(|held| held.get(CLASSIFICATION_PROPERTY))
            .and_then(Value::as_str),
    ]
    .iter()
    .flatten()
    .map(|named| named.to_ascii_lowercase())
    .collect::<Vec<String>>()
    .join(" ");
    if named.contains("parquet") {
        return SourceRecordFormat::Parquet;
    }
    if OPAQUE_FORMAT_NAMES
        .iter()
        .any(|opaque| named.contains(opaque))
    {
        return SourceRecordFormat::Opaque;
    }
    SourceRecordFormat::Text(::service_common::catalog_table_rows::text_format(
        &parameters(serde),
        &parameters(Some(table)),
    ))
}

/// The objects the bucket `bucket` holds under the table location `prefix`,
/// counted as the statistics of a migration report them and listed as its
/// reports carry a row for each, or `None` when the object store did not answer
/// the listing.
///
/// The RECORDS the planned objects hold are read where those objects stand, in
/// the format `record_format` says the table's data is written in: a migration
/// commits those records into its destination table, so how many there are is a
/// fact about the source and is read off it rather than claimed.
async fn counted_objects(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    prefix: &str,
    partition_keys: usize,
    record_format: &SourceRecordFormat,
) -> Option<(SourceObjects, Vec<ScannedSourceObject>)> {
    // A table's location names a PLACE, so what stands UNDER it are the keys
    // below that path — the path followed by the layout's own separator, however
    // the catalog entry spelled the location.
    let under = match prefix {
        "" => String::new(),
        path if path.ends_with('/') => path.to_string(),
        path => format!("{path}/"),
    };
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    let mut counted = SourceObjects::default();
    let mut walked: Vec<ScannedSourceObject> = Vec::new();
    let mut partitions: BTreeSet<String> = BTreeSet::new();
    let mut continuation: Option<String> = None;
    // How much of the source this scan has already READ to count its records,
    // which is what [`MAX_RECORD_COUNTED_OBJECTS`] bounds.
    let mut objects_read: usize = 0;
    let mut bytes_read: u64 = 0;
    // And how much of it this scan KEEPS to write into the destination table,
    // which is what [`MAX_MIGRATED_DATA_BYTES`] bounds.
    let mut migrated_bytes: u64 = 0;
    // BOUNDED: at most [`MAX_SOURCE_OBJECTS`] keys are walked, whatever the
    // listing still holds after them.
    for _ in 0..MAX_SOURCE_LISTING_PAGES {
        let page = client
            .list_objects_v2()
            .bucket(bucket)
            .prefix(&under)
            .max_keys(SOURCE_LISTING_PAGE_SIZE)
            .set_continuation_token(continuation.clone())
            .send()
            .await
            .ok()?;
        for object in page.contents() {
            let Some(key) = object.key() else { continue };
            // A key ending in the layout's own separator is a prefix marker a
            // console write leaves behind rather than a source object.
            if key.ends_with('/') {
                continue;
            }
            counted.scanned = counted.scanned.saturating_add(1);
            // The object itself, recorded as the object compatibility report
            // carries a row for it; whether the plan covers it is settled below.
            walked.push(ScannedSourceObject {
                key: key.to_string(),
                planned: false,
                // What the object HOLDS is settled below, where it is read: an
                // object the scan does not read states nothing about its records
                // and leaves nothing for the migration to write.
                records: 0,
                data: None,
            });
            // What the migration MIGRATES, of what it found: an object Hive and
            // every engine over it leave out of a table's data is no part of the
            // plan (`::service_common::catalog_table_rows::is_hidden_key`), and
            // neither is one standing outside the partitions a partitioned
            // table's data stands in.
            if ::service_common::catalog_table_rows::is_hidden_key(key) {
                continue;
            }
            let Some(relative) = key.strip_prefix(under.as_str()) else {
                continue;
            };
            let Some(partition) = partition_of(relative, partition_keys) else {
                continue;
            };
            counted.planned = counted.planned.saturating_add(1);
            if let Some(walked) = walked.last_mut() {
                walked.planned = true;
            }
            if !partition.is_empty() {
                partitions.insert(partition);
            }
            // What the object HOLDS: the records the migration would commit for
            // it, read out of the object itself. The object is fetched only
            // while this scan's reading allowance lasts, and an object larger
            // than one read takes is left uncounted rather than read whole.
            let size = u64::try_from(object.size().unwrap_or_default()).unwrap_or(u64::MAX);
            if objects_read >= MAX_RECORD_COUNTED_OBJECTS
                || size > MAX_SOURCE_OBJECT_BYTES
                || bytes_read.saturating_add(size) > MAX_RECORD_COUNTED_BYTES
            {
                continue;
            }
            if let Some(body) = fetched_object(&client, bucket, key).await {
                objects_read = objects_read.saturating_add(1);
                bytes_read = bytes_read.saturating_add(size);
                let records = record_format.records_of(&body);
                counted.records = counted.records.saturating_add(records);
                // And what the migration WRITES into the destination table for
                // it: the object itself, kept on the record until the commit
                // stores it in the table's warehouse, for as many of them as one
                // scan keeps.
                let kept = migrated_bytes.saturating_add(size) <= MAX_MIGRATED_DATA_BYTES
                    && record_format.stores_a_data_object(&body);
                if let Some(walked) = walked.last_mut() {
                    walked.records = records;
                    if kept {
                        migrated_bytes = migrated_bytes.saturating_add(size);
                        walked.data = Some(body.to_vec());
                    }
                }
            }
        }
        match page.next_continuation_token() {
            Some(token) => continuation = Some(token.to_string()),
            None => break,
        }
    }
    counted.partitions = u64::try_from(partitions.len()).unwrap_or(u64::MAX);
    Some((counted, walked))
}

/// The bytes the object `key` of `bucket` holds, or `None` when the object store
/// did not answer for it — an object a scan could not read states nothing about
/// what it holds, which is the same answer a source that could not be read gives.
async fn fetched_object(
    client: &::aws_sdk_s3::Client,
    bucket: &str,
    key: &str,
) -> Option<::bytes::Bytes> {
    let answered = client
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .ok()?;
    Some(answered.body.collect().await.ok()?.into_bytes())
}

/// The partition the object at the relative path `relative` stands in, or `None`
/// when it stands in no partition of a table that declares `partition_keys` of
/// them.
///
/// "For a start, these are the source objects in the Amazon Web Services Glue
/// table's partitions, or under the table's location if the table isn't
/// partitioned" (`PlanningStats$objectsPlanned`): a table that declares no
/// partition keys holds every object under its location — one partition that is
/// no partition, the empty path — while a partitioned table holds the objects
/// standing under one directory per partition key, each named `<key>=<value>` as
/// the Hive layout writes it.
fn partition_of(relative: &str, partition_keys: usize) -> Option<String> {
    if partition_keys == 0 {
        return Some(String::new());
    }
    let mut folders: Vec<&str> = relative.split('/').collect();
    // The last segment is the object's own name, not a directory.
    folders.pop()?;
    let named: Vec<&str> = folders.into_iter().take(partition_keys).collect();
    if named.len() < partition_keys || !named.iter().all(|folder| folder.contains('=')) {
        return None;
    }
    Some(named.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of an Apache Parquet file holding `records` rows of one
    /// `item_id` column, written by the format's own implementation so the
    /// footer the reading below counts is one a Parquet writer wrote.
    fn parquet_object(records: u64) -> Vec<u8> {
        use ::parquet::basic::{Repetition, Type as PhysicalType};
        use ::parquet::data_type::Int64Type;
        use ::parquet::file::properties::WriterProperties;
        use ::parquet::file::writer::SerializedFileWriter;
        use ::parquet::schema::types::Type as SchemaType;

        let field = ::std::sync::Arc::new(
            SchemaType::primitive_type_builder("item_id", PhysicalType::INT64)
                .with_repetition(Repetition::OPTIONAL)
                .build()
                .expect("a well-formed column"),
        );
        let schema = SchemaType::group_type_builder("source_object")
            .with_fields(vec![field])
            .build()
            .expect("a well-formed schema");
        let mut writer = SerializedFileWriter::new(
            Vec::new(),
            ::std::sync::Arc::new(schema),
            ::std::sync::Arc::new(WriterProperties::builder().build()),
        )
        .expect("a writer over memory");
        if records > 0 {
            let values: Vec<i64> = (0..records)
                .map(|row| i64::try_from(row).unwrap_or(i64::MAX))
                .collect();
            let levels: Vec<i16> = values.iter().map(|_| 1).collect();
            let mut row_group = writer.next_row_group().expect("a row group");
            while let Some(mut column) = row_group.next_column().expect("a column writer") {
                column
                    .typed::<Int64Type>()
                    .write_batch(&values, Some(&levels), None)
                    .expect("the column's values");
                column.close().expect("the column closes");
            }
            row_group.close().expect("the row group closes");
        }
        writer.into_inner().expect("the file closes")
    }

    /// RULE: how many records an object at a source table's location holds is
    /// read out of the object itself, in the format the catalog records for the
    /// table, and an object of a format whose records this emulator does not
    /// read is counted as holding none.
    ///
    /// The rows differ along the format, along how many records the object
    /// holds, and — for delimited text — along whether the table declares a
    /// header line its reader skips.
    #[test]
    fn an_objects_records_are_read_out_of_the_object() {
        let comma = ::service_common::catalog_table_rows::TextFormat {
            delimiter: b',',
            quote: Some(b'"'),
            null_text: "\\N".to_string(),
            skip_header_lines: 0,
        };
        let headed = ::service_common::catalog_table_rows::TextFormat {
            skip_header_lines: 1,
            ..comma.clone()
        };
        /// (case, the format the catalog records, the object's bytes, the
        /// records it holds)
        type Row = (&'static str, SourceRecordFormat, Vec<u8>, u64);
        let rows: Vec<Row> = vec![
            (
                "a Parquet object of three rows",
                SourceRecordFormat::Parquet,
                parquet_object(3),
                3,
            ),
            (
                "a Parquet object of a single row",
                SourceRecordFormat::Parquet,
                parquet_object(1),
                1,
            ),
            (
                "a Parquet object holding no row at all",
                SourceRecordFormat::Parquet,
                parquet_object(0),
                0,
            ),
            (
                "bytes that are no Parquet file",
                SourceRecordFormat::Parquet,
                b"not a parquet file".to_vec(),
                0,
            ),
            (
                "a comma-separated object of two records",
                SourceRecordFormat::Text(comma.clone()),
                b"1,first\n2,second\n".to_vec(),
                2,
            ),
            (
                "a comma-separated object whose table declares a header line",
                SourceRecordFormat::Text(headed),
                b"item_id,label\n1,first\n2,second\n".to_vec(),
                2,
            ),
            (
                "an empty text object",
                SourceRecordFormat::Text(comma),
                Vec::new(),
                0,
            ),
            (
                "an object of a format whose records are not read here",
                SourceRecordFormat::Opaque,
                parquet_object(3),
                0,
            ),
        ];
        for (case, format, body, expected) in rows {
            let counted = format.records_of(&body);
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} records, got {counted}"
            );
        }
    }

    /// RULE: the object a migration writes into its destination table for a
    /// source object is that object itself — so a source object that really IS a
    /// file of the format a table's data files are written in STANDS as one, and
    /// bytes of any other format do not.
    ///
    /// SOURCE for the formats: the one a migration's source holds its data in
    /// ("an external Apache Hive table whose data is stored as Parquet",
    /// `smithy_query(query="shape", shape="GlueTableSource")`) beside the format
    /// a table's data files are written in
    /// (`::service_common::iceberg_manifest::DATA_FILE_FORMAT`).
    #[test]
    fn the_source_objects_a_migration_writes_into_its_table_are_its_data_files() {
        let comma = ::service_common::catalog_table_rows::TextFormat {
            delimiter: b',',
            quote: Some(b'"'),
            null_text: "\\N".to_string(),
            skip_header_lines: 0,
        };
        /// (case, the format the catalog records, the object's bytes, whether
        /// the object stands as a data file of the destination table)
        type Row = (&'static str, SourceRecordFormat, Vec<u8>, bool);
        let rows: Vec<Row> = vec![
            (
                "a Parquet object of several rows",
                SourceRecordFormat::Parquet,
                parquet_object(3),
                true,
            ),
            (
                "a Parquet object holding no row at all",
                SourceRecordFormat::Parquet,
                parquet_object(0),
                true,
            ),
            (
                "bytes a Parquet table's location holds that are no Parquet file",
                SourceRecordFormat::Parquet,
                b"not a parquet file".to_vec(),
                false,
            ),
            (
                "an empty object of a Parquet table",
                SourceRecordFormat::Parquet,
                Vec::new(),
                false,
            ),
            (
                "a delimited-text object",
                SourceRecordFormat::Text(comma),
                b"1,first\n2,second\n".to_vec(),
                false,
            ),
            (
                "an object of a format whose records are not read here",
                SourceRecordFormat::Opaque,
                parquet_object(3),
                false,
            ),
        ];
        for (case, format, body, expected) in rows {
            let stands = format.stores_a_data_object(&body);
            assert_eq!(
                stands, expected,
                "case {case:?}: expected a data object of the destination table: {expected}, got \
                 {stands}"
            );
        }
    }

    /// RULE: how the objects at a table's location are written is read off the
    /// table's own description of its data — the SerDe recorded for it, the
    /// input format its splits are read through, or the `classification`
    /// property — and a table naming none of them holds the delimited text
    /// Hive's own default SerDe reads.
    #[test]
    fn a_tables_record_format_is_read_off_its_catalog_entry() {
        // (case, the table as the catalog answers it, the format it declares)
        let rows: Vec<(&str, ::serde_json::Value, SourceRecordFormat)> = vec![
            (
                "a table whose SerDe is the Parquet one",
                ::serde_json::json!({
                    "StorageDescriptor": {
                        "SerdeInfo": {
                            "SerializationLibrary":
                                "org.apache.hadoop.hive.ql.io.parquet.serde.ParquetHiveSerDe"
                        }
                    }
                }),
                SourceRecordFormat::Parquet,
            ),
            (
                "a table whose input format is the Parquet one",
                ::serde_json::json!({
                    "StorageDescriptor": {
                        "InputFormat":
                            "org.apache.hadoop.hive.ql.io.parquet.MapredParquetInputFormat"
                    }
                }),
                SourceRecordFormat::Parquet,
            ),
            (
                "a table a crawler classified as Parquet",
                ::serde_json::json!({ "Parameters": { "classification": "parquet" } }),
                SourceRecordFormat::Parquet,
            ),
            (
                "a table a crawler classified as ORC",
                ::serde_json::json!({ "Parameters": { "classification": "orc" } }),
                SourceRecordFormat::Opaque,
            ),
            (
                "a table a crawler classified as Avro",
                ::serde_json::json!({ "Parameters": { "classification": "avro" } }),
                SourceRecordFormat::Opaque,
            ),
            (
                "a table a crawler classified as comma-separated values",
                ::serde_json::json!({
                    "StorageDescriptor": {
                        "SerdeInfo": { "Parameters": { "field.delim": "," } }
                    },
                    "Parameters": { "classification": "csv", "skip.header.line.count": "1" }
                }),
                SourceRecordFormat::Text(::service_common::catalog_table_rows::TextFormat {
                    delimiter: b',',
                    quote: None,
                    null_text: "\\N".to_string(),
                    skip_header_lines: 1,
                }),
            ),
            (
                "a table that names no format at all",
                ::serde_json::json!({ "StorageDescriptor": {} }),
                SourceRecordFormat::Text(::service_common::catalog_table_rows::TextFormat {
                    delimiter: 1,
                    quote: None,
                    null_text: "\\N".to_string(),
                    skip_header_lines: 0,
                }),
            ),
        ];
        for (case, table, expected) in rows {
            let declared = declared_record_format(&table);
            assert_eq!(
                declared, expected,
                "case {case:?}: expected {expected:?}, got {declared:?}"
            );
        }
    }

    /// RULE: an object of a table's data stands under one directory per partition
    /// key the table declares, each spelled `<key>=<value>`; a table that
    /// declares none holds every object under its location, and an object
    /// standing outside those directories is part of no partition of the table.
    #[test]
    fn an_objects_partition_is_the_hive_directories_it_stands_under() {
        /// (case, the path under the location, how many partition keys the table
        /// declares, the partition it stands in)
        type Row<'a> = (&'a str, &'a str, usize, Option<&'a str>);
        let rows: &[Row<'_>] = &[
            (
                "an object directly under the location of an unpartitioned table",
                "part-00000.parquet",
                0,
                Some(""),
            ),
            (
                "an object in a sub-prefix of an unpartitioned table's location",
                "nested/part-00000.parquet",
                0,
                Some(""),
            ),
            (
                "an object under the one partition directory its table declares",
                "dt=2026-01-01/part-00000.parquet",
                1,
                Some("dt=2026-01-01"),
            ),
            (
                "an object under both partition directories its table declares",
                "dt=2026-01-01/region=eu-west-1/part-00000.parquet",
                2,
                Some("dt=2026-01-01/region=eu-west-1"),
            ),
            (
                "an object deeper than the partitions its table declares, which \
                 stands in the partition its first directories name",
                "dt=2026-01-01/nested/part-00000.parquet",
                1,
                Some("dt=2026-01-01"),
            ),
            (
                "an object directly under the location of a partitioned table",
                "part-00000.parquet",
                1,
                None,
            ),
            (
                "an object under a directory that names no partition key",
                "daily/part-00000.parquet",
                1,
                None,
            ),
            (
                "an object one directory short of the partitions its table \
                 declares",
                "dt=2026-01-01/part-00000.parquet",
                2,
                None,
            ),
        ];
        for (case, relative, partition_keys, expected) in rows {
            let actual = partition_of(relative, *partition_keys);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected the partition {expected:?}, got {actual:?}"
            );
        }
    }
}
