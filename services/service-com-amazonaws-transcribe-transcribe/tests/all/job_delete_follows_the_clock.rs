// SPDX-License-Identifier: CC0-1.0

//! WHAT DECIDES whether a job of this service can be deleted, end to end over the wire,
//! for every job family it serves.
//!
//! THE RULE UNDER TEST: a job's deletability is decided by the status the CLOCK has
//! brought its record to, never by how long ago the call that started it was made. While
//! the service is still working on a job — a non-terminal status — its family's delete is
//! refused with that family's own non-terminal sentence
//! ("This can occur when the entity you're trying to delete doesn't exist or if it's in a
//! non-terminal state (such as IN PROGRESS)", `BadRequestException`'s own documentation,
//! `smithy_query(query="operation", operation="DeleteMedicalTranscriptionJob")`) and the
//! record survives the refusal; once the clock has finished the job, the very same delete
//! removes it and the family's reader no longer finds the name.
//!
//! One row per job family whose records carry a status the clock moves — transcription,
//! medical transcription, Medical Scribe and Call Analytics jobs — because the rule is a
//! property of the status, not of one family's operation: each of those deletes refuses a
//! non-terminal record and each carries the same fixed sentence
//! (`crate::state::not_deletable_message`).
//!
//! NOTHING HERE IS TIMED. The premise that a job is still being processed is held by
//! moving the instant its completion falls due out of reach
//! (`crate::transcription_jobs::hold_jobs_in_flight`), so the refusals below meet the
//! state a fast host meets however slow this one is, and every read a held job gets takes
//! its own clock reading — a job whose completion the clock had brought due would report
//! it. The premise that a job has FINISHED is reached by making that completion fall due
//! (`crate::transcription_jobs::release_held_job_completions`) and then POLLING the
//! family's own reader through the crate's poll-until wait
//! (`crate::transcription_jobs::Transcribe::job_settled`) until its status reports the
//! transition materialised: the condition, never a span.

use serde_json::{json, Value};

use crate::transcription_jobs::{hold_jobs_in_flight, release_held_job_completions, Transcribe};

/// The modelled client error every one of these deletes answers, and the status this
/// service's awsJson1_1 protocol puts on a client error (both pinned by
/// `crate::client_error_wire_status`).
const REFUSAL_CODE: &str = "BadRequestException";
/// See [`REFUSAL_CODE`].
const CLIENT_ERROR_STATUS: u16 = 400;

/// The status a job the service is still working on reports, in all four families: their
/// status enums are modelled with the same values
/// (`smithy_query(query="shape", shape="TranscriptionJobStatus")`,
/// `smithy_query(query="shape", shape="MedicalScribeJobStatus")`,
/// `smithy_query(query="shape", shape="CallAnalyticsJobStatus")`).
const RUNNING_STATUS: &str = "IN_PROGRESS";

/// The status a job the clock has finished with reports. See [`RUNNING_STATUS`].
const FINISHED_STATUS: &str = "COMPLETED";

/// The fixed sentence a delete of a job the service has not finished with carries
/// (`crate::state::not_deletable_message`): it names neither the job asked about nor the
/// status it is in.
const NOT_DELETABLE: &str = "The job couldn't be deleted. Make sure it exists and isn't pending.";

/// The IAM role a start that reads an Amazon S3 location names, in the form
/// `DataAccessRoleArn`'s `@pattern` pins.
const ROLE_ARN: &str = "arn:aws:iam::111122223333:role/TranscribeAccess";

/// How many times a held job is read and its delete attempted: more than one, because the
/// point of the premise is that it does not decay — every one of these reads takes its own
/// clock reading, and a job whose completion had fallen due would report it on any of them.
const LOOKS_AT_A_HELD_JOB: usize = 3;

/// One job family this suite drives: the start that establishes a job, the reader that
/// reports its status, the delete under test, and the members each of them names.
struct Family {
    case: &'static str,
    start: &'static str,
    read: &'static str,
    delete: &'static str,
    /// The member every one of those operations names the job with.
    name_member: &'static str,
    /// The member of a read's answer that holds the job.
    job_member: &'static str,
    /// The member of that job which carries its status.
    status_member: &'static str,
    /// This family's start request for a job named `name`.
    start_body: fn(&str) -> Value,
}

