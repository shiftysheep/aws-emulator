// SPDX-License-Identifier: CC0-1.0

//! The RECORDS one object of the columnar Apache ORC format holds.
//!
//! A Data Catalog table says how the objects at its location are written
//! (`StorageDescriptor$SerdeInfo` and `StorageDescriptor$InputFormat`), and a table whose
//! descriptor names the ORC format holds ORC FILES — a self-describing, columnar,
//! per-stripe-compressed format, not lines of text. So such an object is read by the
//! implementation of that format ([`::orc_rust`]), which is also the one this workspace writes
//! such objects with (a Firehose destination whose data format conversion names an `OrcSerDe`
//! serializer): the values a read reports are the values that reader decoded out of the file's
//! own stripes, and nothing here reads the bytes as text or infers a value from the table's
//! definition.
//!
//! A record's values are taken BY NAME, the way Hive's ORC SerDe resolves a column against a
//! file's schema — the same reading [`super::parquet_objects`] does for the other columnar
//! format, whose leaves this module answers in, so one reading of a columnar record serves
//! both formats.

use ::orc_arrow::array::{Array, AsArray, RecordBatch};
use ::orc_arrow::datatypes::{DataType, TimeUnit};
use ::service_com_amazonaws_glue_awsglue::state as glue_state;

use super::parquet_objects::{bad_data, date_text, instant_text, Cell, LeafType, LeafValue,
    Limits, Precision, RecordLeaf};
use super::{cannot_open_split, ddl, Budget, Failure, Relation};

/// The serialization libraries that read the columnar ORC format: the one Athena's own
/// `STORED AS ORC` records ([`ddl::ORC_SERDE`]), and the name the Hive integration of that
/// format also ships under, which a catalog entry another writer wrote still carries.
const ORC_SERDES: &[&str] = &[ddl::ORC_SERDE, "org.apache.hadoop.hive.ql.io.orc.OrcSerDe"];

/// The input formats of a table whose objects are ORC files.
const ORC_INPUT_FORMATS: &[&str] = &[ddl::ORC_INPUT_FORMAT];

/// How many rows of one object the reader decodes at a time.
///
/// THE EMULATOR'S OWN CEILING, not a limit the format states: an ORC file holds its stripes
/// compressed and a stripe may hold a great many rows, so without this the reader would
/// materialise one whole stripe — however much that decodes to — before anything could be
/// charged for it. Far above the rows a read of one object of a test or a demo holds, so no
/// object a client would really write is read in more batches than it has stripes.
const MAX_ROWS_PER_BATCH: usize = 1_024;

/// Whether the storage descriptor of a table says its objects are ORC files.
///
/// EITHER half says so, as for every other format the catalog records: the serialization
/// library names the SerDe the records are written by, and the input format names how the
/// objects themselves are — a catalog entry carrying one of them and not the other still
/// names this format.
pub fn stores_orc(library: &str, input_format: Option<&str>) -> bool {
    ORC_SERDES
        .iter()
        .any(|serde| library.trim().eq_ignore_ascii_case(serde))
        || input_format.is_some_and(|format| {
            ORC_INPUT_FORMATS
                .iter()
                .any(|known| format.trim().eq_ignore_ascii_case(known))
        })
}

