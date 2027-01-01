// SPDX-License-Identifier: CC0-1.0

//! The CEILING on the clinical text a medical coding job is started with, and what a note
//! past it earns.
//!
//! RULE under test: `StartMedicalCodingJob` accepts a clinical note of at most the number of
//! CHARACTERS the service states a ceiling for, and refuses a longer note at submit time with
//! the modelled client-input error — HTTP 400, `ValidationException` — whose sentence states
//! the limit the service enforced and nothing of the note, minting no job, no id and no ARN
//! for it. The bound is on CHARACTERS, not on bytes or on anything the encoding of the note
//! decides.
//!
//! Where the bound comes from. `StartMedicalCodingJobRequest$text` targets
//! `SensitiveNonEmptyString`, which declares a `@pattern` and NO `@length`
//! (`smithy_query(query="shape",shape="StartMedicalCodingJobRequest,SensitiveNonEmptyString",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`),
//! so the boundary walk measures the note in no way at all and the ceiling is the service's
//! own documented one ([`CEILING`]). The same query reports `ValidationException` among this
//! operation's errors, `@httpError 400`, and the operation's success code 200, which the
//! served rows assert.
//!
//! The rows differ along what the rule generalises over: WHERE the note sits relative to the
//! ceiling (one character below it, exactly on it, one past it, far past it) and WHAT its
//! characters are (one-byte, three-byte and four-byte ones) — so a note whose BYTES are far
//! past the ceiling while its characters are not is a served row, and a note at the ceiling
//! is served whatever its characters weigh. The 100,001-character note of the recorded
//! refusal is one row of that table.
//!
//! Every served row is read back through `GetMedicalCodingJob`, which reports the note it
//! coded: a start at the ceiling persists the whole note rather than a truncated one.
//!
//! The harness, the refusal readers and the job census are the parent suite's and its
//! siblings': one way of driving this service, not two.

use serde_json::{json, Value};

use service_com_amazonaws_connecthealth_connecthealth::state;

use super::withheld_request_values::stored_jobs;
use crate::domain_subscription_lifecycle::{detail_text, error_code, string_at, Emulator};

/// The Region every request of this suite is signed for.
const REGION: &str = "us-west-2";

/// The most characters of clinical text a medical coding job is started with: the ceiling the
/// service documents for the text submitted for medical coding, written here independently of
/// the constant the emulator enforces (which the first assertion below holds to it).
const CEILING: usize = 100_000;

/// The shape this service's model declares for invalid client input, and the status its
/// `@httpError` declares.
const INVALID_REQUEST: (u16, &str) = (400, "ValidationException");

/// The sentence a note past the ceiling earns, written here independently of the emulator's
/// own renderer: the fixed text is `Text field exceeds maximum length of ` and ` characters`,
/// and the only value between them is the limit the service enforced.
fn over_limit_sentence(limit: usize) -> String {
    format!("Text field exceeds maximum length of {limit} characters")
}

/// `POST /domain/{domainId}/medical-coding-job` — `StartMedicalCodingJob`'s route.
fn start_path(domain_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job")
}

/// `GET /domain/{domainId}/medical-coding-job/{jobId}` — `GetMedicalCodingJob`'s route.
fn job_path(domain_id: &str, job_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job/{job_id}")
}

/// A clinical note of exactly `characters` copies of `filler`, which is a value
/// `SensitiveNonEmptyString`'s own `@pattern` admits for every filler below (none of them is
/// whitespace).
fn note(filler: char, characters: usize) -> String {
    std::iter::repeat_n(filler, characters).collect()
}

/// A `StartMedicalCodingJob` body the model admits whole, carrying `text`.
fn start_body(text: &str) -> Value {
    json!({
        "text": text,
        "encounterContext": { "encounterType": "IN_PERSON", "encounterReason": "Annual physical" },
        "patientContext": { "sex": "UNKNOWN", "status": "ESTABLISHED" },
        "outputDataConfig": { "s3OutputPath": "s3://clinic-codes/over-limit/" },
        "clientToken": "a-client-token",
    })
}

