// SPDX-License-Identifier: CC0-1.0

//! The report a finished plan execution GENERATES, and its delivery into the bucket the
//! plan's `reportConfiguration` names.
//!
//! `ReportConfiguration` is "Configuration for automatic report generation for plan
//! executions. When configured, Region switch automatically generates a report after each
//! plan execution that includes execution events, plan configuration, and CloudWatch alarm
//! states."
//! (`smithy_query(query="shape", shape="ReportConfiguration", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! so the report is generated when an execution ENDS, once per execution, and only for a
//! plan that configures one. `GeneratedReportDetails` then reports where it went or why it
//! could not be written (`@length(0..1)` — one report per execution).
//!
//! Generating it is WRITING it: the only output destination the model declares is
//! `s3Configuration`, so the report is an object in the caller's own bucket, delivered
//! through this emulator's own Amazon S3 over the in-process transport
//! ([`::service_common::s3_client`]) exactly as any other emulated service delivers one. The
//! Region that hop is addressed in is read under the Region grammar every model states for
//! the field ([`::service_common::arn::region_label`]) rather than as arbitrary text, so no
//! part of a caller's request becomes a destination. Nothing claims an object the object store did not take: the `s3ObjectKey` a caller reads
//! back is the key of an object Amazon S3 answered that it stored, a refusal is reported as
//! the modelled `FailedReportOutput` for what the store answered, and a call NOTHING
//! answered (an assembly with no object store in it) establishes nothing, so no report is
//! recorded for it at all.
//!
//! The document carries what this service holds about the run — the plan's configuration as
//! stored, the execution and its step states, and the execution's own event timeline — and,
//! for each alarm the plan associates, the STATE Amazon CloudWatch holds for that alarm,
//! read when the report is generated ([`super::alarm_states`]), which is the third item the
//! sentence above names. An alarm's `externalId` is a secret key the configuration carries,
//! so it is never written into an object.

use ::aws_smithy_types::date_time::Format;
use ::aws_smithy_types::error::display::DisplayErrorContext;
use ::serde_json::{json, Value};
use ::service_common::s3_object_read::ObjectRead;
use ::smithy_server_runtime::EmbeddedEmulator;

use super::alarm_states::{AlarmState, AlarmStates};
use super::*;
use crate::ops::types::{
    FailedReportOutput, GeneratedReport, ReportConfiguration, ReportOutput,
    ReportOutputConfiguration, S3ReportOutput,
};

/// The `FailedReportErrorCode` for a plan whose report configuration names no place a
/// report can be delivered to, from the model's own enum
/// (`smithy_query(query="shape", shape="FailedReportErrorCode", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `insufficientPermissions | invalidResource | configurationError`).
const CONFIGURATION_ERROR: &str = "configurationError";

/// The `FailedReportErrorCode` for a destination the object store answered that it holds
/// nothing under: the configuration names a resource that is not there.
const INVALID_RESOURCE: &str = "invalidResource";

/// The `FailedReportErrorCode` for a destination the object store answered the write of is
/// not permitted — which is also what it answers when the bucket is not owned by the account
/// `bucketOwner` expects.
const INSUFFICIENT_PERMISSIONS: &str = "insufficientPermissions";

/// The media type the report object is stored under: it is a PDF document
/// ([`super::execution_report_pdf`]).
const REPORT_MEDIA_TYPE: &str = "application/pdf";

/// What every execution report's object name begins with, after the configured prefix.
const REPORT_NAME_PREFIX: &str = "ExecutionReport-";

/// The extension the report object's name ends in: the document is a PDF.
const REPORT_EXTENSION: &str = ".pdf";

/// What separates a plan ARN's resource segment from the plan id inside it
/// (`arn:aws:arc-region-switch::<account>:plan/<name>:<suffix>`, as `PlanArn`'s pattern
/// spells it), which is where the report's name reads the plan id from.
const PLAN_ARN_RESOURCE_PREFIX: &str = ":plan/";

/// The optional scheme a `bucketPath` may spell the bucket with
/// (`S3ReportOutputConfiguration$bucketPath` is `^(?:s3://)?[a-z0-9][a-z0-9-]{1,61}[a-z0-9](?:/[^/ ][^/]*)*/?$`,
/// documented "The S3 bucket name and optional prefix where reports are stored. Format:
/// bucket-name or bucket-name/prefix").
const S3_SCHEME_PREFIX: &str = "s3://";

