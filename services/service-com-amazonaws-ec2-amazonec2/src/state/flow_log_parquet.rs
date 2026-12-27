// SPDX-License-Identifier: CC0-1.0

//! The Apache Parquet LOG FILE a flow log whose destination options ask for that format
//! delivers.
//!
//! "The format for the flow log. The default is `plain-text`"
//! (`DestinationOptionsRequest$FileFormat`), and the other value that member takes is
//! `parquet` — "Apache Parquet is a columnar data format", and a flow log that asks for it
//! delivers its records as files of that format rather than as the gzipped text lines the
//! default writes ([`super::flow_log_s3_objects`]). The records are the SAME records, closed on
//! the same windows and rendered under the same `LogFormat`: what the format changes is how one
//! window's file is written, which is this module.
//!
//! The file is written by the Apache implementation of the format, through its row-group
//! writer, so what a reader fetches out of the destination bucket is a Parquet file any Parquet
//! reader reads rather than a text file named after one. Its leaves are the COLUMNS the
//! record's fields are read as ([`super::flow_log_columns`]), in the order the flow log's
//! `LogFormat` lays them out and typed the way AWS's published table for flow logs types them,
//! so the Athena table an integration points at the delivered objects
//! ([`crate::ops::get_flow_logs_integration_template`]) and the file itself agree about every
//! column. A field a record has no value for — "the record displays a '-' symbol for that
//! entry" (Amazon VPC User Guide, "Flow log records") — is written as a NULL of its column,
//! which is what that symbol means in a columnar file.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::std::sync::Arc;

use super::flow_log_columns::{flow_log_column_name, flow_log_column_type, FlowLogColumnType};
use super::{flow_log_format_fields, FLOW_LOG_FIELD_WITHOUT_A_VALUE};

/// The name the written Parquet schema carries. A reader addresses the columns by their own
/// names rather than by this, so it names what the file holds: the flow log records of one
/// aggregation window.
const PARQUET_SCHEMA_NAME: &str = "vpcflowlogs";

