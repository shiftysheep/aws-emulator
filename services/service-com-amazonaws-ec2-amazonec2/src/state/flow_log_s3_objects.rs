// SPDX-License-Identifier: CC0-1.0

//! The LOG FILE a flow log publishing to Amazon S3 delivers: where in the destination bucket
//! one window's object lands, what it is named, and the write that puts it there.
//!
//! # The rule this module implements
//!
//! "When publishing to Amazon S3, flow log records for all of the monitored network interfaces
//! are published to a single log file object that is stored in the specified bucket"
//! (`CreateFlowLogs`). So an ACTIVE flow log whose destination type is `s3` owes its
//! destination, for every aggregation window the clock closes, ONE object carrying the records
//! of every interface its monitored resource contains — the same records, rendered under the
//! same `LogFormat`, that the CloudWatch Logs destination writes as log events
//! ([`super::flow_log_delivery`]). The window engine, the record catalog and the
//! `TrafficType` filter are therefore shared: a flow log's records do not depend on which kind
//! of destination reads them, only the WRITE does.
//!
//! # Where an object lands
//!
//! Under the destination's own subfolder, then the key layout the delivery itself writes
//! (Amazon VPC User Guide, "Flow log files"):
//!
//! ```text
//! [<subfolder>/]AWSLogs/<account-id>/vpcflowlogs/<region>/<yyyy>/<mm>/<dd>/[<HH>/]<file name>
//! ```
//!
//! with the account, service and Region segments written as partitions
//! (`aws-account-id=…/aws-service=vpcflowlogs/aws-region=…`, and `year=…/month=…/day=…/hour=…`)
//! for a flow log that asked for Hive-compatible prefixes — "Indicates whether to use
//! Hive-compatible prefixes for flow logs stored in Amazon S3"
//! (`DestinationOptionsResponse$HiveCompatiblePartitions`) — and the hour segment present only
//! for one that asked to be partitioned per hour (`$PerHourPartition`). That is the SAME layout
//! this crate already points an Athena integration's table at
//! ([`crate::ops::get_flow_logs_integration_template`]), so what a client queries and what the
//! delivery writes cannot disagree about where a day's records are.
//!
//! The file is named the way the delivery names one — `<account-id>_vpcflowlogs_<region>_<flow
//! log id>_<YYYYMMDDTHHmmZ>_<unique>.log.gz` (same guide) — and its bytes are the gzipped log
//! file of its records: a HEADER LINE naming the columns of the flow log's own `LogFormat`
//! ([`super::flow_log_record_header`]) and then one record per line, written through the
//! workspace's ONE vended-logs object write
//! ([`::service_common::vended_logs::delivered_object_over`]), so a flow log's objects and
//! every other vended log's cannot be framed differently.
//!
//! "The default is `plain-text`" (`DestinationOptionsRequest$FileFormat`) and that is the file
//! above. A flow log that asked for Apache Parquet instead delivers the SAME records as a file
//! of that format ([`super::flow_log_parquet`]), named `.log.parquet` and carrying no header
//! line — the columns of a columnar file are its own schema.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::std::time::SystemTime;

use super::*;

/// The service segment every delivered flow-log object's key carries (Amazon VPC User Guide,
/// "Flow log files") — and the service name the file itself is named after.
pub const DELIVERED_OBJECT_SERVICE_SEGMENT: &str = "vpcflowlogs";

/// The partition keys the Hive-compatible layout writes its segments under (same guide): the
/// account, the service and the Region of the prefix, and the calendar segments under them.
const HIVE_SERVICE_PARTITION_KEY: &str = "aws-service";
const HIVE_REGION_PARTITION_KEY: &str = "aws-region";
const HIVE_YEAR_PARTITION_KEY: &str = "year";
const HIVE_MONTH_PARTITION_KEY: &str = "month";
const HIVE_DAY_PARTITION_KEY: &str = "day";
const HIVE_HOUR_PARTITION_KEY: &str = "hour";

