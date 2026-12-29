// SPDX-License-Identifier: CC0-1.0

//! The lifecycle events a transformer job PUBLISHES onto the account's default event bus.
//!
//! A job is not only a record `GetTransformerJob` reports: each document it transformed, each
//! transformation it could not perform and each acknowledgment it generated is announced on
//! the account's default event bus, with no opt-in and no subscription, under the `source`
//! this service owns ([`EVENT_SOURCE`]) and the `detail-type` of what happened — so a rule
//! whose pattern pins that pair is delivered the job's outcome and a workflow reacting to
//! EDI processing (picking the transformed output up, routing a failure, collecting the
//! acknowledgments) fires without polling the control plane.
//!
//! The `resources` of an announcement are the resources it is ABOUT — the transformer that
//! ran the job, and the partnership the file was traded under when a partnership is what
//! drove the run — so a rule narrowed to one transformer or one partner receives only that
//! one's announcements.
//!
//! The members of a `detail` are named as this service's own EventBridge documentation names
//! them (<https://docs.aws.amazon.com/b2bi/latest/userguide/eventbridge.html>): the
//! hyphenated attribute names [`DETAIL_JOB_ID`], [`DETAIL_INPUT_FILE`] and the rest below,
//! each file given as its bucket, its object key and the number of bytes it holds
//! ([`FileAttributes`]) — not as the API model spells its own members, which an event does
//! not reuse. A consumer's rule matches on those names, so they are part of the contract.
//!
//! One envelope per OUTCOME, not per call: a transformer that splits its input by
//! transaction set writes one output document per transaction set, so it announces one
//! completion per transaction set, each naming the file it wrote and WHICH split it is
//! ([`Split`]); a job that could not transform its input announces the FAILURE and no
//! completion at all; and a job that generated an acknowledgment announces that file too.
//! Every value an envelope carries is read off the job record this service persisted and the
//! files it really wrote, so an announcement cannot describe work that did not happen.
//!
//! The publication is made by the call (or the ingestion) that ran the job, with NO store
//! guard held: it reaches EventBridge's own handler, which matches the event against the
//! account's rules and delivers it to each of their targets, and a target may call back into
//! this service. EventBridge is reached the way every emulated service reaches another — the
//! AWS SDK over the framework's in-process callback, through the ONE client construction
//! [`service_common::eventbridge_client`] — so nothing here opens a socket, and the only
//! thing the address is built from is the Region the job ran in, so no part of a caller's
//! request is a destination.
//!
//! Publication is BEST EFFORT: an emulator with no EventBridge mounted has nowhere to
//! publish, so a failure is traced and the job's own answer stands.

use crate::ops::types::{EdiType, FormatOptions, S3Location};

/// The `source` of every event Amazon Web Services B2B Data Interchange publishes.
///
/// EventBridge names the publishing service in an event's `source` as `aws.<service>`, and
/// this service's namespace is the one its ARNs carry (`smithy_query(query="service_info")`:
/// `arnNamespace` `b2bi`).
pub(crate) const EVENT_SOURCE: &str = "aws.b2bi";

/// The event bus this service publishes onto: the events an AWS service generates go to the
/// account's default event bus, which is the bus a rule carrying no `EventBusName` is
/// created on.
pub(crate) const DEFAULT_EVENT_BUS: &str = "default";

/// The `detail-type` of one document a job TRANSFORMED, and of a transformation it could not
/// perform.
///
/// The family this service publishes under is `<Noun> <PastParticiple>`, which is how AWS's
/// own schema registry carries this service's acknowledgment event
/// ([`ACKNOWLEDGEMENT_COMPLETED`]); these two name the other outcome a run reaches, the
/// transformation itself, and are the pair a rule written for this service's completions and
/// failures matches.
pub(crate) const TRANSFORMATION_COMPLETED: &str = "Transformation Completed";
pub(crate) const TRANSFORMATION_FAILED: &str = "Transformation Failed";

/// The `detail-type` of one acknowledgment a job GENERATED.
///
/// The one spelling with a source: AWS's schema registry publishes this service's
/// acknowledgment event as `aws.b2bi@AcknowledgementCompleted`, and a registry schema is named
/// after the `detail-type` with its spaces taken out — note that the event spells
/// "Acknowledgement" where the API model spells the member "acknowledgment".
pub(crate) const ACKNOWLEDGEMENT_COMPLETED: &str = "Acknowledgement Completed";

/// The `detail` member naming the job an announcement is about.
pub(crate) const DETAIL_JOB_ID: &str = "transformer-job-id";

