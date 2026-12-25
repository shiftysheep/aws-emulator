// SPDX-License-Identifier: CC0-1.0

//! The document a coded job stores, asserted over DRAWN notes and DRAWN spans rather than a
//! hand-picked pair of them.
//!
//! What a consumer of the object reads is an INVARIANT rather than a value: the body carries
//! one top-level `medicalCodes` array; each entry of it states its ordinal, its code set, its
//! code, that set's descriptor for it, its unit, the pass's score, what justifies it and the
//! passages it was read from; and every such passage is LITERALLY the job's own input text
//! between the two offsets it is stated with, so `text[startOffset..endOffset]` is the quoted
//! passage whatever the note is. An invariant over a class of notes is asserted over values
//! drawn from that class: the draw ranges over how many statements a note makes, how it
//! separates them, whether it is written outside ASCII or outside the Basic Multilingual
//! Plane (where one character advances a reported offset by two), where in the note the pass
//! placed each mention it linked — including a span that cuts only whitespace, an empty span
//! and a span past the end of the note — and whether the start configured an encounter to
//! bill, which is the second ontology the same document carries.
//!
//! The spans are drawn in the unit the linking pass reports them in, UTF-16 code units, so a
//! case exercises the same conversion a real answer does. Each class the draw ranges over is
//! also stated once as a FIXED case ([`fixed_notes`]), so a draw that happens to miss one
//! cannot leave the rule unasserted over it, and the suite ends by asserting that every class
//! really was covered. Nothing is written to disk: the generator's failure persistence is off
//! and every case is a short note and a few offsets.

use ::proptest::strategy::{Strategy, ValueTree};
use ::proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};
use ::serde_json::{json, Value};
use ::std::collections::BTreeSet;

use super::*;

/// The seed the cases are drawn from, so a failing run is reproducible from the message it
/// prints. 32 bytes, which is what the generator's RNG takes.
const DRAW_SEED: &str = "connecthealth-coded-note-spans!!";

/// How many notes are drawn. Bounded: each case codes a short note and builds one document,
/// and the classes the draw ranges over are few.
const DRAWN_NOTES: usize = 64;

/// The statements a drawn note is written from, cut so the draw covers a note written in
/// ASCII, one written outside it and one carrying a character outside the Basic Multilingual
/// Plane.
const STATEMENTS: &[&str] = &[
    "Established patient reports a cough",
    "Known hypertension and asthma",
    "La fièvre est stable",
    "🩺 the blood pressure was reviewed today",
    "Continue the current therapy",
    "Chart reviewed with the care team",
];

/// How a drawn note separates two of its statements — each of the terminators the published
/// sentence boundaries recognise, with the whitespace that follows it.
const SEPARATORS: &[&str] = &[". ", ".  ", ".\n", "? ", "! ", ".\n\n"];

/// The codes a drawn case has the linking pass report, each with the descriptor that pass
/// states for it. The codes are the PASS's answer in this fixture, not a catalog of this
/// service's own: what the case asserts is what the document does with whatever was linked.
const LINKED: &[(&str, &str)] = &[
    ("I10", "a descriptor the ontology states"),
    ("J45.909", "another descriptor the ontology states"),
    ("R05.9", "a third descriptor the ontology states"),
    ("E11.9", "a fourth descriptor the ontology states"),
];

/// How many encounter configurations a case is drawn from ([`drawn_encounter`]).
const ENCOUNTERS: usize = 4;

/// How wide a drawn offset is before it is folded onto the note it indexes, so the draw
/// reaches every position of a note of any length this suite builds, and past its end.
const OFFSET_DRAW: usize = 4096;

/// One drawn case: the note the job coded, the character spans the pass placed its mentions
/// at, and the encounter the start configured, if it configured one.
struct DrawnNote {
    note: String,
    /// Each span as `(start, end)` in CHARACTERS of the note, `start <= end`; an end past the
    /// note's last character is a span the pass placed outside it.
    spans: Vec<(usize, usize)>,
    patient: Option<MedicalCodesPatientContext>,
    encounter: Option<MedicalCodesEncounterContext>,
}