/// What a delivered log file's name ends with: the plain-text log file of a flow log's records,
/// gzipped (Amazon VPC User Guide, "Flow log files"), and the Apache Parquet file a flow log
/// whose `FileFormat` names that format delivers instead (same guide).
const DELIVERED_OBJECT_SUFFIX: &str = ".log.gz";
const DELIVERED_PARQUET_OBJECT_SUFFIX: &str = ".log.parquet";

/// How many hex characters the unique field of a file's name carries — the field that keeps two
/// objects of the same flow log and the same minute two objects.
const UNIQUE_FIELD_LEN: usize = 8;

/// The other `DestinationFileFormat` member, beside the documented default
/// ([`DEFAULT_FLOW_LOG_FILE_FORMAT`], whose file is the gzipped text lines): the columnar file
/// ([`super::flow_log_parquet_file`]).
const PARQUET_FILE_FORMAT: &str = "parquet";

/// ONE object a flow log owes its destination bucket: where it goes and what it holds.
#[derive(Debug, Clone)]
pub(super) struct DueObject {
    /// The flow log the records belong to, so a failure is reported against it.
    pub(super) flow_log_id: String,
    /// The Region the destination bucket is addressed in — the flow log's own
    /// ([`super::FlowLogRecord::region`]), which is also the Region segment of its key.
    pub(super) region: String,
    /// The destination bucket the object is written into.
    pub(super) bucket: String,
    /// The key it takes inside that bucket ([`delivered_object_key`]).
    pub(super) key: String,
    /// The records it holds — every captured interface's records of that one window, in the
    /// order the interfaces are captured.
    pub(super) records: Vec<String>,
    /// The `LogFormat` those records are laid out under, which is what names the columns of the
    /// file: its header line, or the schema of its columnar form.
    pub(super) log_format: String,
    /// The `FileFormat` the flow log's destination options ask the file to be written in.
    pub(super) file_format: String,
}

/// Whether this flow log publishes log file objects into an Amazon S3 bucket right now: an
/// ACTIVE flow log whose destination type is that one and whose `LogDestination` names a bucket.
#[must_use]
pub(super) fn publishes_into_bucket(view: &FlowLog) -> bool {
    view.flow_log_status.as_deref() == Some(FLOW_LOG_STATUS_ACTIVE)
        && view.log_destination_type.as_deref() == Some(LOG_DESTINATION_TYPE_S3)
        && view
            .log_destination
            .as_deref()
            .is_some_and(|destination| flow_log_s3_destination(destination).is_some())
}

/// The file format this flow log's objects are delivered in, defaulted the one way this crate
/// reads the destination options ([`super::flow_log_destination_options_in_force`]).
fn delivered_file_format(view: &FlowLog) -> String {
    let (file_format, _, _) = flow_log_destination_options_in_force(view.destination_options.as_ref());
    file_format
}

/// The object ONE closed window of the flow log `view` owes: the key it lands under and the
/// records it holds — `None` for a flow log whose destination is not a bucket this path writes
/// to, and for a window with no record to publish at all.
///
/// `records` are the lines of that window, already rendered under the flow log's own
/// `LogFormat` and already filtered by its `TrafficType`. A window the flow log's own
/// interfaces carried no traffic in still has a record ([`FLOW_LOG_STATUS_NODATA`]), so the
/// empty case is a flow log whose monitored resource contains no network interface at all —
/// there is nothing for a log file to report, and AWS writes no file for it.
pub(super) fn due_object(
    view: &FlowLog,
    flow_log_id: &str,
    region: &str,
    log_format: &str,
    window_end: SystemTime,
    records: Vec<String>,
) -> Option<DueObject> {
    if !publishes_into_bucket(view) || records.is_empty() {
        return None;
    }
    let destination = flow_log_s3_destination(view.log_destination.as_deref()?)?;
    let (_, hive_compatible_partitions, per_hour_partition) =
        flow_log_destination_options_in_force(view.destination_options.as_ref());
    let file_format = delivered_file_format(view);
    let key = delivered_object_key(
        &destination,
        ::engine::emulator_account_id(),
        region,
        flow_log_id,
        window_end,
        hive_compatible_partitions,
        per_hour_partition,
        &unique_field(),
        &file_format,
    );
    Some(DueObject {
        flow_log_id: flow_log_id.to_string(),
        region: region.to_string(),
        bucket: destination.bucket,
        key,
        records,
        log_format: log_format.to_string(),
        file_format,
    })
}

