// SPDX-License-Identifier: CC0-1.0

//! The LOG FILE a build's Amazon S3 delivery leaves in a bucket, and how the build reports it.
//!
//! # The rule this module implements
//!
//! A build delivers its output to every destination the log configuration it RUNS WITH enables,
//! not only to CloudWatch Logs: `S3LogsConfig$status` `ENABLED` means "S3 build logs are enabled
//! for this build project", so the build's whole log is written to the location that
//! configuration names — ONE object, compressed, holding the same records the build's agent and
//! commands produced. A configuration that leaves S3 delivery `DISABLED`, and one that names no
//! bucket to deliver to, has nothing written for it.
//!
//! Where the object goes follows from the configuration and the build:
//!
//! * `S3LogsConfig$location` is "the ARN of an S3 bucket and the path prefix for S3 logs", and
//!   the member states both acceptable forms itself (`my-bucket/build-log` or
//!   `arn:aws:s3:::my-bucket/build-log`), so either names the same bucket and the same prefix
//!   ([`bucket_and_prefix`]);
//! * the object is the BUILD's own log, so it is named after the build's own half of its id
//!   ([`super::uuid_half`]) under that prefix — two builds of one project therefore never
//!   overwrite each other's log — and it is compressed, which is what the name says
//!   ([`LOG_OBJECT_SUFFIX`]);
//! * `S3LogsConfig$encryptionDisabled` is the opt-out AWS documents on the member ("set to true
//!   if you do not want your S3 build log output encrypted. By default S3 build logs are
//!   encrypted"), so the object is sealed under the key the build encrypts its output with
//!   unless the configuration opted out — the same resolution each of the build's artifact
//!   destinations goes through ([`super::artifact_upload::sealing_key`]).
//!
//! The write is made BY the build, AS the build: it is the object store's own write action, so
//! it is authorized against the permissions in force on the project's service role before
//! anything is put anywhere — the one decision every object a build writes goes through
//! ([`super::artifact_upload::withheld_object_writes`]) — and a log object those documents
//! withhold is one the store would refuse, so nothing is written and the build reports no object.
//!
//! Once the object is there the build ADDRESSES it: `LogsLocation$s3LogsArn` states its own
//! format (`arn:${Partition}:s3:::${BucketName}/${ObjectName}`) and `$s3DeepLink` is "the URL to
//! a build log in an S3 bucket", so both are composed from the bucket and key the upload really
//! wrote — and both stay absent for a build whose log was not delivered to a bucket, there being
//! no object to address.
//!
//! What ONE object comes to needs no bound of its own: it holds the records the build already
//! produced, which are what its command session was allowed to write
//! (`::service_common::posix_shell_session`) plus its agent's own account of the phases.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::artifact_upload::{self, UploadIdentity};
use super::LOGS_ENABLED;
use crate::ops::types::LogsLocation;

/// What a `location` naming the bucket as an ARN has between the partition and the bucket:
/// Amazon S3 bucket ARNs carry no Region or account, so `arn:aws:s3:::my-bucket/build-log`
/// names the same bucket and prefix as `my-bucket/build-log`.
const S3_ARN_INFIX: &str = ":s3:::";

/// What every ARN starts with, which is what tells the ARN form of a `location` from a bucket
/// name that merely contains the infix above.
const ARN_PREFIX: &str = "arn:";

/// The extension of the ONE object a build's log is delivered to a bucket as: the log file is
/// gzip-compressed, which is what the name says.
const LOG_OBJECT_SUFFIX: &str = ".gz";

/// The Amazon S3 console view of ONE object, which is what `s3DeepLink` addresses — the same
/// kind of address `deepLink` carries for the log events in CloudWatch Logs
/// ([`super::build_logs`]).
const S3_CONSOLE: &str = "https://s3.console.aws.amazon.com/s3/object";

/// The bucket and the path prefix `location` names — `None` for a location naming no bucket.
///
/// Both forms the member documents are read: a bare `my-bucket/build-log` and the ARN
/// `arn:aws:s3:::my-bucket/build-log`. A location naming only a bucket delivers under that
/// bucket's own root.
fn bucket_and_prefix(location: &str) -> Option<(&str, &str)> {
    let location = location.trim();
    let path = match location.split_once(S3_ARN_INFIX) {
        Some((partition, path)) if partition.starts_with(ARN_PREFIX) => path,
        _ => location,
    };
    let (bucket, prefix) = match path.split_once('/') {
        Some((bucket, prefix)) => (bucket.trim(), prefix.trim()),
        None => (path, ""),
    };
    (!bucket.is_empty()).then_some((bucket, prefix))
}