/// The `detail` members naming the file a job READ and the file the announcement is about —
/// the document it transformed ([`DETAIL_OUTPUT_FILE`]), or the acknowledgment it generated
/// ([`DETAIL_ACK_FILE`]), which an announcement names as the acknowledgment file it is. A
/// failure names no written file at all, because it wrote none.
pub(crate) const DETAIL_INPUT_FILE: &str = "input-file-s3-attributes";
pub(crate) const DETAIL_OUTPUT_FILE: &str = "output-file-s3-attributes";
pub(crate) const DETAIL_ACK_FILE: &str = "ack-file-s3-attributes";

/// The `detail` members reporting what the transformer's configured validation rules found
/// about the input: the verdict, and the findings themselves for an input that has any.
pub(crate) const DETAIL_VALIDATION_STATUS: &str = "validation-status";
pub(crate) const DETAIL_VALIDATION_MESSAGES: &str = "validation-messages";

/// The `detail` member describing WHICH split of the input file a completion is about, for a
/// run that split its input by transaction set ([`Split`]).
pub(crate) const DETAIL_SPLIT: &str = "split-attributes";

/// The `detail` member reporting that the acknowledgments the input file is answered with
/// were generated, the member naming WHICH acknowledgment document one announcement is about,
/// and the member reporting whether that document acknowledges an error in what it answers.
pub(crate) const DETAIL_ACK_GENERATION_STATUS: &str = "ack-generation-status";
pub(crate) const DETAIL_ACK_X12_TYPE: &str = "ack-x12-type";
pub(crate) const DETAIL_ACK_ERROR_DETECTED: &str = "ack-error-code-detected";

/// The `detail` members a failure reports itself with: the class of failure, and the reason
/// the job record itself carries (`GetTransformerJob$message`).
pub(crate) const DETAIL_FAILURE_CODE: &str = "failure-code";
pub(crate) const DETAIL_FAILURE_MESSAGE: &str = "failure-message";

/// The `detail` members a completion names the X12 type of the document it transformed by,
/// and the members an acknowledgment names the X12 type of the file it ANSWERS by — the
/// acknowledgment's own type being [`DETAIL_ACK_X12_TYPE`], so the file's is qualified as the
/// input's.
pub(crate) const DETAIL_X12_TRANSACTION_SET: &str = "x12-transaction-set";
pub(crate) const DETAIL_X12_VERSION: &str = "x12-version";
pub(crate) const DETAIL_INPUT_X12_TRANSACTION_SET: &str = "input-x12-transaction-set";
pub(crate) const DETAIL_INPUT_X12_VERSION: &str = "input-x12-version";

/// The members an event names one Amazon S3 file by.
pub(crate) const FILE_BUCKET: &str = "bucket";
pub(crate) const FILE_OBJECT_KEY: &str = "object-key";
pub(crate) const FILE_OBJECT_SIZE: &str = "object-size-bytes";

/// The members a completion describes one split of a split input file by.
pub(crate) const SPLIT_NUMBER: &str = "split-number";
pub(crate) const SPLIT_TOTAL_COUNT: &str = "total-split-count";
pub(crate) const SPLIT_IS_VALID: &str = "split-is-valid";

/// The `validation-status` of a document the transformer's configured validation rules ran
/// over: one they reported no finding against, and one they did report a finding against.
/// Both are verdicts a validation that RAN produced.
pub(crate) const VALIDATION_SUCCEEDED: &str = "SUCCEEDED";
pub(crate) const VALIDATION_FAILED: &str = "FAILED";

/// The status of a step of the run that never ran at all, reported on both the validation
/// and the acknowledgment generation of a file the transformation itself could not be
/// performed on: a file that was never read as an interchange was never validated and was
/// never answered with a generated document, so neither step has a verdict to report.
///
/// Distinct from [`VALIDATION_FAILED`], which a consumer's rule matches to route the
/// findings of a validation that did run.
pub(crate) const STEP_NOT_ATTEMPTED: &str = "NOT_ATTEMPTED";

/// The `ack-generation-status` of a run whose acknowledgment documents were generated.
pub(crate) const ACK_GENERATION_COMPLETED: &str = "COMPLETED";

/// The `ack-x12-type` of each acknowledgment document: the functional one, named for the X12
/// transaction set it is (997), and the technical one, named for its own segment (TA1).
pub(crate) const ACK_TYPE_FUNCTIONAL: &str = "X12_997";
pub(crate) const ACK_TYPE_TECHNICAL: &str = "TA1";

