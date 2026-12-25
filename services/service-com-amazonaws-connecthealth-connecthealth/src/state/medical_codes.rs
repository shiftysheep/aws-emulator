// SPDX-License-Identifier: CC0-1.0

//! The medical codes a completed coding job reports, and the document it writes them in.
//!
//! # Where the codes come from
//!
//! The operation "generates medical codes (ICD-10 and CPT) for clinical text"
//! (`smithy_query(query="doc",shape="StartMedicalCodingJob",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`),
//! and nothing in THIS service links clinical text to a code set. The component that does is
//! Amazon Comprehend Medical's ICD-10-CM ontology linking (`InferICD10CM`), which this
//! emulator mounts beside this service, so the codes a job reports are the codes THAT plane
//! returned for the job's own stored text — asked over the emulator's in-process transport,
//! exactly as this service asks a FHIR server about a patient ([`super::insights_run`]) and
//! writes a job's work product into an object store ([`super::object_store_write`]). No
//! second terminology is held here, and nothing in this module reads a code off the text
//! itself.
//!
//! What an answer ESTABLISHES follows the same asymmetry those hops keep
//! ([`CodingAnswer`]): the entities it reports are the codes of the note, an ANSWERED
//! refusal is a note this emulator could not link at all (the linking pass accepts at most
//! the 10,000 characters its `OntologyLinkingBoundedLengthString` declares), and a call
//! NOTHING answered — no ontology-linking plane is mounted in this assembly — establishes
//! nothing, so the job keeps the write it owes rather than storing a document that reports
//! no codes nobody looked for.
//!
//! # The document
//!
//! The model declares no shape for the body — `medicalCodingOutput` carries only the URI of
//! the object
//! (`smithy_query(query="shape",shape="MedicalCodingOutput",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`)
//! — so its composition is RECORDED behaviour, stated here once: a single top-level
//! `medicalCodes` array, each of whose entries carries
//!
//! * `sequence`, the entry's ordinal in that array, counted from one;
//! * `system`, the code set the code belongs to ([`ICD10_CODE_SYSTEM`] for a code the
//!   ICD-10-CM pass linked, [`CPT_CODE_SYSTEM`] for the procedure an encounter is coded as);
//! * `name`, the code itself, as that code set spells it;
//! * `description`, that code set's OWN descriptor for the code, with any applied modifier
//!   appended in the one form the document states modifiers in
//!   ([`described_with_modifiers`]);
//! * `unit`, how many of it the note supports — one per coded note ([`CODE_UNIT`]);
//! * `confidence`, the coding pass's own score for the entry, between zero and one;
//! * `linkedCodes`, the entries this one is justified BY — empty for a code read straight
//!   off the note, and naming the diagnosis entries a procedure line item is supported by,
//!   each with its own `name`, `system`, `sequence` and the `linkageSequence` it is named
//!   under here;
//! * `modifiers`, carried only where a modifier applies, each naming its own code and that
//!   code set's descriptor for it; and
//! * `evidence`, the passages of the note the entry was read from — the note's SENTENCES,
//!   each carrying the passage `text` together with the `startOffset` and `endOffset` it
//!   sits at in the job's own input text.
//!
//! An offset counts CHARACTERS of that text, so `text[startOffset..endOffset]` is literally
//! the passage. The linking pass reports its own offsets in UTF-16 code units, which is how
//! Amazon Comprehend Medical counts a character, so each span is re-expressed in the note's
//! characters here ([`character_span`]) and then widened to the SENTENCE it was read in
//! ([`note_sentences`]) — a code is read from a statement of the note, not from a bare term,
//! so what it cites is the statement — and a span that cuts no passage of the note it was
//! reported for is not carried into the document at all.

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;
use ::unicode_segmentation::UnicodeSegmentation;

use crate::ops::types::{MedicalCodesEncounterContext, MedicalCodesPatientContext};

/// The PROCEDURE a coded encounter is billed as: the office-visit code the encounter the
/// start configured selects, the modifiers that encounter carries, and the descriptor its
/// code set states for each of them.
mod encounter_procedure;
pub use encounter_procedure::*;

/// The code set a code the ICD-10-CM ontology-linking pass returned belongs to, as the
/// document's `system` member names it.
pub const ICD10_CODE_SYSTEM: &str = "ICD10";

/// How many of one code a coded note reports.
///
/// The document states a code once per note, with the quantity one: a note is the
/// documentation of a single encounter, however many of its passages state the code.
pub const CODE_UNIT: u32 = 1;

/// The signing name the ontology-linking plane authenticates a request under (that model's
/// `sigv4Name` / `endpointPrefix`,
/// `smithy_query(query="service_info",model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json")`).
const LINKING_SIGNING_NAME: &str = "comprehendmedical";