/// The patient and encounter of configuration `index`: no encounter at all, a telehealth
/// encounter of an established patient, an in-person encounter of a new patient, and an
/// encounter that states neither selector.
fn drawn_encounter(
    index: usize,
) -> (
    Option<MedicalCodesPatientContext>,
    Option<MedicalCodesEncounterContext>,
) {
    let patient = |status: &str| MedicalCodesPatientContext {
        status: Some(status.to_string()),
        ..Default::default()
    };
    let encounter = |encounter_type: Option<&str>, minutes: Option<i32>| {
        MedicalCodesEncounterContext {
            encounter_type: encounter_type.map(str::to_string),
            encounter_duration_minutes: minutes,
            ..Default::default()
        }
    };
    match index {
        0 => (None, None),
        1 => (
            Some(patient("ESTABLISHED")),
            Some(encounter(Some("TELEHEALTH"), Some(25))),
        ),
        2 => (
            Some(patient("NEW")),
            Some(encounter(Some("IN_PERSON"), Some(45))),
        ),
        _ => (None, Some(encounter(None, None))),
    }
}

/// The UTF-16 code-unit offset the linking pass reports for character `characters` of `note`.
///
/// A position past the note's last character is reported past its last code unit, which is a
/// span that indexes no passage of it.
fn utf16_offset(note: &str, characters: usize) -> usize {
    note.chars()
        .take(characters)
        .map(char::len_utf16)
        .sum::<usize>()
        + characters.saturating_sub(note.chars().count())
}

/// The cases every run asserts the rule over, whatever the draw produces: each class the
/// sweep requires, stated once so the suite cannot go vacuous on a draw that happens to miss
/// one.
///
/// One note of three statements with a code stated in two of them, a span that cuts only the
/// whitespace between two statements, an empty span, a span past the note's end and an
/// encounter that licenses a modifier; then a note written outside ASCII and outside the
/// Basic Multilingual Plane, with no encounter to bill.
fn fixed_notes() -> Vec<DrawnNote> {
    let stated_twice = "The cough is dry. Review in a week. The cough is unchanged.";
    let outside_ascii = "La fièvre est stable. 🩺 the blood pressure was reviewed today";
    let (patient, encounter) = drawn_encounter(1);
    vec![
        DrawnNote {
            note: stated_twice.to_string(),
            // The fifth span carries the first span's code again, so the entry it merges into
            // cites two statements of the note.
            spans: vec![
                (4, 9),
                (0, 0),
                (
                    stated_twice.chars().count(),
                    stated_twice.chars().count() + 1,
                ),
                (17, 18),
                (40, 45),
            ],
            patient,
            encounter,
        },
        DrawnNote {
            note: outside_ascii.to_string(),
            spans: vec![(3, 9)],
            patient: None,
            encounter: None,
        },
    ]
}

/// The fixed cases and then the drawn ones.
fn coding_cases() -> Vec<DrawnNote> {
    let mut cases = fixed_notes();
    cases.extend(drawn_notes());
    cases
}

/// The drawn cases.
fn drawn_notes() -> Vec<DrawnNote> {
    assert_eq!(
        DRAW_SEED.len(),
        32,
        "seed {DRAW_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAW_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        // The case count is this function's own, which draws one value tree per case; what
        // this configuration contributes is that no failure is persisted to disk.
        Config {
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAW_SEED.as_bytes()),
    );
    let strategy = (
        ::proptest::collection::vec(0..STATEMENTS.len(), 1..=4),
        ::proptest::collection::vec(0..SEPARATORS.len(), 1..=4),
        ::proptest::collection::vec((0..OFFSET_DRAW, 0..OFFSET_DRAW), 0..=5),
        0..ENCOUNTERS,
    );
    (0..DRAWN_NOTES)
        .map(|case| {
            let (statements, separators, offsets, encounter) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAW_SEED:?}: case {case} could not be generated: {error}")
                })
                .current();
            let mut note = String::new();
            for (position, statement) in statements.iter().enumerate() {
                if position > 0 {
                    note.push_str(SEPARATORS[separators[(position - 1) % separators.len()]]);
                }
                note.push_str(STATEMENTS[*statement]);
            }
            // Folded onto the note, with one position past its end left reachable.
            let positions = note.chars().count() + 2;
            let spans = offsets
                .iter()
                .map(|(first, second)| {
                    let (first, second) = (first % positions, second % positions);
                    (first.min(second), first.max(second))
                })
                .collect();
            let (patient, encounter) = drawn_encounter(encounter);
            DrawnNote {
                note,
                spans,
                patient,
                encounter,
            }
        })
        .collect()
}