/// The report of ONE finished execution, waiting to be written.
///
/// Queued by [`ComAmazonawsArcregionswitchArcregionswitchState::finish_execution`], which
/// holds the store lock and so cannot write anything itself, and drained by
/// [`settle_due`] — the one entry point every handler settles through. The document is built
/// from the FINISHED record under that lock, so what the object carries is what the
/// execution came to.
#[derive(Debug, Clone)]
pub struct PendingReport {
    /// The execution the report is of, as `(plan ARN, executionId)`.
    pub key: (String, String),
    /// The Region the object store is addressed in: the Region the execution ran in.
    region: String,
    /// Where the plan's configuration says the report goes.
    destination: Destination,
    /// The report document as the FINISHED record determines it, with every associated
    /// alarm's `state` still the absence of an answer: that one member is not in this
    /// service's store, and is filled in from CloudWatch's own answer when the report is
    /// generated ([`Self::document`]).
    document: Value,
    /// The alarms the plan associates, in the order the document lists them: what the state
    /// of each is read by.
    alarms: Vec<ReportedAlarm>,
}

/// One alarm a plan associates, as the report document carries it.
///
/// `externalId` is "The external ID (secret key) for the configuration", so it is not among
/// these members: a secret a caller configured is never written into an object.
#[derive(Debug, Clone)]
struct ReportedAlarm {
    /// The name the plan associates the alarm under — the key of `associatedAlarms`.
    name: String,
    /// "The resource identifier for alarms that you associate with a plan"
    /// (`AssociatedAlarm$resourceIdentifier`), which is what the alarm's state is read by.
    resource_identifier: String,
    /// The `AlarmType` the plan associates it as: `applicationHealth` or `trigger`.
    alarm_type: String,
    /// The role the alarm is read as when it belongs to another account.
    cross_account_role: Option<String>,
}

/// Where one report is to be delivered, resolved from the plan's `reportConfiguration`.
#[derive(Debug, Clone)]
enum Destination {
    /// The bucket, the key under it, and the account `bucketOwner` expects to own the
    /// bucket — "Required to ensure the bucket is still owned by the same expected owner at
    /// generation time", which is what the write states it with.
    Object {
        bucket: String,
        key: String,
        owner: Option<String>,
    },
    /// The configuration names no place a report can go, and this says what is missing.
    Unusable(String),
}

impl Destination {
    /// What a destination that cannot be written to reports, before anything is asked of the
    /// object store; `None` for one that can be written to, which the store itself answers
    /// for.
    fn refusal(&self) -> Option<ReportOutput> {
        match self {
            Self::Unusable(why) => Some(failed_output(Some(CONFIGURATION_ERROR), why.clone())),
            Self::Object { .. } => None,
        }
    }
}

impl PendingReport {
    /// The report `execution` has generated, or `None` when the plan version it ran
    /// configures no report generation at all — nothing is generated for a plan that asked
    /// for none.
    ///
    /// The plan is the one the record PINNED at its start ([`StoredExecution::plan`]), not
    /// the plan record as it now stands: the report is of one run, so the configuration it
    /// carries, the alarms it reads and the destination it goes to are the ones that run
    /// had, whatever has been written to the plan since.
    #[must_use]
    pub fn of(execution: &StoredExecution) -> Option<Self> {
        let plan = &execution.plan;
        let configuration = plan.report_configuration.as_ref()?;
        let alarms = associated_alarms(plan);
        Some(Self {
            key: (execution.plan_arn.clone(), execution.execution_id.clone()),
            region: execution.execution_region.clone(),
            destination: destination_of(configuration, plan, execution),
            document: report_document(plan, execution, &alarms),
            alarms,
        })
    }

    /// The bytes the report object is stored as: the document the finished record determined,
    /// with the state CloudWatch holds for each alarm the plan associates read into it,
    /// written as the PDF the report is delivered as.
    ///
    /// The states are read when the report is GENERATED, which is the instant the report is
    /// of; every other member is the record's, so nothing else can move between the
    /// execution's end and the write.
    async fn document(&self, callback: &EmbeddedEmulator) -> Vec<u8> {
        let identifiers: Vec<String> = self
            .alarms
            .iter()
            .map(|alarm| alarm.resource_identifier.clone())
            .collect();
        let states = alarm_states::alarm_states(callback, &self.region, &identifiers).await;
        let mut document = self.document.clone();
        // The slot the document reserves for them, filled in place: the states are the one
        // part of it this service does not answer for itself.
        if let Some(slot) = document
            .get_mut(PLAN_CONFIGURATION)
            .and_then(|configuration| configuration.get_mut(ASSOCIATED_ALARMS))
        {
            *slot = alarm_documents(&self.alarms, &states);
        }
        super::execution_report_pdf::pdf_document(&super::execution_report_pdf::document_lines(
            &document,
        ))
    }