/// The `X-Amz-Target` the ICD-10-CM linking operation is addressed by: that service's own
/// target prefix and the operation name, which is how an `awsJson1_1` request names what it
/// calls.
const LINKING_TARGET: &str = "ComprehendMedical_20181030.InferICD10CM";

/// The media type an `awsJson1_1` request and its answer carry.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The most bytes an answer to the linking call is read from: a bound on what this service
/// holds in memory for one job, since the entity list the plane reports grows with the note
/// it was given.
const MAX_LINKING_ANSWER_BYTES: usize = 1 << 20;

/// The member the linking request carries the text in, and the members of its answer this
/// service reads
/// (`smithy_query(query="closure",operation="InferICD10CM",model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json")`).
const TEXT_MEMBER: &str = "Text";
const ENTITIES_MEMBER: &str = "Entities";
const CONCEPTS_MEMBER: &str = "ICD10CMConcepts";
const CODE_MEMBER: &str = "Code";
const DESCRIPTION_MEMBER: &str = "Description";
const SCORE_MEMBER: &str = "Score";
const BEGIN_OFFSET_MEMBER: &str = "BeginOffset";
const END_OFFSET_MEMBER: &str = "EndOffset";

/// How many places of a score the document states.
///
/// The pass reports its scores in single precision; the document states them to the
/// hundredth, so widening one to the double precision JSON carries cannot write digits no
/// pass ever reported.
const CONFIDENCE_PLACES: f64 = 100.0;

/// One passage of the note a code was read from: the passage itself, and where it sits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// The passage, which is literally the note's characters between the two offsets.
    pub text: String,
    /// The character offset the passage starts at.
    pub start_offset: usize,
    /// The character offset one past its last character.
    pub end_offset: usize,
}

/// One entry of the codes document: a code the encounter supports, what that code set says
/// it means, how sure the pass is of it, what justifies it and every passage it was read
/// from.
#[derive(Debug, Clone, PartialEq)]
pub struct MedicalCode {
    /// Its ordinal in the document, counted from one — what a [`LinkedCode`] names it by.
    pub sequence: u32,
    /// The code set it belongs to, as the document names that set.
    pub system: String,
    /// The code itself, as that code set spells it.
    pub name: String,
    /// That code set's descriptor for the code, with any applied modifier appended.
    pub description: String,
    pub unit: u32,
    /// The coding pass's own score for this entry, between zero and one.
    pub confidence: f32,
    /// The entries this one is justified by: empty for a code read off the note itself.
    pub linked_codes: Vec<LinkedCode>,
    /// The modifiers that apply to the code, empty where none does.
    pub modifiers: Vec<CodeModifier>,
    pub evidence: Vec<Evidence>,
}

/// One entry another entry is justified BY, as that entry names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedCode {
    /// The linked entry's code, as its code set spells it.
    pub name: String,
    /// The code set that entry belongs to.
    pub system: String,
    /// Which of this entry's linkages it is, counted from one.
    pub linkage_sequence: u32,
    /// The linked entry's own [`MedicalCode::sequence`] in the document.
    pub sequence: u32,
}

/// One modifier applied to a code: the modifier itself and its code set's descriptor for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeModifier {
    pub code: String,
    pub description: String,
}

/// What asking the ontology-linking plane about a job's text established.
#[derive(Debug, Clone, PartialEq)]
pub enum CodingAnswer {
    /// The plane linked the note, and these are the codes it returned — EMPTY for a note it
    /// linked no code in, which is that plane reporting that the note supports none.
    Coded(Vec<MedicalCode>),
    /// The plane ANSWERED a refusal: it could not link this note at all.
    Refused,
    /// Nothing that links an ontology answered, so nothing is established about the note.
    Unanswered,
}

