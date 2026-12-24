// SPDX-License-Identifier: CC0-1.0

//! The PROCEDURE a coded encounter is billed as.
//!
//! A medical coding job "generates medical codes (ICD-10 and CPT) for clinical text"
//! (`smithy_query(query="doc",shape="StartMedicalCodingJob",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`),
//! so a coded note is coded into BOTH ontologies: the conditions it states are the diagnosis
//! entries the ontology-linking pass reads off its text ([`super::codes_from_entities`]), and
//! the ENCOUNTER it documents is the procedure line item built here. The encounter is not
//! read off the text at all: it is what `StartMedicalCodingJob.encounterContext` and
//! `patientContext` state about it, which is exactly what the procedure code set selects a
//! visit level by, so a job that configured no encounter has no procedure to bill and this
//! module reports none.
//!
//! WHAT SELECTS THE CODE. The office-or-other-outpatient-visit family of the procedure code
//! set is levelled by two things, and this emulator holds both as the request states them:
//! whether the patient is NEW or ESTABLISHED to the practice
//! (`MedicalCodesPatientContext.status`, whose modelled values are `NEW` and `ESTABLISHED`),
//! and the TOTAL TIME on the date of the encounter
//! (`MedicalCodesEncounterContext.encounterDurationMinutes`, "the duration of the encounter,
//! in minutes, from 1 to 1440"). Each level of that family states the least total time it is
//! selected by ([`NEW_PATIENT_LEVELS`], [`ESTABLISHED_PATIENT_LEVELS`]), so the encounter is
//! coded at the highest level its stated time reaches, and at the lowest level of its patient
//! class when the request stated no time to select one by. A time past the top level stays at
//! that level: the code set bills the time beyond it as its own service, which this emulator
//! does not code.
//!
//! WHAT MODIFIES IT. A modifier states HOW a service was rendered rather than what it was, so
//! each one here is licensed by a member of the encounter that says exactly that
//! ([`ENCOUNTER_MODIFIERS`]): a telehealth encounter carries the code set's synchronous
//! telemedicine modifier. Every applied modifier is carried on the entry AND appended to its
//! descriptor, in the one form the document states them in
//! ([`super::described_with_modifiers`]).
//!
//! WHAT JUSTIFIES IT. A procedure line item is paid against the diagnoses that support it, so
//! the entry names them: each diagnosis entry of the same document, by its own code, code set
//! and `sequence`, up to the [`MAX_DIAGNOSIS_POINTERS`] a line item can point at. What the
//! line item CITES is therefore the documentation those diagnoses were read from — the same
//! sentences of the note — and, for a note that states no diagnosis at all, the note's own
//! sentences, since the encounter is what the whole note documents.

use crate::ops::types::{MedicalCodesEncounterContext, MedicalCodesPatientContext};

use super::{
    described_with_modifiers, note_sentences, CodeModifier, Evidence, LinkedCode, MedicalCode,
    CODE_UNIT,
};

/// The code set the procedure an encounter is coded as belongs to, as the document's `system`
/// member names it — the second of the two ontologies a coding job codes into.
pub const CPT_CODE_SYSTEM: &str = "CPT";

/// The modelled `EncounterType` value for an encounter held over a telecommunications link
/// rather than in the room (`MedicalCodesEncounterContext.encounterType`, "the type of the
/// encounter, either in person or telehealth"; its values are `TELEHEALTH` and `IN_PERSON`).
const ENCOUNTER_TYPE_TELEHEALTH: &str = "TELEHEALTH";

/// The modelled `PatientStatus` value for a patient who is new to the practice
/// (`MedicalCodesPatientContext.status`, "the status of the patient, either new or
/// established"; its values are `NEW` and `ESTABLISHED`).
const PATIENT_STATUS_NEW: &str = "NEW";

/// The most diagnosis entries one procedure line item names.
///
/// A line item is justified by pointing at the diagnoses of the same claim, and a claim line
/// carries at most four such pointers, so a note stating more diagnoses than that still
/// reports one line item justified by its first four.
pub const MAX_DIAGNOSIS_POINTERS: usize = 4;

/// The score the coding pass reports for a procedure entry whose level the encounter
/// DETERMINES: the patient's status and the total time on the date of the encounter are
/// exactly what the code set levels this family by, so an encounter stating both is coded at
/// this confidence.
///
/// Neither the model nor the code set states a score for a levelling, so the weight is THIS
/// emulator's own, and chosen below certainty because a level is a judgement about
/// documentation rather than a fact read off it.
const ENCOUNTER_CONFIDENCE: f32 = 0.9;

/// How far that score falls for each of those two selectors the request left unstated: a
/// level the request gave nothing to select by is coded from the class alone. Chosen with
/// [`ENCOUNTER_CONFIDENCE`], and for the same reason.
const UNSTATED_SELECTOR_PENALTY: f32 = 0.1;