    /// Write the report and report what `generatedReportDetails` carries for it, or `None`
    /// when NOTHING answered the write — there is no object store in this assembly to ask,
    /// so nothing establishes that a report was generated or that it failed.
    ///
    /// Call it with NO store lock held: the write is an in-process call this emulator
    /// serves.
    pub async fn generate(
        &self,
        callback: &EmbeddedEmulator,
        at: SystemTime,
    ) -> Option<GeneratedReport> {
        let output = match &self.destination {
            // Nothing is asked of the object store for a destination that is no destination:
            // the configuration itself is what the report failed on.
            Destination::Unusable(_) => self.destination.refusal(),
            Destination::Object { bucket, key, owner } => {
                let document = self.document(callback).await;
                self.deliver(callback, bucket, key, owner.as_deref(), &document)
                    .await
            }
        }?;
        Some(GeneratedReport {
            // The report is generated when it is written, which is this instant.
            report_generation_time: Some(reported_instant(at)),
            report_output: Some(output),
        })
    }

    /// Put the document into the bucket and read what the object store answered.
    async fn deliver(
        &self,
        callback: &EmbeddedEmulator,
        bucket: &str,
        key: &str,
        owner: Option<&str>,
        document: &[u8],
    ) -> Option<ReportOutput> {
        // The Region ends up in the AUTHORITY of the endpoint this hop is made on, so it is
        // read under the Region grammar every model states for the field rather than as
        // arbitrary text: a value that is not a Region label names no Amazon S3 endpoint, so
        // the write is not made at all rather than addressed at a host read off caller text.
        // Nothing was then attempted, so nothing is claimed about the report either.
        let Some(region) = ::service_common::arn::region_label(&self.region) else {
            ::tracing::warn!(
                region = %self.region,
                "a plan execution ran in no Region in which an object can be written, so its \
                 report was not delivered"
            );
            return None;
        };
        // The ONE shared construction of this hop, so the report is delivered exactly as
        // every other emulated service delivers an object. The endpoint it carries is
        // addressing for the emulator's own transport, not a host anything connects to.
        let mut write = ::service_common::s3_client::s3_client(callback, region)
            .put_object()
            .bucket(bucket)
            .key(key)
            .content_type(REPORT_MEDIA_TYPE)
            .body(::aws_sdk_s3::primitives::ByteStream::from(
                document.to_vec(),
            ));
        if let Some(owner) = owner {
            write = write.expected_bucket_owner(owner);
        }
        let answered = match write.send().await {
            Ok(_) => {
                return Some(ReportOutput::s3ReportOutput(S3ReportOutput {
                    // The location the object store took the report at, as the full S3 URI
                    // of the object: the bucket it went to is part of where the report IS,
                    // so a caller reading this member reaches the object with it.
                    s3_object_key: Some(object_uri(bucket, key)),
                }))
            }
            Err(error) => error,
        };
        // What the store ANSWERED decides which failure this is, read by the one
        // classification every service of this tree reads an object store's refusal by.
        let why = format!(
            "The execution report could not be written to {bucket}/{key}: {}",
            DisplayErrorContext(&answered)
        );
        match ::service_common::s3_object_read::answered_refusal(&answered) {
            ObjectRead::Absent => Some(failed_output(Some(INVALID_RESOURCE), why)),
            ObjectRead::Denied => Some(failed_output(Some(INSUFFICIENT_PERMISSIONS), why)),
            // The store answered something this service cannot place among the three codes
            // the model declares, so the failure names none: `errorCode` is optional, and a
            // code invented for it would say something the answer did not.
            ObjectRead::Unreadable => Some(failed_output(None, why)),
            // Nothing answered: there is no object store to ask, or the call could not be
            // dispatched. That establishes nothing about the report, so none is recorded.
            ObjectRead::Unanswered | ObjectRead::Served(_) => {
                ::tracing::warn!(
                    bucket = %bucket,
                    key = %key,
                    error = %DisplayErrorContext(&answered),
                    "a plan execution's report could not be delivered, and the object store \
                     answered nothing about it"
                );
                None
            }
        }
    }
}

/// The modelled `FailedReportOutput` for a report that was not written, naming `code` when
/// the failure is one of the codes the model declares.
fn failed_output(code: Option<&str>, message: String) -> ReportOutput {
    ReportOutput::failedReportOutput(FailedReportOutput {
        error_code: code.map(str::to_string),
        error_message: Some(message),
    })
}