/// Ask the ICD-10-CM ontology-linking plane for the codes of `text`, in `region`, over this
/// emulator's own in-process transport.
///
/// The call reaches no network: it goes back into this same emulator, carries the credential
/// the framework hands this service (signed through the workspace's one in-process signer,
/// under the signing name that plane authenticates), and is answered by whatever
/// ontology-linking plane this assembly mounts.
pub async fn infer_medical_codes(
    callback: &EmbeddedEmulator,
    region: &str,
    text: &str,
) -> CodingAnswer {
    // The Region lands in the authority the question is addressed to, so it is held to the
    // Region-label form first, as every in-process question of this workspace holds it.
    let Some(region_label) = ::service_common::arn::region_label(region) else {
        return CodingAnswer::Unanswered;
    };
    let host = format!("{LINKING_SIGNING_NAME}.{region_label}.amazonaws.com");
    let Ok(payload) = ::serde_json::to_vec(&::serde_json::json!({ TEXT_MEMBER: text })) else {
        return CodingAnswer::Unanswered;
    };
    let Ok(mut request) = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", AWS_JSON_1_1)
        .header(::service_common::rpc_target::TARGET_HEADER, LINKING_TARGET)
        .body(payload)
    else {
        return CodingAnswer::Unanswered;
    };
    if ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        LINKING_SIGNING_NAME,
        region_label,
        callback,
    )
    .await
    .is_err()
    {
        return CodingAnswer::Unanswered;
    }
    let (parts, payload) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(payload)));
    let Ok(request) = ::aws_smithy_runtime_api::http::Request::try_from(request) else {
        return CodingAnswer::Unanswered;
    };
    let connector = callback.http_connector();
    let Ok(answer) = HttpConnector::call(&connector, request).await else {
        return CodingAnswer::Unanswered;
    };
    let linked = answer.status().is_success();
    let Some(bytes) = answer.body().bytes() else {
        return CodingAnswer::Unanswered;
    };
    if bytes.len() > MAX_LINKING_ANSWER_BYTES {
        return CodingAnswer::Unanswered;
    }
    // A call the front door refused reached no service at all, so it establishes nothing —
    // told from an addressed service's own answer by the workspace's one reading of that
    // refusal.
    if ::service_common::in_process_refusal::is_transport_refusal(bytes) {
        return CodingAnswer::Unanswered;
    }
    if !linked {
        return CodingAnswer::Refused;
    }
    let Ok(document) = ::serde_json::from_slice::<::serde_json::Value>(bytes) else {
        return CodingAnswer::Unanswered;
    };
    // Only an answer carrying the list that operation reports is an answer about the note.
    let Some(entities) = document
        .get(ENTITIES_MEMBER)
        .and_then(::serde_json::Value::as_array)
    else {
        return CodingAnswer::Unanswered;
    };
    CodingAnswer::Coded(codes_from_entities(text, entities))
}

/// The CHARACTER span of `text` that the UTF-16 code-unit span `begin..end` names.
///
/// The linking pass counts a character as Amazon Comprehend Medical counts one — in UTF-16
/// code units — while this document's offsets index the note's characters, so one span is
/// re-expressed in the other's unit here. `None` when either end falls inside a character or
/// past the end of the note, which is a span that cuts no passage of it.
fn character_span(text: &str, begin: usize, end: usize) -> Option<(usize, usize)> {
    if end < begin {
        return None;
    }
    let mut units = 0usize;
    let mut characters = 0usize;
    let mut start_at = None;
    let mut end_at = None;
    for character in text.chars() {
        if units == begin {
            start_at = Some(characters);
        }
        if units == end {
            end_at = Some(characters);
        }
        units += character.len_utf16();
        characters += 1;
    }
    // The end of the text is a position a span may name: an entity running to the last
    // character ends there.
    if units == begin {
        start_at = Some(characters);
    }
    if units == end {
        end_at = Some(characters);
    }
    Some((start_at?, end_at?))
}

/// The SENTENCES of `text`, each with the character offsets it sits at.
///
/// A sentence is where one statement of a note ends and the next begins, so the passages a
/// code cites are cut here rather than at a term: the boundaries are the published Unicode
/// text-segmentation ones (UAX #29, read from the maintained implementation), and the
/// whitespace between two sentences belongs to neither, so a cited passage is the statement
/// itself and `text[startOffset..endOffset]` is literally that passage.
#[must_use]
pub fn note_sentences(text: &str) -> Vec<Evidence> {
    let mut sentences: Vec<Evidence> = Vec::new();
    let mut characters_before = 0usize;
    for piece in text.split_sentence_bounds() {
        let stated = piece.trim();
        let leading = piece.len() - piece.trim_start().len();
        let start_offset = characters_before + piece[..leading].chars().count();
        characters_before += piece.chars().count();
        if stated.is_empty() {
            continue;
        }
        sentences.push(Evidence {
            text: stated.to_string(),
            start_offset,
            end_offset: start_offset + stated.chars().count(),
        });
    }
    sentences
}

/// The sentence of the note that the character span `start..end` was read in — the first one
/// the span reaches into. `None` when the span reaches into none, which is a span that cuts
/// no statement of the note.
fn citing_sentence(sentences: &[Evidence], start: usize, end: usize) -> Option<Evidence> {
    sentences
        .iter()
        .find(|sentence| sentence.start_offset < end && start < sentence.end_offset)
        .cloned()
}

/// A score as the document STATES it: the pass's own score, to the hundredth.
#[must_use]
pub fn stated_confidence(confidence: f32) -> f64 {
    (f64::from(confidence) * CONFIDENCE_PLACES).round() / CONFIDENCE_PLACES
}