/// One level of the office-or-other-outpatient-visit family: the code, the descriptor its
/// code set states for it, and the least total time on the date of the encounter the level is
/// selected by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfficeVisitLevel {
    /// The code, as the procedure code set spells it.
    pub code: &'static str,
    /// That code set's own descriptor for it.
    pub description: &'static str,
    /// The least total time, in minutes, the level is selected by. Zero for the level the
    /// code set states no time for.
    pub from_minutes: i32,
}

/// The levels of that family for a patient NEW to the practice, in the order the code set
/// levels them — lowest first.
///
/// Source: the office-or-other-outpatient-visit codes for a new patient (99202 to 99205) of
/// the procedure code set this document's `CPT` system names, each stated with the total time
/// on the date of the encounter that selects it.
pub const NEW_PATIENT_LEVELS: &[OfficeVisitLevel] = &[
    OfficeVisitLevel {
        code: "99202",
        description: "Office or other outpatient visit for the evaluation and management of a \
                      new patient, which requires a medically appropriate history and/or \
                      examination and straightforward medical decision making. When using \
                      total time on the date of the encounter for code selection, 15 minutes \
                      must be met or exceeded.",
        from_minutes: 15,
    },
    OfficeVisitLevel {
        code: "99203",
        description: "Office or other outpatient visit for the evaluation and management of a \
                      new patient, which requires a medically appropriate history and/or \
                      examination and low level of medical decision making. When using total \
                      time on the date of the encounter for code selection, 30 minutes must be \
                      met or exceeded.",
        from_minutes: 30,
    },
    OfficeVisitLevel {
        code: "99204",
        description: "Office or other outpatient visit for the evaluation and management of a \
                      new patient, which requires a medically appropriate history and/or \
                      examination and moderate level of medical decision making. When using \
                      total time on the date of the encounter for code selection, 45 minutes \
                      must be met or exceeded.",
        from_minutes: 45,
    },
    OfficeVisitLevel {
        code: "99205",
        description: "Office or other outpatient visit for the evaluation and management of a \
                      new patient, which requires a medically appropriate history and/or \
                      examination and high level of medical decision making. When using total \
                      time on the date of the encounter for code selection, 60 minutes must be \
                      met or exceeded.",
        from_minutes: 60,
    },
];

/// The lowest level of the office-visit family: the established-patient level the code set
/// states no total time for, which is therefore the level of an encounter whose context
/// selects none.
pub const LOWEST_LEVEL: OfficeVisitLevel = OfficeVisitLevel {
    code: "99211",
    description: "Office or other outpatient visit for the evaluation and management of an \
                  established patient that may not require the presence of a physician or other \
                  qualified health care professional.",
    from_minutes: 0,
};

/// The levels of that family for a patient ESTABLISHED with the practice, lowest first.
///
/// Source: the office-or-other-outpatient-visit codes for an established patient (99211 to
/// 99215) of the same code set. Its lowest level states no total time at all, which is why it
/// is the level an encounter stating no time is coded at.
pub const ESTABLISHED_PATIENT_LEVELS: &[OfficeVisitLevel] = &[
    LOWEST_LEVEL,
    OfficeVisitLevel {
        code: "99212",
        description: "Office or other outpatient visit for the evaluation and management of an \
                      established patient, which requires a medically appropriate history \
                      and/or examination and straightforward medical decision making. When \
                      using total time on the date of the encounter for code selection, 10 \
                      minutes must be met or exceeded.",
        from_minutes: 10,
    },
    OfficeVisitLevel {
        code: "99213",
        description: "Office or other outpatient visit for the evaluation and management of an \
                      established patient, which requires a medically appropriate history \
                      and/or examination and low level of medical decision making. When using \
                      total time on the date of the encounter for code selection, 20 minutes \
                      must be met or exceeded.",
        from_minutes: 20,
    },
    OfficeVisitLevel {
        code: "99214",
        description: "Office or other outpatient visit for the evaluation and management of an \
                      established patient, which requires a medically appropriate history \
                      and/or examination and moderate level of medical decision making. When \
                      using total time on the date of the encounter for code selection, 30 \
                      minutes must be met or exceeded.",
        from_minutes: 30,
    },
    OfficeVisitLevel {
        code: "99215",
        description: "Office or other outpatient visit for the evaluation and management of an \
                      established patient, which requires a medically appropriate history \
                      and/or examination and high level of medical decision making. When using \
                      total time on the date of the encounter for code selection, 40 minutes \
                      must be met or exceeded.",
        from_minutes: 40,
    },
];

/// The modifiers of that code set this emulator applies, each with the descriptor the set
/// states for it and the thing about the encounter that licenses it.
///
/// Source: the modifiers of the procedure code set that report HOW a service was rendered.
/// Only a modifier a MEMBER of the encounter states is applied: the service holds nothing
/// else about how the encounter was held, so no other modifier is licensed.
const ENCOUNTER_MODIFIERS: &[(&str, &str, Licence)] = &[(
    "95",
    "Synchronous telemedicine service rendered via a real-time interactive audio and video \
     telecommunications system",
    Licence::Telehealth,
)];