/// Read `body` as one ORC object, handing `take` the leaves of every record it holds in file
/// order.
///
/// `split` is where the object lives, which is what a failure to OPEN it names: the unit of
/// work Hive calls a split is one object of the table's location, and an object that is not
/// the ORC file the table says it is cannot be opened as one at all.
///
/// BOUNDED on both counts a caller can grow, and before the rows reach it:
///
/// * the STORED size of the body, which no read can be cheaper than — the same first check the
///   Parquet reader beside this one makes;
/// * what the FILE's own statistics declare its values decode to
///   ([`declared_decoded_bytes`]) and how many rows it declares, both read out of the footer —
///   the only part of the object the reader touches before a stripe — and both refused against
///   what the query may still decode and still materialise BEFORE anything is allocated for
///   them. This is what the stored size does not bound: an ORC file holds its stripes
///   compressed, so a small object can decode to a large one;
/// * and what each batch really took once decoded, charged as soon as it is materialised and
///   before any of its rows is handed over, with the reader held to batches of
///   [`MAX_ROWS_PER_BATCH`] rows so no single stripe is materialised whole.
///
/// Then STREAMING: each record is handed over as it is read, so a caller that charges a record
/// against a budget stops the read at the first one over it rather than after the whole object
/// is decoded.
pub fn for_each_record(
    body: &[u8],
    relation: &Relation,
    split: &str,
    limits: Limits,
    mut take: impl FnMut(&[RecordLeaf]) -> Result<(), Failure>,
) -> Result<(), Failure> {
    // The STORED bytes first, before the file's own metadata is read at all: what an object
    // decodes to is at least what it holds, so a body larger than the query may still decode
    // is refused whatever it declares about itself.
    if body.len() > limits.decoded_bytes {
        return Err(Budget::too_many_bytes(relation));
    }
    let built = ::orc_rust::ArrowReaderBuilder::try_new(::bytes::Bytes::copy_from_slice(body))
        .map_err(|reason| cannot_open_split(split, &reason.to_string()))?;
    // What the file's own statistics DECLARE its values decode to, read out of the footer
    // before a stripe is touched: a read larger than the query may still decode is refused
    // here rather than after the reader has allocated for it.
    if declared_decoded_bytes(built.file_metadata()) > limits.decoded_bytes {
        return Err(Budget::too_many_bytes(relation));
    }
    // And how many rows the file declares, against the rows the query may still materialise.
    if declared(built.file_metadata().number_of_rows()) > limits.records {
        return Err(Budget::too_many_rows(relation));
    }
    let reader = built.with_batch_size(MAX_ROWS_PER_BATCH).build();
    let mut rows_left = limits.records;
    let mut bytes_left = limits.decoded_bytes;
    for batch in reader {
        let batch = batch.map_err(|reason| bad_data(relation, &reason.to_string()))?;
        if batch.num_rows() > rows_left {
            return Err(Budget::too_many_rows(relation));
        }
        rows_left -= batch.num_rows();
        // What this batch DECODED to, charged before one of its rows is read: the arrays hold
        // the stripe's values uncompressed, which is the memory this read really costs.
        let decoded = batch
            .columns()
            .iter()
            .map(|column| column.get_array_memory_size())
            .fold(0usize, usize::saturating_add);
        if decoded > bytes_left {
            return Err(Budget::too_many_bytes(relation));
        }
        bytes_left -= decoded;
        for row in 0..batch.num_rows() {
            take(&leaves_of(&batch, row))?;
        }
    }
    Ok(())
}

/// What one count the file's own metadata declares stands for, as a size: a count this
/// platform's own counts cannot hold declares more than any budget allows.
fn declared(count: u64) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// How many bytes one value of a fixed-width column takes once decoded, as the widest of them
/// does: the boolean, the integers, the approximate numbers, a calendar day and an instant are
/// all narrower than this, and the exact-numeric value is exactly it.
const WIDEST_SCALAR_BYTES: usize = 16;

/// What the FILE's own statistics declare its values decode to.
///
/// ORC records, per column of the file, how many values it holds and — for the columns whose
/// values are not fixed-width — the total LENGTH of those values, which is the uncompressed
/// size of what reading that column produces. That is read out of the footer, which is the only
/// part of the object the reader touches before a stripe, so a read whose declared size is over
/// what the query may still decode is refused before anything is allocated for it. A column the
/// statistics say nothing byte-wise about is counted at the widest a fixed-width value takes.
fn declared_decoded_bytes(metadata: &::orc_rust::reader::metadata::FileMetadata) -> usize {
    use ::orc_rust::statistics::TypeStatistics;

    metadata
        .column_file_statistics()
        .iter()
        .map(|column| match column.type_statistics() {
            Some(TypeStatistics::String { sum, .. }) | Some(TypeStatistics::Binary { sum, .. }) => {
                declared(u64::try_from(*sum).unwrap_or(u64::MAX))
            }
            _ => declared(column.number_of_values()).saturating_mul(WIDEST_SCALAR_BYTES),
        })
        .fold(0usize, usize::saturating_add)
}

/// The leaves the record at `row` of `batch` holds, in the order the FILE declares them: the
/// name each column was written under, folded the way the Data Catalog folds a column name,
/// and what it holds.
///
/// The order is the file's own, for the same reason the Parquet reader's is: a reader
/// resolving its columns by POSITION reads the column at a column's own place in the file, and
/// a column holding no value is still one leaf, so a record with a null in it does not shift
/// the leaves beside it.
fn leaves_of(batch: &RecordBatch, row: usize) -> Vec<RecordLeaf> {
    batch
        .schema()
        .fields()
        .iter()
        .enumerate()
        .map(|(at, field)| RecordLeaf {
            name: glue_state::fold_name(field.name()),
            field: field.name().clone(),
            held: batch
                .columns()
                .get(at)
                .and_then(|column| held_value(column.as_ref(), row)),
        })
        .collect()
}

