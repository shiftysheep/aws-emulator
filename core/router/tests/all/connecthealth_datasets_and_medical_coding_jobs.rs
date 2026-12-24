// SPDX-License-Identifier: CC0-1.0

//! The OBJECT a completed connecthealth medical coding job leaves behind, asserted on the
//! ASSEMBLED router — the arrangement a client actually talks to, where connecthealth and
//! the object store it writes through are mounted on one engine.
//!
//! The RULE under test: a job that ran to completion reports the codes document it wrote as
//! `medicalCodingOutput.uri`, and that object IS THERE — read back through Amazon S3's own
//! `GetObject`, the service that OWNS it. The document carries, under its one top-level
//! `medicalCodes` member, the codes of the note in BOTH ontologies a coding job codes into:
//! the DIAGNOSES are exactly the codes the plane that LINKS clinical text to a code set
//! returned for the job's own text (Amazon Comprehend Medical's `InferICD10CM`, asked here
//! directly for the same note), and a job whose start configured an ENCOUNTER also carries the
//! procedure line item that encounter is billed as, naming the diagnoses that justify it and
//! carrying the modifier its encounter licenses. Every entry states its ordinal, its code set,
//! its code, that set's descriptor for it, its unit, the pass's score and the statements of
//! that note it was read from, at the offsets those statements sit at. Three services answer
//! one question, which is why this suite lives here rather than in any one service's crate.
//!
//! The rows differ along what the rule generalises over: the clinical text the job coded
//! (several conditions, one, and a note that states none), whether the start configures an
//! encounter and what that encounter states, whether the start names a dataset, and the shape
//! of the configured output path — a bucket root, a deep prefix, and a prefix with no
//! trailing separator.
//!
//! Everything about the pair that one service alone answers — the ids and ARNs it mints, the
//! parameters it persists and projects, the statuses the clock moves a job through, the
//! `@timestampFormat("date-time")` form of its instants, the scoping of a job to its domain
//! and the gating of the dataset it names — is asserted in the owning crate's own suite
//! (`services/service-com-amazonaws-connecthealth-connecthealth/tests/all/shared_due_materialisation/datasets_and_medical_coding_jobs.rs`).
//!
//! The harness (the signed dispatch, the assembled router, the domain every case is scoped
//! by) is the sibling suite's: one way of driving this service, not two. Assembling the
//! whole router costs stack, so the test builds it, and drives its requests, on a sized
//! thread.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_connecthealth_connecthealth::state::MEDICAL_CODES_OBJECT_NAME;

use super::connecthealth_patient_insights_job_response_wire_form::{
    assembled, connecthealth, domain, send, BOOT_STACK_SIZE, S3,
};

/// The bucket every job of this suite is configured to write into.
const BUCKET: &str = "clinic-coding-out";

/// How long a poll keeps LOOKING for a condition before it gives up: many times over the
/// spans this emulator's own lifecycles take, so a loaded host has room while a fast one
/// never waits at all.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll pauses between two reads: short enough that the condition is observed as
/// soon as it holds, long enough that the loop does not spin a core flat while it waits. It
/// is not a bound on anything — [`POLL_DEADLINE`] is.
const BETWEEN_READS: Duration = Duration::from_millis(20);

/// `POST /domains/{domainId}/datasets` — `CreateDataset`'s route.
fn datasets_path(domain_id: &str) -> String {
    format!("/domains/{domain_id}/datasets")
}

/// `GET /domains/{domainId}/datasets/{datasetId}` — the dataset reader's route.
fn dataset_path(domain_id: &str, dataset_id: &str) -> String {
    format!("/domains/{domain_id}/datasets/{dataset_id}")
}

/// `POST /domain/{domainId}/medical-coding-job` — `StartMedicalCodingJob`'s route.
fn coding_jobs_path(domain_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job")
}

/// `GET /domain/{domainId}/medical-coding-job/{jobId}` — `GetMedicalCodingJob`'s route.
fn coding_job_path(domain_id: &str, job_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job/{job_id}")
}