/// Every job family of this service whose records carry a status the clock moves.
fn families() -> Vec<Family> {
    vec![
        Family {
            case: "a transcription job",
            start: "StartTranscriptionJob",
            read: "GetTranscriptionJob",
            delete: "DeleteTranscriptionJob",
            name_member: "TranscriptionJobName",
            job_member: "TranscriptionJob",
            status_member: "TranscriptionJobStatus",
            start_body: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": "s3://example-media/audio.wav"}
                })
            },
        },
        Family {
            case: "a medical transcription job",
            start: "StartMedicalTranscriptionJob",
            read: "GetMedicalTranscriptionJob",
            delete: "DeleteMedicalTranscriptionJob",
            name_member: "MedicalTranscriptionJobName",
            job_member: "MedicalTranscriptionJob",
            status_member: "TranscriptionJobStatus",
            start_body: |name| {
                json!({
                    "MedicalTranscriptionJobName": name,
                    // "US English (en-US) is the only valid value for medical
                    // transcription jobs" (model doc for this request's LanguageCode).
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": "s3://example-media/dictation.wav"},
                    "OutputBucketName": "example-medical-output",
                    "Specialty": "PRIMARYCARE",
                    "Type": "DICTATION"
                })
            },
        },
        Family {
            case: "a Medical Scribe job",
            start: "StartMedicalScribeJob",
            read: "GetMedicalScribeJob",
            delete: "DeleteMedicalScribeJob",
            name_member: "MedicalScribeJobName",
            job_member: "MedicalScribeJob",
            status_member: "MedicalScribeJobStatus",
            start_body: |name| {
                json!({
                    "MedicalScribeJobName": name,
                    "Media": {"MediaFileUri": "s3://example-media/consult.flac"},
                    "OutputBucketName": "example-scribe-output",
                    "DataAccessRoleArn": ROLE_ARN,
                    "Settings": {"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2}
                })
            },
        },
        Family {
            case: "a Call Analytics job",
            start: "StartCallAnalyticsJob",
            read: "GetCallAnalyticsJob",
            delete: "DeleteCallAnalyticsJob",
            name_member: "CallAnalyticsJobName",
            job_member: "CallAnalyticsJob",
            status_member: "CallAnalyticsJobStatus",
            start_body: |name| {
                json!({
                    "CallAnalyticsJobName": name,
                    "Media": {"MediaFileUri": "s3://example-media/call.flac"}
                })
            },
        },
    ]
}

/// RULE: a job the service is still working on is not deletable, however many times the
/// delete is tried and whatever the host is doing in between; the same delete removes the
/// job once the clock has finished it, and the reader then refuses the name.
#[tokio::test]
async fn a_job_is_deletable_only_once_the_clock_has_finished_it() {
    for family in families() {
        // No object store beside the service, so no start here is refused for a location
        // it names: resolving a media address or an output bucket against a store that is
        // not there establishes nothing about either (`crate::media_object_resolution`).
        // The engine comes back with the emulator so this suite can hold the completion
        // each started job is owed instead of racing the span it runs for.
        let (transcribe, engine) = Transcribe::new_keeping_its_engine();
        let name = "clock-decides-the-delete";
        let started = transcribe
            .call(family.start, (family.start_body)(name))
            .await;
        let status = started.ok(family.case)[family.job_member][family.status_member].clone();
        assert_eq!(
            status,
            json!(RUNNING_STATUS),
            "case {:?}: a job this service accepted below its family's ceiling is being \
             processed from the moment it is started, got {status:?}",
            family.case
        );

        // The completion this service owes the job is due at an instant stored on its
        // record, so the premise the refusals below rest on is held by moving that instant
        // out of reach rather than by this host getting through them first.
        hold_jobs_in_flight(&engine);

        for look in 1..=LOOKS_AT_A_HELD_JOB {
            let case = format!("{} on look {look}", family.case);
            let refused = transcribe
                .call(family.delete, json!({ family.name_member: name }))
                .await;
            refused.refused(&case, CLIENT_ERROR_STATUS, REFUSAL_CODE);
            let message = refused.error_message(&case);
            assert_eq!(
                message, NOT_DELETABLE,
                "case {case:?}: expected the job families' non-terminal delete refusal, \
                 got {message:?}"
            );

            // The refusal left the record exactly where it was, and this read takes its
            // own clock reading: a job whose completion had fallen due would report it.
            let fetched = transcribe
                .call(family.read, json!({ family.name_member: name }))
                .await;
            let status = fetched.ok(&case)[family.job_member][family.status_member].clone();
            assert_eq!(
                status,
                json!(RUNNING_STATUS),
                "case {case:?}: a refused delete must leave the job stored and unchanged, \
                 got {status:?}"
            );
        }

        // The completion the held record is owed now falls due, exactly as it would on a
        // host fast enough to need no hold at all, and the job is POLLED for until its own
        // status reports that transition materialised — the condition, not a span.
        release_held_job_completions(&engine);
        let finished = transcribe
            .job_settled(
                family.read,
                family.name_member,
                family.job_member,
                family.status_member,
                name,
                None,
            )
            .await;
        let status = finished[family.status_member].clone();
        assert_eq!(
            status,
            json!(FINISHED_STATUS),
            "case {:?}: a job whose processing has finished must be {FINISHED_STATUS}, \
             got {finished:?}",
            family.case
        );

        // Terminal, so the very same delete goes through, and the record is gone with it.
        transcribe
            .call(family.delete, json!({ family.name_member: name }))
            .await
            .ok_status(family.case, 200);
        transcribe
            .call(family.read, json!({ family.name_member: name }))
            .await
            .refused(family.case, CLIENT_ERROR_STATUS, REFUSAL_CODE);
    }
}
