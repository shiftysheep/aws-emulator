// SPDX-License-Identifier: CC0-1.0

//! WHERE a Spark session's driver output is PUBLISHED as objects: the Amazon S3 location its
//! monitoring configuration names, encrypted under the key that configuration names.
//!
//! `MonitoringConfiguration$S3LoggingConfiguration` is "configuration settings for delivering
//! logs to Amazon S3 buckets", whose `Enabled` "enables S3 log delivery", whose `LogLocation` is
//! "the Amazon S3 destination URI for log publishing" and whose `KmsKey` is "the KMS key ARN to
//! encrypt the logs published to the given Amazon S3 destination". So naming a location is not a
//! value to echo back out of `GetSession`: it makes the session's driver output EXIST as objects
//! under that location, and the key makes those objects SSE-KMS encrypted under it. Until it
//! does, a client that starts a session and lists the location reads an empty prefix whatever
//! the session ran.
//!
//! This is the Amazon S3 half of a session's log delivery; the CloudWatch Logs half is
//! [`super::session_logs`]'s, and the two are configured independently — a session can ask for
//! either, both or neither. What is delivered is the SAME driver output in both: the records the
//! driver writes as the session comes up ([`super::spark_driver_log`]) and what a calculation
//! submitted into the session really wrote ([`super::calculation_engine`] runs the code block).
//!
//! # What is published, and where
//!
//! * the BUCKET and the key prefix are the ones the session's own configuration names, resolved
//!   ONCE when the session was started ([`super::session_monitoring_configuration`]) and read off
//!   the session's record from then on ([`session_s3_log_delivery`]). So publishing is BOUND AT
//!   START: a workgroup whose default logging is moved afterwards does not move a session already
//!   running.
//! * the KEY is the location's own prefix followed by the workgroup, the session and the driver's
//!   console stream — `<prefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/stdout`
//!   and the same with `stderr` ([`driver_log_object_key`]) — and what a CALCULATION of that
//!   session wrote is keyed under the calculation it ran in, so one cell's output is told from
//!   another's by name alone. The model states no key scheme, so this is the recorded keying; the
//!   session id is always part of it.
//! * each object holds the lines of that console stream in the order they were written, one per
//!   line ([`driver_log_body`]) — the driver's own console output as text, which is what a client
//!   that downloads a driver log reads.
//! * HOW each object is stored is the configuration's own: `KmsKey` names the key, so the objects
//!   are written SSE-KMS under it, resolved against KMS through the object store's own resolution
//!   of a write's key exactly as a query's result objects are ([`super::query_results`]). A
//!   configuration naming no key publishes under the destination bucket's own default encryption,
//!   as a write that asks for none is.
//!
//! The write itself goes through the one path this service writes an object by
//! ([`super::query_results::write`]), so a published log object counts against the object store's
//! own budgets and is read back by that store's own operations, exactly like an object a client
//! wrote through `PutObject` — and it is an object CREATED in its bucket, so the bucket's own
//! event notification configuration is notified of it
//! ([`super::query_results::Publication::publish`]).
//!
//! It is BEST EFFORT, as every log destination's write is: the session has already been started,
//! so a bucket the account does not hold — or one KMS mints no data key for — loses the lines and
//! is traced rather than failing the call.

use std::sync::Arc;
use std::time::SystemTime;

use ::service_com_amazonaws_s3_amazons3::state as s3_state;

use super::query_results::{Publication, ResultObject};
use super::*;
use crate::ops::types::EncryptionConfiguration;

/// The media type a published driver-log object carries: the driver's console output is text.
const DRIVER_LOG_CONTENT_TYPE: &str = "text/plain";

/// The segment of a published object's key that names the CALCULATION whose cell wrote the
/// output, for the output of one calculation of the session.
const CALCULATIONS_SEGMENT: &str = "calculations";