/// The `failure-code` of a run that could not transform the file it read.
pub(crate) const FILE_TRANSFORM_FAILED: &str = "FILE_TRANSFORM_FAILED";

/// How many entries one `PutEvents` request carries.
///
/// The bound the service this publishes to declares: its `PutEventsRequestEntryList` is
/// `@length(min: 1, max: 10)`, so a job owing more envelopes than that — a split file
/// announcing one completion per transaction set — is published in several requests rather
/// than in one the bus would refuse whole.
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// One Amazon S3 file as an event names it: where it is stored and how many bytes it holds.
#[derive(Debug, Clone)]
pub(crate) struct FileAttributes {
    bucket: String,
    object_key: String,
    /// `None` for a file this service did not read or write, whose size it therefore does
    /// not know: the member is left out rather than reported as a count nothing measured.
    bytes: Option<usize>,
}

impl FileAttributes {
    /// The file stored at `location`, holding `bytes` bytes — the length of the very content
    /// this service read or wrote there, never a number taken from anywhere else.
    pub(crate) fn of(location: &S3Location, bytes: usize) -> Self {
        Self {
            bucket: location.bucket_name.clone().unwrap_or_default(),
            object_key: location.key.clone().unwrap_or_default(),
            bytes: Some(bytes),
        }
    }

    /// The file at `location`, whose content this service never read, so its size is not
    /// one this service can state.
    pub(crate) fn unmeasured(location: &S3Location) -> Self {
        Self {
            bucket: location.bucket_name.clone().unwrap_or_default(),
            object_key: location.key.clone().unwrap_or_default(),
            bytes: None,
        }
    }

    /// The rendered members.
    fn rendered(&self) -> ::serde_json::Value {
        let mut rendered = ::serde_json::json!({
            FILE_BUCKET: self.bucket,
            FILE_OBJECT_KEY: self.object_key,
        });
        if let Some(bytes) = self.bytes {
            rendered[FILE_OBJECT_SIZE] = ::serde_json::json!(bytes);
        }
        rendered
    }
}

/// The `ack-x12-type` of the acknowledgment document `document`, as the acknowledgment
/// writer names it ([`super::acknowledgements::FUNCTIONAL_ACKNOWLEDGMENT`],
/// [`super::acknowledgements::TECHNICAL_ACKNOWLEDGMENT`]).
pub(crate) fn ack_x12_type(document: &str) -> &'static str {
    if document == super::acknowledgements::TECHNICAL_ACKNOWLEDGMENT {
        ACK_TYPE_TECHNICAL
    } else {
        ACK_TYPE_FUNCTIONAL
    }
}

/// The X12 type the transformer that ran a job reads its input files as: the transaction set
/// and the version its `inputConversion` declares, as the model's own enumerations spell them
/// (`smithy_query(query="shape",shape="X12Details")` -> `transactionSet` `X12TransactionSet`,
/// `version` `X12Version`).
///
/// "If an EDI input file contains more than one transaction, each transaction must have the
/// same transaction set and version" (`X12Details`), so one type describes every document one
/// run transformed.
#[derive(Debug, Clone, Default)]
pub(crate) struct X12Type {
    transaction_set: Option<String>,
    version: Option<String>,
}

impl X12Type {
    /// The type `transformer` reads its input files as, in whichever style it carries it: the
    /// `inputConversion`'s own format options, or the `ediType` of a transformer configured
    /// the deprecated way.
    pub(crate) fn of(transformer: &crate::state::Transformer) -> Self {
        let details = transformer
            .input_conversion
            .as_ref()
            .and_then(|conversion| conversion.format_options.as_ref())
            .map(|FormatOptions::X12(details)| details)
            .or_else(|| {
                transformer
                    .edi_type
                    .as_ref()
                    .map(|EdiType::x12Details(details)| details)
            });
        Self {
            transaction_set: details.and_then(|details| details.transaction_set.clone()),
            version: details.and_then(|details| details.version.clone()),
        }
    }

    /// Write this type into `detail` under the members `transaction_set` and `version`. A
    /// part the transformer does not declare is left out rather than reported as a type
    /// nothing named.
    fn written_into(&self, detail: &mut ::serde_json::Value, transaction_set: &str, version: &str) {
        if let Some(declared) = &self.transaction_set {
            detail[transaction_set] = ::serde_json::json!(declared);
        }
        if let Some(declared) = &self.version {
            detail[version] = ::serde_json::json!(declared);
        }
    }
}

