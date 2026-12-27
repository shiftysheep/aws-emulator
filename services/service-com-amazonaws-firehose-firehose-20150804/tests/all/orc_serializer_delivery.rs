// SPDX-License-Identifier: CC0-1.0

//! The object a destination whose data format conversion names an `OrcSerDe` serializer
//! delivers, driven over the wire.
//!
//! The rule under test: `Serializer` declares TWO output formats — `ParquetSerDe` and
//! `OrcSerDe` — and a destination that names either has the records of each flush
//! "serialize[d] … to the Parquet or ORC format" against "the column information from the
//! Amazon Web Services Glue table" its `SchemaConfiguration` binds. So the object delivered
//! under `Prefix` is a file of the format the serializer named, holding one row per record
//! that converted with one column per Glue column, and a record that could not be
//! deserialized into those columns is written under the destination's `ErrorOutputPrefix`
//! instead: neither half of a flush vanishes, whichever of the two serializers the
//! destination asks for.
//!
//! The rule under test beside it: `HiveJsonSerDe$TimestampFormats` is a LIST of the forms a
//! `timestamp` column's text may be written in — the special `millis` value for epoch
//! milliseconds, and otherwise a pattern in the DATETIME PATTERN notation of the JVM's
//! datetime formatter — and a record is converted under the first of those forms its own text
//! reads as. So records of one buffer written in different forms convert into the one instant
//! each of them names.
//!
//! The rows of the conversion table differ along the COLUMN TYPE each value is read into
//! (every scalar Hive type the conversion writes), the FORM a timestamp is written in (epoch
//! millis, each declared pattern, and the default `java.sql.Timestamp::valueOf` form) and the
//! compression the serializer asks for (every value `OrcCompression` declares).
//!
//! Firehose, Amazon S3 and Glue are mounted on ONE shared engine, exactly as the router
//! mounts them: the Glue table is created through Glue's own wire, the records are put
//! through Firehose's, the delivered object is read back through Amazon S3's — and that
//! object is then read by the maintained implementation of the ORC format, so what is
//! asserted is what any reader of the format decodes out of it.

use orc_rust::ArrowReaderBuilder;
use arrow::array::AsArray;
use serde_json::{json, Value};

use crate::conversion_buffer_floor::SIZE_FLOOR;
use crate::delivery_stream_lifecycle::{REGION, ROLE_ARN};
use crate::destination_delivery::Emulator;
use crate::format_conversion_delivery::{create_database, create_table, delivered};

/// The bound Glue table's columns, as `(Name, Type)` with Hive's own data type names, which
/// is what a Glue column's `Type` carries (`Column$Type`): every scalar type the conversion
/// reads a value into, so one table spans the column types this writer places.
const COLUMNS: &[(&str, &str)] = &[
    ("id", "string"),
    ("flag", "boolean"),
    ("tiny", "tinyint"),
    ("small", "smallint"),
    ("whole", "int"),
    ("big", "bigint"),
    ("single", "float"),
    ("wide", "double"),
    ("day", "date"),
    ("seen", "timestamp"),
];

/// The datetime patterns the destination's `HiveJsonSerDe` declares beside the special
/// `millis` value, in the notation of the JVM's datetime formatter.
const TIMESTAMP_FORMATS: &[&str] = &["millis", "yyyy-MM-dd'T'HH:mm:ss", "dd/MM/yyyy HH:mm:ss"];

/// One record of the one buffer: the JSON a producer puts, and the row the delivered object
/// must hold for it — each value as the text that column reads back as, and `None` for a
/// record that must land under the error-output prefix instead.
struct Record {
    case: &'static str,
    put: &'static str,
    row: Option<&'static [&'static str]>,
}