/// A descriptor as an entry carries it: the code set's own descriptor for the code, with the
/// codes of every applied modifier appended in the one form the document states them in.
#[must_use]
pub fn described_with_modifiers(description: &str, modifiers: &[CodeModifier]) -> String {
    if modifiers.is_empty() {
        return description.to_string();
    }
    let codes: Vec<&str> = modifiers
        .iter()
        .map(|modifier| modifier.code.as_str())
        .collect();
    format!("{description} (Modifiers: {})", codes.join(", "))
}

/// The codes `entities` reports for `text`, as the document carries them.
///
/// One entry per CODE: an entity the pass linked to a code is a statement of that code, so
/// two entities linked to one code are two cited sentences of one entry rather than two
/// entries. An entity the pass linked no code to states no code, and one whose span cuts no
/// passage of the note cites nothing, so neither is carried. The order is the order the pass
/// reports its entities in, which is the order the note states them, and that order is what
/// each entry's `sequence` counts.
///
/// Each entry is DESCRIBED and SCORED by the pass that linked it: the descriptor is the one
/// the ontology states for the code, and the confidence is that pass's own score for the
/// match — the strongest score of the statements the entry is read from, since one entry
/// reports one code however many statements support it.
#[must_use]
pub fn codes_from_entities(text: &str, entities: &[::serde_json::Value]) -> Vec<MedicalCode> {
    let sentences = note_sentences(text);
    let mut codes: Vec<MedicalCode> = Vec::new();
    for entity in entities {
        // The linked concepts are ranked by the pass's own score, so the code of the entity
        // is the one it ranked first.
        let concept = entity
            .get(CONCEPTS_MEMBER)
            .and_then(::serde_json::Value::as_array)
            .and_then(|concepts| concepts.first());
        let linked = concept
            .and_then(|concept| concept.get(CODE_MEMBER))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        if linked.is_empty() {
            continue;
        }
        let descriptor = concept
            .and_then(|concept| concept.get(DESCRIPTION_MEMBER))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        // The score of the MATCH is the linked concept's own; an answer that scores only the
        // span it placed is read for that score instead.
        let confidence = concept
            .and_then(|concept| concept.get(SCORE_MEMBER))
            .or_else(|| entity.get(SCORE_MEMBER))
            .and_then(::serde_json::Value::as_f64)
            .unwrap_or_default()
            .clamp(0.0, 1.0) as f32;
        let begin = entity
            .get(BEGIN_OFFSET_MEMBER)
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or_default();
        let end = entity
            .get(END_OFFSET_MEMBER)
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or_default();
        let Some((start_offset, end_offset)) = usize::try_from(begin)
            .ok()
            .zip(usize::try_from(end).ok())
            .and_then(|(begin, end)| character_span(text, begin, end))
        else {
            continue;
        };
        // A span of no characters states nothing, whatever sits around it.
        if end_offset <= start_offset {
            continue;
        }
        let Some(evidence) = citing_sentence(&sentences, start_offset, end_offset) else {
            continue;
        };
        match codes.iter_mut().find(|code| code.name == linked) {
            Some(code) => {
                code.confidence = code.confidence.max(confidence);
                if !code.evidence.contains(&evidence) {
                    code.evidence.push(evidence);
                }
            }
            None => codes.push(MedicalCode {
                sequence: u32::try_from(codes.len() + 1).unwrap_or(u32::MAX),
                system: ICD10_CODE_SYSTEM.to_string(),
                name: linked.to_string(),
                description: descriptor.to_string(),
                unit: CODE_UNIT,
                confidence,
                linked_codes: Vec::new(),
                modifiers: Vec::new(),
                evidence: vec![evidence],
            }),
        }
    }
    codes
}

/// Every entry a coded job reports: the DIAGNOSES the ontology-linking pass read off the
/// job's own note, in the order the note states them, and then the PROCEDURE the encounter
/// the start configured is coded as — the note is coded into both ontologies, and the
/// procedure line item names the diagnoses that justify it
/// ([`encounter_procedure`]).
///
/// A job whose start configured no encounter is coded into diagnoses alone: there is no
/// encounter to bill, and this service reads no procedure off the note itself.
#[must_use]
pub fn coded_entries(
    text: &str,
    diagnoses: Vec<MedicalCode>,
    patient_context: Option<&MedicalCodesPatientContext>,
    encounter_context: Option<&MedicalCodesEncounterContext>,
) -> Vec<MedicalCode> {
    let mut entries = diagnoses;
    if let Some(procedure) =
        encounter_procedure(text, &entries, patient_context, encounter_context)
    {
        entries.push(procedure);
    }
    entries
}

/// The document a completed job stores at the location it reports: `codes`, under the one
/// top-level member the recorded object carries.
#[must_use]
pub fn medical_codes_document(codes: &[MedicalCode]) -> ::serde_json::Value {
    let codes: Vec<::serde_json::Value> = codes.iter().map(code_entry).collect();
    ::serde_json::json!({ "medicalCodes": codes })
}