/// WHERE one build's log file goes and HOW it is sealed there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3LogDestination {
    /// The bucket the configuration names.
    pub bucket: String,
    /// The key the build's own log object is written under.
    pub key: String,
    /// The KMS key the object is sealed under — `None` for a configuration that opted out of
    /// encryption, whose object is written naming none and so takes the bucket's own default.
    pub sealed_under: Option<String>,
}

/// Where the log of the build `build_id` goes under the destination `logs` reports it runs
/// with — `None` for a build that delivers its log to no bucket at all.
///
/// Nowhere is every configuration that delivers nothing to a bucket: one whose `s3Logs` status
/// is not `ENABLED`, and one that names no bucket to deliver to. `build_key` is the key that
/// build encrypts its output with, which is its own `encryptionKey`.
#[must_use]
pub fn s3_log_destination(
    logs: Option<&LogsLocation>,
    build_id: &str,
    build_key: Option<&str>,
) -> Option<S3LogDestination> {
    let s3_logs = logs?.s3_logs.as_ref()?;
    if s3_logs.status != LOGS_ENABLED {
        return None;
    }
    let (bucket, prefix) = bucket_and_prefix(s3_logs.location.as_deref()?)?;
    // The object is this BUILD's log, so it is named after the build's own half of its id —
    // the other half names the project, which the configured prefix already addresses.
    let object = format!("{}{LOG_OBJECT_SUFFIX}", super::uuid_half(build_id));
    let sealed_under = if s3_logs
        .encryption_disabled
        .unwrap_or(super::DEFAULT_LOG_ENCRYPTION_DISABLED)
    {
        None
    } else {
        build_key
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string)
    };
    Some(S3LogDestination {
        bucket: bucket.to_string(),
        key: artifact_upload::joined(&[prefix, &object]),
        sealed_under,
    })
}

/// How a build ADDRESSES the log object its S3 delivery wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveredLogObject {
    /// `LogsLocation$s3LogsArn` — the object's own ARN, in the format the member states.
    pub arn: String,
    /// `LogsLocation$s3DeepLink` — the URL to that build log in the bucket.
    pub deep_link: String,
}

impl DeliveredLogObject {
    /// How the object `key` of `bucket`, written in `region`, is addressed.
    fn at(region: &str, bucket: &str, key: &str) -> Self {
        Self {
            arn: format!("arn:aws:s3:::{bucket}/{key}"),
            deep_link: format!("{S3_CONSOLE}/{bucket}/{key}?region={region}"),
        }
    }
}

/// `records` as the log FILE holds them: one line per record, which is how the build's agent
/// wrote them, compressed the way the object's own name says — `None` when the compressor
/// could not take them.
fn gzipped(records: &[String]) -> Option<Vec<u8>> {
    use ::std::io::Write;

    let mut encoder =
        ::flate2::write::GzEncoder::new(Vec::new(), ::flate2::Compression::default());
    for record in records {
        encoder.write_all(record.as_bytes()).ok()?;
        encoder.write_all(b"\n").ok()?;
    }
    encoder.finish().ok()
}