/// The records the one flush carries.
///
/// The rows differ along the FORM each timestamp is written in — epoch milliseconds as a
/// number and as text, each declared pattern, and the default `valueOf` form — along the
/// values the other columns carry (the bounds of each integer width, a negative day, a null),
/// and along how a record fails to convert at all.
fn records() -> Vec<Record> {
    vec![
        Record {
            case: "a timestamp in epoch milliseconds, as a number",
            put: r#"{"id": "millis-number", "flag": true, "tiny": 127, "small": 32767,
                     "whole": 2147483647, "big": 9007199254740991, "single": 1.5,
                     "wide": 2.25, "day": "2024-01-02", "seen": 1704164645123}"#,
            row: Some(&[
                "millis-number",
                "true",
                "127",
                "32767",
                "2147483647",
                "9007199254740991",
                "1.5",
                "2.25",
                "2024-01-02",
                "2024-01-02 03:04:05.123",
            ]),
        },
        Record {
            case: "the same instant in epoch milliseconds, as text",
            put: r#"{"id": "millis-text", "flag": false, "tiny": -128, "small": -32768,
                     "whole": -2147483648, "big": -1, "single": -0.5, "wide": -0.25,
                     "day": "1969-12-31", "seen": "1704164645123"}"#,
            row: Some(&[
                "millis-text",
                "false",
                "-128",
                "-32768",
                "-2147483648",
                "-1",
                "-0.5",
                "-0.25",
                "1969-12-31",
                "2024-01-02 03:04:05.123",
            ]),
        },
        Record {
            case: "a timestamp under the first declared pattern",
            put: r#"{"id": "pattern-one", "flag": true, "tiny": 0, "small": 0, "whole": 0,
                     "big": 0, "single": 0.0, "wide": 0.0, "day": "1970-01-01",
                     "seen": "2024-01-02T03:04:05"}"#,
            row: Some(&[
                "pattern-one",
                "true",
                "0",
                "0",
                "0",
                "0",
                "0",
                "0",
                "1970-01-01",
                "2024-01-02 03:04:05.000",
            ]),
        },
        Record {
            case: "a timestamp under the second declared pattern",
            put: r#"{"id": "pattern-two", "flag": false, "tiny": 1, "small": 2, "whole": 3,
                     "big": 4, "single": 5.5, "wide": 6.5, "day": "2024-02-29",
                     "seen": "02/01/2024 03:04:05"}"#,
            row: Some(&[
                "pattern-two",
                "false",
                "1",
                "2",
                "3",
                "4",
                "5.5",
                "6.5",
                "2024-02-29",
                "2024-01-02 03:04:05.000",
            ]),
        },
        Record {
            case: "a timestamp in the default valueOf form, which stands beside the patterns",
            put: r#"{"id": "value-of", "flag": true, "tiny": 2, "small": 3, "whole": 4,
                     "big": 5, "single": 6.5, "wide": 7.5, "day": "2024-03-04",
                     "seen": "2024-01-02 03:04:05"}"#,
            row: Some(&[
                "value-of",
                "true",
                "2",
                "3",
                "4",
                "5",
                "6.5",
                "7.5",
                "2024-03-04",
                "2024-01-02 03:04:05.000",
            ]),
        },
        Record {
            case: "a record naming no value for most of its columns",
            put: r#"{"id": "sparse"}"#,
            row: Some(&["sparse", "", "", "", "", "", "", "", "", ""]),
        },
        Record {
            case: "a value the bound column does not hold",
            put: r#"{"id": "malformed", "big": "many"}"#,
            row: None,
        },
        Record {
            case: "bytes that are not one JSON object at all",
            put: "not json at all",
            row: None,
        },
    ]
}

/// RULE: a destination whose serializer is `OrcSerDe` delivers one ORC object holding the row
/// of every record that converted, and diverts the records that did not.
#[tokio::test]
async fn an_orc_serializer_delivers_an_orc_object_and_diverts_what_it_cannot_convert() {
    let emulator = Emulator::new();
    let bucket = "orc-conversion-bucket";
    emulator.create_bucket(bucket).await;
    let database = "orc_conversion_db";
    create_database(&emulator, database).await;

    // Every compression `OrcCompression` declares
    // (`crate::ops::types::shared_types::ORC_COMPRESSION_VALUES`), plus the serializer that
    // names none and takes the documented default.
    let serializers: Vec<(&str, Value)> = vec![
        ("no compression named", json!({})),
        ("NONE", json!({ "Compression": "NONE" })),
        ("SNAPPY", json!({ "Compression": "SNAPPY" })),
        ("ZLIB", json!({ "Compression": "ZLIB" })),
    ];

    let records = records();
    let mut streams: Vec<(&str, String)> = Vec::new();
    for (ordinal, (case, serializer)) in serializers.iter().enumerate() {
        let stream = format!("orc-conversion-{ordinal}");
        let table = format!("readings_{ordinal}");
        create_table(&emulator, database, &table, COLUMNS).await;
        emulator
            .firehose_ok(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": &stream,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": {
                        "RoleARN": ROLE_ARN,
                        "BucketARN": format!("arn:aws:s3:::{bucket}"),
                        "Prefix": format!("{stream}-main/"),
                        "ErrorOutputPrefix":
                            format!("{stream}-err/!{{firehose:error-output-type}}/"),
                        // A conversion in force floors `SizeInMBs`
                        // (`crate::conversion_buffer_floor`); the zero interval is what
                        // flushes this buffer.
                        "BufferingHints": { "SizeInMBs": SIZE_FLOOR, "IntervalInSeconds": 0 },
                        "DataFormatConversionConfiguration": {
                            "Enabled": true,
                            "SchemaConfiguration": {
                                "RoleARN": ROLE_ARN,
                                "DatabaseName": database,
                                "TableName": &table,
                                "Region": REGION,
                            },
                            "InputFormatConfiguration": {
                                "Deserializer": {
                                    "HiveJsonSerDe": { "TimestampFormats": TIMESTAMP_FORMATS },
                                },
                            },
                            "OutputFormatConfiguration": {
                                "Serializer": { "OrcSerDe": serializer.clone() },
                            },
                        },
                    },
                }),
            )
            .await;
        streams.push((case, stream));
    }
    // The wait is on the CONDITION each stream's data plane is served from — the ACTIVE status
    // the clock owes a freshly created stream — and not on a duration, so no case here depends
    // on how fast the host runs.
    for (_, stream) in &streams {
        emulator.await_active(stream).await;
    }

    for (case, stream) in &streams {
        let puts: Vec<Vec<u8>> = records
            .iter()
            .map(|record| record.put.as_bytes().to_vec())
            .collect();
        let (status, answered) = emulator.put_batch(stream, &puts).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the batch must be accepted, got {answered:?}"
        );
    }

    for (case, stream) in &streams {
        let main_prefix = format!("{stream}-main/");
        let error_prefix = format!("{stream}-err/");
        let keys = delivered(&emulator, case, bucket, &main_prefix, 1).await;
        assert_eq!(
            keys.len(),
            1,
            "case {case:?}: expected one converted object, got {keys:?}"
        );
        let body = emulator.object(bucket, &keys[0]).await;
        assert_orc_rows(case, &body, &records);

        let error_keys = delivered(&emulator, case, bucket, &error_prefix, 1).await;
        assert_eq!(
            error_keys.len(),
            1,
            "case {case:?}: expected one error-output object, got {error_keys:?}"
        );
    }
}