/// Where `configuration` sends the report of `execution`.
fn destination_of(
    configuration: &ReportConfiguration,
    plan: &Plan,
    execution: &StoredExecution,
) -> Destination {
    // `reportOutput` is `@length(1..1)`, so a configuration that carries one carries exactly
    // one destination; one that carries none names nowhere for a report to go.
    let configured = configuration
        .report_output
        .as_deref()
        .unwrap_or_default()
        .first();
    let Some(ReportOutputConfiguration::s3Configuration(s3)) = configured else {
        return Destination::Unusable(
            "The plan's report configuration names no output destination for the execution \
             report."
                .to_string(),
        );
    };
    let Some((bucket, prefix)) = s3.bucket_path.as_deref().and_then(bucket_and_prefix) else {
        return Destination::Unusable(
            "The plan's report configuration names no Amazon S3 bucket to store the execution \
             report in."
                .to_string(),
        );
    };
    Destination::Object {
        bucket,
        key: report_object_key(&prefix, plan, execution),
        owner: s3.bucket_owner.clone(),
    }
}

/// The URI an object the store took is reported at: the bucket and the key it is held
/// under, in the one spelling an S3 location is written in.
fn object_uri(bucket: &str, key: &str) -> String {
    format!("{S3_SCHEME_PREFIX}{bucket}/{key}")
}

/// The key one execution's report is delivered under, below the configured prefix.
///
/// The name states WHOSE report it is, so one bucket can hold the reports of every plan of
/// every account that writes into it: the account the plan belongs to, the plan id its ARN
/// carries after its resource segment, and the execution's own id — whose Region and id are
/// separated by a `/` ([`super::execution_id`]), which is a key separator, so it is carried
/// as a hyphen and the whole name stays one object. The instant the run ended closes the
/// name, so a key names one report of one execution.
fn report_object_key(prefix: &str, plan: &Plan, execution: &StoredExecution) -> String {
    let account = &plan.owner;
    let plan_id = plan_id(&execution.plan_arn);
    let run = execution.execution_id.replace('/', "-");
    let ended = name_stamp(execution.end_time.or(Some(execution.start_time)));
    format!("{prefix}{REPORT_NAME_PREFIX}{account}-{plan_id}-{run}-{ended}{REPORT_EXTENSION}")
}

/// The plan id a plan ARN carries: everything after its resource segment
/// (`…:plan/<name>:<suffix>`), which is the name and the suffix that together address one
/// plan. A value carrying no such segment is all id, so nothing of it is dropped from the
/// name.
fn plan_id(plan_arn: &str) -> &str {
    plan_arn
        .split_once(PLAN_ARN_RESOURCE_PREFIX)
        .map_or(plan_arn, |(_, plan_id)| plan_id)
}

/// One instant as an object name carries it: the RFC 3339 rendering of the timestamp the API
/// reports, with the punctuation a date and a time are spelled with left out so the name is
/// one word.
fn name_stamp(at: Option<DateTime>) -> String {
    at.and_then(|at| at.fmt(Format::DateTime).ok())
        .unwrap_or_default()
        .replace([':', '-'], "")
}

/// The bucket a `bucketPath` names and the key prefix under it — ending in `/` when there
/// is one, so a key is the prefix followed by the rest — or `None` when it names no bucket
/// Amazon S3 could hold one under.
///
/// "Format: bucket-name or bucket-name/prefix", optionally spelled `s3://bucket-name/prefix`:
/// the first segment is the bucket and everything after it is the prefix. The bucket NAME is
/// read by the one shared rule for what Amazon S3 holds a bucket under
/// ([`::service_common::s3_bucket_name::is_well_formed`]) rather than by a check written
/// here.
fn bucket_and_prefix(bucket_path: &str) -> Option<(String, String)> {
    let path = bucket_path.trim();
    let path = path.strip_prefix(S3_SCHEME_PREFIX).unwrap_or(path);
    let (bucket, prefix) = match path.split_once('/') {
        Some((bucket, prefix)) => (bucket, prefix),
        None => (path, ""),
    };
    if !::service_common::s3_bucket_name::is_well_formed(bucket) {
        return None;
    }
    let prefix = prefix.trim_matches('/');
    let prefix = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };
    Some((bucket.to_string(), prefix))
}