/// What about an encounter licenses one of those modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Licence {
    /// The encounter was held over a telecommunications link rather than in the room.
    Telehealth,
}

impl Licence {
    /// Whether `encounter` states the thing this licence is about.
    fn applies(self, encounter: &MedicalCodesEncounterContext) -> bool {
        match self {
            Self::Telehealth => {
                encounter.encounter_type.as_deref() == Some(ENCOUNTER_TYPE_TELEHEALTH)
            }
        }
    }
}

/// The level of that family the encounter selects: the highest one the stated total time
/// reaches, or the lowest of the patient's class when the request stated no time.
#[must_use]
pub fn office_visit_level(status: Option<&str>, minutes: Option<i32>) -> &'static OfficeVisitLevel {
    let levels = if status == Some(PATIENT_STATUS_NEW) {
        NEW_PATIENT_LEVELS
    } else {
        // A patient is new to a practice only where the request SAYS so; with nothing stated,
        // the encounter is coded as the continuing care it is documented as.
        ESTABLISHED_PATIENT_LEVELS
    };
    // The highest level the stated total time reaches; with no time stated, the lowest level
    // of the class, which is the one its documentation establishes on its own.
    minutes
        .and_then(|minutes| {
            levels
                .iter()
                .rev()
                .find(|level| minutes >= level.from_minutes)
        })
        .or_else(|| levels.first())
        .unwrap_or(&LOWEST_LEVEL)
}

/// The modifiers `encounter` licenses, in the order the code set lists them.
#[must_use]
pub fn encounter_modifiers(encounter: &MedicalCodesEncounterContext) -> Vec<CodeModifier> {
    ENCOUNTER_MODIFIERS
        .iter()
        .filter(|(_, _, licence)| licence.applies(encounter))
        .map(|(code, description, _)| CodeModifier {
            code: (*code).to_string(),
            description: (*description).to_string(),
        })
        .collect()
}

/// The procedure entry the encounter of a coded job is billed as, numbered after the
/// `diagnoses` already in the document and justified by them.
///
/// `None` for a job whose start configured no encounter: there is nothing to bill, and this
/// service reads no procedure off the note's text.
#[must_use]
pub fn encounter_procedure(
    text: &str,
    diagnoses: &[MedicalCode],
    patient_context: Option<&MedicalCodesPatientContext>,
    encounter_context: Option<&MedicalCodesEncounterContext>,
) -> Option<MedicalCode> {
    let encounter = encounter_context?;
    let status = patient_context.and_then(|patient| patient.status.as_deref());
    let minutes = encounter.encounter_duration_minutes;
    let level = office_visit_level(status, minutes);
    let modifiers = encounter_modifiers(encounter);
    // The diagnoses this line item points at, each named by where it sits in the document.
    let supporting: Vec<&MedicalCode> = diagnoses.iter().take(MAX_DIAGNOSIS_POINTERS).collect();
    let linked_codes = supporting
        .iter()
        .enumerate()
        .map(|(linkage, diagnosis)| LinkedCode {
            name: diagnosis.name.clone(),
            system: diagnosis.system.clone(),
            linkage_sequence: u32::try_from(linkage + 1).unwrap_or(u32::MAX),
            sequence: diagnosis.sequence,
        })
        .collect();
    // A selector the request left unstated is a level this code was not given evidence for.
    let unstated = u32::from(status.is_none()) + u32::from(minutes.is_none());
    #[allow(clippy::cast_precision_loss)]
    let confidence =
        (ENCOUNTER_CONFIDENCE - unstated as f32 * UNSTATED_SELECTOR_PENALTY).clamp(0.0, 1.0);
    Some(MedicalCode {
        sequence: u32::try_from(diagnoses.len() + 1).unwrap_or(u32::MAX),
        system: CPT_CODE_SYSTEM.to_string(),
        name: level.code.to_string(),
        description: described_with_modifiers(level.description, &modifiers),
        unit: CODE_UNIT,
        confidence,
        linked_codes,
        modifiers,
        evidence: supporting_evidence(text, &supporting),
    })
}

/// The passages a line item cites: the sentences the diagnoses it points at were read from,
/// in the order the note states them — or, for a note stating no diagnosis, the sentences of
/// the note itself, which is the documentation of the encounter as a whole.
fn supporting_evidence(text: &str, supporting: &[&MedicalCode]) -> Vec<Evidence> {
    if supporting.is_empty() {
        return note_sentences(text);
    }
    let mut cited: Vec<Evidence> = Vec::new();
    for diagnosis in supporting {
        for passage in &diagnosis.evidence {
            if !cited.contains(passage) {
                cited.push(passage.clone());
            }
        }
    }
    cited.sort_by_key(|passage| passage.start_offset);
    cited
}

#[cfg(test)]
mod tests;