/// Look at a dataset through its own reader until it reports `ACTIVE` — the status the clock
/// owes a dataset the create accepted, and the one the model requires of a dataset a coding
/// job codes against.
fn poll_until_dataset_active(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    domain_id: &str,
    dataset_id: &str,
) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let fetched = connecthealth(
            router,
            runtime,
            "GET",
            &dataset_path(domain_id, dataset_id),
            None,
        );
        if fetched.status == 200 && fetched.body["status"].as_str() == Some("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the dataset was still not ACTIVE after {POLL_DEADLINE:?}, last read {} with {:?}",
            fetched.status,
            fetched.body
        );
        std::thread::sleep(BETWEEN_READS);
    }
}

/// Look at a medical coding job through its own reader until it reports a terminal
/// `JobStatus`, and answer that reading — or fail once [`POLL_DEADLINE`] has passed.
///
/// The CONDITION is what is waited for, never an interval: a transition is owed at an
/// instant, so looking again is how a caller observes it.
fn poll_until_job_terminal(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    domain_id: &str,
    job_id: &str,
) -> Value {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let fetched = connecthealth(
            router,
            runtime,
            "GET",
            &coding_job_path(domain_id, job_id),
            None,
        );
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: GetMedicalCodingJob must answer 200, got {} with {:?}",
            fetched.status, fetched.body
        );
        if matches!(
            fetched.body["jobStatus"].as_str(),
            Some("SUCCEEDED") | Some("FAILED")
        ) {
            return fetched.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job was still not terminal after {POLL_DEADLINE:?}, last read \
             {:?}",
            fetched.body
        );
        std::thread::sleep(BETWEEN_READS);
    }
}

/// The SigV4 signing name Amazon Comprehend Medical is routed on — its `endpointPrefix` /
/// `arnNamespace`
/// (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json")`).
const COMPREHEND_MEDICAL: &str = "comprehendmedical";

/// The `X-Amz-Target` its ICD-10-CM ontology linking is addressed by.
const INFER_ICD10CM_TARGET: &str = "ComprehendMedical_20181030.InferICD10CM";

/// The codes the ontology-linking plane links in `note`: the code each entity it reports
/// ranked first, which is the code of that passage.
///
/// Asked of that plane DIRECTLY, so this suite compares the document a coding job wrote with
/// what the component that owns medical ontology linking says about the same note, rather
/// than with a code list of its own.
fn linked_codes(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    note: &str,
) -> Vec<String> {
    let answer = send(
        router,
        runtime,
        COMPREHEND_MEDICAL,
        "POST",
        "/",
        &[
            ("x-amz-target", INFER_ICD10CM_TARGET),
            ("content-type", "application/x-amz-json-1.1"),
        ],
        serde_json::to_vec(&json!({ "Text": note })).expect("a serializable request"),
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: InferICD10CM must answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["Entities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the linking plane must report an Entities list, got {:?}",
                answer.body
            )
        })
        .iter()
        .filter_map(|entity| {
            entity["ICD10CMConcepts"]
                .as_array()
                .and_then(|concepts| concepts.first())
                .and_then(|concept| concept["Code"].as_str())
                .map(str::to_string)
        })
        .collect()
}

