// SPDX-License-Identifier: CC0-1.0

//! What the ENCOUNTER of a coded job is billed as: the level of the office-visit family its
//! context selects, the modifiers it licenses, the diagnoses it is justified by, and the
//! documentation it cites.

use super::*;

/// An encounter as a start configured it.
fn encounter(
    encounter_type: Option<&str>,
    minutes: Option<i32>,
) -> MedicalCodesEncounterContext {
    MedicalCodesEncounterContext {
        encounter_type: encounter_type.map(str::to_string),
        encounter_reason: Some("annual review".to_string()),
        after_hours: Some(false),
        encounter_date: Some("2026-01-05".to_string()),
        encounter_duration_minutes: minutes,
    }
}

/// A patient as a start configured one.
fn patient(status: Option<&str>) -> MedicalCodesPatientContext {
    MedicalCodesPatientContext {
        sex: Some("FEMALE".to_string()),
        status: status.map(str::to_string),
        date_of_birth: Some("1981-04-02".to_string()),
        insurance: None,
    }
}

/// One diagnosis entry as the ontology-linking pass's codes reach this module.
fn diagnosis(sequence: u32, name: &str, cited: &[(usize, usize, &str)]) -> MedicalCode {
    MedicalCode {
        sequence,
        system: "ICD10".to_string(),
        name: name.to_string(),
        description: "a descriptor the ontology states".to_string(),
        unit: CODE_UNIT,
        confidence: 0.95,
        linked_codes: Vec::new(),
        modifiers: Vec::new(),
        evidence: cited
            .iter()
            .map(|(start_offset, end_offset, text)| Evidence {
                text: (*text).to_string(),
                start_offset: *start_offset,
                end_offset: *end_offset,
            })
            .collect(),
    }
}

/// The level of the office-visit family an encounter is coded at is the highest one its
/// STATED total time reaches, within the levels of its patient class.
#[test]
fn the_stated_time_and_patient_class_select_the_level() {
    // The rows walk each published bound of both classes and one minute past it, the band
    // between two bounds, the ends of the modelled `encounterDurationMinutes` range (1 to
    // 1440), and an encounter that states no time at all.
    let rows: Vec<(&str, Option<&str>, Option<i32>, &str)> = vec![
        ("a new patient at the first bound", Some("NEW"), Some(15), "99202"),
        ("a new patient one minute past it", Some("NEW"), Some(16), "99202"),
        ("a new patient below every bound", Some("NEW"), Some(1), "99202"),
        ("a new patient at the second bound", Some("NEW"), Some(30), "99203"),
        ("a new patient between two bounds", Some("NEW"), Some(44), "99203"),
        ("a new patient at the third bound", Some("NEW"), Some(45), "99204"),
        ("a new patient at the top bound", Some("NEW"), Some(60), "99205"),
        ("a new patient past the top bound", Some("NEW"), Some(1440), "99205"),
        ("a new patient stating no time", Some("NEW"), None, "99202"),
        (
            "an established patient stating no time",
            Some("ESTABLISHED"),
            None,
            "99211",
        ),
        (
            "an established patient below every timed bound",
            Some("ESTABLISHED"),
            Some(9),
            "99211",
        ),
        (
            "an established patient at the first timed bound",
            Some("ESTABLISHED"),
            Some(10),
            "99212",
        ),
        (
            "an established patient at the second",
            Some("ESTABLISHED"),
            Some(20),
            "99213",
        ),
        (
            "an established patient one minute past it",
            Some("ESTABLISHED"),
            Some(21),
            "99213",
        ),
        (
            "an established patient at the third",
            Some("ESTABLISHED"),
            Some(30),
            "99214",
        ),
        (
            "an established patient at the top bound",
            Some("ESTABLISHED"),
            Some(40),
            "99215",
        ),
        (
            "an established patient past the top bound",
            Some("ESTABLISHED"),
            Some(1440),
            "99215",
        ),
        // A patient the request says nothing about is not claimed to be new.
        ("a patient of unstated status", None, Some(25), "99213"),
    ];
    for (case, status, minutes, expected) in &rows {
        let selected = office_visit_level(*status, *minutes);
        assert_eq!(
            selected.code, *expected,
            "case {case:?}: expected {expected:?}, got {selected:?}"
        );
        assert!(
            !selected.description.is_empty(),
            "case {case:?}: every level states the descriptor its code set gives it, got \
             {selected:?}"
        );
    }
}