/// WHICH split of a split input file one completion is about: its position, how many splits
/// the file was transformed into, and whether this one carries a valid document.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Split {
    pub(crate) number: usize,
    pub(crate) total: usize,
    pub(crate) valid: bool,
}

impl Split {
    /// The rendered members.
    fn rendered(self) -> ::serde_json::Value {
        ::serde_json::json!({
            SPLIT_NUMBER: self.number,
            SPLIT_TOTAL_COUNT: self.total,
            SPLIT_IS_VALID: self.valid,
        })
    }
}

/// One document a job TRANSFORMED, as the completion announcing it is built from.
pub(crate) struct Completion<'a> {
    /// The job the announcement is about.
    pub(crate) job_id: &'a str,
    /// The file the job read, and the document it wrote out of it.
    pub(crate) input: &'a FileAttributes,
    pub(crate) output: &'a FileAttributes,
    /// What the transformer's configured validation rules reported about the input.
    pub(crate) validation_messages: &'a [String],
    /// WHICH split this document is, for a run that split its input by transaction set.
    pub(crate) split: Option<Split>,
    /// The X12 type the transformer read the input file as.
    pub(crate) x12: &'a X12Type,
    /// Whether the run generated the acknowledgment documents the input file is answered
    /// with: a run that generated none has no generation to report.
    pub(crate) acknowledged: bool,
}

/// One announcement a job owes: what happened, and the `detail` describing it.
#[derive(Debug, Clone)]
#[must_use = "an outcome a job reached is published onto the default event bus"]
pub(crate) struct JobEvent {
    detail_type: &'static str,
    detail: ::serde_json::Value,
}

impl JobEvent {
    /// One document the job TRANSFORMED: the file it read, the file it wrote, what the
    /// configured validation rules reported about the input, and which split of the input it
    /// holds.
    pub(crate) fn completed(completion: Completion<'_>) -> Self {
        let Completion {
            job_id,
            input,
            output,
            validation_messages,
            split,
            x12,
            acknowledged,
        } = completion;
        let mut detail = identity(job_id, input);
        detail[DETAIL_OUTPUT_FILE] = output.rendered();
        x12.written_into(&mut detail, DETAIL_X12_TRANSACTION_SET, DETAIL_X12_VERSION);
        detail[DETAIL_VALIDATION_STATUS] = ::serde_json::json!(if validation_messages.is_empty() {
            VALIDATION_SUCCEEDED
        } else {
            VALIDATION_FAILED
        });
        if !validation_messages.is_empty() {
            detail[DETAIL_VALIDATION_MESSAGES] = ::serde_json::json!(validation_messages);
        }
        if let Some(split) = split {
            detail[DETAIL_SPLIT] = split.rendered();
        }
        if acknowledged {
            detail[DETAIL_ACK_GENERATION_STATUS] = ::serde_json::json!(ACK_GENERATION_COMPLETED);
        }
        Self {
            detail_type: TRANSFORMATION_COMPLETED,
            detail,
        }
    }

    /// A transformation the job could not perform, carrying the reason the job record itself
    /// reports (`GetTransformerJob$message`) and naming no written file, because none was
    /// written.
    ///
    /// A run that could not transform the file never got as far as validating it or as
    /// generating an acknowledgment of it, so both of those steps report that they were not
    /// attempted ([`STEP_NOT_ATTEMPTED`]) rather than a verdict neither of them reached.
    pub(crate) fn failed(job_id: &str, input: &FileAttributes, message: &str) -> Self {
        let mut detail = identity(job_id, input);
        detail[DETAIL_FAILURE_CODE] = ::serde_json::json!(FILE_TRANSFORM_FAILED);
        detail[DETAIL_FAILURE_MESSAGE] = ::serde_json::json!(message);
        detail[DETAIL_VALIDATION_STATUS] = ::serde_json::json!(STEP_NOT_ATTEMPTED);
        detail[DETAIL_ACK_GENERATION_STATUS] = ::serde_json::json!(STEP_NOT_ATTEMPTED);
        Self {
            detail_type: TRANSFORMATION_FAILED,
            detail,
        }
    }