/// What one column of one record holds, with the TYPE the file stores it as — `None` for a
/// column holding no value there, which is what a null in the file is.
fn held_value(column: &dyn Array, row: usize) -> Option<LeafValue> {
    if row >= column.len() || column.is_null(row) {
        return None;
    }
    let (cell, stored) = match column.data_type() {
        DataType::Boolean => (
            Cell::Text(column.as_boolean().value(row).to_string()),
            LeafType::Boolean,
        ),
        DataType::Int8 => (
            Cell::Text(column.as_primitive::<::orc_arrow::datatypes::Int8Type>().value(row).to_string()),
            LeafType::Int32,
        ),
        DataType::Int16 => (
            Cell::Text(column.as_primitive::<::orc_arrow::datatypes::Int16Type>().value(row).to_string()),
            LeafType::Int32,
        ),
        DataType::Int32 => (
            Cell::Text(column.as_primitive::<::orc_arrow::datatypes::Int32Type>().value(row).to_string()),
            LeafType::Int32,
        ),
        DataType::Int64 => (
            Cell::Text(column.as_primitive::<::orc_arrow::datatypes::Int64Type>().value(row).to_string()),
            LeafType::Int64,
        ),
        DataType::Float32 => (
            Cell::Text(column.as_primitive::<::orc_arrow::datatypes::Float32Type>().value(row).to_string()),
            LeafType::Float,
        ),
        DataType::Float64 => (
            Cell::Text(column.as_primitive::<::orc_arrow::datatypes::Float64Type>().value(row).to_string()),
            LeafType::Double,
        ),
        DataType::Utf8 => (
            Cell::Text(column.as_string::<i32>().value(row).to_string()),
            LeafType::ByteArray,
        ),
        DataType::LargeUtf8 => (
            Cell::Text(column.as_string::<i64>().value(row).to_string()),
            LeafType::ByteArray,
        ),
        // Binary data is the one kind of value that is not text.
        DataType::Binary => (
            Cell::Bytes(column.as_binary::<i32>().value(row).to_vec()),
            LeafType::ByteArray,
        ),
        DataType::LargeBinary => (
            Cell::Bytes(column.as_binary::<i64>().value(row).to_vec()),
            LeafType::ByteArray,
        ),
        // A calendar value is stored as a count from the epoch, so the text its column holds
        // is that instant written out — the same rendering the Parquet reader beside this one
        // gives a calendar leaf, and the same stored class, because what a declaration over
        // one may be is not decided in either reader.
        DataType::Date32 => (
            Cell::Text(date_text(i64::from(
                column.as_primitive::<::orc_arrow::datatypes::Date32Type>().value(row),
            ))?),
            LeafType::Other,
        ),
        DataType::Timestamp(unit, _) => {
            let (count, precision) = match unit {
                TimeUnit::Second => (
                    column
                        .as_primitive::<::orc_arrow::datatypes::TimestampSecondType>()
                        .value(row)
                        .checked_mul(1_000)?,
                    Precision::Millisecond,
                ),
                TimeUnit::Millisecond => (
                    column
                        .as_primitive::<::orc_arrow::datatypes::TimestampMillisecondType>()
                        .value(row),
                    Precision::Millisecond,
                ),
                TimeUnit::Microsecond => (
                    column
                        .as_primitive::<::orc_arrow::datatypes::TimestampMicrosecondType>()
                        .value(row),
                    Precision::Microsecond,
                ),
                TimeUnit::Nanosecond => {
                    // The ORC format carries a timestamp to the nanosecond, so that is the
                    // unit its reader hands one back in: the count is rendered at the finest
                    // precision it NEEDS — the milliseconds a whole count of them names, and
                    // microseconds otherwise — so a column written from milliseconds reads
                    // back with the three digits Athena renders such a value with.
                    let nanos = column
                        .as_primitive::<::orc_arrow::datatypes::TimestampNanosecondType>()
                        .value(row);
                    if nanos % 1_000_000 == 0 {
                        (nanos / 1_000_000, Precision::Millisecond)
                    } else {
                        (nanos / 1_000, Precision::Microsecond)
                    }
                }
            };
            (Cell::Text(instant_text(count, precision)?), LeafType::Other)
        }
        // An exact-numeric value is rendered as the digits it has, at the scale the file
        // declares for it — the same text a `decimal` column holds such a value as, and what
        // the Parquet reader beside this one answers for the same leaf.
        DataType::Decimal128(..) => (
            Cell::Text(
                column
                    .as_primitive::<::orc_arrow::datatypes::Decimal128Type>()
                    .value_as_string(row),
            ),
            LeafType::Other,
        ),
        DataType::Decimal256(..) => (
            Cell::Text(
                column
                    .as_primitive::<::orc_arrow::datatypes::Decimal256Type>()
                    .value_as_string(row),
            ),
            LeafType::Other,
        ),
        // Every other column — a nested struct, list or map — is reported as no value at all
        // rather than as some other type's: what the catalog may declare over one is not
        // decided here.
        _ => return None,
    };
    Some(LeafValue { cell, stored })
}