/// Every level of both classes names a distinct code and states a descriptor, and the levels
/// of one class rise with the time they are selected by — the ordering the selection reads.
#[test]
fn each_level_of_the_family_is_distinct_and_ordered() {
    let mut codes: Vec<&str> = Vec::new();
    for (case, levels) in [
        ("new", NEW_PATIENT_LEVELS),
        ("established", ESTABLISHED_PATIENT_LEVELS),
    ] {
        assert!(
            !levels.is_empty(),
            "case {case:?}: a patient class states at least one level"
        );
        let mut previous: Option<i32> = None;
        for level in levels {
            assert!(
                previous.is_none_or(|before| before < level.from_minutes),
                "case {case:?}: the levels rise with the time they are selected by, got \
                 {level:?} after {previous:?}"
            );
            previous = Some(level.from_minutes);
            assert!(
                !level.description.is_empty() && level.code.len() == 5,
                "case {case:?}: a level names a five-character code and its descriptor, got \
                 {level:?}"
            );
            codes.push(level.code);
        }
    }
    let distinct: std::collections::BTreeSet<&str> = codes.iter().copied().collect();
    assert_eq!(
        distinct.len(),
        codes.len(),
        "no two levels share a code, got {codes:?}"
    );
}

/// A modifier is carried exactly where a member of the encounter licenses it, and an applied
/// modifier is appended to the entry's descriptor in the one form the document states them in.
#[test]
fn a_modifier_is_carried_where_the_encounter_licenses_it() {
    // One row per shape of encounter the licence distinguishes.
    let rows: Vec<(&str, Option<&str>, Vec<&str>)> = vec![
        ("a telehealth encounter", Some("TELEHEALTH"), vec!["95"]),
        ("an encounter held in person", Some("IN_PERSON"), Vec::new()),
        ("an encounter stating no type", None, Vec::new()),
    ];
    for (case, encounter_type, expected) in &rows {
        let context = encounter(*encounter_type, Some(25));
        let carried = encounter_modifiers(&context);
        assert_eq!(
            carried
                .iter()
                .map(|modifier| modifier.code.as_str())
                .collect::<Vec<_>>(),
            *expected,
            "case {case:?}: expected {expected:?}, got {carried:?}"
        );
        for modifier in &carried {
            assert!(
                !modifier.description.is_empty(),
                "case {case:?}: a carried modifier states its code set's descriptor, got \
                 {modifier:?}"
            );
        }

        let entry = encounter_procedure("The visit is documented.", &[], None, Some(&context))
            .unwrap_or_else(|| panic!("case {case:?}: a configured encounter is coded"));
        let level = office_visit_level(None, Some(25));
        let expected_description = if expected.is_empty() {
            level.description.to_string()
        } else {
            format!("{} (Modifiers: {})", level.description, expected.join(", "))
        };
        assert_eq!(
            entry.description, expected_description,
            "case {case:?}: the descriptor carries every applied modifier, got {entry:?}"
        );
        assert_eq!(
            entry
                .modifiers
                .iter()
                .map(|modifier| modifier.code.as_str())
                .collect::<Vec<_>>(),
            *expected,
            "case {case:?}: the entry carries the modifiers it was described with, got {entry:?}"
        );
    }
}