    /// One acknowledgment the job GENERATED for the file it read: `ack_x12_type` is the
    /// document it is ([`ACK_TYPE_FUNCTIONAL`], [`ACK_TYPE_TECHNICAL`]), `output` the file it
    /// was written to and `error_detected` whether the document acknowledges an error in what
    /// it answers ([`super::acknowledgements::error_code_detected`]). The input file it names
    /// is the file the acknowledgment ANSWERS — the whole interchange, never one of the
    /// documents it was split into.
    pub(crate) fn acknowledged(
        job_id: &str,
        input: &FileAttributes,
        ack_x12_type: &str,
        output: &FileAttributes,
        error_detected: bool,
        x12: &X12Type,
    ) -> Self {
        let mut detail = identity(job_id, input);
        detail[DETAIL_ACK_X12_TYPE] = ::serde_json::json!(ack_x12_type);
        detail[DETAIL_ACK_FILE] = output.rendered();
        detail[DETAIL_ACK_ERROR_DETECTED] = ::serde_json::json!(error_detected);
        x12.written_into(
            &mut detail,
            DETAIL_INPUT_X12_TRANSACTION_SET,
            DETAIL_INPUT_X12_VERSION,
        );
        Self {
            detail_type: ACKNOWLEDGEMENT_COMPLETED,
            detail,
        }
    }

    /// The `detail-type` this event is published under.
    pub(crate) fn detail_type(&self) -> &'static str {
        self.detail_type
    }

    /// The rendered `detail` a rule's pattern matches on and its targets receive.
    pub(crate) fn detail(&self) -> &::serde_json::Value {
        &self.detail
    }
}

/// The members every one of this service's job events carries: the job the announcement is
/// about and the file the job read.
fn identity(job_id: &str, input: &FileAttributes) -> ::serde_json::Value {
    ::serde_json::json!({
        DETAIL_JOB_ID: job_id,
        DETAIL_INPUT_FILE: input.rendered(),
    })
}