/// One entry of that document, as the recorded object spells its members.
fn code_entry(code: &MedicalCode) -> ::serde_json::Value {
    let mut entry = ::serde_json::json!({
        "sequence": code.sequence,
        "system": code.system,
        "name": code.name,
        "description": code.description,
        "unit": code.unit,
        "confidence": stated_confidence(code.confidence),
        "linkedCodes": code
            .linked_codes
            .iter()
            .map(|linked| ::serde_json::json!({
                "name": linked.name,
                "system": linked.system,
                "linkageSequence": linked.linkage_sequence,
                "sequence": linked.sequence,
            }))
            .collect::<Vec<_>>(),
        "evidence": code
            .evidence
            .iter()
            .map(|passage| ::serde_json::json!({
                "text": passage.text,
                "startOffset": passage.start_offset,
                "endOffset": passage.end_offset,
            }))
            .collect::<Vec<_>>(),
    });
    // The modifiers are carried only where one applies: an entry no modifier applies to
    // states none rather than an empty list.
    if !code.modifiers.is_empty() {
        if let Some(members) = entry.as_object_mut() {
            members.insert(
                "modifiers".to_string(),
                ::serde_json::json!(code
                    .modifiers
                    .iter()
                    .map(|modifier| ::serde_json::json!({
                        "code": modifier.code,
                        "description": modifier.description,
                    }))
                    .collect::<Vec<_>>()),
            );
        }
    }
    entry
}

/// The same document over DRAWN notes and DRAWN spans: the invariant every cited passage
/// satisfies, asserted over the class of notes a job can carry rather than over picked ones.
#[cfg(test)]
mod drawn_notes;

#[cfg(test)]
mod tests {
    use super::*;

    use ::serde_json::json;

    /// One entity as the linking pass reports it, with its offsets in UTF-16 code units and
    /// its linked concepts ranked by that pass's own score.
    fn entity(text: &str, begin: usize, end: usize, code: &str) -> ::serde_json::Value {
        json!({
            "Text": text,
            "BeginOffset": begin,
            "EndOffset": end,
            "ICD10CMConcepts": [
                { "Code": code, "Description": "the concept it ranked first", "Score": 0.9 },
                { "Code": "Z00.00", "Description": "a lower-ranked candidate", "Score": 0.1 },
            ],
        })
    }

    /// Every passage a code cites is a SENTENCE of the note, literally the note's characters
    /// between the offsets it is cited with — the invariant a consumer cuts the note by —
    /// whatever the note is, and it is the sentence the mention it was read from sits in.
    #[test]
    fn every_cited_passage_is_the_sentence_the_code_was_read_in() {
        // The rows differ along what the rule generalises over: where in the note the mention
        // sits, how many sentences the note states and which of them a code is read from, how
        // many codes are reported, whether one code is stated twice, and whether the note
        // carries characters outside ASCII or outside the Basic Multilingual Plane, where one
        // character advances a reported offset by two.
        let rows: Vec<(&str, String, Vec<::serde_json::Value>)> = vec![
            (
                "one code in a note of one sentence",
                "cough since Monday".to_string(),
                vec![entity("cough", 0, 5, "R05.9")],
            ),
            (
                "one code at the very end of the note",
                "the patient reports a cough".to_string(),
                vec![entity("cough", 22, 27, "R05.9")],
            ),
            (
                "two codes in one sentence",
                "hypertension and asthma".to_string(),
                vec![
                    entity("hypertension", 0, 12, "I10"),
                    entity("asthma", 17, 23, "J45.909"),
                ],
            ),
            (
                "one code stated twice in one sentence",
                "cough; the cough is dry".to_string(),
                vec![
                    entity("cough", 0, 5, "R05.9"),
                    entity("cough", 11, 16, "R05.9"),
                ],
            ),
            (
                "a code read from the second sentence of three",
                "The patient is well. Hypertension is stable. Review in a year.".to_string(),
                vec![entity("Hypertension", 21, 33, "I10")],
            ),
            (
                "one code stated in two sentences of a note",
                "The cough is dry. Review in a week. The cough is unchanged.".to_string(),
                vec![
                    entity("cough", 4, 9, "R05.9"),
                    entity("cough", 40, 45, "R05.9"),
                ],
            ),
            (
                "a note whose sentences are written on their own lines",
                "Hypertension is stable\nAsthma is unchanged\n".to_string(),
                vec![
                    entity("Hypertension", 0, 12, "I10"),
                    entity("Asthma", 23, 29, "J45.909"),
                ],
            ),
            (
                "a note carrying a character outside the Basic Multilingual Plane",
                "🩺 cough noted".to_string(),
                vec![entity("cough", 3, 8, "R05.9")],
            ),
            (
                "a note carrying characters outside ASCII",
                "fièvre et cough".to_string(),
                vec![entity("cough", 10, 15, "R05.9")],
            ),
        ];
        for (case, note, entities) in &rows {
            let characters: Vec<char> = note.chars().collect();
            let sentences = note_sentences(note);
            let codes = codes_from_entities(note, entities);
            assert!(
                !codes.is_empty(),
                "case {case:?}: a linked note must report the codes the pass returned, got \
                 {codes:?}"
            );
            for code in &codes {
                assert_eq!(
                    (code.system.as_str(), code.unit),
                    (ICD10_CODE_SYSTEM, CODE_UNIT),
                    "case {case:?}: a linked code names its set and one unit, got {code:?}"
                );
                assert!(
                    !code.evidence.is_empty(),
                    "case {case:?}: a reported code cites the note, got {code:?}"
                );
                for passage in &code.evidence {
                    let cut: String = characters
                        .get(passage.start_offset..passage.end_offset)
                        .unwrap_or_default()
                        .iter()
                        .collect();
                    assert_eq!(
                        cut, passage.text,
                        "case {case:?}: the note at {}..{} must be the cited passage, got \
                         {cut:?} for {passage:?}",
                        passage.start_offset, passage.end_offset
                    );
                    assert!(
                        sentences.contains(passage),
                        "case {case:?}: a cited passage is a sentence of the note, got \
                         {passage:?} against {sentences:?}"
                    );
                }
            }
        }
    }