/// The entity list the linking pass reports for `spans` of `note`: one entity per span, at
/// the offsets that pass counts in, each linked to a code of [`LINKED`].
fn reported_entities(note: &str, spans: &[(usize, usize)]) -> Vec<Value> {
    spans
        .iter()
        .enumerate()
        .map(|(index, (start, end))| {
            let (code, descriptor) = LINKED[index % LINKED.len()];
            json!({
                "Text": note.chars().take(*end).skip(*start).collect::<String>(),
                "BeginOffset": utf16_offset(note, *start),
                "EndOffset": utf16_offset(note, *end),
                "ICD10CMConcepts": [{ "Code": code, "Description": descriptor, "Score": 0.9 }],
            })
        })
        .collect()
}

/// RULE: the object a completed coding job leaves at its output location carries the codes of
/// THAT job's note under one top-level `medicalCodes` array, and every passage an entry cites
/// is the note's own characters between the offsets it is cited with.
#[test]
fn a_drawn_note_is_coded_into_a_document_whose_passages_cut_that_note() {
    // What the draw must really have covered, so no case asserts the rule vacuously.
    let mut coded = 0usize;
    let mut dropped_a_span = 0usize;
    let mut cited_two_statements = 0usize;
    let mut carried_a_modifier = 0usize;
    let mut written_outside_ascii = 0usize;
    for (case, drawn) in coding_cases().into_iter().enumerate() {
        let DrawnNote {
            note,
            spans,
            patient,
            encounter,
        } = drawn;
        let characters: Vec<char> = note.chars().collect();
        let sentences = note_sentences(&note);
        assert!(
            !sentences.is_empty(),
            "seed {DRAW_SEED:?}: case {case}: a drawn note states a sentence, got {note:?}"
        );

        let entities = reported_entities(&note, &spans);
        let diagnoses = codes_from_entities(&note, &entities);
        let entries = coded_entries(&note, diagnoses, patient.as_ref(), encounter.as_ref());
        let document = medical_codes_document(&entries);

        // ONE top-level member, and it carries every entry.
        let members = document.as_object().unwrap_or_else(|| {
            panic!("seed {DRAW_SEED:?}: case {case}: the document is an object, got {document}")
        });
        assert_eq!(
            members.keys().collect::<Vec<_>>(),
            vec!["medicalCodes"],
            "seed {DRAW_SEED:?}: case {case}: the document carries the codes under one member, \
             got {document}"
        );
        let carried = members["medicalCodes"].as_array().unwrap_or_else(|| {
            panic!("seed {DRAW_SEED:?}: case {case}: medicalCodes is an array, got {document}")
        });
        assert_eq!(
            carried.len(),
            entries.len(),
            "seed {DRAW_SEED:?}: case {case}: every coded entry is carried, got {document}"
        );

        for (index, code) in carried.iter().enumerate() {
            assert_eq!(
                code["sequence"].as_u64(),
                u64::try_from(index + 1).ok(),
                "seed {DRAW_SEED:?}: case {case}: an entry is numbered by where it sits, got \
                 {code}"
            );
            for member in ["system", "name", "description"] {
                assert!(
                    code[member].as_str().is_some_and(|stated| !stated.is_empty()),
                    "seed {DRAW_SEED:?}: case {case}: an entry states {member}, got {code}"
                );
            }
            // The quantity the recorded object states for a code of one note, as a literal
            // rather than as the constant the builder itself carries.
            assert_eq!(
                code["unit"].as_u64(),
                Some(1),
                "seed {DRAW_SEED:?}: case {case}: a code read off one note carries one unit, got \
                 {code}"
            );
            assert!(
                code["confidence"]
                    .as_f64()
                    .is_some_and(|score| (0.0..=1.0).contains(&score)),
                "seed {DRAW_SEED:?}: case {case}: an entry states the pass's score, got {code}"
            );
            assert!(
                code["linkedCodes"].is_array(),
                "seed {DRAW_SEED:?}: case {case}: an entry states what justifies it, got {code}"
            );

            // THE INVARIANT a consumer anchors on: the cited passage is the note at its own
            // offsets, and it is a statement of that note.
            let evidence = code["evidence"].as_array().unwrap_or_else(|| {
                panic!("seed {DRAW_SEED:?}: case {case}: an entry cites the note, got {code}")
            });
            assert!(
                !evidence.is_empty(),
                "seed {DRAW_SEED:?}: case {case}: an entry cites at least one passage, got {code}"
            );
            for passage in evidence {
                let bounds = passage["startOffset"]
                    .as_u64()
                    .zip(passage["endOffset"].as_u64())
                    .and_then(|(start, end)| {
                        usize::try_from(start).ok().zip(usize::try_from(end).ok())
                    });
                let Some((start, end)) = bounds else {
                    panic!(
                        "seed {DRAW_SEED:?}: case {case}: a passage states where it sits, got \
                         {passage}"
                    );
                };
                let cut: String = characters
                    .get(start..end)
                    .unwrap_or_else(|| {
                        panic!(
                            "seed {DRAW_SEED:?}: case {case}: {start}..{end} must index the coded \
                             note of {} characters, got {passage}",
                            characters.len()
                        )
                    })
                    .iter()
                    .collect();
                assert_eq!(
                    passage["text"].as_str(),
                    Some(cut.as_str()),
                    "seed {DRAW_SEED:?}: case {case}: the cited passage is the note at its own \
                     offsets, expected {cut:?}, got {passage}"
                );
                assert!(
                    sentences.iter().any(|sentence| sentence.text == cut
                        && sentence.start_offset == start
                        && sentence.end_offset == end),
                    "seed {DRAW_SEED:?}: case {case}: a cited passage is a statement of the note, \
                     got {passage} against {sentences:?}"
                );
            }

            // An applied modifier is carried AND appended to the entry's descriptor; an entry
            // none applies to states none at all.
            match code.get("modifiers") {
                None | Some(Value::Null) => {}
                Some(stated) => {
                    let modifiers = stated.as_array().unwrap_or_else(|| {
                        panic!(
                            "seed {DRAW_SEED:?}: case {case}: the modifiers are a list, got {code}"
                        )
                    });
                    let applied: Vec<&str> = modifiers
                        .iter()
                        .filter_map(|modifier| modifier["code"].as_str())
                        .collect();
                    assert_eq!(
                        applied.len(),
                        modifiers.len(),
                        "seed {DRAW_SEED:?}: case {case}: every modifier states its code, got \
                         {code}"
                    );
                    assert!(
                        !applied.is_empty()
                            && modifiers.iter().all(|modifier| modifier["description"]
                                .as_str()
                                .is_some_and(|stated| !stated.is_empty())),
                        "seed {DRAW_SEED:?}: case {case}: a carried modifier states its \
                         descriptor, got {code}"
                    );
                    let appended = format!(" (Modifiers: {})", applied.join(", "));
                    assert!(
                        code["description"]
                            .as_str()
                            .is_some_and(|stated| stated.ends_with(&appended)),
                        "seed {DRAW_SEED:?}: case {case}: an applied modifier is appended to the \
                         descriptor as {appended:?}, got {code}"
                    );
                }
            }
        }

        // The DIAGNOSES are exactly the codes the pass linked at a span that cuts a statement
        // of the note: a span the pass placed in whitespace, an empty one and one past the
        // note's end state nothing, and one code stated twice is one entry.
        let cuts_a_statement: Vec<bool> = spans
            .iter()
            .map(|(start, end)| {
                start < end
                    && *end <= characters.len()
                    && sentences.iter().any(|sentence| {
                        sentence.start_offset < *end && *start < sentence.end_offset
                    })
            })
            .collect();
        let expected: BTreeSet<&str> = cuts_a_statement
            .iter()
            .enumerate()
            .filter(|(_, cuts)| **cuts)
            .map(|(index, _)| LINKED[index % LINKED.len()].0)
            .collect();
        let diagnosed: Vec<&Value> = carried
            .iter()
            .filter(|code| code["system"].as_str() == Some(ICD10_CODE_SYSTEM))
            .collect();
        let reported: BTreeSet<&str> = diagnosed
            .iter()
            .filter_map(|code| code["name"].as_str())
            .collect();
        assert_eq!(
            reported, expected,
            "seed {DRAW_SEED:?}: case {case}: the document carries the codes the pass linked in \
             {note:?} at {spans:?}, got {document}"
        );
        assert_eq!(
            reported.len(),
            diagnosed.len(),
            "seed {DRAW_SEED:?}: case {case}: one code is one entry, got {document}"
        );
        for diagnosis in &diagnosed {
            assert_eq!(
                (&diagnosis["linkedCodes"], diagnosis.get("modifiers")),
                (&json!([]), None),
                "seed {DRAW_SEED:?}: case {case}: a diagnosis is justified by the note itself and \
                 carries no modifier, got {diagnosis}"
            );
        }

        // And the ENCOUNTER a start configured is the one procedure line item of the same
        // document, naming the diagnoses that justify it.
        let billed: Vec<&Value> = carried
            .iter()
            .filter(|code| code["system"].as_str() == Some(CPT_CODE_SYSTEM))
            .collect();
        assert_eq!(
            billed.len(),
            usize::from(encounter.is_some()),
            "seed {DRAW_SEED:?}: case {case}: a configured encounter is billed exactly once, got \
             {document}"
        );
        coded += usize::from(!diagnosed.is_empty());
        dropped_a_span += usize::from(cuts_a_statement.iter().any(|cuts| !cuts));
        cited_two_statements += usize::from(
            diagnosed
                .iter()
                .any(|code| code["evidence"].as_array().is_some_and(|cited| cited.len() > 1)),
        );
        carried_a_modifier += usize::from(
            carried
                .iter()
                .any(|code| code.get("modifiers").is_some_and(|stated| !stated.is_null())),
        );
        written_outside_ascii += usize::from(!note.is_ascii());

        let Some(line_item) = billed.first() else {
            continue;
        };
        assert_eq!(
            line_item["sequence"].as_u64(),
            u64::try_from(carried.len()).ok(),
            "seed {DRAW_SEED:?}: case {case}: the procedure is numbered after the diagnoses, got \
             {document}"
        );
        let named = line_item["linkedCodes"].as_array().unwrap_or_else(|| {
            panic!(
                "seed {DRAW_SEED:?}: case {case}: a line item names what justifies it, got \
                 {line_item}"
            )
        });
        assert_eq!(
            named.len(),
            diagnosed.len().min(MAX_DIAGNOSIS_POINTERS),
            "seed {DRAW_SEED:?}: case {case}: a line item names the diagnoses it can point at, \
             got {document}"
        );
        for (linkage, pointer) in named.iter().enumerate() {
            assert_eq!(
                (
                    pointer["name"].as_str(),
                    pointer["system"].as_str(),
                    pointer["linkageSequence"].as_u64(),
                    pointer["sequence"].as_u64(),
                ),
                (
                    diagnosed[linkage]["name"].as_str(),
                    Some(ICD10_CODE_SYSTEM),
                    u64::try_from(linkage + 1).ok(),
                    diagnosed[linkage]["sequence"].as_u64(),
                ),
                "seed {DRAW_SEED:?}: case {case}: a linkage names the diagnosis entry it points \
                 at, got {pointer} against {document}"
            );
        }
    }

    // The sweep really ranged over each class the rule generalises over.
    for (class, drawn) in [
        ("a note the pass linked a code in", coded),
        ("a span that cuts no statement of the note", dropped_a_span),
        ("one code stated in two statements", cited_two_statements),
        ("an entry a modifier applies to", carried_a_modifier),
        ("a note written outside ASCII", written_outside_ascii),
    ] {
        assert!(
            drawn > 0,
            "seed {DRAW_SEED:?}: the sweep of {DRAWN_NOTES} drawn notes and the fixed cases \
             beside them held no case of {class:?}, so the rule was not asserted over it"
        );
    }
}
