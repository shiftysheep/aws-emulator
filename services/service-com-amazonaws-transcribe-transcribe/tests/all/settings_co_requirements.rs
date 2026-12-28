// SPDX-License-Identifier: CC0-1.0

//! The co-dependencies the settings shapes of the job families document, end to end
//! over the wire.
//!
//! THE RULE UNDER TEST: a settings toggle and the value that qualifies it are
//! CO-REQUIRED in both directions — the model documents each direction on the member
//! itself ("If you enable ShowSpeakerLabels in your request, you must also include
//! MaxSpeakerLabels", "If you specify the MaxSpeakerLabels field, you must set the
//! ShowSpeakerLabels field to true", and the same two sentences for ShowAlternatives /
//! MaxAlternatives: `smithy_query(query="shape",
//! shape="Settings,MedicalTranscriptionSetting,MedicalScribeSettings")`) — so a start
//! that satisfies only one side of such a pair is refused with the modelled
//! `BadRequestException` (HTTP 400) and stores nothing, while a start whose pairs are
//! whole (or absent) is accepted and reads its settings back unchanged. A second rule
//! of the same validation class: a `Settings.VocabularyName` must name a custom
//! vocabulary of ITS OWN family that this account holds, so a dangling name is refused
//! rather than stored on a job that would report it back.
//!
//! The emulator, the call and the answer assertions are the transcription-job suite's
//! harness (`crate::transcription_jobs`), reused rather than stood up a second time.
//!
//! A read-back here has to meet the job the start stored while it is still being
//! PROCESSED, because a transcription job reports the settings its request spelled until
//! the completion the clock owes it is materialised and the ones it RAN with afterwards.
//! So every job this suite starts is held in flight
//! (`crate::transcription_jobs::hold_jobs_in_flight`) before it is read, rather than the
//! read racing the span the job runs for; both ends of that timeline are pinned by
//! [`the_settings_a_job_reports_follow_its_status_and_not_the_clock`], which waits for the
//! finished job by polling its status.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_transcribe_transcribe::state::DEFAULT_NOTE_TEMPLATE;

use crate::transcription_jobs::{hold_jobs_in_flight, release_held_job_completions, Transcribe};

/// A `DataAccessRoleArn` of the form the model's `@pattern` allows, for the Medical
/// Scribe rows (that operation models the member `@required`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/TranscribeRole";

/// The two job families whose settings shape carries BOTH documented pairs
/// (`Settings` on `StartTranscriptionJob`, `MedicalTranscriptionSetting` on
/// `StartMedicalTranscriptionJob`): the same rows apply to each, so a rule applied to
/// one operation and not the other fails here.
struct Family {
    /// The family, for the case label.
    case: &'static str,
    /// The operation that starts a job of this family.
    start: &'static str,
    /// A start request for `name`, carrying every member this family requires.
    base: fn(&str) -> Value,
    /// The operation that reads a started job back.
    read: &'static str,
    /// The member a read request names the job in.
    read_name_member: &'static str,
    /// The member a read answer carries the job record in.
    record: &'static str,
}