/// Publish `events` onto the account's default event bus in `region`, naming `resources` as
/// the resources each of them is about.
///
/// Call it with NO store guard held, for the reason the module docs give. Nothing about the
/// outcome changes what the caller of the job that reached these outcomes is told.
pub(crate) async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    resources: &[String],
    events: &[JobEvent],
) {
    if events.is_empty() {
        return;
    }
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    // The instant the job reached these outcomes, which is this call:
    // `PutEventsRequestEntry$Time` is "the time stamp of the event, per RFC3339. If no time
    // stamp is provided, the time stamp of the PutEvents call is used."
    for batch in events.chunks(MAX_PUT_EVENTS_ENTRIES) {
        let mut request = client.put_events();
        for event in batch {
            let mut entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                .event_bus_name(DEFAULT_EVENT_BUS)
                .source(EVENT_SOURCE)
                .detail_type(event.detail_type())
                .detail(event.detail().to_string());
            // The resources the event is about, which is what a rule filtering on
            // `resources` reads.
            for resource in resources {
                entry = entry.resources(resource);
            }
            request = request.entries(entry.build());
        }
        match request.send().await {
            Ok(answer) if answer.failed_entry_count() > 0 => {
                ::tracing::warn!(
                    "a transformer job event was not accepted by the default event bus"
                );
            }
            Ok(_) => {}
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "a transformer job event could not be published to the default event bus"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The locations every row below names.
    fn file(bucket: &str, key: &str, bytes: usize) -> FileAttributes {
        FileAttributes::of(
            &S3Location {
                bucket_name: Some(bucket.to_string()),
                key: Some(key.to_string()),
            },
            bytes,
        )
    }

    /// The X12 type a transformer reading 850s at version 4010 declares, as the model's own
    /// enumerations spell them.
    fn x12_850() -> X12Type {
        X12Type {
            transaction_set: Some("X12_850".to_string()),
            version: Some("VERSION_4010".to_string()),
        }
    }

    /// RULE: every job event names the job and the file the job read, and the `detail-type`
    /// says WHICH outcome it announces.
    ///
    /// The rows span the outcomes a job reaches: a document it transformed with no finding
    /// against it, one a configured validation rule reported a finding for, a transformation
    /// it could not perform, and each of the two acknowledgments it can generate.
    #[test]
    fn every_job_event_names_its_job_and_the_file_it_read() {
        let input = file("edi-in", "in/850.edi", 320);
        let output = file("edi-out", "out/job.json", 96);
        let x12 = x12_850();
        let rows: [(&str, JobEvent, &str); 5] = [
            (
                "a transformed document",
                JobEvent::completed(Completion {
                    job_id: "job-1",
                    input: &input,
                    output: &output,
                    validation_messages: &[],
                    split: None,
                    x12: &x12,
                    acknowledged: true,
                }),
                TRANSFORMATION_COMPLETED,
            ),
            (
                "a document a validation rule reported on",
                JobEvent::completed(Completion {
                    job_id: "job-2",
                    input: &input,
                    output: &output,
                    validation_messages: &["BEG-02 is required".to_string()],
                    split: None,
                    x12: &x12,
                    acknowledged: false,
                }),
                TRANSFORMATION_COMPLETED,
            ),
            (
                "a transformation that could not be performed",
                JobEvent::failed("job-3", &input, "the input file could not be parsed"),
                TRANSFORMATION_FAILED,
            ),
            (
                "a generated functional acknowledgment",
                JobEvent::acknowledged("job-4", &input, ACK_TYPE_FUNCTIONAL, &output, false, &x12),
                ACKNOWLEDGEMENT_COMPLETED,
            ),
            (
                "a generated technical acknowledgment",
                JobEvent::acknowledged("job-5", &input, ACK_TYPE_TECHNICAL, &output, true, &x12),
                ACKNOWLEDGEMENT_COMPLETED,
            ),
        ];
        for (case, event, detail_type) in rows {
            assert_eq!(
                event.detail_type(),
                detail_type,
                "case {case:?}: expected the detail-type {detail_type:?}, got {:?}",
                event.detail_type()
            );
            let detail = event.detail();
            assert_eq!(
                detail[DETAIL_INPUT_FILE],
                ::serde_json::json!({
                    "bucket": "edi-in",
                    "object-key": "in/850.edi",
                    "object-size-bytes": 320,
                }),
                "case {case:?}: expected the file the job read, got {detail}"
            );
            assert!(
                detail[DETAIL_JOB_ID].as_str().is_some_and(|id| !id.is_empty()),
                "case {case:?}: expected the job the event is about, got {detail}"
            );
        }
    }

    /// One row of [`the_x12_type_travels_with_the_announcement`]: the case, the type the
    /// transformer declares and the members a completion must then name it under.
    struct X12Row {
        case: &'static str,
        declared: X12Type,
        named: Vec<(&'static str, &'static str)>,
    }

    /// RULE: a completion names the X12 type the transformer read the file as, and an
    /// acknowledgment names that same type as the type of the file it ANSWERS — each only as
    /// far as the transformer declares it.
    #[test]
    fn the_x12_type_travels_with_the_announcement() {
        let input = file("edi-in", "in/850.edi", 320);
        let output = file("edi-out", "out/job.json", 96);
        let rows = [
            X12Row {
                case: "a transformer declaring both",
                declared: x12_850(),
                named: vec![
                    (DETAIL_X12_TRANSACTION_SET, "X12_850"),
                    (DETAIL_X12_VERSION, "VERSION_4010"),
                ],
            },
            X12Row {
                case: "a transformer declaring the transaction set alone",
                declared: X12Type {
                    transaction_set: Some("X12_997".to_string()),
                    version: None,
                },
                named: vec![(DETAIL_X12_TRANSACTION_SET, "X12_997")],
            },
            X12Row {
                case: "a transformer declaring neither",
                declared: X12Type::default(),
                named: vec![],
            },
        ];
        for X12Row {
            case,
            declared: x12,
            named: expected,
        } in rows
        {
            let completed = JobEvent::completed(Completion {
                job_id: "job-1",
                input: &input,
                output: &output,
                validation_messages: &[],
                split: None,
                x12: &x12,
                acknowledged: true,
            });
            let acknowledged =
                JobEvent::acknowledged("job-1", &input, ACK_TYPE_FUNCTIONAL, &output, false, &x12);
            for (member, declared) in &expected {
                assert_eq!(
                    completed.detail()[*member],
                    ::serde_json::json!(declared),
                    "case {case:?}: expected {member} to be {declared}, got {}",
                    completed.detail()
                );
            }
            // The acknowledgment names the same type, under the input's own members.
            for (member, declared) in [
                (
                    DETAIL_INPUT_X12_TRANSACTION_SET,
                    x12.transaction_set.as_deref(),
                ),
                (DETAIL_INPUT_X12_VERSION, x12.version.as_deref()),
            ] {
                assert_eq!(
                    acknowledged.detail().get(member).and_then(|held| held.as_str()),
                    declared,
                    "case {case:?}: expected {member} to be {declared:?}, got {}",
                    acknowledged.detail()
                );
            }
            assert_eq!(
                completed.detail().as_object().map_or(0, |detail| detail
                    .keys()
                    .filter(|member| member.contains("x12"))
                    .count()),
                expected.len(),
                "case {case:?}: a type part the transformer does not declare is left out, got {}",
                completed.detail()
            );
        }
    }

    /// RULE: a completion reports the file it wrote and the validation verdict on the input;
    /// a failure reports the class of failure and the reason, and names no output file at
    /// all.
    #[test]
    fn a_completion_names_its_output_file_and_a_failure_names_the_reason() {
        let input = file("edi-in", "in/850.edi", 320);
        let output = file("edi-out", "out/job.json", 96);
        let x12 = x12_850();

        let clean = JobEvent::completed(Completion {
            job_id: "job-1",
            input: &input,
            output: &output,
            validation_messages: &[],
            split: None,
            x12: &x12,
            acknowledged: true,
        });
        assert_eq!(
            clean.detail()[DETAIL_OUTPUT_FILE],
            ::serde_json::json!({
                "bucket": "edi-out",
                "object-key": "out/job.json",
                "object-size-bytes": 96,
            }),
            "a completion names the file it wrote, got {}",
            clean.detail()
        );
        let acknowledged =
            JobEvent::acknowledged("job-1", &input, ACK_TYPE_FUNCTIONAL, &output, false, &x12);
        assert_eq!(
            acknowledged.detail()[DETAIL_ACK_FILE],
            ::serde_json::json!({
                "bucket": "edi-out",
                "object-key": "out/job.json",
                "object-size-bytes": 96,
            }),
            "an acknowledgment names the acknowledgment file it wrote, got {}",
            acknowledged.detail()
        );
        // Whether the acknowledgment reports an error in what it answers travels with it.
        for (case, error_detected) in [("a clean acknowledgment", false), ("a rejection", true)] {
            let announced =
                JobEvent::acknowledged("job-1", &input, ACK_TYPE_TECHNICAL, &output, error_detected, &x12);
            assert_eq!(
                announced.detail()[DETAIL_ACK_ERROR_DETECTED],
                ::serde_json::json!(error_detected),
                "case {case:?}: expected ack-error-code-detected {error_detected}, got {}",
                announced.detail()
            );
        }
        assert_eq!(
            clean.detail()[DETAIL_VALIDATION_STATUS],
            ::serde_json::json!(VALIDATION_SUCCEEDED),
            "a document with no finding against it validates, got {}",
            clean.detail()
        );
        assert_eq!(
            clean.detail()[DETAIL_ACK_GENERATION_STATUS],
            ::serde_json::json!(ACK_GENERATION_COMPLETED),
            "a run that generated its acknowledgments reports it, got {}",
            clean.detail()
        );
        assert!(
            clean.detail().get(DETAIL_VALIDATION_MESSAGES).is_none()
                && clean.detail().get(DETAIL_SPLIT).is_none(),
            "a clean unsplit document carries neither findings nor split attributes, got {}",
            clean.detail()
        );

        let reported = JobEvent::completed(Completion {
            job_id: "job-2",
            input: &input,
            output: &output,
            validation_messages: &["BEG-02 is required".to_string()],
            split: Some(Split {
                number: 2,
                total: 3,
                valid: false,
            }),
            x12: &x12,
            acknowledged: false,
        });
        assert_eq!(
            reported.detail()[DETAIL_VALIDATION_STATUS],
            ::serde_json::json!(VALIDATION_FAILED),
            "a reported finding fails validation, got {}",
            reported.detail()
        );
        assert_eq!(
            reported.detail()[DETAIL_VALIDATION_MESSAGES],
            ::serde_json::json!(["BEG-02 is required"]),
            "the findings travel with the event, got {}",
            reported.detail()
        );
        assert_eq!(
            reported.detail()[DETAIL_SPLIT],
            ::serde_json::json!({
                "split-number": 2,
                "total-split-count": 3,
                "split-is-valid": false,
            }),
            "a split document says which split it is, got {}",
            reported.detail()
        );
        assert!(
            reported.detail().get(DETAIL_ACK_GENERATION_STATUS).is_none(),
            "a run that generated no acknowledgment reports no generation, got {}",
            reported.detail()
        );

        let failed = JobEvent::failed("job-3", &input, "no output file was written");
        assert_eq!(
            failed.detail()[DETAIL_FAILURE_CODE],
            ::serde_json::json!(FILE_TRANSFORM_FAILED),
            "a failure says which class of failure it is, got {}",
            failed.detail()
        );
        assert_eq!(
            failed.detail()[DETAIL_FAILURE_MESSAGE],
            ::serde_json::json!("no output file was written"),
            "a failure says why, got {}",
            failed.detail()
        );
        assert_eq!(
            (
                failed.detail()[DETAIL_VALIDATION_STATUS].clone(),
                failed.detail()[DETAIL_ACK_GENERATION_STATUS].clone(),
            ),
            (
                ::serde_json::json!(STEP_NOT_ATTEMPTED),
                ::serde_json::json!(STEP_NOT_ATTEMPTED),
            ),
            "a transformation that did not happen validated nothing and generated nothing, \
             got {}",
            failed.detail()
        );
        assert!(
            failed.detail().get(DETAIL_OUTPUT_FILE).is_none()
                && failed.detail().get(DETAIL_ACK_FILE).is_none(),
            "a failure wrote no file to name, got {}",
            failed.detail()
        );
    }

    /// RULE: a step of a run that never ran reports that it was not attempted, and a step
    /// that did run reports its own verdict — so the two are never the same value.
    ///
    /// The rows of the first table span the failures a run announces, differing in the job,
    /// the file read (bucket, key, size, and a file whose size this service never measured)
    /// and the reason reported; the rows of the second span the runs whose validation and
    /// acknowledgment generation did happen, with and without a finding against the input.
    #[test]
    fn a_step_a_run_never_reached_is_not_attempted_rather_than_failed() {
        let unmeasured = FileAttributes::unmeasured(&S3Location {
            bucket_name: Some("edi-in".to_string()),
            key: Some("in/opaque.bin".to_string()),
        });
        let never_ran: [(&str, &str, FileAttributes, &str); 4] = [
            (
                "a plain-text object that is no interchange",
                "job-nr-1",
                file("edi-in", "in/memo.txt", 36),
                "the input file is not a readable X12 interchange",
            ),
            (
                "an empty object",
                "job-nr-2",
                file("edi-in", "in/empty.edi", 0),
                "no output file was written",
            ),
            (
                "a large object in another bucket",
                "job-nr-3",
                file("partner-drop", "inbound/2026/850.edi", 1_048_576),
                "the interchange envelope could not be read",
            ),
            (
                "a file whose size this service never measured",
                "job-nr-4",
                unmeasured,
                "the input file could not be read",
            ),
        ];
        for (case, job_id, input, message) in never_ran {
            let announced = JobEvent::failed(job_id, &input, message);
            let detail = announced.detail();
            for member in [DETAIL_VALIDATION_STATUS, DETAIL_ACK_GENERATION_STATUS] {
                assert_eq!(
                    detail[member],
                    ::serde_json::json!(STEP_NOT_ATTEMPTED),
                    "case {case:?}: expected {member} {STEP_NOT_ATTEMPTED:?} for a step the run \
                     never reached, got {detail}"
                );
            }
        }

        // A step that DID run reports its own verdict, which is never the not-attempted one.
        let input = file("edi-in", "in/850.edi", 320);
        let output = file("edi-out", "out/job.json", 96);
        let x12 = x12_850();
        let did_run: [(&str, &[&str], &str); 2] = [
            ("an input with no finding against it", &[], VALIDATION_SUCCEEDED),
            (
                "an input a configured validation rule reported on",
                &["BEG-02 is required"],
                VALIDATION_FAILED,
            ),
        ];
        for (case, findings, verdict) in did_run {
            let messages: Vec<String> = findings.iter().map(|m| (*m).to_string()).collect();
            let announced = JobEvent::completed(Completion {
                job_id: "job-dr",
                input: &input,
                output: &output,
                validation_messages: &messages,
                split: None,
                x12: &x12,
                acknowledged: true,
            });
            let detail = announced.detail();
            assert_eq!(
                detail[DETAIL_VALIDATION_STATUS],
                ::serde_json::json!(verdict),
                "case {case:?}: expected the verdict {verdict:?} of a validation that ran, got \
                 {detail}"
            );
            assert_eq!(
                detail[DETAIL_ACK_GENERATION_STATUS],
                ::serde_json::json!(ACK_GENERATION_COMPLETED),
                "case {case:?}: expected {ACK_GENERATION_COMPLETED:?} for a generation that ran, \
                 got {detail}"
            );
            for member in [DETAIL_VALIDATION_STATUS, DETAIL_ACK_GENERATION_STATUS] {
                assert_ne!(
                    detail[member],
                    ::serde_json::json!(STEP_NOT_ATTEMPTED),
                    "case {case:?}: a step that ran must not report {member} as \
                     {STEP_NOT_ATTEMPTED:?}, got {detail}"
                );
            }
        }
    }
}