/// The report document for one finished execution: the plan's configuration as stored, the
/// execution and its steps, and the execution's own event timeline.
///
/// The alarms are rendered through the one renderer [`PendingReport::document`] re-renders
/// them with CloudWatch's answer, so the member set of an `associatedAlarms` entry cannot
/// differ between the two.
fn report_document(plan: &Plan, execution: &StoredExecution, alarms: &[ReportedAlarm]) -> Value {
    json!({
        "planArn": execution.plan_arn,
        "planName": plan.name,
        "planVersion": execution.plan_version,
        "executionId": execution.execution_id,
        "execution": {
            "executionState": execution.execution_state,
            "executionAction": execution.action,
            "executionRegion": execution.execution_region,
            "mode": execution.mode,
            "comment": execution.comment,
            "startTime": instant(Some(execution.start_time)),
            "endTime": instant(execution.end_time),
            "actualRecoveryTime": execution.actual_recovery_time(),
            "steps": execution
                .step_states
                .iter()
                .map(|step| json!({
                    "name": step.name,
                    "status": step.status,
                    "startTime": instant(step.start_time),
                    "endTime": instant(step.end_time),
                    "mode": step.step_mode,
                }))
                .collect::<Vec<Value>>(),
        },
        "planConfiguration": {
            "regions": plan.regions,
            "recoveryApproach": plan.recovery_approach,
            "primaryRegion": plan.primary_region,
            "executionRole": plan.execution_role,
            "recoveryTimeObjectiveMinutes": plan.recovery_time_objective_minutes,
            "associatedAlarms": alarm_documents(alarms, &AlarmStates::new()),
            "workflows": plan
                .workflows
                .iter()
                .map(|workflow| json!({
                    "workflowTargetAction": workflow.workflow_target_action,
                    "workflowTargetRegion": workflow.workflow_target_region,
                    "workflowDescription": workflow.workflow_description,
                    "steps": workflow
                        .steps
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .map(|step| json!({
                            "name": step.name,
                            "executionBlockType": step.execution_block_type,
                        }))
                        .collect::<Vec<Value>>(),
                }))
                .collect::<Vec<Value>>(),
        },
        "events": execution
            .events
            .iter()
            .map(|event| json!({
                "eventId": event.event_id,
                "timestamp": instant(event.timestamp),
                "type": event.r#type,
                "stepName": event.step_name,
                "description": event.description,
                "error": event.error,
            }))
            .collect::<Vec<Value>>(),
    })
}

/// The member of the document the plan's configuration is written under, and the member of
/// THAT the alarms the plan associates are written under: the one slot whose content is not
/// this service's own to answer for.
const PLAN_CONFIGURATION: &str = "planConfiguration";
const ASSOCIATED_ALARMS: &str = "associatedAlarms";

/// The alarms the plan associates, by alarm name in ascending order so one execution's
/// report is one document however the map is iterated.
fn associated_alarms(plan: &Plan) -> Vec<ReportedAlarm> {
    let alarms = plan.associated_alarms.iter().flatten();
    let mut named: Vec<(&String, &crate::ops::types::AssociatedAlarm)> = alarms.collect();
    named.sort_by_key(|(name, _)| *name);
    named
        .into_iter()
        .map(|(name, alarm)| ReportedAlarm {
            name: name.clone(),
            resource_identifier: alarm.resource_identifier.clone(),
            alarm_type: alarm.alarm_type.clone(),
            cross_account_role: alarm.cross_account_role.clone(),
        })
        .collect()
}

/// The `associatedAlarms` of the document: each alarm as the plan associates it, together
/// with the state CloudWatch answered for it — `null` for an alarm nothing answered about,
/// which is the absence of an answer rather than a state.
fn alarm_documents(alarms: &[ReportedAlarm], states: &AlarmStates) -> Value {
    Value::Array(
        alarms
            .iter()
            .map(|alarm| {
                json!({
                    "name": alarm.name,
                    "resourceIdentifier": alarm.resource_identifier,
                    "alarmType": alarm.alarm_type,
                    "crossAccountRole": alarm.cross_account_role,
                    "state": alarm_state_document(states.get(&alarm.resource_identifier)),
                })
            })
            .collect(),
    )
}

/// One alarm's state as the document carries it, from the members CloudWatch reports it with.
fn alarm_state_document(state: Option<&AlarmState>) -> Value {
    state.map_or(Value::Null, |state| {
        json!({
            "stateValue": state.state_value,
            "stateReason": state.state_reason,
            "stateUpdatedTimestamp": instant(state.state_updated_timestamp),
        })
    })
}