/// The Apache Parquet file one window's `records` are delivered as, laid out under
/// `log_format` — and `None` when the format names no column at all, or the encoder itself
/// could not write the file.
///
/// `records` are the lines of that window, each already rendered under that same format
/// ([`super::flow_log_record_line`]), so a column's value is the token at that field's position
/// in the line: the format states one field per space-separated token, which is how a reader of
/// the plain-text file reads them too.
#[must_use]
pub fn flow_log_parquet_file(log_format: &str, records: &[String]) -> Option<Vec<u8>> {
    use ::parquet::basic::{Compression, ConvertedType, Repetition, Type as PhysicalType};
    use ::parquet::data_type::{ByteArray, ByteArrayType, Int32Type, Int64Type};
    use ::parquet::file::properties::WriterProperties;
    use ::parquet::file::writer::SerializedFileWriter;
    use ::parquet::schema::types::Type as SchemaType;

    let columns = parquet_columns(log_format);
    if columns.is_empty() {
        return None;
    }
    let mut fields = Vec::with_capacity(columns.len());
    for column in &columns {
        let physical = match column.column_type {
            FlowLogColumnType::Int => PhysicalType::INT32,
            FlowLogColumnType::BigInt => PhysicalType::INT64,
            FlowLogColumnType::Text => PhysicalType::BYTE_ARRAY,
        };
        let mut builder = SchemaType::primitive_type_builder(&column.name, physical)
            // Every column is OPTIONAL: a record writes `-` for a field it has no value for,
            // which is a null of that column.
            .with_repetition(Repetition::OPTIONAL);
        if column.column_type == FlowLogColumnType::Text {
            builder = builder.with_converted_type(ConvertedType::UTF8);
        }
        fields.push(Arc::new(builder.build().ok()?));
    }
    let schema = SchemaType::group_type_builder(PARQUET_SCHEMA_NAME)
        .with_fields(fields)
        .build()
        .ok()?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut writer =
        SerializedFileWriter::new(Vec::new(), Arc::new(schema), Arc::new(properties)).ok()?;
    if !records.is_empty() {
        let rows: Vec<Vec<&str>> = records
            .iter()
            .map(|record| record.split_whitespace().collect())
            .collect();
        let mut group = writer.next_row_group().ok()?;
        let mut at = 0usize;
        while let Some(mut column) = group.next_column().ok()? {
            let held = columns.get(at)?;
            let values: Vec<Option<&str>> = rows
                .iter()
                .map(|row| row.get(held.at).copied().filter(|value| *value != FLOW_LOG_FIELD_WITHOUT_A_VALUE))
                .collect();
            // The definition level of a value an OPTIONAL leaf carries is 1 and of one it does
            // not 0, which is how a null is written; only the values that are there are handed
            // to the writer, and a value that is not of the column's own type is one the column
            // holds nothing for.
            match held.column_type {
                FlowLogColumnType::Int => {
                    let read: Vec<Option<i32>> = values
                        .iter()
                        .map(|value| value.and_then(|value| value.parse().ok()))
                        .collect();
                    let levels: Vec<i16> =
                        read.iter().map(|value| i16::from(value.is_some())).collect();
                    let written: Vec<i32> = read.iter().flatten().copied().collect();
                    column
                        .typed::<Int32Type>()
                        .write_batch(&written, Some(&levels), None)
                        .ok()?;
                }
                FlowLogColumnType::BigInt => {
                    let read: Vec<Option<i64>> = values
                        .iter()
                        .map(|value| value.and_then(|value| value.parse().ok()))
                        .collect();
                    let levels: Vec<i16> =
                        read.iter().map(|value| i16::from(value.is_some())).collect();
                    let written: Vec<i64> = read.iter().flatten().copied().collect();
                    column
                        .typed::<Int64Type>()
                        .write_batch(&written, Some(&levels), None)
                        .ok()?;
                }
                FlowLogColumnType::Text => {
                    let levels: Vec<i16> = values
                        .iter()
                        .map(|value| i16::from(value.is_some()))
                        .collect();
                    let written: Vec<ByteArray> = values
                        .iter()
                        .flatten()
                        .map(|value| ByteArray::from(value.as_bytes()))
                        .collect();
                    column
                        .typed::<ByteArrayType>()
                        .write_batch(&written, Some(&levels), None)
                        .ok()?;
                }
            }
            column.close().ok()?;
            at = at.saturating_add(1);
        }
        group.close().ok()?;
    }
    // `into_inner` finalises the file — it writes the footer the schema is read back from.
    writer.into_inner().ok()
}

/// ONE column of the delivered file: its name, its type, and WHICH token of a record line
/// carries it.
#[derive(Debug, Clone)]
struct ParquetColumn {
    /// The column's name ([`flow_log_column_name`]).
    name: String,
    /// The kind of value it holds ([`flow_log_column_type`]).
    column_type: FlowLogColumnType,
    /// The position of the field in the record line, which is the position of its token.
    at: usize,
}