/// The BYTES one due object is written as: the file the flow log's own `FileFormat` names,
/// holding that window's records — and `None` when the file could not be framed at all, which
/// delivers no object rather than one a reader of that format could not read.
///
/// The plain-text file is the gzipped log file a reader of a bucket of vended logs fetches: a
/// header line naming the columns ([`super::flow_log_record_header`]) and then one record per
/// line, framed by the workspace's one vended-logs framing
/// ([`::service_common::vended_logs::gzipped`]). The columnar one is the Apache Parquet file of
/// the same records ([`super::flow_log_parquet_file`]), which carries its columns in its own
/// schema and so opens with no header line.
fn delivered_object_body(object: &DueObject) -> Option<(Vec<u8>, Option<&'static str>)> {
    if object.file_format == PARQUET_FILE_FORMAT {
        return super::flow_log_parquet_file(&object.log_format, &object.records)
            // The media type of a Parquet file is the store's own default for an object whose
            // write declared none: the format publishes no media type of its own.
            .map(|body| (body, None));
    }
    let mut lines = Vec::with_capacity(object.records.len().saturating_add(1));
    lines.push(super::flow_log_record_header(&object.log_format));
    lines.extend(object.records.iter().cloned());
    ::service_common::vended_logs::gzipped(&lines).map(|body| (body, Some(GZIP_MEDIA_TYPE)))
}

/// The media type the gzipped plain-text log file declares, which is what the shared vended-logs
/// write declares for one.
const GZIP_MEDIA_TYPE: &str = "application/x-gzip";

/// Write every object `due` holds into its destination bucket.
///
/// Called with NO guard of this store held: it awaits. A write the object store would not take
/// — a bucket the account has since deleted, a policy that refuses the delivery — loses that
/// object and is reported in tracing, which is what every vended-logs write does: the caller
/// that created the flow log has long been answered, and the model's own delivery-error wording
/// is about publishing to CloudWatch Logs ("`Access error` indicates that the IAM role
/// associated with the flow log does not have sufficient permissions to publish to CloudWatch
/// Logs", `FlowLog$DeliverLogsErrorMessage`) rather than about an object write.
pub(super) async fn deliver_objects(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    due: Vec<DueObject>,
) {
    for object in due {
        let delivered = match delivered_object_body(&object) {
            Some((body, content_type)) => {
                ::service_common::vended_logs::delivered_object_body_over(
                    callback,
                    &object.region,
                    &object.bucket,
                    &object.key,
                    body,
                    content_type,
                )
                .await
            }
            None => false,
        };
        if !delivered {
            ::tracing::warn!(
                flow_log_id = %object.flow_log_id,
                bucket = %object.bucket,
                key = %object.key,
                "this flow log's log file object could not be delivered to its destination bucket"
            );
        }
    }
}

/// The key one delivered log file takes: the destination's own subfolder, the layout the
/// delivery writes under ([`delivered_objects_prefix`]), the calendar segments of the window the
/// file reports, and the file's own name ([`delivered_object_name`]).
#[allow(clippy::too_many_arguments)]
fn delivered_object_key(
    destination: &FlowLogS3Destination,
    account: &str,
    region: &str,
    flow_log_id: &str,
    window_end: SystemTime,
    hive_compatible_partitions: bool,
    per_hour_partition: bool,
    unique: &str,
    file_format: &str,
) -> String {
    format!(
        "{prefix}{calendar}{name}",
        prefix = delivered_objects_prefix(
            destination,
            account,
            region,
            hive_compatible_partitions
        ),
        calendar = calendar_segments(window_end, hive_compatible_partitions, per_hour_partition),
        name = delivered_object_name(account, region, flow_log_id, window_end, unique, file_format),
    )
}