    /// The sentences of a note are its own statements: each is literally the note between its
    /// offsets, they are in the order the note writes them, and the whitespace between two of
    /// them belongs to neither.
    #[test]
    fn the_sentences_of_a_note_are_its_statements_in_order() {
        // The rows differ along how the note separates its statements and what it is written
        // in, which is what the segmentation generalises over.
        let rows: Vec<(&str, &str, Vec<&str>)> = vec![
            ("a note of one statement", "Cough since Monday", vec!["Cough since Monday"]),
            (
                "statements separated by one space",
                "The cough is dry. Review in a week.",
                vec!["The cough is dry.", "Review in a week."],
            ),
            (
                "statements separated by more whitespace",
                "The cough is dry.   Review in a week.",
                vec!["The cough is dry.", "Review in a week."],
            ),
            (
                "statements written on their own lines",
                "Hypertension is stable\nAsthma is unchanged\n",
                vec!["Hypertension is stable", "Asthma is unchanged"],
            ),
            (
                "statements ending in a question and an exclamation",
                "Is the cough dry? It is!",
                vec!["Is the cough dry?", "It is!"],
            ),
            (
                "a note written outside ASCII",
                "La fièvre est stable. Révision dans un an.",
                vec!["La fièvre est stable.", "Révision dans un an."],
            ),
            ("a note of no statement at all", "   ", Vec::new()),
        ];
        for (case, note, expected) in &rows {
            let sentences = note_sentences(note);
            assert_eq!(
                sentences
                    .iter()
                    .map(|sentence| sentence.text.as_str())
                    .collect::<Vec<_>>(),
                *expected,
                "case {case:?}: expected {expected:?}, got {sentences:?}"
            );
            let characters: Vec<char> = note.chars().collect();
            let mut previous_end = 0usize;
            for sentence in &sentences {
                let cut: String = characters
                    .get(sentence.start_offset..sentence.end_offset)
                    .unwrap_or_default()
                    .iter()
                    .collect();
                assert_eq!(
                    cut, sentence.text,
                    "case {case:?}: the note at {}..{} must be the sentence, got {cut:?}",
                    sentence.start_offset, sentence.end_offset
                );
                assert!(
                    previous_end <= sentence.start_offset
                        && sentence.start_offset < sentence.end_offset,
                    "case {case:?}: the sentences are ordered and do not overlap, got \
                     {sentence:?} after {previous_end}"
                );
                previous_end = sentence.end_offset;
            }
        }
    }