/// The columns a file of records written under `log_format` holds: one per `${field-id}` token
/// of the format, in the order the format lays them out.
///
/// A token the format REPEATS is one column, because a file cannot carry the same column twice
/// — the same rule the Athena table over these objects follows
/// ([`crate::ops::get_flow_logs_integration_template`]) — and it is read from the position the
/// format names it first.
fn parquet_columns(log_format: &str) -> Vec<ParquetColumn> {
    let mut columns: Vec<ParquetColumn> = Vec::new();
    for (at, field) in flow_log_format_fields(log_format).into_iter().enumerate() {
        let name = flow_log_column_name(field);
        if name.is_empty() || columns.iter().any(|column| column.name == name) {
            continue;
        }
        columns.push(ParquetColumn {
            name,
            column_type: flow_log_column_type(field),
            at,
        });
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the delivered file is a real Parquet file whose schema is the columns the flow
    /// log's own format names, in that order and typed as the published table types them.
    ///
    /// The rows span what the rule generalises over: the documented default format and a
    /// narrower custom one, and a window that carried records beside one that carried none.
    #[test]
    fn the_file_is_parquet_whose_schema_is_the_formats_own_columns() {
        use ::parquet::file::reader::FileReader;

        let default_format = super::super::DEFAULT_FLOW_LOG_FORMAT;
        let custom = "${srcaddr} ${dstaddr} ${packets} ${action}";
        // (case, the format, the records of the window, the column names the file carries)
        let cases: [(&str, &str, Vec<String>, Vec<&str>); 3] = [
            (
                "the default format, for a window that carried a flow",
                default_format,
                vec![
                    "2 000000000000 eni-0123456789abcdef0 10.0.1.5 10.0.2.9 49152 80 6 14 2048 \
                     1431280876 1431280934 ACCEPT OK"
                        .to_string(),
                ],
                vec![
                    "version",
                    "account_id",
                    "interface_id",
                    "srcaddr",
                    "dstaddr",
                    "srcport",
                    "dstport",
                    "protocol",
                    "packets",
                    "bytes",
                    "start",
                    "end",
                    "action",
                    "log_status",
                ],
            ),
            (
                "a custom format of four fields",
                custom,
                vec!["10.0.1.5 10.0.2.9 14 ACCEPT".to_string()],
                vec!["srcaddr", "dstaddr", "packets", "action"],
            ),
            (
                "a format whose window carried no record at all",
                custom,
                Vec::new(),
                vec!["srcaddr", "dstaddr", "packets", "action"],
            ),
        ];
        for (case, log_format, records, expected) in cases {
            let file = flow_log_parquet_file(log_format, &records)
                .unwrap_or_else(|| panic!("case {case:?}: the window must have a file"));
            assert_eq!(
                file.get(..4),
                Some(b"PAR1".as_slice()),
                "case {case:?}: expected a Parquet file, got {:?}",
                file.get(..4)
            );
            let reader = ::parquet::file::reader::SerializedFileReader::new(
                ::bytes::Bytes::from(file),
            )
            .unwrap_or_else(|error| panic!("case {case:?}: not a Parquet file: {error}"));
            let schema = reader.metadata().file_metadata().schema_descr();
            let held: Vec<String> = (0..schema.num_columns())
                .map(|at| schema.column(at).name().to_string())
                .collect();
            assert_eq!(
                held, expected,
                "case {case:?}: expected the columns {expected:?}, got {held:?}"
            );
        }
    }

    /// RULE: every record of the window is a row of the file, and a field the record has no
    /// value for is a NULL of its column rather than the `-` symbol the text line writes.
    #[test]
    fn every_record_is_a_row_and_a_missing_field_is_a_null() {
        use ::parquet::file::reader::FileReader;
        use ::parquet::record::RowAccessor as _;

        let log_format = "${srcaddr} ${dstaddr} ${packets} ${action}";
        let records = vec![
            "10.0.1.5 10.0.2.9 14 ACCEPT".to_string(),
            // The record of a window with no traffic in it, whose flow fields are `-`.
            "- - - -".to_string(),
        ];
        let file = flow_log_parquet_file(log_format, &records).expect("a file");
        let reader =
            ::parquet::file::reader::SerializedFileReader::new(::bytes::Bytes::from(file))
                .expect("a Parquet file");
        let rows: Vec<::parquet::record::Row> = reader
            .get_row_iter(None)
            .expect("the rows")
            .map(|row| row.expect("a row"))
            .collect();
        assert_eq!(
            rows.len(),
            records.len(),
            "expected one row per record, got {rows:?}"
        );
        let first = rows.first().expect("the first row");
        assert_eq!(
            first.get_string(0).ok().cloned(),
            Some("10.0.1.5".to_string()),
            "expected the source address of the first record, got {first:?}"
        );
        assert_eq!(
            first.get_long(2).ok(),
            Some(14),
            "expected the packet count of the first record, got {first:?}"
        );
        let second = rows.get(1).expect("the second row");
        assert!(
            second.get_string(0).is_err() && second.get_long(2).is_err(),
            "expected the fields of the no-data record to be null, got {second:?}"
        );
    }
}