#[tokio::test]
async fn a_note_past_the_text_ceiling_is_refused_and_one_within_it_is_coded() {
    assert_eq!(
        state::MAX_MEDICAL_CODING_TEXT_CHARS,
        CEILING,
        "the ceiling this service enforces must be the documented one, got {}",
        state::MAX_MEDICAL_CODING_TEXT_CHARS
    );

    let emulator = Emulator::new(REGION);
    let domain_id = string_at(
        &emulator
            .create_domain(&json!({ "name": "clinic-text-ceiling" }))
            .await,
        "domainId",
    );

    // Each row: where the note sits relative to the ceiling, what its characters are, and
    // whether the start is served. A `char` filler of 1, 3 and 4 UTF-8 bytes, so the rows
    // that are served on the character count include notes whose BYTES are far past it.
    let rows: Vec<(&str, char, usize, bool)> = vec![
        ("a note one character below the ceiling", 'a', CEILING - 1, true),
        ("a note of exactly the ceiling", 'a', CEILING, true),
        ("a note one character past the ceiling", 'a', CEILING + 1, false),
        ("a note far past the ceiling", 'a', CEILING + 4_096, false),
        (
            "a note of three-byte characters at the ceiling, 300,000 bytes",
            '\u{754c}',
            CEILING,
            true,
        ),
        (
            "a note of three-byte characters one character past the ceiling",
            '\u{754c}',
            CEILING + 1,
            false,
        ),
        (
            "a note of four-byte characters whose bytes alone are past the ceiling",
            '\u{1fa7a}',
            CEILING / 2,
            true,
        ),
    ];

    for (case, filler, characters, served) in rows {
        let text = note(filler, characters);
        assert_eq!(
            text.chars().count(),
            characters,
            "case {case:?}: the note must carry {characters} characters, got {}",
            text.chars().count()
        );
        let held_before = stored_jobs(&emulator, &domain_id);
        let (status, answered) = emulator
            .send("POST", &start_path(&domain_id), Some(&start_body(&text)))
            .await;

        if !served {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                INVALID_REQUEST,
                "case {case:?}: expected {INVALID_REQUEST:?}, got {status} with {answered}"
            );
            let stated = detail_text(case, &answered);
            let expected = over_limit_sentence(CEILING);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // Nothing of the note itself: neither a passage of it nor the length it was
            // measured at — only the limit the service enforced.
            let rendered = answered.to_string();
            let passage: String = std::iter::repeat_n(filler, 8).collect();
            for disclosed in [passage.as_str(), &characters.to_string()] {
                assert!(
                    !rendered.contains(disclosed),
                    "case {case:?}: the refusal must not state {disclosed:?}, got {rendered}"
                );
            }
            assert_eq!(
                stored_jobs(&emulator, &domain_id),
                held_before,
                "case {case:?}: a refused start must persist no job, the domain held \
                 {held_before} before it"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the modelled success code 200, got {status} with {answered}"
        );
        let job_id = string_at(&answered, "jobId");
        assert_eq!(
            stored_jobs(&emulator, &domain_id),
            held_before + 1,
            "case {case:?}: a served start must persist exactly one job, the domain held \
             {held_before} before it"
        );

        // Read the job back: the reader reports the note it codes, so a start at the ceiling
        // is shown to have persisted the whole note.
        let (read_status, read) = emulator
            .send("GET", &job_path(&domain_id, &job_id), None)
            .await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: GetMedicalCodingJob must answer 200, got {read_status} with {read}"
        );
        assert_eq!(
            string_at(&read, "jobId"),
            job_id,
            "case {case:?}: the reader must answer about the started job, got {read}"
        );
        let coded = string_at(&read, "text");
        assert_eq!(
            coded.chars().count(),
            characters,
            "case {case:?}: the persisted note must carry all {characters} characters, got {}",
            coded.chars().count()
        );
        assert_eq!(
            coded, text,
            "case {case:?}: the persisted note must be the submitted one"
        );
    }
}