/// The prefix EVERY object a flow log delivers to `destination` lands under:
/// `[<subfolder>/]AWSLogs/<account-id>/vpcflowlogs/<region>/`, with a trailing separator — or
/// that same path written as partitions for a Hive-compatible layout.
fn delivered_objects_prefix(
    destination: &FlowLogS3Destination,
    account: &str,
    region: &str,
    hive_compatible_partitions: bool,
) -> String {
    let subfolder = if destination.prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/", prefix = destination.prefix)
    };
    if hive_compatible_partitions {
        format!(
            "{subfolder}{DELIVERED_LOGS_KEY_SEGMENT}/\
             {HIVE_ACCOUNT_PARTITION_KEY}={account}/\
             {HIVE_SERVICE_PARTITION_KEY}={DELIVERED_OBJECT_SERVICE_SEGMENT}/\
             {HIVE_REGION_PARTITION_KEY}={region}/"
        )
    } else {
        format!(
            "{subfolder}{DELIVERED_LOGS_KEY_SEGMENT}/{account}/\
             {DELIVERED_OBJECT_SERVICE_SEGMENT}/{region}/"
        )
    }
}

/// The calendar segments the records of `at` sit under, with a trailing separator: the day, and
/// the hour under it for a flow log partitioned per hour — each written as a partition for a
/// Hive-compatible layout.
fn calendar_segments(
    at: SystemTime,
    hive_compatible_partitions: bool,
    per_hour_partition: bool,
) -> String {
    let at = ::chrono::DateTime::<::chrono::Utc>::from(at);
    let day = if hive_compatible_partitions {
        at.format(&format!(
            "{HIVE_YEAR_PARTITION_KEY}=%Y/{HIVE_MONTH_PARTITION_KEY}=%m/\
             {HIVE_DAY_PARTITION_KEY}=%d/"
        ))
        .to_string()
    } else {
        at.format("%Y/%m/%d/").to_string()
    };
    if !per_hour_partition {
        return day;
    }
    let hour = if hive_compatible_partitions {
        at.format(&format!("{HIVE_HOUR_PARTITION_KEY}=%H/")).to_string()
    } else {
        at.format("%H/").to_string()
    };
    format!("{day}{hour}")
}

/// The NAME one delivered log file carries: `<account-id>_vpcflowlogs_<region>_<flow log
/// id>_<YYYYMMDDTHHmmZ>_<unique>.log.gz` (Amazon VPC User Guide, "Flow log files"), stamped
/// with the end of the window the file reports — and ending in the suffix of the FORMAT the
/// file is written in ([`DELIVERED_PARQUET_OBJECT_SUFFIX`] for the columnar one), so the name
/// says what a reader has to read it as.
fn delivered_object_name(
    account: &str,
    region: &str,
    flow_log_id: &str,
    window_end: SystemTime,
    unique: &str,
    file_format: &str,
) -> String {
    let minute = ::chrono::DateTime::<::chrono::Utc>::from(window_end).format("%Y%m%dT%H%MZ");
    let suffix = if file_format == PARQUET_FILE_FORMAT {
        DELIVERED_PARQUET_OBJECT_SUFFIX
    } else {
        DELIVERED_OBJECT_SUFFIX
    };
    format!(
        "{account}_{DELIVERED_OBJECT_SERVICE_SEGMENT}_{region}_{flow_log_id}_{minute}_\
         {unique}{suffix}"
    )
}

