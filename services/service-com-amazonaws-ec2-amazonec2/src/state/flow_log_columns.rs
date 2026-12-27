// SPDX-License-Identifier: CC0-1.0

//! The COLUMN one flow log record field is read as: the name a reader addresses it by and the
//! type its values carry.
//!
//! A flow log record is "a space-separated string" of the fields its `LogFormat` names
//! (`CreateFlowLogsRequest$LogFormat`), and every consumer that reads those records as a TABLE
//! has to agree on the same two facts about each field: what the column is called, and what
//! kind of value it holds. Two readers in this crate do:
//!
//! * the Amazon Athena table an integration points at the delivered objects
//!   ([`crate::ops::get_flow_logs_integration_template`]), whose column list is AWS's published
//!   one for flow logs;
//! * and the delivery that writes those objects in the columnar Apache Parquet format
//!   ([`super::flow_log_parquet`]), whose leaves are those same columns.
//!
//! So the catalog is held here once: a column the table declares as a number is a column the
//! delivered Parquet file writes as one, and a query over the table reads the values the file
//! holds rather than a second opinion about their type.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

/// The KIND of value one record column holds — AWS's published Athena table for flow logs
/// declares each of its columns as one of these three (Amazon VPC User Guide, "Query flow logs
/// using Amazon Athena", the `CREATE EXTERNAL TABLE` statement's column list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowLogColumnType {
    /// A 32-bit integer: the small, bounded quantities of a record.
    Int,
    /// A 64-bit integer: the counters and the window bounds.
    BigInt,
    /// Text: every other field, an address and an id among them.
    Text,
}

/// The flow log record fields AWS's published Athena table types as `int`, every other one of
/// them being text or [`BIGINT_RECORD_FIELDS`] (same statement).
const INT_RECORD_FIELDS: [&str; 5] = ["version", "srcport", "dstport", "tcp-flags", "traffic-path"];

/// The flow log record fields that table types as `bigint`: the counters and the two window
/// bounds of a record (same statement as [`INT_RECORD_FIELDS`]), with the packet counters a
/// transit gateway record adds (Amazon Web Services Transit Gateway Guide, "Flow log records").
const BIGINT_RECORD_FIELDS: [&str; 9] = [
    "protocol",
    "packets",
    "bytes",
    "start",
    "end",
    "packets-lost-no-route",
    "packets-lost-blackhole",
    "packets-lost-mtu-exceeded",
    "packets-lost-ttl-expired",
];

/// The type of the column that carries the record field `field`.
#[must_use]
pub fn flow_log_column_type(field: &str) -> FlowLogColumnType {
    if INT_RECORD_FIELDS.contains(&field) {
        FlowLogColumnType::Int
    } else if BIGINT_RECORD_FIELDS.contains(&field) {
        FlowLogColumnType::BigInt
    } else {
        FlowLogColumnType::Text
    }
}

/// The column name the record field `field` is read under: its field id with every character
/// that cannot appear in a column name replaced by `_`, which is how AWS's published table
/// names them (`account-id` becomes `account_id`).
#[must_use]
pub fn flow_log_column_name(field: &str) -> String {
    field
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a field's column is named by its own field id with the characters a column name
    /// cannot carry replaced, and typed as the published table types it — the numeric fields as
    /// numbers and every other field as text.
    ///
    /// The rows span what the rule generalises over: a field id written with a separator, one
    /// written without, each of the three types, and a field of the transit gateway table that
    /// the Amazon VPC one does not carry.
    #[test]
    fn a_field_is_read_as_the_column_the_published_table_declares() {
        // (case, the field id, its column name, its type)
        let cases: [(&str, &str, &str, FlowLogColumnType); 9] = [
            ("a text field", "srcaddr", "srcaddr", FlowLogColumnType::Text),
            (
                "a text field whose id carries a separator",
                "account-id",
                "account_id",
                FlowLogColumnType::Text,
            ),
            ("the record version", "version", "version", FlowLogColumnType::Int),
            ("a port", "dstport", "dstport", FlowLogColumnType::Int),
            (
                "the TCP flag bits",
                "tcp-flags",
                "tcp_flags",
                FlowLogColumnType::Int,
            ),
            ("a counter", "packets", "packets", FlowLogColumnType::BigInt),
            (
                "a window bound",
                "start",
                "start",
                FlowLogColumnType::BigInt,
            ),
            (
                "a transit gateway counter",
                "packets-lost-blackhole",
                "packets_lost_blackhole",
                FlowLogColumnType::BigInt,
            ),
            (
                "a transit gateway text field",
                "tgw-attachment-id",
                "tgw_attachment_id",
                FlowLogColumnType::Text,
            ),
        ];
        for (case, field, name, column_type) in cases {
            let read = (flow_log_column_name(field), flow_log_column_type(field));
            assert_eq!(
                read,
                (name.to_string(), column_type),
                "case {case:?}: expected the column ({name:?}, {column_type:?}), got {read:?}"
            );
        }
    }
}