/// One recorded instant as the document carries it: the RFC 3339 rendering of the timestamp
/// the API reports, or null for an instant the record does not carry.
fn instant(at: Option<DateTime>) -> Value {
    at.and_then(|at| at.fmt(Format::DateTime).ok())
        .map_or(Value::Null, Value::String)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the bucket-path table: the case, the `bucketPath`, and the bucket and the
    /// key prefix it names.
    type PathCase = (
        &'static str,
        &'static str,
        Option<(&'static str, &'static str)>,
    );

    /// One row of the destination table: the case, the plan's `reportConfiguration`, and the
    /// `FailedReportErrorCode` the report it generates fails with — the outer `Option` being
    /// whether a report is generated at all.
    type DestinationCase = (
        &'static str,
        Option<ReportConfiguration>,
        Option<Option<&'static str>>,
    );

    /// RULE: a `bucketPath` names the bucket in its first segment and the key prefix in the
    /// rest, with or without the `s3://` scheme; one whose first segment is no bucket name
    /// names no destination.
    #[test]
    fn a_bucket_path_names_its_bucket_and_prefix() {
        // The rows differ along what the rule generalises over: the scheme, the presence,
        // depth and trailing slash of a prefix, and the forms that name no bucket at all.
        let cases: [PathCase; 11] = [
            ("the bucket alone", "reports-bucket", Some(("reports-bucket", ""))),
            ("the bucket with a scheme", "s3://reports-bucket", Some(("reports-bucket", ""))),
            ("a trailing slash", "reports-bucket/", Some(("reports-bucket", ""))),
            (
                "one prefix segment",
                "reports-bucket/region-switch",
                Some(("reports-bucket", "region-switch/")),
            ),
            (
                "one prefix segment with a scheme",
                "s3://reports-bucket/region-switch",
                Some(("reports-bucket", "region-switch/")),
            ),
            (
                "a deep prefix",
                "reports-bucket/reports/region-switch/2026",
                Some(("reports-bucket", "reports/region-switch/2026/")),
            ),
            (
                "a deep prefix with a trailing slash",
                "reports-bucket/reports/region-switch/",
                Some(("reports-bucket", "reports/region-switch/")),
            ),
            ("surrounding whitespace", "  reports-bucket/x  ", Some(("reports-bucket", "x/"))),
            ("nothing at all", "", None),
            ("a name no bucket is held under", "Reports_Bucket/x", None),
            ("a scheme and nothing else", "s3://", None),
        ];
        for (case, bucket_path, expected) in cases {
            let resolved = bucket_and_prefix(bucket_path);
            let resolved = resolved
                .as_ref()
                .map(|(bucket, prefix)| (bucket.as_str(), prefix.as_str()));
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?} from {bucket_path:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: a plan that configures no report generates none, and one whose configuration
    /// names no usable destination reports `configurationError` rather than an object key.
    #[test]
    fn a_configuration_with_nowhere_to_write_is_a_configuration_error() {
        // The rows differ along which part of the destination is missing.
        let cases: [DestinationCase; 5] = [
            ("no report configured at all", None, None),
            (
                "a configuration with no output",
                Some(ReportConfiguration { report_output: None }),
                Some(Some(CONFIGURATION_ERROR)),
            ),
            (
                "a configuration with an empty output list",
                Some(ReportConfiguration {
                    report_output: Some(Vec::new()),
                }),
                Some(Some(CONFIGURATION_ERROR)),
            ),
            (
                "an S3 destination with no bucket path",
                Some(s3_configuration(None, None)),
                Some(Some(CONFIGURATION_ERROR)),
            ),
            (
                "an S3 destination whose bucket path names no bucket",
                Some(s3_configuration(Some("Not A Bucket"), None)),
                Some(Some(CONFIGURATION_ERROR)),
            ),
        ];
        for (case, configuration, expected) in cases {
            let plan = plan_with(configuration);
            let execution = execution_of("us-west-2/0123456789abcdef", &plan);
            let pending = PendingReport::of(&execution);
            let reported = pending
                .as_ref()
                .map(|pending| pending.destination.refusal());
            match (reported, expected) {
                (None, None) => {}
                (Some(Some(ReportOutput::failedReportOutput(failed))), Some(expected)) => {
                    assert_eq!(
                        failed.error_code.as_deref(),
                        expected,
                        "case {case:?}: expected error code {expected:?}, got {failed:?}"
                    );
                    assert!(
                        failed
                            .error_message
                            .as_deref()
                            .is_some_and(|message| !message.is_empty()),
                        "case {case:?}: a failed report names why it failed, got {failed:?}"
                    );
                }
                (reported, expected) => panic!(
                    "case {case:?}: expected a report failing with {expected:?}, got \
                     {reported:?}"
                ),
            }
        }
    }

    /// RULE: the object key a usable destination resolves to is the configured prefix
    /// followed by a name stating whose report it is — the account, the plan id the ARN
    /// carries and the execution id, with its key separator carried as a hyphen — and the
    /// PDF extension, so two executions of one plan never write one object.
    #[test]
    fn the_object_key_names_the_account_the_plan_and_the_execution() {
        let plan = plan_with(Some(s3_configuration(
            Some("reports-bucket/region-switch"),
            Some("000000000000"),
        )));
        let keys: Vec<String> = ["us-west-2/0123456789abcdef", "us-east-1/fedcba9876543210"]
            .into_iter()
            .map(|execution_id| {
                let pending = PendingReport::of(&execution_of(execution_id, &plan))
                    .expect("a configured plan generates a report");
                match pending.destination {
                    Destination::Object { bucket, key, owner } => {
                        assert_eq!(
                            bucket, "reports-bucket",
                            "expected the configured bucket, got {bucket:?}"
                        );
                        assert_eq!(
                            owner.as_deref(),
                            Some("000000000000"),
                            "expected the configured bucket owner, got {owner:?}"
                        );
                        // The URI a caller reads the report back at names the bucket too.
                        let uri = object_uri(&bucket, &key);
                        assert_eq!(
                            uri,
                            format!("s3://reports-bucket/{key}"),
                            "expected the key reported as an s3 URI, got {uri:?}"
                        );
                        key
                    }
                    other => panic!("expected a usable destination, got {other:?}"),
                }
            })
            .collect();
        assert_eq!(
            keys,
            vec![
                "region-switch/ExecutionReport-000000000000-Switch:abc123-us-west-2-\
                 0123456789abcdef-20231114T221322Z.pdf"
                    .to_string(),
                "region-switch/ExecutionReport-000000000000-Switch:abc123-us-east-1-\
                 fedcba9876543210-20231114T221322Z.pdf"
                    .to_string(),
            ],
            "expected one key per execution under the configured prefix, got {keys:?}"
        );
    }

    /// RULE: the plan id in a report's name is what the plan ARN carries after its resource
    /// segment; a value that is no plan ARN is all id, so nothing of it is dropped.
    #[test]
    fn the_name_carries_the_plan_id_the_arn_carries() {
        let cases = [
            (
                "a plan ARN",
                "arn:aws:arc-region-switch::000000000000:plan/Switch:abc123",
                "Switch:abc123",
            ),
            (
                "a plan ARN in another partition",
                "arn:aws-us-gov:arc-region-switch::000000000000:plan/orders-eu:zz9900",
                "orders-eu:zz9900",
            ),
            ("a value that is no ARN", "Switch", "Switch"),
        ];
        for (case, plan_arn, expected) in cases {
            let read = plan_id(plan_arn);
            assert_eq!(
                read, expected,
                "case {case:?}: expected the plan id {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the document is built from the record, so it carries the execution's own state,
    /// its steps and its events — and never an alarm's secret external id.
    #[test]
    fn the_document_carries_what_the_record_holds() {
        let mut plan = plan_with(Some(s3_configuration(Some("reports-bucket"), None)));
        plan.plan.associated_alarms = Some(::std::collections::HashMap::from([(
            "health".to_string(),
            crate::ops::types::AssociatedAlarm {
                resource_identifier: "arn:aws:cloudwatch:us-west-2:000000000000:alarm:health"
                    .to_string(),
                alarm_type: "applicationHealth".to_string(),
                external_id: Some("a-secret-external-id".to_string()),
                cross_account_role: None,
            },
        )]));
        let execution = execution_of("us-west-2/0123456789abcdef", &plan);
        let alarms = associated_alarms(&execution.plan);
        let document = report_document(&execution.plan, &execution, &alarms);
        for (pointer, expected) in [
            ("/planName", json!("Switch")),
            ("/executionId", json!("us-west-2/0123456789abcdef")),
            ("/execution/executionState", json!(COMPLETED)),
            ("/execution/actualRecoveryTime", json!("PT2S")),
            ("/planConfiguration/associatedAlarms/0/alarmType", json!("applicationHealth")),
            (
                "/planConfiguration/associatedAlarms/0/resourceIdentifier",
                json!("arn:aws:cloudwatch:us-west-2:000000000000:alarm:health"),
            ),
            // Nothing has been asked of CloudWatch yet, so the state is the absence of an
            // answer rather than a state.
            ("/planConfiguration/associatedAlarms/0/state", Value::Null),
        ] {
            let found = document.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                found, expected,
                "expected {pointer} to be {expected}, got {found} in {document}"
            );
        }
        let rendered = document.to_string();
        assert!(
            !rendered.contains("a-secret-external-id"),
            "expected no alarm secret in the report document, got {rendered}"
        );
    }

    /// RULE: each associated alarm carries the state CloudWatch holds for the alarm its
    /// `resourceIdentifier` names, and an alarm nothing answered about carries none.
    #[test]
    fn each_associated_alarm_carries_the_state_read_for_it() {
        let identifier = "arn:aws:cloudwatch:us-west-2:000000000000:alarm:health";
        let alarms = vec![
            ReportedAlarm {
                name: "health".to_string(),
                resource_identifier: identifier.to_string(),
                alarm_type: "applicationHealth".to_string(),
                cross_account_role: None,
            },
            ReportedAlarm {
                name: "unheld".to_string(),
                resource_identifier: "no-such-alarm".to_string(),
                alarm_type: "trigger".to_string(),
                cross_account_role: None,
            },
        ];
        // The states CloudWatch answered for the alarms the plan associates: one it holds,
        // and nothing at all for the other.
        let mut states = AlarmStates::new();
        states.insert(
            identifier.to_string(),
            AlarmState {
                state_value: Some("ALARM".to_string()),
                state_reason: Some("Threshold Crossed".to_string()),
                state_updated_timestamp: Some(DateTime::from_secs(1_700_000_001)),
            },
        );
        let rendered = alarm_documents(&alarms, &states);
        for (case, pointer, expected) in [
            (
                "the alarm CloudWatch answered for",
                "/0/state/stateValue",
                json!("ALARM"),
            ),
            (
                "its reason",
                "/0/state/stateReason",
                json!("Threshold Crossed"),
            ),
            (
                "when its state was last updated",
                "/0/state/stateUpdatedTimestamp",
                json!("2023-11-14T22:13:21Z"),
            ),
            (
                "the alarm nothing answered about",
                "/1/state",
                Value::Null,
            ),
            (
                "which is still reported as the plan associates it",
                "/1/alarmType",
                json!("trigger"),
            ),
        ] {
            let found = rendered.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                found, expected,
                "case {case:?}: expected {pointer} to be {expected}, got {found} in {rendered}"
            );
        }
    }

    /// A plan carrying `configuration`, with everything else a stored plan holds.
    fn plan_with(configuration: Option<ReportConfiguration>) -> StoredPlan {
        StoredPlan {
            plan: crate::ops::types::Plan {
                arn: "arn:aws:arc-region-switch::000000000000:plan/Switch:abc123".to_string(),
                name: "Switch".to_string(),
                owner: "000000000000".to_string(),
                regions: vec!["us-east-1".to_string(), "us-west-2".to_string()],
                recovery_approach: "activePassive".to_string(),
                execution_role: "arn:aws:iam::000000000000:role/Switch".to_string(),
                report_configuration: configuration,
                ..crate::ops::types::Plan::default()
            },
            revision: 1,
            tags: BTreeMap::new(),
            executions: Vec::new(),
            active_execution: None,
        }
    }

    /// A `reportConfiguration` naming one Amazon S3 destination.
    fn s3_configuration(
        bucket_path: Option<&str>,
        bucket_owner: Option<&str>,
    ) -> ReportConfiguration {
        ReportConfiguration {
            report_output: Some(vec![ReportOutputConfiguration::s3Configuration(
                crate::ops::types::S3ReportOutputConfiguration {
                    bucket_path: bucket_path.map(str::to_string),
                    bucket_owner: bucket_owner.map(str::to_string),
                },
            )]),
        }
    }

    /// A finished execution that took two seconds, pinned to `plan` as a start pins the
    /// plan version it runs.
    fn execution_of(execution_id: &str, plan: &StoredPlan) -> StoredExecution {
        let started = DateTime::from_millis(1_700_000_000_000);
        StoredExecution {
            plan_arn: "arn:aws:arc-region-switch::000000000000:plan/Switch:abc123".to_string(),
            execution_id: execution_id.to_string(),
            sequence: 1,
            plan_version: plan.version(),
            plan: plan.as_plan(),
            comment: None,
            mode: MODE_GRACEFUL.to_string(),
            action: "activate".to_string(),
            execution_state: COMPLETED.to_string(),
            execution_region: "us-west-2".to_string(),
            activate_region: Some("us-west-2".to_string()),
            deactivate_region: Some("us-east-1".to_string()),
            recovery_execution_id: None,
            start_time: started,
            end_time: Some(DateTime::from_millis(1_700_000_002_000)),
            updated_at: started,
            step_states: Vec::new(),
            planned_steps: Vec::new(),
            events: Vec::new(),
            events_evicted: 0,
            outcome_due_at: None,
            resumes_to: None,
            owed_on_resume: None,
            generated_report: None,
            report_requested: false,
        }
    }
}