/// The ORC object a case delivered holds the row of every record that converted, under the
/// Glue table's own columns, and nothing of the records that did not.
fn assert_orc_rows(case: &str, body: &[u8], records: &[Record]) {
    let reader = ArrowReaderBuilder::try_new(bytes::Bytes::copy_from_slice(body))
        .unwrap_or_else(|error| panic!("case {case:?}: the object must be ORC: {error}"))
        .build();
    let mut read: Vec<Vec<String>> = Vec::new();
    let mut columns: Vec<String> = Vec::new();
    for batch in reader {
        let batch = batch
            .unwrap_or_else(|error| panic!("case {case:?}: the object must be read: {error}"));
        columns = batch
            .schema()
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect();
        for row in 0..batch.num_rows() {
            read.push(
                (0..batch.num_columns())
                    .map(|at| cell_text(case, &batch, at, row))
                    .collect(),
            );
        }
    }

    let expected_columns: Vec<String> = COLUMNS
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    assert_eq!(
        columns, expected_columns,
        "case {case:?}: expected the Glue table's own columns, got {columns:?}"
    );
    let expected: Vec<(&str, Vec<String>)> = records
        .iter()
        .filter_map(|record| {
            record
                .row
                .map(|row| (record.case, row.iter().map(|value| (*value).to_string()).collect()))
        })
        .collect();
    assert_eq!(
        read.len(),
        expected.len(),
        "case {case:?}: expected one row per record that converts, got {read:?}"
    );
    for (held, (record, want)) in read.iter().zip(&expected) {
        assert_eq!(
            held, want,
            "case {case:?}, record {record:?}: expected {want:?}, got {held:?}"
        );
    }
}

/// The value at `row` of the column at `at`, as the text this case asserts it by — the empty
/// text for a column holding no value there, which is what a record naming none leaves.
fn cell_text(case: &str, batch: &arrow::array::RecordBatch, at: usize, row: usize) -> String {
    use arrow::array::Array;
    use arrow::datatypes::{
        DataType, Date32Type, Float32Type, Float64Type, Int16Type, Int32Type, Int64Type,
        Int8Type, TimeUnit, TimestampNanosecondType,
    };

    let column = batch.column(at);
    if column.is_null(row) {
        return String::new();
    }
    match column.data_type() {
        DataType::Boolean => column.as_boolean().value(row).to_string(),
        DataType::Int8 => column.as_primitive::<Int8Type>().value(row).to_string(),
        DataType::Int16 => column.as_primitive::<Int16Type>().value(row).to_string(),
        DataType::Int32 => column.as_primitive::<Int32Type>().value(row).to_string(),
        DataType::Int64 => column.as_primitive::<Int64Type>().value(row).to_string(),
        DataType::Float32 => column.as_primitive::<Float32Type>().value(row).to_string(),
        DataType::Float64 => column.as_primitive::<Float64Type>().value(row).to_string(),
        DataType::Utf8 => column.as_string::<i32>().value(row).to_string(),
        DataType::Date32 => {
            let days = column.as_primitive::<Date32Type>().value(row);
            let epoch = chrono::NaiveDate::from_ymd_opt(1970, 1, 1).expect("the epoch is a date");
            (epoch + chrono::Duration::days(i64::from(days))).to_string()
        }
        DataType::Timestamp(TimeUnit::Nanosecond, _) => {
            // The ORC format carries a timestamp to the nanosecond, so that is the unit the
            // format's own reader hands one back in whatever unit it was written from.
            let nanos = column.as_primitive::<TimestampNanosecondType>().value(row);
            chrono::DateTime::<chrono::Utc>::from_timestamp_nanos(nanos)
                .format("%Y-%m-%d %H:%M:%S%.3f")
                .to_string()
        }
        other => panic!("case {case:?}: a converted column must be a scalar, got {other:?}"),
    }
}