/// WHERE one session's driver output is published as objects, resolved from the configuration the
/// session was STARTED under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionS3LogDelivery {
    /// The bucket the location names — `S3LoggingConfiguration$LogLocation`.
    pub bucket: String,
    /// The key prefix that location names under the bucket, or the empty string for a location
    /// naming the bucket alone.
    pub key_prefix: String,
    /// "The KMS key ARN to encrypt the logs published to the given Amazon S3 destination"
    /// (`S3LoggingConfiguration$KmsKey`), or `None` for a configuration naming none.
    pub kms_key: Option<String>,
    /// The workgroup the session runs in, which its objects are keyed by.
    pub work_group: String,
    /// The session itself, which its objects are keyed by.
    pub session_id: String,
}

/// Where `session`'s driver output is published, or `None` for a session nothing asked Amazon S3
/// delivery of.
///
/// Read off the session's STORED monitoring configuration, which the start resolved once from the
/// request and the workgroup ([`super::session_monitoring_configuration`]) — so the destination is
/// the one the session was started with whatever the workgroup says now. A configuration whose
/// `Enabled` is false asks for no delivery ("Enables S3 log delivery"), and one that names no
/// location names no destination to publish to.
#[must_use]
pub fn session_s3_log_delivery(session: &SessionRecord) -> Option<SessionS3LogDelivery> {
    let configured = session
        .monitoring_configuration
        .as_ref()?
        .s3_logging_configuration
        .as_ref()?;
    if !configured.enabled {
        return None;
    }
    // "The Amazon S3 destination URI for log publishing", which names a bucket and the prefix
    // under it; anything else names nowhere this service can publish to.
    let (bucket, key_prefix) = super::catalog_sql::data::parse_s3_uri(
        configured.log_location.as_deref().map(str::trim)?,
    )?;
    Some(SessionS3LogDelivery {
        bucket,
        key_prefix,
        kms_key: configured
            .kms_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string),
        work_group: session.work_group.clone(),
        session_id: session.id.clone(),
    })
}

/// The object `log_type` of this session's driver is published as:
/// `<prefix>/workgroups/<workgroup>/sessions/<session id>/SPARK_DRIVER/<log type>` for the
/// driver's own output, and the same with `/calculations/<calculation id>` after the session
/// segment for what a calculation submitted into it wrote.
///
/// RECORDED keying — the model states no key scheme — and the session id is always part of it, so
/// one session's driver output is found by name alone under a location many sessions publish to. A
/// location naming the bucket alone is keyed from the workgroup segment.
#[must_use]
pub fn driver_log_object_key(
    delivery: &SessionS3LogDelivery,
    calculation_execution_id: Option<&str>,
    log_type: &str,
) -> String {
    let mut key = String::new();
    if !delivery.key_prefix.is_empty() {
        key.push_str(&delivery.key_prefix);
        key.push('/');
    }
    key.push_str(&format!(
        "{}/{}/{}/{}",
        WORK_GROUPS_SEGMENT, delivery.work_group, SESSIONS_SEGMENT, delivery.session_id
    ));
    if let Some(calculation_execution_id) = calculation_execution_id {
        key.push_str(&format!("/{CALCULATIONS_SEGMENT}/{calculation_execution_id}"));
    }
    key.push_str(&format!("/{SPARK_DRIVER_WORKER_TYPE}/{log_type}"));
    key
}

/// The bytes one published object holds: the `lines` of that console stream in the order they
/// were written, one per line and each terminated — the driver's console output as a reader of
/// the object reads it.
#[must_use]
pub fn driver_log_body(lines: &[String]) -> Vec<u8> {
    let mut text = String::new();
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.into_bytes()
}

/// The server-side encryption this delivery's objects are published under: SSE-KMS under the key
/// the configuration names, resolved against KMS, or the bucket's own default encryption for a
/// configuration naming no key.
///
/// `Err` carries KMS's own sentence for a reference it mints no data key under, which is a write
/// this service cannot make at all — the same resolution a query's result objects take
/// ([`super::query_results::resolved_encryption`]), so a log object and a result object encrypted
/// under one key record that key the same way.
///
/// LOCKING: this takes the KMS store's lock and no other, and no store of this service is held
/// while it asks.
fn published_encryption<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    delivery: &SessionS3LogDelivery,
) -> Result<super::query_results::ResultEncryption, String> {
    let Some(kms_key) = delivery.kms_key.clone() else {
        return Ok(None);
    };
    super::query_results::resolved_encryption(
        engine,
        region,
        Some(&EncryptionConfiguration {
            encryption_option: ENCRYPTION_OPTION_SSE_KMS.to_string(),
            kms_key: Some(kms_key),
        }),
    )
}