fn families() -> Vec<Family> {
    vec![
        Family {
            case: "transcription job",
            start: "StartTranscriptionJob",
            base: |name| {
                json!({
                    "TranscriptionJobName": name,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": "s3://example-media/audio.wav"}
                })
            },
            read: "GetTranscriptionJob",
            read_name_member: "TranscriptionJobName",
            record: "TranscriptionJob",
        },
        Family {
            case: "medical transcription job",
            start: "StartMedicalTranscriptionJob",
            base: |name| {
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
            read: "GetMedicalTranscriptionJob",
            read_name_member: "MedicalTranscriptionJobName",
            record: "MedicalTranscriptionJob",
        },
    ]
}

/// A start request of `family` named `name`, asking for `settings` — or asking for no
/// `Settings` at all when `settings` is JSON null.
fn start_request(family: &Family, name: &str, settings: &Value) -> Value {
    let mut request = (family.base)(name);
    if !settings.is_null() {
        request
            .as_object_mut()
            .expect("a start request is a JSON object")
            .insert("Settings".to_string(), settings.clone());
    }
    request
}

/// Read the job `name` of `family` back.
async fn read(
    transcribe: &Transcribe,
    family: &Family,
    name: &str,
) -> crate::transcription_jobs::Reply {
    let mut request = serde_json::Map::new();
    request.insert(family.read_name_member.to_string(), json!(name));
    transcribe.call(family.read, Value::Object(request)).await
}

/// Settings that satisfy only one side of a documented pair, one row per direction of
/// each pair and per published bound of the qualifying member (`MaxSpeakers` is
/// `@range(min: 2, max: 30)` and `MaxAlternatives` `@range(min: 2, max: 10)` —
/// `smithy_query(query="shape", shape="MedicalTranscriptionSetting")`), including rows
/// where the half-specified pair sits beside a whole one or beside channel
/// identification.
fn half_specified_settings() -> Vec<(&'static str, Value)> {
    vec![
        (
            "speaker partitioning with no speaker ceiling",
            json!({"ShowSpeakerLabels": true}),
        ),
        (
            "the lowest published speaker ceiling, no partitioning asked for",
            json!({"MaxSpeakerLabels": 2}),
        ),
        (
            "the highest published speaker ceiling, partitioning switched off",
            json!({"ShowSpeakerLabels": false, "MaxSpeakerLabels": 30}),
        ),
        (
            "alternative transcriptions with no alternatives ceiling",
            json!({"ShowAlternatives": true}),
        ),
        (
            "the lowest published alternatives ceiling, no alternatives asked for",
            json!({"MaxAlternatives": 2}),
        ),
        (
            "the highest published alternatives ceiling, alternatives switched off",
            json!({"ShowAlternatives": false, "MaxAlternatives": 10}),
        ),
        (
            "a dangling speaker ceiling beside a whole alternatives pair",
            json!({"ShowAlternatives": true, "MaxAlternatives": 3, "MaxSpeakerLabels": 4}),
        ),
        (
            "dangling alternatives beside a whole speaker pair",
            json!({"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2, "ShowAlternatives": true}),
        ),
        (
            "a dangling speaker ceiling beside channel identification",
            json!({"ChannelIdentification": true, "MaxSpeakerLabels": 5}),
        ),
    ]
}

/// Settings whose pairs all hold together, including the rows where neither member of
/// a pair is given at all and where a toggle is explicitly off with no ceiling.
fn whole_settings() -> Vec<(&'static str, Value)> {
    vec![
        ("no Settings member at all", Value::Null),
        (
            "the speaker pair whole at the lowest published ceiling",
            json!({"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2}),
        ),
        (
            "the alternatives pair whole at the highest published ceiling",
            json!({"ShowAlternatives": true, "MaxAlternatives": 10}),
        ),
        (
            "both pairs whole at once",
            json!({
                "ShowSpeakerLabels": true,
                "MaxSpeakerLabels": 30,
                "ShowAlternatives": true,
                "MaxAlternatives": 2
            }),
        ),
        (
            "channel identification, neither pair asked for",
            json!({"ChannelIdentification": true}),
        ),
        (
            "both toggles explicitly off, neither ceiling given",
            json!({"ShowSpeakerLabels": false, "ShowAlternatives": false}),
        ),
    ]
}

#[tokio::test]
async fn a_start_satisfying_only_one_side_of_a_settings_pair_is_refused() {
    let transcribe = Transcribe::new();

    for family in families() {
        for (index, (row, settings)) in half_specified_settings().iter().enumerate() {
            let case = format!("{} / {row}", family.case);
            let name = format!("half-pair-{index}");
            let refused = transcribe
                .call(family.start, start_request(&family, &name, settings))
                .await;
            refused.refused(&case, 400, "BadRequestException");

            // A refused start stores nothing, so the name it asked for is unknown.
            read(&transcribe, &family, &name)
                .await
                .refused(&case, 400, "BadRequestException");
        }
    }
}

/// The WHOLE wording this service refuses speaker partitioning asked for with no speaker
/// ceiling with: the sentence that says which two members have to travel together, and the
/// sentence that says what span the ceiling may take and what the number means. Every word
/// of it is fixed text for that condition — no part comes from the request or from stored
/// state, so the job name, the media and the settings sent appear nowhere in it.
///
/// Spelled out here rather than read from the crate, so the assertions below compare the
/// served message against the text itself.
pub const SPEAKER_PARTITIONING_REFUSAL: &str = concat!(
    "To enable speaker labeling, you must set ShowSpeakerLabels to true and provide a ",
    "value for MaxSpeakerLabels. MaxSpeakerLabels must be between 2 and 10 and should ",
    "be set to the expected number of speakers in the input audio.",
);

/// How this service words EVERY OTHER broken co-requirement: the member the caller sent and
/// the companion it needs, both spelled as the caller spells them.
fn companion_refusal(member: &str, companion: &str) -> String {
    format!(
        "{companion} is required when {member} is specified. Correct your request and try \
         again."
    )
}

/// A Medical Scribe start named `name` asking for `settings`, carrying every member that
/// family requires — and the channel definitions its own rule pairs with channel
/// identification ("A MedicalScribeChannelDefinitions array should be set if and only if
/// the ChannelIdentification value of Settings is set to true").
fn scribe_request(name: &str, settings: &Value) -> Value {
    let mut request = json!({
        "MedicalScribeJobName": name,
        "Media": {"MediaFileUri": "s3://example-media/two-channel.wav"},
        "OutputBucketName": "example-scribe-output",
        "DataAccessRoleArn": ROLE_ARN,
        "Settings": settings.clone()
    });
    if settings["ChannelIdentification"] == json!(true) {
        request.as_object_mut().expect("an object").insert(
            "ChannelDefinitions".to_string(),
            json!([
                {"ChannelId": 0, "ParticipantRole": "CLINICIAN"},
                {"ChannelId": 1, "ParticipantRole": "PATIENT"}
            ]),
        );
    }
    request
}

/// Settings that ask for speaker partitioning and name no ceiling to bound it, in the
/// company a request may put that half-pair in: alone, beside channel identification, and
/// beside a pair that IS whole. Whatever else the request carries, the condition is the
/// same one and is worded the same way.
fn partitioning_without_a_ceiling_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "speaker partitioning alone",
            json!({"ShowSpeakerLabels": true}),
        ),
        (
            "speaker partitioning beside channel identification",
            json!({"ShowSpeakerLabels": true, "ChannelIdentification": true}),
        ),
        (
            "speaker partitioning beside a whole alternatives pair",
            json!({"ShowSpeakerLabels": true, "ShowAlternatives": true, "MaxAlternatives": 2}),
        ),
        (
            "speaker partitioning with channel identification explicitly off",
            json!({"ShowSpeakerLabels": true, "ChannelIdentification": false}),
        ),
    ]
}

/// A request that asks for speaker partitioning without saying how many speakers to
/// partition into is refused with the WHOLE wording this service has for that condition —
/// both sentences, the requirement and the ceiling's span and meaning — and the same
/// wording from every settings shape of this service that carries the pair.
#[tokio::test]
async fn speaker_partitioning_with_no_ceiling_is_refused_with_the_whole_wording() {
    let transcribe = Transcribe::new();

    for family in families() {
        for (index, (row, settings)) in partitioning_without_a_ceiling_rows().iter().enumerate() {
            let case = format!("{} / {row}", family.case);
            let name = format!("partitioning-no-ceiling-{index}");
            let refused = transcribe
                .call(family.start, start_request(&family, &name, settings))
                .await;
            refused.refused(&case, 400, "BadRequestException");
            let message = refused.error_message(&case);
            assert_eq!(
                message, SPEAKER_PARTITIONING_REFUSAL,
                "case {case:?}: expected {SPEAKER_PARTITIONING_REFUSAL:?}, got {message:?}"
            );

            // A refused start stores nothing, so the name it asked for is unknown.
            read(&transcribe, &family, &name)
                .await
                .refused(&case, 400, "BadRequestException");
        }
    }

    // The Medical Scribe family carries the same pair in a settings shape of its own, and
    // its "one and only one of ChannelIdentification and ShowSpeakerLabels" rule leaves
    // exactly one row for the pair rule to decide.
    let case = "medical scribe job / speaker partitioning alone";
    let refused = transcribe
        .call(
            "StartMedicalScribeJob",
            scribe_request("scribe-partitioning-no-ceiling", &json!({"ShowSpeakerLabels": true})),
        )
        .await;
    refused.refused(case, 400, "BadRequestException");
    let message = refused.error_message(case);
    assert_eq!(
        message, SPEAKER_PARTITIONING_REFUSAL,
        "case {case:?}: expected {SPEAKER_PARTITIONING_REFUSAL:?}, got {message:?}"
    );
    transcribe
        .call(
            "GetMedicalScribeJob",
            json!({"MedicalScribeJobName": "scribe-partitioning-no-ceiling"}),
        )
        .await
        .refused(case, 400, "BadRequestException");
}

/// The wording above belongs to THAT condition alone: every other half-specified pair —
/// the speaker pair's other direction included — is refused with this service's one
/// template for a broken co-requirement, naming the member sent and the companion it
/// needs.
#[tokio::test]
async fn every_other_broken_settings_pair_keeps_the_services_companion_template() {
    let transcribe = Transcribe::new();

    let rows: Vec<(&str, Value, String)> = vec![
        (
            "the lowest published speaker ceiling, no partitioning asked for",
            json!({"MaxSpeakerLabels": 2}),
            companion_refusal("Settings.MaxSpeakerLabels", "Settings.ShowSpeakerLabels"),
        ),
        (
            "the highest published speaker ceiling, partitioning switched off",
            json!({"ShowSpeakerLabels": false, "MaxSpeakerLabels": 30}),
            companion_refusal("Settings.MaxSpeakerLabels", "Settings.ShowSpeakerLabels"),
        ),
        (
            "alternative transcriptions with no alternatives ceiling",
            json!({"ShowAlternatives": true}),
            companion_refusal("Settings.ShowAlternatives", "Settings.MaxAlternatives"),
        ),
        (
            "the highest published alternatives ceiling, none asked for",
            json!({"MaxAlternatives": 10}),
            companion_refusal("Settings.MaxAlternatives", "Settings.ShowAlternatives"),
        ),
    ];

    for family in families() {
        for (index, (row, settings, expected)) in rows.iter().enumerate() {
            let case = format!("{} / {row}", family.case);
            let name = format!("other-broken-pair-{index}");
            let refused = transcribe
                .call(family.start, start_request(&family, &name, settings))
                .await;
            refused.refused(&case, 400, "BadRequestException");
            let message = refused.error_message(&case);
            assert_eq!(
                message, *expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    let case = "medical scribe job / a speaker ceiling beside channel identification";
    let refused = transcribe
        .call(
            "StartMedicalScribeJob",
            scribe_request(
                "scribe-dangling-ceiling",
                &json!({"ChannelIdentification": true, "MaxSpeakerLabels": 2}),
            ),
        )
        .await;
    refused.refused(case, 400, "BadRequestException");
    let expected = companion_refusal("Settings.MaxSpeakerLabels", "Settings.ShowSpeakerLabels");
    let message = refused.error_message(case);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

#[tokio::test]
async fn a_start_whose_settings_pairs_hold_together_is_accepted_and_read_back() {
    let (transcribe, engine) = Transcribe::new_keeping_its_engine();

    for family in families() {
        for (index, (row, settings)) in whole_settings().iter().enumerate() {
            let case = format!("{} / {row}", family.case);
            let name = format!("whole-pair-{index}");
            transcribe
                .call(family.start, start_request(&family, &name, settings))
                .await
                .ok(&case);
            // Held as it is started ([`hold_jobs_in_flight`]): what a job reports its
            // settings as depends on whether the completion the clock owes it has been
            // materialised yet, so the read below meets the job still being processed —
            // the state a host fast enough to need no hold meets — instead of racing the
            // span it runs for
            // ([`the_settings_a_job_reports_follow_its_status_and_not_the_clock`] is where
            // both ends of that timeline are pinned).
            hold_jobs_in_flight(&engine);

            let fetched = read(&transcribe, &family, &name).await;
            let job = fetched.ok(&case)[family.record].clone();
            // A member the request left out is absent from the answer rather than
            // defaulted: nothing is invented for it.
            assert_eq!(
                job["Settings"], *settings,
                "case {case:?}: the stored job must report the settings it was started \
                 with, got {:?}",
                job["Settings"]
            );
        }
    }
}

/// The member both transcription families carry a job's status in
/// (`smithy_query(query="shape", shape="TranscriptionJob,MedicalTranscriptionJob")`), which
/// is the condition a wait for a finished job looks at.
const JOB_STATUS_MEMBER: &str = "TranscriptionJobStatus";

/// One row of [`the_settings_a_job_reports_follow_its_status_and_not_the_clock`]: the
/// settings a start asks for, and the ones the job reports once it has FINISHED.
///
/// The two options the service switches on or off for every job — channel identification
/// and alternative transcriptions — are reported at the value the job ran them at, so each
/// is `false` on a finished job whose request asked for neither; the members that name a
/// ceiling or a resource have no default and stay exactly as the request left them
/// (`smithy_query(query="doc", shape="MedicalTranscriptionJob", member="Settings")`).
fn reported_settings_rows() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "no Settings member at all",
            Value::Null,
            json!({"ChannelIdentification": false, "ShowAlternatives": false}),
        ),
        (
            "channel identification switched on",
            json!({"ChannelIdentification": true}),
            json!({"ChannelIdentification": true, "ShowAlternatives": false}),
        ),
        (
            "the speaker pair whole at the lowest published ceiling",
            json!({"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2}),
            json!({
                "ShowSpeakerLabels": true,
                "MaxSpeakerLabels": 2,
                "ChannelIdentification": false,
                "ShowAlternatives": false
            }),
        ),
        (
            "the alternatives pair whole at the highest published ceiling",
            json!({"ShowAlternatives": true, "MaxAlternatives": 10}),
            json!({
                "ShowAlternatives": true,
                "MaxAlternatives": 10,
                "ChannelIdentification": false
            }),
        ),
    ]
}

/// WHICH settings a job reports is decided by its status, never by how long the host took
/// to get to the read: a job still being processed reports the settings its request
/// spelled, and one whose clock-owed completion has been materialised reports the settings
/// it RAN with.
///
/// Neither end is raced. The first read is made with every started job HELD in flight
/// ([`hold_jobs_in_flight`]), which is what the suite's own read-back assertions above rely
/// on; the second is made after that hold is lifted
/// ([`release_held_job_completions`]) and the finished job is waited for by POLLING its
/// status through the harness's own loop — the condition, not a span — so a slow host only
/// makes the loop look again.
#[tokio::test]
async fn the_settings_a_job_reports_follow_its_status_and_not_the_clock() {
    let (transcribe, engine) = Transcribe::new_keeping_its_engine();

    for family in families() {
        for (index, (row, settings, effective)) in reported_settings_rows().iter().enumerate() {
            let case = format!("{} / {row}", family.case);
            let name = format!("reported-settings-{index}");
            transcribe
                .call(family.start, start_request(&family, &name, settings))
                .await
                .ok(&case);
            hold_jobs_in_flight(&engine);

            let fetched = read(&transcribe, &family, &name).await;
            let in_flight = fetched.ok(&case)[family.record]["Settings"].clone();
            assert_eq!(
                in_flight, *settings,
                "case {case:?}: a job still being processed reports the settings its \
                 request spelled, expected {settings:?}, got {in_flight:?}"
            );

            release_held_job_completions(&engine);
            let finished = transcribe
                .job_settled(
                    family.read,
                    family.read_name_member,
                    family.record,
                    JOB_STATUS_MEMBER,
                    &name,
                    None,
                )
                .await;
            assert_eq!(
                finished["Settings"], *effective,
                "case {case:?}: a finished job reports the settings it ran with, expected \
                 {effective:?}, got {:?}",
                finished["Settings"]
            );
        }
    }
}

/// The Medical Scribe family carries only the speaker pair (its settings shape has no
/// alternatives members), and its own "one and only one of ChannelIdentification and
/// ShowSpeakerLabels" rule already refuses a request that names no toggle — so the row
/// that the pair rule alone decides is a speaker ceiling beside channel
/// identification.
///
/// This family's jobs need no hold: completing one of them records where its output was
/// written and nothing else, so the settings it reports are the same before and after the
/// completion the clock owes it, and the read below cannot race that span.
#[tokio::test]
async fn a_medical_scribe_start_with_a_speaker_ceiling_and_no_partitioning_is_refused() {
    let transcribe = Transcribe::new();

    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a speaker ceiling beside channel identification",
            json!({"ChannelIdentification": true, "MaxSpeakerLabels": 2}),
            false,
        ),
        (
            "the highest published speaker ceiling beside channel identification",
            json!({"ChannelIdentification": true, "MaxSpeakerLabels": 30}),
            false,
        ),
        (
            "channel identification alone",
            json!({"ChannelIdentification": true}),
            true,
        ),
        (
            "the speaker pair whole",
            json!({"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2}),
            true,
        ),
    ];

    for (index, (case, settings, accepted)) in rows.iter().enumerate() {
        let name = format!("scribe-pair-{index}");
        let mut request = json!({
            "MedicalScribeJobName": name,
            "Media": {"MediaFileUri": "s3://example-media/two-channel.wav"},
            "OutputBucketName": "example-scribe-output",
            "DataAccessRoleArn": ROLE_ARN,
            "Settings": settings.clone()
        });
        if settings["ChannelIdentification"] == json!(true) {
            // "A MedicalScribeChannelDefinitions array should be set if and only if the
            // ChannelIdentification value of Settings is set to true."
            request.as_object_mut().expect("an object").insert(
                "ChannelDefinitions".to_string(),
                json!([
                    {"ChannelId": 0, "ParticipantRole": "CLINICIAN"},
                    {"ChannelId": 1, "ParticipantRole": "PATIENT"}
                ]),
            );
        }
        let reply = transcribe.call("StartMedicalScribeJob", request).await;
        if *accepted {
            reply.ok(case);
        } else {
            reply.refused(case, 400, "BadRequestException");
        }

        let fetched = transcribe
            .call(
                "GetMedicalScribeJob",
                json!({"MedicalScribeJobName": name}),
            )
            .await;
        if *accepted {
            // The settings the job was started with, plus the clinical-note template
            // its record materialises from the member's documented default ("The
            // default is HISTORY_AND_PHYSICAL", model doc for
            // `ClinicalNoteGenerationSettings$NoteTemplate`; pinned over the whole
            // template class by `crate::medical_scribe_clinical_note_template`).
            let mut expected = settings.clone();
            expected
                .as_object_mut()
                .expect("a row's settings are a JSON object")
                .insert(
                    "ClinicalNoteGenerationSettings".to_string(),
                    json!({"NoteTemplate": DEFAULT_NOTE_TEMPLATE}),
                );
            assert_eq!(
                fetched.ok(case)["MedicalScribeJob"]["Settings"],
                expected,
                "case {case:?}: the stored job must report the settings it was started \
                 with, expected {expected:?}, got {:?}",
                fetched.body
            );
        } else {
            // A refused start stores nothing, so the name it asked for is unknown.
            fetched.refused(case, 400, "BadRequestException");
        }
    }
}

/// The media the medical family's rows name, staged in the object store the two
/// medical-vocabulary tests below mount beside the service: with a store to ask, a
/// start whose media it does not hold is refused for the media, which is another
/// suite's subject (`crate::media_object_resolution`).
const STAGED_MEDIA: &[&str] = &["s3://example-media/dictation.wav"];

/// An emulator that can hold a USABLE custom medical vocabulary: the service with the
/// object store beside it, and the media the medical rows name already staged.
///
/// A custom medical vocabulary's terms come only from the table file at its
/// `VocabularyFileUri`, so a build that makes one `READY` needs a store that serves
/// that file ([`Transcribe::medical_vocabulary_ready`]).
/// The engine it is mounted on is handed back with it, so a test whose read has to meet a
/// job still being PROCESSED can hold that job's clock-owed completion
/// ([`hold_jobs_in_flight`]) rather than race the span it runs for.
async fn given_the_object_store() -> (Transcribe, Arc<engine::InMemoryEngine>) {
    let (transcribe, engine) = Transcribe::with_object_store_keeping_its_engine();
    transcribe.given_media_objects(STAGED_MEDIA).await;
    // The medical and Medical Scribe rows direct their output into a bucket of their own,
    // and a start naming one the store does not hold is refused for that bucket.
    transcribe.given_output_buckets().await;
    (transcribe, engine)
}

/// A start whose `Settings.VocabularyName` names a custom medical vocabulary this
/// account never created is refused and stores nothing; the same name, created and
/// built first, is accepted and read back.
///
/// Holding the name is what this test is about; that the vocabulary must also be in a
/// state a job may APPLY it in is the `medical_job_start_vocabulary_state` suite's
/// subject, so every vocabulary here is waited out until its build settled `READY`.
#[tokio::test]
async fn a_start_naming_a_custom_medical_vocabulary_this_account_lacks_is_refused() {
    let (transcribe, engine) = given_the_object_store().await;
    let family = families()
        .into_iter()
        .find(|family| family.start == "StartMedicalTranscriptionJob")
        .expect("the medical transcription family");

    // The name forms `VocabularyName`'s pattern allows (`^[0-9a-zA-Z._-]+$`),
    // including both published length bounds (`@length(min: 1, max: 200)`).
    let long_name = "v".repeat(200);
    let names = ["never-created", "a", "clinic.terms_2", "9", &long_name];

    for (index, vocabulary) in names.iter().enumerate() {
        let case = format!("a job naming the unheld custom medical vocabulary {vocabulary:?}");
        let name = format!("dangling-vocabulary-{index}");
        let refused = transcribe
            .call(
                family.start,
                start_request(&family, &name, &json!({"VocabularyName": vocabulary})),
            )
            .await;
        refused.refused(&case, 400, "BadRequestException");
        // The service's own not-found text names the KIND of resource and never
        // echoes the name the caller asked about — and the medical vocabulary family
        // is named with the PLAIN vocabulary noun, as its recorded refusal words it
        // (`crate::transcription_job_request_rules::not_found_message`).
        let message = refused.error_message(&case);
        assert_eq!(
            message,
            crate::transcription_job_request_rules::not_found_message("medical vocabulary"),
            "case {case:?}: unexpected refusal message, got {message:?}"
        );

        read(&transcribe, &family, &name)
            .await
            .refused(&case, 400, "BadRequestException");
    }

    for (index, vocabulary) in names.iter().enumerate() {
        let case = format!("a job naming the held custom medical vocabulary {vocabulary:?}");
        let name = format!("held-vocabulary-{index}");
        transcribe.medical_vocabulary_ready(vocabulary).await;
        transcribe
            .call(
                family.start,
                start_request(&family, &name, &json!({"VocabularyName": vocabulary})),
            )
            .await
            .ok(&case);
        // Held as it is started ([`hold_jobs_in_flight`]): a job reports the settings its
        // request spelled until the completion the clock owes it has been materialised,
        // and then the ones it RAN with, so the read below meets the job still being
        // processed instead of racing that span (the two ends of the timeline are pinned
        // by [`the_settings_a_job_reports_follow_its_status_and_not_the_clock`]).
        hold_jobs_in_flight(&engine);

        let fetched = read(&transcribe, &family, &name).await;
        assert_eq!(
            fetched.ok(&case)[family.record]["Settings"],
            json!({"VocabularyName": vocabulary}),
            "case {case:?}: the stored job must report the custom medical vocabulary it \
             was started with, got {:?}",
            fetched.body
        );
    }
}

/// The custom MEDICAL vocabularies are a family of their own: a custom vocabulary of
/// the same name is a different resource, so creating one does not make the name known
/// to a medical transcription job.
#[tokio::test]
async fn a_custom_vocabulary_does_not_stand_in_for_a_custom_medical_vocabulary() {
    let (transcribe, _engine) = given_the_object_store().await;
    let family = families()
        .into_iter()
        .find(|family| family.start == "StartMedicalTranscriptionJob")
        .expect("the medical transcription family");

    for (index, vocabulary) in ["plain-terms", "shared-name"].iter().enumerate() {
        let case = format!("a job naming the custom vocabulary {vocabulary:?}");
        transcribe
            .call(
                "CreateVocabulary",
                json!({
                    "VocabularyName": vocabulary,
                    "LanguageCode": "en-US",
                    "Phrases": ["Aardvark", "Transcribe"]
                }),
            )
            .await
            .ok(&case);

        let name = format!("wrong-family-{index}");
        transcribe
            .call(
                family.start,
                start_request(&family, &name, &json!({"VocabularyName": vocabulary})),
            )
            .await
            .refused(&case, 400, "BadRequestException");
        read(&transcribe, &family, &name)
            .await
            .refused(&case, 400, "BadRequestException");

        // Created in the MEDICAL family too, and built, the same name is accepted.
        transcribe.medical_vocabulary_ready(vocabulary).await;
        let accepted = format!("medical-family-{index}");
        transcribe
            .call(
                family.start,
                start_request(&family, &accepted, &json!({"VocabularyName": vocabulary})),
            )
            .await
            .ok(&case);
    }
}