#[test]
fn a_completed_medical_coding_job_stores_the_object_its_response_reports() {
    std::thread::Builder::new()
        .name("connecthealth-medical-coding-objects".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = assembled();
            let created = send(
                &router,
                &runtime,
                S3,
                "PUT",
                &format!("/{BUCKET}"),
                &[],
                Vec::new(),
            );
            assert_eq!(
                created.status, 200,
                "CreateBucket must answer 200, got {} with {:?}",
                created.status, created.body
            );
            let (domain_id, _) = domain(&router, &runtime, "clinic-coding-objects");

            // An ACTIVE dataset to code against, created and waited for the way a caller
            // does, so the row that names one names a dataset this service really holds.
            let dataset = connecthealth(
                &router,
                &runtime,
                "POST",
                &datasets_path(&domain_id),
                Some(json!({
                    "name": "coding-examples",
                    "config": {
                        "medicalCoding": {
                            "s3InputPath": "s3://clinic-coding-in/examples/",
                            "s3OutputPath": format!("s3://{BUCKET}/scores/"),
                        }
                    },
                })),
            );
            assert_eq!(
                dataset.status, 201,
                "CreateDataset must answer 201, got {} with {:?}",
                dataset.status, dataset.body
            );
            let dataset_id = dataset.string_at("datasetId");
            poll_until_dataset_active(&router, &runtime, &domain_id, &dataset_id);

            // One row per note the rule distinguishes, each with the output-path shape it
            // writes under and the encounter, if any, its start configures.
            struct CodingRow {
                case: &'static str,
                dataset: Option<String>,
                output_path: String,
                note: &'static str,
                /// Whether the note states a condition at all, so the plane that links an
                /// ontology has a code to return for it.
                links_a_code: bool,
                /// The encounter and patient the start configures, if it configures any.
                context: Option<Value>,
                /// The procedure code the configured encounter is billed as, with the
                /// modifier codes that encounter licenses — by the published levelling of the
                /// office-visit family, which selects on the patient's status and the total
                /// time on the date of the encounter.
                procedure: Option<(&'static str, Vec<&'static str>)>,
            }
            let rows: Vec<CodingRow> = vec![
                CodingRow {
                    case: "a note stating one condition, into a bucket root",
                    dataset: None,
                    output_path: format!("s3://{BUCKET}"),
                    note: "Established patient reports a cough.",
                    links_a_code: true,
                    context: None,
                    procedure: None,
                },
                CodingRow {
                    case: "a note stating several, into a prefix with a trailing separator",
                    dataset: Some(dataset_id.clone()),
                    output_path: format!("s3://{BUCKET}/2026/01/codes/"),
                    note: "Known hypertension and asthma; the cough is unchanged.",
                    links_a_code: true,
                    context: None,
                    procedure: None,
                },
                CodingRow {
                    case: "a note stating none, into a prefix with no trailing separator",
                    dataset: Some(dataset_id.clone()),
                    output_path: format!("s3://{BUCKET}/codes"),
                    note: "Chart reviewed with the care team; records were filed.",
                    links_a_code: false,
                    context: None,
                    procedure: None,
                },
                CodingRow {
                    case: "a telehealth encounter of an established patient",
                    dataset: None,
                    output_path: format!("s3://{BUCKET}/encounters/"),
                    note: "Hypertension is stable. The blood pressure was reviewed today. \
                           Continue the current therapy.",
                    links_a_code: true,
                    context: Some(json!({
                        "patientContext": { "status": "ESTABLISHED" },
                        "encounterContext": {
                            "encounterType": "TELEHEALTH",
                            "encounterDurationMinutes": 25,
                        },
                    })),
                    procedure: Some(("99213", vec!["95"])),
                },
                CodingRow {
                    case: "an encounter of a new patient, held in person",
                    dataset: None,
                    output_path: format!("s3://{BUCKET}/new-patients/"),
                    note: "The patient reports a cough. It has lasted a week.",
                    links_a_code: true,
                    context: Some(json!({
                        "patientContext": { "status": "NEW" },
                        "encounterContext": {
                            "encounterType": "IN_PERSON",
                            "encounterDurationMinutes": 45,
                        },
                    })),
                    procedure: Some(("99204", Vec::new())),
                },
            ];

            let mut written: BTreeSet<String> = BTreeSet::new();
            for row in &rows {
                let CodingRow {
                    case,
                    dataset,
                    output_path,
                    note,
                    links_a_code,
                    context,
                    procedure,
                } = row;
                let mut body = json!({
                    "text": note,
                    "outputDataConfig": { "s3OutputPath": output_path },
                });
                if let Some(dataset) = dataset {
                    body["datasetId"] = json!(dataset);
                }
                if let Some(members) = context.as_ref().and_then(Value::as_object) {
                    for (member, stated) in members {
                        body[member.as_str()] = stated.clone();
                    }
                }
                let started = connecthealth(
                    &router,
                    &runtime,
                    "POST",
                    &coding_jobs_path(&domain_id),
                    Some(body),
                );
                assert_eq!(
                    started.status, 200,
                    "case {case:?}: StartMedicalCodingJob must answer 200, got {} with {:?}",
                    started.status, started.body
                );
                let job_id = started.string_at("jobId");

                let done = poll_until_job_terminal(&router, &runtime, case, &domain_id, &job_id);
                assert_eq!(
                    done["jobStatus"].as_str(),
                    Some("SUCCEEDED"),
                    "case {case:?}: a job whose output was stored must report the modelled \
                     success status, got {done}"
                );

                // The key the document sits under, by the rule: the configured path with any
                // trailing separator collapsed, then the job's own id and the object name.
                let expected_uri = format!(
                    "{}/{job_id}/{MEDICAL_CODES_OBJECT_NAME}",
                    output_path.trim_end_matches('/')
                );
                assert_eq!(
                    done["medicalCodingOutput"],
                    json!({ "uri": expected_uri }),
                    "case {case:?}: a completed job must report the codes object it wrote, got \
                     {done}"
                );
                assert!(
                    written.insert(expected_uri.clone()),
                    "case {case:?}: two jobs must not write over one another, got the reused \
                     {expected_uri:?}"
                );

                // And the object is where it says it is, read back through the service that
                // OWNS it.
                let key = expected_uri
                    .strip_prefix(&format!("s3://{BUCKET}/"))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: {expected_uri} must name an object in {BUCKET}")
                    });
                let object = send(
                    &router,
                    &runtime,
                    S3,
                    "GET",
                    &format!("/{BUCKET}/{key}"),
                    &[],
                    Vec::new(),
                );
                assert_eq!(
                    object.status, 200,
                    "case {case:?}: the object at {expected_uri} must exist, got {} with {}",
                    object.status,
                    String::from_utf8_lossy(&object.bytes)
                );
                let document: Value =
                    serde_json::from_slice(&object.bytes).unwrap_or_else(|error| {
                        panic!("case {case:?}: the stored document must be JSON: {error}")
                    });
                let codes = document["medicalCodes"].as_array().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the stored document must carry the codes under \
                         medicalCodes, got {document}"
                    )
                });
                // The DIAGNOSES are the LINKING PLANE's, for this job's own note: the same
                // codes that plane reports when it is asked directly, each carried once.
                let expected: BTreeSet<String> =
                    linked_codes(&router, &runtime, case, note).into_iter().collect();
                assert_eq!(
                    !expected.is_empty(),
                    *links_a_code,
                    "case {case:?}: a note stating a condition is a note the linking plane has \
                     a code for, got {expected:?}"
                );
                let diagnoses: Vec<&Value> = codes
                    .iter()
                    .filter(|code| code["system"].as_str() == Some("ICD10"))
                    .collect();
                let reported: BTreeSet<String> = diagnoses
                    .iter()
                    .filter_map(|code| code["name"].as_str().map(str::to_string))
                    .collect();
                assert_eq!(
                    reported, expected,
                    "case {case:?}: the document must carry the codes the linking plane \
                     returned for this note, got {document}"
                );
                let characters: Vec<char> = note.chars().collect();
                for (index, code) in codes.iter().enumerate() {
                    assert_eq!(
                        code["sequence"].as_u64(),
                        u64::try_from(index + 1).ok(),
                        "case {case:?}: every entry is numbered by where it sits, got {code}"
                    );
                    for member in ["system", "name", "description"] {
                        assert!(
                            code[member]
                                .as_str()
                                .is_some_and(|stated| !stated.is_empty()),
                            "case {case:?}: every entry states {member}, got {code}"
                        );
                    }
                    assert!(
                        code["confidence"]
                            .as_f64()
                            .is_some_and(|score| (0.0..=1.0).contains(&score)),
                        "case {case:?}: every entry states the pass's score, got {code}"
                    );
                    assert!(
                        code["linkedCodes"].is_array(),
                        "case {case:?}: every entry states what justifies it, got {code}"
                    );
                    assert_eq!(
                        code["unit"].as_u64(),
                        Some(1),
                        "case {case:?}: a code read off one note carries one unit, got {code}"
                    );
                    let evidence = code["evidence"].as_array().unwrap_or_else(|| {
                        panic!("case {case:?}: a code cites the note it was read from, got {code}")
                    });
                    assert!(
                        !evidence.is_empty(),
                        "case {case:?}: a code cites at least one passage, got {code}"
                    );
                    for passage in evidence {
                        let start = passage["startOffset"].as_u64().unwrap_or_else(|| {
                            panic!("case {case:?}: a passage states where it starts, got {passage}")
                        }) as usize;
                        let end = passage["endOffset"].as_u64().unwrap_or_else(|| {
                            panic!("case {case:?}: a passage states where it ends, got {passage}")
                        }) as usize;
                        let cut: String = characters
                            .get(start..end)
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: {start}..{end} must index the coded note, got \
                                     {passage}"
                                )
                            })
                            .iter()
                            .collect();
                        assert_eq!(
                            passage["text"].as_str(),
                            Some(cut.as_str()),
                            "case {case:?}: the cited passage must be the note at its own \
                             offsets, got {passage}"
                        );
                    }
                }
                for diagnosis in &diagnoses {
                    assert_eq!(
                        (&diagnosis["linkedCodes"], &diagnosis["modifiers"]),
                        (&json!([]), &Value::Null),
                        "case {case:?}: a diagnosis is justified by the note itself and carries \
                         no modifier, got {diagnosis}"
                    );
                }

                // And the ENCOUNTER a start configured is billed as its own procedure line
                // item, which names the diagnoses that support it.
                let billed: Vec<&Value> = codes
                    .iter()
                    .filter(|code| code["system"].as_str() == Some("CPT"))
                    .collect();
                let Some((expected_code, expected_modifiers)) = procedure else {
                    assert!(
                        billed.is_empty(),
                        "case {case:?}: a job that configured no encounter bills no procedure, \
                         got {document}"
                    );
                    continue;
                };
                assert_eq!(
                    billed.len(),
                    1,
                    "case {case:?}: a configured encounter is billed once, got {document}"
                );
                let line_item = billed[0];
                assert_eq!(
                    line_item["name"].as_str(),
                    Some(*expected_code),
                    "case {case:?}: the encounter must be coded at the level its status and \
                     total time select, got {line_item}"
                );
                assert_eq!(
                    line_item["modifiers"]
                        .as_array()
                        .map(|carried| carried
                            .iter()
                            .filter_map(|modifier| modifier["code"].as_str())
                            .collect::<Vec<_>>())
                        .unwrap_or_default(),
                    *expected_modifiers,
                    "case {case:?}: the line item carries the modifiers its encounter \
                     licenses, got {line_item}"
                );
                for modifier in expected_modifiers {
                    assert!(
                        line_item["description"]
                            .as_str()
                            .is_some_and(|stated| stated.contains(modifier)),
                        "case {case:?}: an applied modifier is appended to the descriptor, got \
                         {line_item}"
                    );
                }
                let named: Vec<(Option<&str>, Option<u64>)> = line_item["linkedCodes"]
                    .as_array()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a line item names what justifies it, got {line_item}")
                    })
                    .iter()
                    .map(|linked| (linked["name"].as_str(), linked["sequence"].as_u64()))
                    .collect();
                assert_eq!(
                    named,
                    diagnoses
                        .iter()
                        .map(|diagnosis| (
                            diagnosis["name"].as_str(),
                            diagnosis["sequence"].as_u64()
                        ))
                        .collect::<Vec<_>>(),
                    "case {case:?}: the line item names the diagnosis entries of its own \
                     document, got {document}"
                );
            }
        })
        .expect("spawn the medical coding object thread")
        .join()
        .expect("a completed medical coding job must store the object its response reports");
}