    /// A code is reported exactly for an entity the pass LINKED, with the code it ranked
    /// first; an entity it linked nothing to, and a span that cuts no passage of the note,
    /// report nothing.
    #[test]
    fn only_a_linked_entity_whose_span_cuts_the_note_is_reported() {
        let note = "cough since Monday";
        // One row per answer shape the pass can report, over the same note.
        let rows: Vec<(&str, Vec<::serde_json::Value>, Vec<&str>)> = vec![
            (
                "a linked entity",
                vec![entity("cough", 0, 5, "R05.9")],
                vec!["R05.9"],
            ),
            (
                "an entity with no linked concept",
                vec![json!({
                    "Text": "Monday",
                    "BeginOffset": 12,
                    "EndOffset": 18,
                    "ICD10CMConcepts": [],
                })],
                Vec::new(),
            ),
            (
                "an entity carrying no concepts member at all",
                vec![json!({ "Text": "cough", "BeginOffset": 0, "EndOffset": 5 })],
                Vec::new(),
            ),
            (
                "a span past the end of the note",
                vec![entity("cough", 100, 105, "R05.9")],
                Vec::new(),
            ),
            ("an empty span", vec![entity("", 5, 5, "R05.9")], Vec::new()),
            ("no entity at all", Vec::new(), Vec::new()),
        ];
        for (case, entities, expected) in &rows {
            let reported: Vec<String> = codes_from_entities(note, entities)
                .into_iter()
                .map(|code| code.name)
                .collect();
            assert_eq!(
                reported,
                expected
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<_>>(),
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// Two entities linked to ONE code are one entry citing each STATEMENT that code was read
    /// from, in the order the note states them, and a statement is cited once however many
    /// mentions of the code it carries.
    #[test]
    fn entities_sharing_a_code_are_one_entry() {
        // The rows differ along where in the note the mentions of one code sit, which is what
        // the rule generalises over.
        /// One row: the case, the note, the entities the pass reports for it and the spans the
        /// entry must then cite.
        struct SharedCodeRow {
            case: &'static str,
            note: &'static str,
            entities: Vec<::serde_json::Value>,
            cited: Vec<(usize, usize)>,
        }
        let rows: Vec<SharedCodeRow> = vec![
            SharedCodeRow {
                case: "two mentions in one statement",
                note: "cough; the cough is dry",
                entities: vec![
                    entity("cough", 0, 5, "R05.9"),
                    entity("cough", 11, 16, "R05.9"),
                ],
                cited: vec![(0, 23)],
            },
            SharedCodeRow {
                case: "the same mention reported twice",
                note: "cough; the cough is dry",
                entities: vec![
                    entity("cough", 11, 16, "R05.9"),
                    entity("cough", 11, 16, "R05.9"),
                ],
                cited: vec![(0, 23)],
            },
            SharedCodeRow {
                case: "mentions in two statements of the note",
                note: "The cough is dry. Review in a week. The cough is unchanged.",
                entities: vec![
                    entity("cough", 4, 9, "R05.9"),
                    entity("cough", 40, 45, "R05.9"),
                ],
                cited: vec![(0, 17), (36, 59)],
            },
        ];
        for row in &rows {
            let SharedCodeRow {
                case,
                note,
                entities,
                cited,
            } = row;
            let codes = codes_from_entities(note, entities);
            assert_eq!(
                codes.len(),
                1,
                "case {case:?}: one code is one entry however many statements state it, got \
                 {codes:?}"
            );
            assert_eq!(
                codes
                    .first()
                    .map(|code| code
                        .evidence
                        .iter()
                        .map(|passage| (passage.start_offset, passage.end_offset))
                        .collect::<Vec<_>>())
                    .unwrap_or_default(),
                *cited,
                "case {case:?}: expected {cited:?}, got {codes:?}"
            );
            assert_eq!(
                codes.first().map(|code| code.sequence),
                Some(1),
                "case {case:?}: the first entry of the document is numbered one, got {codes:?}"
            );
        }
    }

    /// The document carries, under the one top-level member the recorded object carries, EVERY
    /// member of an entry: its ordinal, its code set, its code, that set's descriptor for it,
    /// its unit, the pass's score, what justifies it, the modifiers that apply to it and the
    /// statements it was read from — for a note coded into both ontologies, and nothing at all
    /// for a note no code was read from.
    #[test]
    fn the_document_carries_every_member_of_an_entry() {
        let note = "Hypertension is stable. The asthma is unchanged. Review in a year.";
        let diagnoses = codes_from_entities(
            note,
            &[
                entity("Hypertension", 0, 12, "I10"),
                entity("asthma", 28, 34, "J45.909"),
            ],
        );
        // One row per encounter the document distinguishes: one a modifier applies to, one
        // none applies to, and a job that configured no encounter at all.
        let rows: Vec<(&str, Option<MedicalCodesEncounterContext>, Option<&str>)> = vec![
            (
                "a telehealth encounter",
                Some(MedicalCodesEncounterContext {
                    encounter_type: Some("TELEHEALTH".to_string()),
                    encounter_duration_minutes: Some(25),
                    ..Default::default()
                }),
                Some("95"),
            ),
            (
                "an encounter held in person",
                Some(MedicalCodesEncounterContext {
                    encounter_type: Some("IN_PERSON".to_string()),
                    encounter_duration_minutes: Some(25),
                    ..Default::default()
                }),
                None,
            ),
            ("no encounter at all", None, None),
        ];
        for (case, encounter, modifier) in &rows {
            let patient = MedicalCodesPatientContext {
                status: Some("ESTABLISHED".to_string()),
                ..Default::default()
            };
            let entries = coded_entries(
                note,
                diagnoses.clone(),
                Some(&patient),
                encounter.as_ref(),
            );
            let document = medical_codes_document(&entries);
            let written = document["medicalCodes"].as_array().unwrap_or_else(|| {
                panic!("case {case:?}: the document carries medicalCodes, got {document}")
            });
            assert_eq!(
                written.len(),
                diagnoses.len() + usize::from(encounter.is_some()),
                "case {case:?}: a coded note carries its diagnoses and the procedure its \
                 encounter is coded as, got {document}"
            );
            for (index, code) in written.iter().enumerate() {
                assert_eq!(
                    code["sequence"].as_u64(),
                    Some(index as u64 + 1),
                    "case {case:?}: every entry is numbered by where it sits, got {code}"
                );
                assert_eq!(
                    code["unit"].as_u64(),
                    Some(u64::from(CODE_UNIT)),
                    "case {case:?}: every entry states its unit, got {code}"
                );
                for member in ["system", "name", "description"] {
                    assert!(
                        code[member].as_str().is_some_and(|stated| !stated.is_empty()),
                        "case {case:?}: every entry states {member}, got {code}"
                    );
                }
                let confidence = code["confidence"].as_f64().unwrap_or_else(|| {
                    panic!("case {case:?}: every entry states the pass's score, got {code}")
                });
                assert!(
                    (0.0..=1.0).contains(&confidence),
                    "case {case:?}: a score is stated between zero and one, got {code}"
                );
                let linked = code["linkedCodes"].as_array().unwrap_or_else(|| {
                    panic!("case {case:?}: every entry states what justifies it, got {code}")
                });
                let evidence = code["evidence"].as_array().unwrap_or_else(|| {
                    panic!("case {case:?}: every entry cites the note, got {code}")
                });
                assert!(
                    !evidence.is_empty(),
                    "case {case:?}: every entry cites at least one statement, got {code}"
                );
                for passage in evidence {
                    let start = passage["startOffset"].as_u64().unwrap_or_default() as usize;
                    let end = passage["endOffset"].as_u64().unwrap_or_default() as usize;
                    let cut: String = note.chars().take(end).skip(start).collect();
                    assert_eq!(
                        passage["text"].as_str(),
                        Some(cut.as_str()),
                        "case {case:?}: a cited passage is the note at its own offsets, got \
                         {passage}"
                    );
                }
                // A diagnosis is justified by the note itself; the procedure line item names
                // the diagnoses that support it, and carries every modifier that applies.
                if index < diagnoses.len() {
                    assert_eq!(
                        (code["system"].as_str(), linked.len(), &code["modifiers"]),
                        (Some(ICD10_CODE_SYSTEM), 0, &::serde_json::Value::Null),
                        "case {case:?}: a diagnosis entry states its set, no linkage and no \
                         modifier, got {code}"
                    );
                    continue;
                }
                assert_eq!(
                    code["system"].as_str(),
                    Some(CPT_CODE_SYSTEM),
                    "case {case:?}: the procedure entry states its own code set, got {code}"
                );
                assert_eq!(
                    linked.len(),
                    diagnoses.len(),
                    "case {case:?}: the procedure names the diagnoses that support it, got \
                     {code}"
                );
                for (linkage, named) in linked.iter().enumerate() {
                    assert_eq!(
                        (
                            named["name"].as_str(),
                            named["system"].as_str(),
                            named["linkageSequence"].as_u64(),
                            named["sequence"].as_u64(),
                        ),
                        (
                            Some(diagnoses[linkage].name.as_str()),
                            Some(ICD10_CODE_SYSTEM),
                            Some(linkage as u64 + 1),
                            Some(u64::from(diagnoses[linkage].sequence)),
                        ),
                        "case {case:?}: a linkage names the diagnosis it points at, got {named}"
                    );
                }
                match modifier {
                    Some(expected) => {
                        assert_eq!(
                            code["modifiers"][0]["code"].as_str(),
                            Some(*expected),
                            "case {case:?}: an encounter that licenses a modifier carries it, \
                             got {code}"
                        );
                        assert!(
                            code["modifiers"][0]["description"]
                                .as_str()
                                .is_some_and(|stated| !stated.is_empty())
                                && code["description"]
                                    .as_str()
                                    .is_some_and(|stated| stated.ends_with(&format!(
                                        "(Modifiers: {expected})"
                                    ))),
                            "case {case:?}: a carried modifier states its descriptor and is \
                             appended to the entry's, got {code}"
                        );
                    }
                    None => assert_eq!(
                        code["modifiers"],
                        ::serde_json::Value::Null,
                        "case {case:?}: an entry no modifier applies to states none, got {code}"
                    ),
                }
            }
        }
        assert_eq!(
            medical_codes_document(&[]),
            json!({ "medicalCodes": [] }),
            "a note the pass linked no code in carries no code"
        );
    }
}