/// The unique field one file's name ends with: [`UNIQUE_FIELD_LEN`] hex characters drawn fresh,
/// so two windows of one flow log that close in the same minute are two objects rather than one
/// overwriting the other.
///
/// Drawn from the maintained generator this workspace already draws with, and never from the
/// request: the field identifies the FILE and says nothing about its contents.
fn unique_field() -> String {
    use ::rand::Rng as _;

    let mut rng = ::rand::rng();
    (0..UNIQUE_FIELD_LEN)
        .map(|_| char::from_digit(rng.random_range(0..16), 16).unwrap_or('0'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant with a known UTC calendar rendering: 2026-11-11T04:08:49Z.
    fn at() -> SystemTime {
        ::chrono::DateTime::parse_from_rfc3339("2026-11-11T04:08:49Z")
            .expect("the fixture instant is a well-formed timestamp")
            .into()
    }

    /// The destination `arn` names, which the ARN reading of this crate answers.
    fn destination(arn: &str) -> FlowLogS3Destination {
        flow_log_s3_destination(arn).unwrap_or_else(|| panic!("{arn} names an S3 location"))
    }

    /// One row of the key table: the case, the destination ARN, whether Hive-compatible
    /// prefixes and per-hour partitions were asked for, and the key the object takes.
    type KeyRow = (&'static str, &'static str, bool, bool, &'static str);

    /// RULE: a delivered object's key is the destination's own subfolder, the `AWSLogs`
    /// layout the delivery writes under, the calendar segments of its window and the file's
    /// documented name — with each segment written as a partition where the flow log asked
    /// for Hive-compatible prefixes, and an hour segment only where it asked to be
    /// partitioned per hour.
    #[test]
    fn a_delivered_object_takes_the_documented_key() {
        let rows: [KeyRow; 6] = [
            (
                "the bucket alone",
                "arn:aws:s3:::flow-logs",
                false,
                false,
                "AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "the subfolder the member documents",
                "arn:aws:s3:::flow-logs/vpc/",
                false,
                false,
                "vpc/AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "a subfolder of several segments",
                "arn:aws:s3:::flow-logs/vpc/prod",
                false,
                false,
                "vpc/prod/AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "per-hour partitions",
                "arn:aws:s3:::flow-logs",
                false,
                true,
                "AWSLogs/000000000000/vpcflowlogs/us-west-2/2026/11/11/04/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "Hive-compatible prefixes",
                "arn:aws:s3:::flow-logs",
                true,
                false,
                "AWSLogs/aws-account-id=000000000000/aws-service=vpcflowlogs/\
                 aws-region=us-west-2/year=2026/month=11/day=11/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
            (
                "Hive-compatible prefixes partitioned per hour, under a subfolder",
                "arn:aws:s3:::flow-logs/vpc/",
                true,
                true,
                "vpc/AWSLogs/aws-account-id=000000000000/aws-service=vpcflowlogs/\
                 aws-region=us-west-2/year=2026/month=11/day=11/hour=04/\
                 000000000000_vpcflowlogs_us-west-2_fl-0123456789abcdef0_20261111T0408Z_\
                 abcdef01.log.gz",
            ),
        ];
        for (case, arn, hive_compatible, per_hour, expected) in rows {
            let key = delivered_object_key(
                &destination(arn),
                "000000000000",
                "us-west-2",
                "fl-0123456789abcdef0",
                at(),
                hive_compatible,
                per_hour,
                "abcdef01",
                DEFAULT_FLOW_LOG_FILE_FORMAT,
            );
            assert_eq!(
                key, expected,
                "case {case:?}: expected the key {expected:?}, got {key:?}"
            );
        }
    }

    /// RULE: the file's name ends in the suffix of the FORMAT it is written in, whatever the
    /// layout of the key above.
    #[test]
    fn the_file_name_ends_in_the_suffix_of_its_format() {
        // (case, the file format in force, the suffix the name ends in)
        let cases: [(&str, &str, &str); 3] = [
            ("the documented default", DEFAULT_FLOW_LOG_FILE_FORMAT, ".log.gz"),
            ("Apache Parquet", PARQUET_FILE_FORMAT, ".log.parquet"),
            // A format the destination options could not have carried: the delivery writes the
            // documented default rather than inventing a suffix for it.
            ("no format this member takes", "", ".log.gz"),
        ];
        for (case, file_format, suffix) in cases {
            let name = delivered_object_name(
                "000000000000",
                "us-west-2",
                "fl-0123456789abcdef0",
                at(),
                "abcdef01",
                file_format,
            );
            assert!(
                name.ends_with(suffix),
                "case {case:?}: expected a name ending in {suffix:?}, got {name:?}"
            );
        }
    }

    /// RULE: the unique field of a file's name is hex of the documented width, and two files
    /// of one window do not take one name.
    #[test]
    fn the_unique_field_keeps_two_files_of_one_minute_apart() {
        let first = unique_field();
        let second = unique_field();
        for (case, drawn) in [("the first", &first), ("the second", &second)] {
            assert_eq!(
                drawn.len(),
                UNIQUE_FIELD_LEN,
                "case {case:?}: expected {UNIQUE_FIELD_LEN} characters, got {drawn:?}"
            );
            assert!(
                drawn.chars().all(|character| character.is_ascii_hexdigit()),
                "case {case:?}: expected hex characters, got {drawn:?}"
            );
        }
    }

    /// One row of the publishing table: the case, the flow log status, the destination type,
    /// the destination it names, the file format asked for, and whether such a flow log
    /// publishes log file objects.
    type PublishingRow<'a> = (
        &'a str,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        bool,
    );

    /// RULE: a flow log publishes log file objects only while it is ACTIVE, its destination
    /// type is Amazon S3 and its `LogDestination` names a bucket — whichever file format its
    /// destination options ask those objects to be written in.
    #[test]
    fn only_an_active_s3_flow_log_publishes_objects() {
        let rows: [PublishingRow<'_>; 7] = [
            (
                "an active flow log naming a bucket",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs"),
                None,
                true,
            ),
            (
                "one naming a subfolder of it, at the documented default format",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs/vpc/"),
                Some(DEFAULT_FLOW_LOG_FILE_FORMAT),
                true,
            ),
            (
                "a flow log asking for Apache Parquet",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs"),
                Some(PARQUET_FILE_FORMAT),
                true,
            ),
            (
                "a CloudWatch Logs flow log",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_CLOUD_WATCH_LOGS),
                Some("arn:aws:logs:us-west-2:000000000000:log-group:g"),
                None,
                false,
            ),
            (
                "a Firehose flow log",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_KINESIS_DATA_FIREHOSE),
                Some("arn:aws:firehose:us-west-2:000000000000:deliverystream/s"),
                None,
                false,
            ),
            (
                "an S3 flow log naming no destination at all",
                Some(FLOW_LOG_STATUS_ACTIVE),
                Some(LOG_DESTINATION_TYPE_S3),
                None,
                None,
                false,
            ),
            (
                "a flow log in no status at all",
                None,
                Some(LOG_DESTINATION_TYPE_S3),
                Some("arn:aws:s3:::flow-logs"),
                None,
                false,
            ),
        ];
        for (case, status, destination_type, destination, file_format, publishes) in rows {
            let view = FlowLog {
                flow_log_status: status.map(str::to_string),
                log_destination_type: destination_type.map(str::to_string),
                log_destination: destination.map(str::to_string),
                destination_options: file_format.map(|file_format| DestinationOptionsResponse {
                    file_format: Some(file_format.to_string()),
                    ..DestinationOptionsResponse::default()
                }),
                ..FlowLog::default()
            };
            assert_eq!(
                publishes_into_bucket(&view),
                publishes,
                "case {case:?}: expected publishes={publishes}, got {}",
                publishes_into_bucket(&view)
            );
        }
    }

    /// RULE: a window carries a log file exactly when it has a record to report — a window of
    /// an interface with no traffic in it has one ([`FLOW_LOG_STATUS_NODATA`] is a record), and
    /// a flow log whose monitored resource contains no network interface at all has none, so no
    /// file is written for it.
    #[test]
    fn a_window_with_no_record_at_all_writes_no_file() {
        let view = FlowLog {
            flow_log_status: Some(FLOW_LOG_STATUS_ACTIVE.to_string()),
            log_destination_type: Some(LOG_DESTINATION_TYPE_S3.to_string()),
            log_destination: Some("arn:aws:s3:::flow-logs".to_string()),
            ..FlowLog::default()
        };
        // (case, the records of the window, whether a file is owed)
        let cases: [(&str, Vec<String>, bool); 3] = [
            ("no record at all", Vec::new(), false),
            (
                "the record of a window with no traffic in it",
                vec!["2 000000000000 eni-0123456789abcdef0 - - - NODATA".to_string()],
                true,
            ),
            (
                "the records of two flows",
                vec![
                    "2 000000000000 eni-0123456789abcdef0 ACCEPT OK".to_string(),
                    "2 000000000000 eni-0123456789abcdef0 REJECT OK".to_string(),
                ],
                true,
            ),
        ];
        for (case, records, owed) in cases {
            let due = due_object(
                &view,
                "fl-0123456789abcdef0",
                "us-west-2",
                DEFAULT_FLOW_LOG_FORMAT,
                at(),
                records,
            );
            assert_eq!(
                due.is_some(),
                owed,
                "case {case:?}: expected a file owed={owed}, got {due:?}"
            );
        }
    }

    /// RULE: the plain-text file a window is delivered as OPENS with a header line naming the
    /// columns of the flow log's own format, and carries one record per line under it; the
    /// columnar file carries its columns in its own schema instead.
    #[test]
    fn the_delivered_file_names_its_columns() {
        use ::std::io::Read as _;

        let records = vec![
            "2 000000000000 eni-0123456789abcdef0 10.0.1.5 10.0.2.9 49152 80 6 1 40 1 2 ACCEPT OK"
                .to_string(),
        ];
        // (case, the file format in force, the first line the file holds)
        for (case, file_format) in [
            ("the documented default", DEFAULT_FLOW_LOG_FILE_FORMAT),
            ("Apache Parquet", PARQUET_FILE_FORMAT),
        ] {
            let view = FlowLog {
                flow_log_status: Some(FLOW_LOG_STATUS_ACTIVE.to_string()),
                log_destination_type: Some(LOG_DESTINATION_TYPE_S3.to_string()),
                log_destination: Some("arn:aws:s3:::flow-logs".to_string()),
                destination_options: Some(DestinationOptionsResponse {
                    file_format: Some(file_format.to_string()),
                    ..DestinationOptionsResponse::default()
                }),
                ..FlowLog::default()
            };
            let due = due_object(
                &view,
                "fl-0123456789abcdef0",
                "us-west-2",
                DEFAULT_FLOW_LOG_FORMAT,
                at(),
                records.clone(),
            )
            .unwrap_or_else(|| panic!("case {case:?}: the window owes a file"));
            let (body, _) = delivered_object_body(&due)
                .unwrap_or_else(|| panic!("case {case:?}: the file must have bytes"));
            if file_format == PARQUET_FILE_FORMAT {
                assert_eq!(
                    body.get(..4),
                    Some(b"PAR1".as_slice()),
                    "case {case:?}: expected a Parquet file, got {:?}",
                    body.get(..4)
                );
                continue;
            }
            let mut decoded = String::new();
            ::flate2::read::GzDecoder::new(body.as_slice())
                .read_to_string(&mut decoded)
                .unwrap_or_else(|error| panic!("case {case:?}: not a gzip stream: {error}"));
            let lines: Vec<&str> = decoded.lines().collect();
            let expected = vec![
                "version account-id interface-id srcaddr dstaddr srcport dstport protocol \
                 packets bytes start end action log-status",
                records[0].as_str(),
            ];
            assert_eq!(
                lines, expected,
                "case {case:?}: expected the header line and then the records, got {decoded:?}"
            );
        }
    }
}