/// Put `records` at `destination` as the build's one compressed log object, through this
/// emulator's own object store, and answer how the build addresses it — `None` when nothing
/// was written.
///
/// `identity` is as WHOM the build writes it — the role it runs as and the session it acts in
/// — and the write is authorized against the permissions in force on that role BEFORE anything
/// is put anywhere ([`artifact_upload::withheld_object_writes`]): a log object those documents
/// withhold is one the store would refuse, so nothing is written and the build addresses none.
/// `None` for a build that names no role, which withholds nothing. The write itself is signed
/// as that session too ([`artifact_upload::upload_client`]), so the store decides it against
/// the destination bucket's own policy as a write by the build's role.
pub async fn deliver_log_object(
    callback: &EmbeddedEmulator,
    region: &str,
    destination: &S3LogDestination,
    records: &[String],
    identity: Option<&UploadIdentity>,
) -> Option<DeliveredLogObject> {
    if records.is_empty() {
        return None;
    }
    if let Some(identity) = identity {
        if let Some(context) = artifact_upload::withheld_object_writes(
            callback,
            region,
            &destination.bucket,
            &[destination.key.as_str()],
            identity,
        )
        .await
        {
            ::tracing::debug!(
                bucket = %destination.bucket,
                key = %destination.key,
                refusal = ?context.message,
                "a build's log object was not written: the permissions in force on its service \
                 role withhold the write"
            );
            return None;
        }
    }
    let body = gzipped(records)?;
    let client = artifact_upload::upload_client(callback, region, identity);
    let mut writing = client
        .put_object()
        .bucket(&destination.bucket)
        .key(&destination.key)
        .content_type(GZIP_CONTENT_TYPE)
        .body(::aws_sdk_s3::primitives::ByteStream::from(body));
    // The object is SEALED under the build's own key unless the destination opted out: the key
    // reference travels as the build states it, and the store is what resolves it.
    if let Some(key_reference) = destination.sealed_under.as_deref() {
        writing = writing
            .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
            .ssekms_key_id(key_reference);
    }
    if let Err(error) = writing.send().await {
        ::tracing::warn!(
            bucket = %destination.bucket,
            key = %destination.key,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "a build's log object was not taken by the emulator's Amazon S3"
        );
        return None;
    }
    Some(DeliveredLogObject::at(
        region,
        &destination.bucket,
        &destination.key,
    ))
}