/// Publish `stdout` and `stderr` — the lines the session's driver wrote on each console stream —
/// as the objects `delivery` names, and answer the writes the object store RECORDED.
///
/// `calculation_execution_id` names the calculation whose cell wrote the lines, for the output of
/// one calculation of the session, and is `None` for the driver's own output.
///
/// A stream nothing was written on publishes no object: there is nothing in it for a reader to
/// read, and an empty object would report a driver as having logged where it logged nothing.
///
/// Best effort; see this module's header. Call it with NO state guard of this service held.
pub fn publish_driver_output<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    delivery: &SessionS3LogDelivery,
    calculation_execution_id: Option<&str>,
    stdout: &[String],
    stderr: &[String],
) -> Vec<s3_state::notifications::RecordedWrite> {
    let objects: Vec<ResultObject> = [
        (DRIVER_STDOUT_LOG_TYPE, stdout),
        (DRIVER_STDERR_LOG_TYPE, stderr),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .map(|(log_type, lines)| ResultObject {
        uri: format!(
            "s3://{}/{}",
            delivery.bucket,
            driver_log_object_key(delivery, calculation_execution_id, log_type)
        ),
        body: driver_log_body(lines),
        content_type: DRIVER_LOG_CONTENT_TYPE,
    })
    .collect();
    if objects.is_empty() {
        return Vec::new();
    }
    let encryption = match published_encryption(engine, region, delivery) {
        Ok(encryption) => encryption,
        // KMS mints no data key under the reference the configuration named, so there is nothing
        // to encrypt the driver's output with and no object is published — the session itself is
        // unaffected, exactly as a destination that takes no write leaves it.
        Err(refused) => {
            ::tracing::warn!(
                session_id = %delivery.session_id,
                bucket = %delivery.bucket,
                %refused,
                "the key the session's S3 log delivery names encrypts nothing, so its driver's \
                 output was not published",
            );
            return Vec::new();
        }
    };
    super::query_results::write(engine, objects, &encryption)
}

/// Publish the records the driver of `session` writes as the session comes up, once the clock has
/// reached the instant its resources are due.
///
/// A session's driver starts with the session's RESOURCES — "CREATING - The session is being
/// started, including acquiring resources" — so its first output is owed at the instant those
/// resources are ([`SessionRecord::resources_due_at`]) rather than at the instant the start was
/// answered: a client listing the location before then reads a driver that has not come up yet.
/// The wait is this task's, never a caller's.
///
/// Nothing at all happens for a session whose configuration asks for no Amazon S3 delivery.
pub fn publish_driver_start<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session: &SessionRecord,
) {
    let Some(delivery) = session_s3_log_delivery(session) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        // With no async runtime to spawn onto there is nothing to publish the objects on; the
        // session itself is unaffected.
        return;
    };
    let (stdout, stderr) = driver_start_records(session, session.resources_due_at);
    let engine = Arc::clone(engine);
    let publication = Publication::of_request(ctx);
    let region = region.to_string();
    let due_at = session.resources_due_at;
    runtime.spawn(async move {
        if let Ok(waited) = due_at.duration_since(SystemTime::now()) {
            ::tokio::time::sleep(waited).await;
        }
        let recorded = publish_driver_output(
            &*engine,
            &region,
            &delivery,
            None,
            &stdout,
            &stderr,
        );
        publication.publish(&*engine, &recorded);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{MonitoringConfiguration, S3LoggingConfiguration};

    /// A session started in `work_group` whose configuration carries `configured`.
    fn session_with(
        work_group: &str,
        session_id: &str,
        configured: Option<S3LoggingConfiguration>,
    ) -> SessionRecord {
        let mut record = SessionRecord::started(
            session_id.to_string(),
            work_group.to_string(),
            None,
            SystemTime::UNIX_EPOCH,
        );
        record.monitoring_configuration = Some(MonitoringConfiguration {
            s3_logging_configuration: configured,
            ..MonitoringConfiguration::default()
        });
        record
    }

    /// An enabled configuration publishing to `log_location` under `kms_key`.
    fn enabled(log_location: &str, kms_key: Option<&str>) -> S3LoggingConfiguration {
        S3LoggingConfiguration {
            enabled: true,
            kms_key: kms_key.map(str::to_string),
            log_location: Some(log_location.to_string()),
        }
    }

    #[test]
    fn a_configuration_that_enables_delivery_names_its_destination() {
        let session = session_with(
            "analytics",
            "s-1",
            Some(enabled(
                "s3://logs-bucket/spark-logs/",
                Some("arn:aws:kms:us-east-1:000000000000:key/abc"),
            )),
        );
        let delivery = session_s3_log_delivery(&session)
            .expect("an enabled configuration naming a location is a destination");
        assert_eq!(
            (
                delivery.bucket.as_str(),
                delivery.key_prefix.as_str(),
                delivery.kms_key.as_deref()
            ),
            (
                "logs-bucket",
                "spark-logs",
                Some("arn:aws:kms:us-east-1:000000000000:key/abc")
            ),
            "the destination is the one the configuration names, got {delivery:?}"
        );
    }

    #[test]
    fn delivery_that_is_not_asked_for_names_nothing() {
        for (case, configured) in [
            (
                "enabled false",
                Some(S3LoggingConfiguration {
                    enabled: false,
                    kms_key: None,
                    log_location: Some("s3://logs-bucket/spark-logs/".to_string()),
                }),
            ),
            (
                "no location",
                Some(S3LoggingConfiguration {
                    enabled: true,
                    kms_key: None,
                    log_location: None,
                }),
            ),
            (
                "a location naming no bucket",
                Some(enabled("s3:///spark-logs/", None)),
            ),
            ("no configuration at all", None),
        ] {
            let session = session_with("analytics", "s-1", configured);
            let delivery = session_s3_log_delivery(&session);
            assert!(
                delivery.is_none(),
                "case {case:?}: expected no destination, got {delivery:?}"
            );
        }
    }

    #[test]
    fn an_object_is_keyed_by_the_session_and_its_stream() {
        let session = session_with("analytics", "s-1", Some(enabled("s3://logs/pre/fix/", None)));
        let delivery = session_s3_log_delivery(&session).expect("a destination");
        assert_eq!(
            driver_log_object_key(&delivery, None, DRIVER_STDOUT_LOG_TYPE),
            "pre/fix/workgroups/analytics/sessions/s-1/SPARK_DRIVER/stdout",
            "the driver's own output is keyed under the session"
        );
        assert_eq!(
            driver_log_object_key(&delivery, Some("calc-1"), DRIVER_STDERR_LOG_TYPE),
            "pre/fix/workgroups/analytics/sessions/s-1/calculations/calc-1/SPARK_DRIVER/stderr",
            "a calculation's output is keyed under the calculation"
        );
    }

    #[test]
    fn a_location_naming_the_bucket_alone_is_keyed_from_the_workgroup() {
        let session = session_with("analytics", "s-1", Some(enabled("s3://logs", None)));
        let delivery = session_s3_log_delivery(&session).expect("a destination");
        assert_eq!(
            driver_log_object_key(&delivery, None, DRIVER_STDOUT_LOG_TYPE),
            "workgroups/analytics/sessions/s-1/SPARK_DRIVER/stdout",
            "a bare bucket carries no prefix segment"
        );
    }

    #[test]
    fn an_object_holds_the_lines_one_per_line() {
        assert_eq!(
            driver_log_body(&["first".to_string(), "second".to_string()]),
            b"first\nsecond\n".to_vec(),
            "every line is terminated"
        );
        assert!(
            driver_log_body(&[]).is_empty(),
            "no line is no body at all"
        );
    }
}