/// The line item names the diagnoses that justify it — by code, code set and the sequence
/// they sit at in the document — and cites the documentation they were read from.
#[test]
fn the_line_item_names_the_diagnoses_that_support_it() {
    let note = "Hypertension is stable. Asthma is unchanged. Obesity is documented. The knee \
                is painful. The rash has resolved.";
    let all = [
        diagnosis(1, "I10", &[(0, 23, "Hypertension is stable.")]),
        diagnosis(2, "J45.909", &[(24, 44, "Asthma is unchanged.")]),
        diagnosis(3, "E66.9", &[(45, 67, "Obesity is documented.")]),
        diagnosis(4, "M25.561", &[(68, 88, "The knee is painful.")]),
        diagnosis(5, "R21", &[(89, 111, "The rash has resolved.")]),
    ];
    // The rows differ along how many diagnoses the note states, which is what the pointer
    // bound generalises over.
    let rows: Vec<(&str, usize, usize)> = vec![
        ("a note stating no diagnosis", 0, 0),
        ("a note stating one", 1, 1),
        ("a note stating two", 2, 2),
        ("a note stating exactly the pointer bound", 4, 4),
        ("a note stating more than the bound", 5, MAX_DIAGNOSIS_POINTERS),
    ];
    for (case, stated, expected_links) in &rows {
        let diagnoses = &all[..*stated];
        let context = encounter(Some("IN_PERSON"), Some(30));
        let entry = encounter_procedure(note, diagnoses, Some(&patient(None)), Some(&context))
            .unwrap_or_else(|| panic!("case {case:?}: a configured encounter is coded"));

        assert_eq!(
            (entry.sequence, entry.system.as_str(), entry.unit),
            (
                u32::try_from(stated + 1).expect("a small count"),
                CPT_CODE_SYSTEM,
                CODE_UNIT
            ),
            "case {case:?}: the line item is numbered after the diagnoses, in its own code \
             set, got {entry:?}"
        );
        assert_eq!(
            entry.linked_codes.len(),
            *expected_links,
            "case {case:?}: expected {expected_links} linked diagnoses, got {entry:?}"
        );
        for (index, linked) in entry.linked_codes.iter().enumerate() {
            let supported = &all[index];
            assert_eq!(
                (
                    linked.name.as_str(),
                    linked.system.as_str(),
                    linked.linkage_sequence,
                    linked.sequence
                ),
                (
                    supported.name.as_str(),
                    supported.system.as_str(),
                    u32::try_from(index + 1).expect("a small count"),
                    supported.sequence
                ),
                "case {case:?}: a linkage names the diagnosis entry it points at, got {linked:?}"
            );
        }

        // What it cites is the documentation of the diagnoses it points at — and the note's
        // own statements where it points at none.
        let characters: Vec<char> = note.chars().collect();
        assert!(
            !entry.evidence.is_empty(),
            "case {case:?}: a line item cites the documentation it is read from, got {entry:?}"
        );
        for passage in &entry.evidence {
            let cut: String = characters
                .get(passage.start_offset..passage.end_offset)
                .unwrap_or_default()
                .iter()
                .collect();
            assert_eq!(
                cut, passage.text,
                "case {case:?}: the note at {}..{} must be the cited passage, got {cut:?} for \
                 {passage:?}",
                passage.start_offset, passage.end_offset
            );
        }
        if *expected_links > 0 {
            let cited: Vec<(usize, usize)> = entry
                .evidence
                .iter()
                .map(|passage| (passage.start_offset, passage.end_offset))
                .collect();
            let supporting: Vec<(usize, usize)> = all[..*expected_links]
                .iter()
                .flat_map(|diagnosis| {
                    diagnosis
                        .evidence
                        .iter()
                        .map(|passage| (passage.start_offset, passage.end_offset))
                })
                .collect();
            assert_eq!(
                cited, supporting,
                "case {case:?}: the line item cites what its diagnoses were read from, got \
                 {entry:?}"
            );
        }
    }
}

/// The score reports how much of what levels this family the encounter actually stated, and
/// stays inside the range a score is reported in.
#[test]
fn the_score_follows_what_the_encounter_stated() {
    // One row per combination of the two selectors the level is read from.
    let rows: Vec<(&str, Option<&str>, Option<i32>)> = vec![
        ("both selectors stated", Some("ESTABLISHED"), Some(25)),
        ("only the patient's status", Some("ESTABLISHED"), None),
        ("only the total time", None, Some(25)),
        ("neither", None, None),
    ];
    let mut previous: Option<f32> = None;
    for (case, status, minutes) in &rows {
        let patient_context = status.map(|stated| patient(Some(stated)));
        let entry = encounter_procedure(
            "The visit is documented.",
            &[],
            patient_context.as_ref(),
            Some(&encounter(Some("IN_PERSON"), *minutes)),
        )
        .unwrap_or_else(|| panic!("case {case:?}: a configured encounter is coded"));
        assert!(
            entry.confidence > 0.0 && entry.confidence <= 1.0,
            "case {case:?}: a score is reported between zero and one, got {entry:?}"
        );
        assert!(
            previous.is_none_or(|before| before >= entry.confidence),
            "case {case:?}: an encounter that states less is coded no more confidently, got \
             {} after {previous:?}",
            entry.confidence
        );
        previous = Some(entry.confidence);
    }
}

/// A job whose start configured no encounter has no procedure to bill.
#[test]
fn a_job_with_no_encounter_reports_no_procedure() {
    let coded = encounter_procedure(
        "Hypertension is stable.",
        &[diagnosis(1, "I10", &[(0, 23, "Hypertension is stable.")])],
        Some(&patient(Some("NEW"))),
        None,
    );
    assert!(
        coded.is_none(),
        "a job that configured no encounter reports no procedure, got {coded:?}"
    );
}