/// The media type a gzip-compressed log object carries.
const GZIP_CONTENT_TYPE: &str = "application/x-gzip";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::S3LogsConfig;

    /// A log location reporting `s3_logs` as the configuration the build runs with.
    fn located(s3_logs: S3LogsConfig) -> LogsLocation {
        LogsLocation {
            group_name: None,
            stream_name: None,
            deep_link: None,
            s3_deep_link: None,
            cloud_watch_logs_arn: None,
            s3_logs_arn: None,
            cloud_watch_logs: None,
            s3_logs: Some(s3_logs),
        }
    }

    /// A configuration delivering to `location` with the status `status`.
    fn configured(status: &str, location: Option<&str>) -> S3LogsConfig {
        S3LogsConfig {
            status: status.to_string(),
            location: location.map(str::to_string),
            encryption_disabled: None,
            bucket_owner_access: None,
        }
    }

    /// RULE: a build whose S3 delivery is enabled writes ONE compressed object, named after
    /// the build's own half of its id, under the prefix the configured location names — in
    /// either form that member accepts — and a build delivering to no bucket writes none.
    ///
    /// The rows differ along what the rule generalises over: the form the location takes, how
    /// much of a prefix it names, the status it carries and the build it is for.
    #[test]
    fn the_log_object_goes_where_the_configured_location_names() {
        /// One row: the case, the status the destination carries, the location it names, the
        /// build it is for, and the bucket and key its log object goes to — `None` for a
        /// configuration that delivers nowhere.
        type Row = (
            &'static str,
            &'static str,
            Option<&'static str>,
            &'static str,
            Option<(&'static str, &'static str)>,
        );

        let rows: Vec<Row> = vec![
            (
                "a bucket and a prefix",
                LOGS_ENABLED,
                Some("my-bucket/build-log"),
                "pipe:1111-2222",
                Some(("my-bucket", "build-log/1111-2222.gz")),
            ),
            (
                "the same location as an ARN",
                LOGS_ENABLED,
                Some("arn:aws:s3:::my-bucket/build-log"),
                "pipe:1111-2222",
                Some(("my-bucket", "build-log/1111-2222.gz")),
            ),
            (
                "a bucket with no prefix at all",
                LOGS_ENABLED,
                Some("my-bucket"),
                "pipe:3333",
                Some(("my-bucket", "3333.gz")),
            ),
            (
                "a nested prefix, for another build",
                LOGS_ENABLED,
                Some("my-bucket/logs/nested/"),
                "pipe:4444",
                Some(("my-bucket", "logs/nested/4444.gz")),
            ),
            (
                "delivery disabled",
                super::super::LOGS_DISABLED,
                Some("my-bucket/build-log"),
                "pipe:5555",
                None,
            ),
            (
                "delivery enabled, naming no bucket",
                LOGS_ENABLED,
                None,
                "pipe:6666",
                None,
            ),
            (
                "delivery enabled, naming an empty bucket",
                LOGS_ENABLED,
                Some("/build-log"),
                "pipe:7777",
                None,
            ),
        ];
        for (case, status, location, build_id, expected) in rows {
            let logs = located(configured(status, location));
            let destination = s3_log_destination(Some(&logs), build_id, None);
            match expected {
                Some((bucket, key)) => {
                    let destination = destination.unwrap_or_else(|| {
                        panic!("case {case:?}: expected a destination, got none")
                    });
                    assert_eq!(
                        (destination.bucket.as_str(), destination.key.as_str()),
                        (bucket, key),
                        "case {case:?}: expected {bucket}/{key}, got {destination:?}"
                    );
                }
                None => assert!(
                    destination.is_none(),
                    "case {case:?}: expected no destination, got {destination:?}"
                ),
            }
        }
    }

    /// RULE: the log object is sealed under the key the build encrypts its output with unless
    /// the destination opted out of encryption.
    #[test]
    fn the_log_object_is_sealed_unless_the_destination_opted_out() {
        /// One row: the case, the opt-out flag as the destination states it, the key the build
        /// encrypts its output with, and the key the log object is sealed under.
        type Row = (
            &'static str,
            Option<bool>,
            Option<&'static str>,
            Option<&'static str>,
        );

        let rows: Vec<Row> = vec![
            ("the flag left unstated", None, Some("alias/aws/s3"), Some("alias/aws/s3")),
            ("encryption not opted out", Some(false), Some("key-arn"), Some("key-arn")),
            ("encryption opted out", Some(true), Some("key-arn"), None),
            ("a build stating no key", None, None, None),
            ("a build stating a blank key", None, Some("  "), None),
        ];
        for (case, encryption_disabled, build_key, expected) in rows {
            let mut s3_logs = configured(LOGS_ENABLED, Some("my-bucket/build-log"));
            s3_logs.encryption_disabled = encryption_disabled;
            let logs = located(s3_logs);
            let destination = s3_log_destination(Some(&logs), "pipe:1111", build_key)
                .unwrap_or_else(|| panic!("case {case:?}: expected a destination, got none"));
            assert_eq!(
                destination.sealed_under.as_deref(),
                expected,
                "case {case:?}: expected the object sealed under {expected:?}, got {:?}",
                destination.sealed_under
            );
        }
    }

    /// RULE: the object a build's log was written to is addressed by its own ARN, in the format
    /// `LogsLocation$s3LogsArn` states, and by a URL to that log in the bucket.
    #[test]
    fn a_delivered_log_object_is_addressed_by_its_arn_and_a_url() {
        let addressed = DeliveredLogObject::at("us-west-2", "my-bucket", "build-log/1111.gz");
        assert_eq!(
            addressed.arn, "arn:aws:s3:::my-bucket/build-log/1111.gz",
            "case \"a delivered object\": expected the object's own ARN, got {:?}",
            addressed.arn
        );
        assert!(
            addressed.deep_link.contains("my-bucket/build-log/1111.gz")
                && addressed.deep_link.contains("us-west-2"),
            "case \"a delivered object\": expected a URL naming the object and its Region, \
             got {:?}",
            addressed.deep_link
        );
    }

    /// RULE: the log FILE holds the build's records, one line each, gzip-compressed.
    #[test]
    fn the_log_file_is_the_gzipped_records() {
        use ::std::io::Read;

        let records = vec!["the marker line".to_string(), "Phase complete: BUILD".to_string()];
        let body = gzipped(&records).expect("the records compress");
        assert_eq!(
            body.get(..2),
            Some([0x1f, 0x8b].as_slice()),
            "case \"a compressed log\": expected the gzip magic, got {:?}",
            body.get(..2)
        );
        let mut inflated = String::new();
        ::flate2::read::GzDecoder::new(body.as_slice())
            .read_to_string(&mut inflated)
            .expect("the object inflates");
        assert_eq!(
            inflated, "the marker line\nPhase complete: BUILD\n",
            "case \"a compressed log\": expected the records one per line, got {inflated:?}"
        );
    }
}
