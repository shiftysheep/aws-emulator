// SPDX-License-Identifier: CC0-1.0

//! What a refusal of the request's own values DISCLOSES, on the planes of this service that
//! disclose nothing of it, and how those planes name a resource they cannot resolve.
//!
//! The RULE under test, asserted over tables rather than one recorded response:
//!
//! 1. On the DATASET surface of the regional control plane (`/domains/{domainId}/datasets…`)
//!    and on the MEDICAL-CODING operations of the runtime host
//!    (`/domain/{domainId}/medical-coding-job…`, `/domain/{domainId}/feedback`), a refusal of
//!    a value bound to the request URI names the member and the requirement it failed and NOT
//!    the value — `1 validation error detected: Value at '<member>' failed to satisfy
//!    constraint: <requirement>` — and where the requirement is a `@pattern`, the expression
//!    is quoted as the rule it states about the whole value, without the `^`/`$` the model
//!    writes around it (`src/service/request_value_refusal.rs`).
//! 2. On those same planes, a request BODY the operation's shapes reject is refused with this
//!    service's ONE fixed request-validation sentence
//!    (`error_detail::REQUEST_VALIDATION_FAILED_MESSAGE`), which names neither the member that
//!    was at fault nor what it held.
//! 3. The DATASET plane names a resource it cannot resolve INSIDE the sentence — `Dataset
//!    <datasetId> not found`, `Domain <domainId> not found` — where the domain plane
//!    (`/domain/{domainId}`) words that same miss `Domain not found: <domainId>`: which
//!    wording a refusal carries is a property of the PLANE that answers, exactly as the wire
//!    key its detail text travels under is.
//! 4. `StartMedicalCodingJob` refuses a value the MEMBERS of its own input constrain more
//!    narrowly than the shapes they target — `MedicalCodesEncounterContext$encounterReason`'s
//!    character class and `$encounterDurationMinutes`' 1..1440 range — with that same fixed
//!    sentence, and persists no job for it.
//!
//! Every member, bound and expression written by hand here is the model's own:
//! `smithy_query(query="operation",operation="ListDatasets,GetDataset,DeleteDataset,CreateDataset,GetMedicalCodingJob,StartMedicalCodingJob",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`
//! reports `maxResults` as `@range{min:1,max:100}` bound as `@httpQuery`, `datasetId` as
//! `DatasetId` (`@length 1..64`, pattern `^[a-z0-9]{1,64}$`) bound as `@httpLabel`, `jobId` as
//! `JobId` (`@length 1..36`) bound as `@httpLabel`, and `config` / `text` / `outputDataConfig`
//! as `@required` BODY members; and
//! `smithy_query(query="shape",shape="MedicalCodesEncounterContext,SensitiveNonEmptyString,SensitiveNonNegativeInteger",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`
//! reports `encounterReason`'s member `@pattern ^[a-zA-Z0-9 .,-]+$` over a target shape whose
//! own `@pattern` is `[\s\S]*\S[\s\S]*`, and `encounterDurationMinutes`' member
//! `@range{min:1,max:1440}` over a target shape whose own `@range` is `{min:0}`.
//!
//! The rows differ along what each rule generalises over: which operation is addressed, which
//! member is at fault, which constraint CLASS it failed (each end of a numeric range, a
//! pattern, a length, an absent required member), where the value travelled (a path segment,
//! a query parameter, the body), and the form of the identifiers (both modelled `DomainId`
//! prefixes, the shortest and longest the length constraint allows, dataset ids of one
//! character and of the longest the shape admits). The ids and the page size the issue
//! recorded are single rows of those tables.

use serde_json::{json, Value};

use service_com_amazonaws_connecthealth_connecthealth::service::error_detail::{
    dataset_not_found_message, dataset_plane_domain_not_found_message, domain_not_found_message,
    REQUEST_VALIDATION_FAILED_MESSAGE,
};
use service_com_amazonaws_connecthealth_connecthealth::state;

use crate::domain_subscription_lifecycle::{detail_text, error_code, string_at, Emulator};

/// The shape this service's model declares for invalid client input, and the status its
/// `@httpError` declares.
const INVALID_REQUEST: (u16, &str) = (400, "ValidationException");

/// The shape it declares for a resource that resolves to nothing, and that status.
const NOT_FOUND: (u16, &str) = (404, "ResourceNotFoundException");

/// AWS's constraint-violation envelope for ONE violation whose VALUE is withheld, written
/// here independently of the emulator's own renderer.
fn one_withheld_violation(member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// `POST`/`GET /domains/{domainId}/datasets`.
fn datasets_path(domain_id: &str) -> String {
    format!("/domains/{domain_id}/datasets")
}

/// `GET`/`DELETE /domains/{domainId}/datasets/{datasetId}`.
fn dataset_path(domain_id: &str, dataset_id: &str) -> String {
    format!("/domains/{domain_id}/datasets/{dataset_id}")
}

/// `POST /domain/{domainId}/medical-coding-job`.
fn coding_jobs_path(domain_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job")
}

/// `GET /domain/{domainId}/medical-coding-job/{jobId}`.
fn coding_job_path(domain_id: &str, job_id: &str) -> String {
    format!("/domain/{domain_id}/medical-coding-job/{job_id}")
}

/// A `CreateDataset` body the model admits whole: a name within `BoundedSafeString` and the
/// one configuration `DatasetConfig` declares.
fn dataset_body(name: &str) -> Value {
    json!({
        "name": name,
        "config": {
            "medicalCoding": {
                "s3InputPath": "s3://clinic-coded-examples/in/",
                "s3OutputPath": "s3://clinic-coded-examples/out/",
            }
        },
    })
}

/// A `StartMedicalCodingJob` body the model admits whole, with whatever encounter context the
/// case carries.
fn coding_job_body(encounter_context: Option<Value>) -> Value {
    let mut body = json!({
        "text": "Patient presents with a sore throat and a fever.",
        "outputDataConfig": { "s3OutputPath": "s3://clinic-codes/out/" },
    });
    if let Some(context) = encounter_context {
        body["encounterContext"] = context;
    }
    body
}

/// How many medical coding jobs a domain holds, read straight out of the shared engine: what
/// a refused start must leave untouched.
///
/// `pub(crate)` so the sibling suite about the TEXT ceiling reads the same census rather than
/// growing a copy of it.
pub(crate) fn stored_jobs(emulator: &Emulator, domain_id: &str) -> usize {
    let store = state::service_state(&**emulator.engine()).expect("this service's own store");
    let store = store.lock();
    store
        .held_domain(emulator.region(), domain_id)
        .map(|domain| domain.medical_coding_jobs.len())
        .unwrap_or_default()
}

/// A well-formed `DomainId` this service never allocated: the prefix, the filler character and
/// the total length are the case's, so a row can address each modelled prefix and each end of
/// the `@length 20..25` bound.
fn unallocated_domain_id(prefix: &str, filler: char, length: usize) -> String {
    format!(
        "{prefix}{}",
        std::iter::repeat_n(filler, length - prefix.len()).collect::<String>()
    )
}

/// RULE 1 and 2: a refusal of the request's own values on these planes names no value the
/// request carried, and a refused body names no member of it either.
#[tokio::test]
async fn a_refused_request_value_is_never_disclosed_by_these_planes() {
    let emulator = Emulator::new("us-west-2");
    let domain_id = string_at(
        &emulator
            .create_domain(&json!({ "name": "clinic-refusals" }))
            .await,
        "domainId",
    );

    // A value bound to the request URI: the member and the requirement, never the value.
    // One row per constraint class a URI-bound member of these planes can fail, per end of
    // the one numeric range among them, and per operation that carries each member.
    let longest_job_id: String = "j".repeat(37);
    let uri_rows: Vec<(&str, &str, String, String)> = vec![
        (
            "ListDatasets with a page size one past the bound",
            "GET",
            format!("{}?maxResults=101", datasets_path(&domain_id)),
            one_withheld_violation("maxResults", "Member must have value less than or equal to 100"),
        ),
        (
            "ListDatasets with a page size far past the bound",
            "GET",
            format!("{}?maxResults=100000", datasets_path(&domain_id)),
            one_withheld_violation("maxResults", "Member must have value less than or equal to 100"),
        ),
        (
            "ListDatasets with a page size one below the bound",
            "GET",
            format!("{}?maxResults=0", datasets_path(&domain_id)),
            one_withheld_violation(
                "maxResults",
                "Member must have value greater than or equal to 1",
            ),
        ),
        (
            "ListDatasets with a negative page size",
            "GET",
            format!("{}?maxResults=-7", datasets_path(&domain_id)),
            one_withheld_violation(
                "maxResults",
                "Member must have value greater than or equal to 1",
            ),
        ),
        (
            "GetDataset with a label outside the dataset-id pattern",
            "GET",
            dataset_path(&domain_id, "Not-A-Dataset-Id"),
            one_withheld_violation(
                "datasetId",
                "Member must satisfy regular expression pattern: [a-z0-9]{1,64}",
            ),
        ),
        (
            "DeleteDataset with a label outside that pattern",
            "DELETE",
            dataset_path(&domain_id, "UPPER"),
            one_withheld_violation(
                "datasetId",
                "Member must satisfy regular expression pattern: [a-z0-9]{1,64}",
            ),
        ),
        (
            "GetMedicalCodingJob with a label past the job-id length",
            "GET",
            coding_job_path(&domain_id, &longest_job_id),
            one_withheld_violation("jobId", "Member must have length less than or equal to 36"),
        ),
    ];
    for (case, method, path, expected) in &uri_rows {
        let (status, refused) = emulator.send(method, path, None).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST:?}, got {status} with {refused}"
        );
        let stated = detail_text(case, &refused);
        assert_eq!(
            stated, *expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // Neither the value the caller submitted nor the anchors the model writes around a
        // quoted expression.
        let rendered = refused.to_string();
        for disclosed in ["101", "100000", "-7", "Not-A-Dataset-Id", "UPPER", "^[a-z0-9]", "$"] {
            assert!(
                !rendered.contains(disclosed),
                "case {case:?}: the refusal must not state {disclosed:?}, got {rendered}"
            );
        }
    }

    // A value in the request BODY: one fixed sentence, naming neither the member nor the
    // value. One row per class a body member of these planes can fail, across both planes.
    let body_rows: Vec<(&str, &str, String, Value)> = vec![
        (
            "CreateDataset without the required config",
            "POST",
            datasets_path(&domain_id),
            json!({ "name": "no-config" }),
        ),
        (
            "CreateDataset with a name below its length bound",
            "POST",
            datasets_path(&domain_id),
            {
                let mut body = dataset_body("");
                body["name"] = json!("");
                body
            },
        ),
        (
            "CreateDataset with a clientToken outside its pattern",
            "POST",
            datasets_path(&domain_id),
            {
                let mut body = dataset_body("tokened");
                body["clientToken"] = json!("not a token");
                body
            },
        ),
        (
            "StartMedicalCodingJob without the required text",
            "POST",
            coding_jobs_path(&domain_id),
            json!({ "outputDataConfig": { "s3OutputPath": "s3://clinic-codes/out/" } }),
        ),
        (
            "StartMedicalCodingJob with text that is only whitespace",
            "POST",
            coding_jobs_path(&domain_id),
            {
                let mut body = coding_job_body(None);
                body["text"] = json!("   ");
                body
            },
        ),
        (
            "StartMedicalCodingJob with an output location outside its pattern",
            "POST",
            coding_jobs_path(&domain_id),
            {
                let mut body = coding_job_body(None);
                body["outputDataConfig"] = json!({ "s3OutputPath": "not-an-s3-uri" });
                body
            },
        ),
        (
            "SubmitFeedback with an artifact source id outside its pattern",
            "POST",
            format!("/domain/{domain_id}/feedback"),
            json!({
                "artifactSourceId": "not-a-uuid",
                "artifactType": "MEDICAL_CODES",
                "signedArtifactS3Uri": "s3://clinic-artifacts/final/first.json",
            }),
        ),
    ];
    for (case, method, path, body) in &body_rows {
        let (status, refused) = emulator.send(method, path, Some(body)).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST:?}, got {status} with {refused}"
        );
        let stated = detail_text(case, &refused);
        assert_eq!(
            stated, REQUEST_VALIDATION_FAILED_MESSAGE,
            "case {case:?}: expected this service's fixed sentence \
             {REQUEST_VALIDATION_FAILED_MESSAGE:?}, got {stated:?}"
        );
        let rendered = refused.to_string();
        for disclosed in [
            "config",
            "name",
            "clientToken",
            "text",
            "s3OutputPath",
            "artifactSourceId",
            "not-an-s3-uri",
            "not-a-uuid",
            "not a token",
        ] {
            assert!(
                !rendered.contains(disclosed),
                "case {case:?}: the refusal must not state {disclosed:?}, got {rendered}"
            );
        }
    }

    // The other side of both rules: every value these shapes DO admit is served. The page
    // size is asserted at each published bound, the dataset id at each end of its own length.
    let longest_dataset_id: String = "d".repeat(64);
    for (case, method, path) in [
        (
            "a page size at the published minimum",
            "GET",
            format!("{}?maxResults=1", datasets_path(&domain_id)),
        ),
        (
            "a page size at the published maximum",
            "GET",
            format!("{}?maxResults=100", datasets_path(&domain_id)),
        ),
    ] {
        let (status, served) = emulator.send(method, &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the request served, got {status} with {served}"
        );
    }
    for (case, dataset_id) in [
        ("a dataset id of one character", "d".to_string()),
        ("a dataset id of the longest the shape admits", longest_dataset_id),
        ("a dataset id of digits", "0123456789".to_string()),
    ] {
        let (status, answered) = emulator
            .send("GET", &dataset_path(&domain_id, &dataset_id), None)
            .await;
        // The shape admits the label, so the answer is about the RESOURCE rather than the
        // request: this domain holds no such dataset.
        assert_eq!(
            (status, error_code(&answered).as_str()),
            NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND:?}, got {status} with {answered}"
        );
    }
}

/// RULE 3: the dataset plane names the resource it could not resolve inside the sentence, and
/// the domain plane keeps the wording recorded for it.
#[tokio::test]
async fn each_plane_words_an_unresolvable_resource_as_that_plane_words_it() {
    let emulator = Emulator::new("eu-west-1");
    let domain_id = string_at(
        &emulator
            .create_domain(&json!({ "name": "clinic-missing" }))
            .await,
        "domainId",
    );

    // A dataset the domain does not hold, addressed by both operations that resolve one, with
    // ids of different forms.
    for (case, method, dataset_id) in [
        ("GetDataset", "GET", "0123456789abcdef0123456789abcdef"),
        ("DeleteDataset", "DELETE", "0123456789abcdef0123456789abcdef"),
        ("GetDataset of a one-character id", "GET", "d"),
        ("DeleteDataset of an all-digit id", "DELETE", "42"),
    ] {
        let (status, refused) = emulator
            .send(method, &dataset_path(&domain_id, dataset_id), None)
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND:?}, got {status} with {refused}"
        );
        let stated = detail_text(case, &refused);
        let expected = dataset_not_found_message(dataset_id);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert_eq!(
            expected,
            format!("Dataset {dataset_id} not found"),
            "case {case:?}: the dataset plane states the id inside the sentence"
        );
    }

    // A domain that resolves to nothing: the four operations of the dataset plane word it one
    // way, and the domain plane's own operations the other. The ids span both modelled
    // prefixes and each end of the `@length 20..25` bound.
    for (id_case, absent_domain) in [
        ("the shortest dom- id", unallocated_domain_id("dom-", '7', 20)),
        ("the longest hai- id", unallocated_domain_id("hai-", 'q', 25)),
    ] {
        for (case, method, path, body) in [
            (
                "ListDatasets",
                "GET",
                datasets_path(&absent_domain),
                None,
            ),
            (
                "GetDataset",
                "GET",
                dataset_path(&absent_domain, "0123456789abcdef"),
                None,
            ),
            (
                "DeleteDataset",
                "DELETE",
                dataset_path(&absent_domain, "0123456789abcdef"),
                None,
            ),
            (
                "CreateDataset",
                "POST",
                datasets_path(&absent_domain),
                Some(dataset_body("in-no-domain")),
            ),
        ] {
            let case = format!("{case} under {id_case}");
            let (status, refused) = emulator.send(method, &path, body.as_ref()).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                NOT_FOUND,
                "case {case:?}: expected {NOT_FOUND:?}, got {status} with {refused}"
            );
            let stated = detail_text(&case, &refused);
            let expected = dataset_plane_domain_not_found_message(&absent_domain);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert_eq!(
                expected,
                format!("Domain {absent_domain} not found"),
                "case {case:?}: the dataset plane states the id inside the sentence"
            );
        }
        for (case, method, path) in [
            ("GetDomain", "GET", format!("/domain/{absent_domain}")),
            ("DeleteDomain", "DELETE", format!("/domain/{absent_domain}")),
        ] {
            let case = format!("{case} of {id_case}");
            let (status, refused) = emulator.send(method, &path, None).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                NOT_FOUND,
                "case {case:?}: expected {NOT_FOUND:?}, got {status} with {refused}"
            );
            let stated = detail_text(&case, &refused);
            let expected = domain_not_found_message(&absent_domain);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert_eq!(
                expected,
                format!("Domain not found: {absent_domain}"),
                "case {case:?}: the domain plane keeps the wording recorded for it"
            );
        }
    }
}

/// RULE 4: a start whose encounter context breaks a rule its own MEMBER declares is refused
/// with the fixed sentence and leaves no job behind, while every value those members admit is
/// started and readable.
#[tokio::test]
async fn a_start_outside_its_own_member_rules_is_refused_and_persists_no_job() {
    let emulator = Emulator::new("ap-south-1");
    let domain_id = string_at(
        &emulator
            .create_domain(&json!({ "name": "clinic-encounters" }))
            .await,
        "domainId",
    );

    // One row per character class `encounterReason`'s member pattern excludes, and per end of
    // the range `encounterDurationMinutes`' member declares — plus one far outside each.
    let refused_rows: Vec<(&str, Value)> = vec![
        (
            "a reason carrying a colon",
            json!({ "encounterReason": "Follow-up: chest pain" }),
        ),
        (
            "a reason carrying an ampersand",
            json!({ "encounterReason": "Cough & fever" }),
        ),
        (
            "a reason carrying a slash",
            json!({ "encounterReason": "r/o pneumonia" }),
        ),
        (
            "a reason carrying a parenthesis",
            json!({ "encounterReason": "Chest pain (new)" }),
        ),
        (
            "a duration one below the member's minimum",
            json!({ "encounterDurationMinutes": 0 }),
        ),
        (
            "a duration one past the member's maximum",
            json!({ "encounterDurationMinutes": 1441 }),
        ),
        (
            "a duration far past that maximum",
            json!({ "encounterDurationMinutes": 100000 }),
        ),
        (
            "a reason outside the class and a duration outside the range at once",
            json!({ "encounterReason": "Chest pain (new)", "encounterDurationMinutes": 0 }),
        ),
    ];
    for (case, context) in &refused_rows {
        let before = stored_jobs(&emulator, &domain_id);
        let (status, refused) = emulator
            .send(
                "POST",
                &coding_jobs_path(&domain_id),
                Some(&coding_job_body(Some(context.clone()))),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST:?}, got {status} with {refused}"
        );
        let stated = detail_text(case, &refused);
        assert_eq!(
            stated, REQUEST_VALIDATION_FAILED_MESSAGE,
            "case {case:?}: expected the fixed sentence {REQUEST_VALIDATION_FAILED_MESSAGE:?}, \
             got {stated:?}"
        );
        let rendered = refused.to_string();
        for disclosed in ["encounterReason", "encounterDurationMinutes", "Follow-up"] {
            assert!(
                !rendered.contains(disclosed),
                "case {case:?}: the refusal must not state {disclosed:?}, got {rendered}"
            );
        }
        assert_eq!(
            stored_jobs(&emulator, &domain_id),
            before,
            "case {case:?}: a refused start must persist no job"
        );
    }

    // The other side of the rule: every value those members admit is started, including each
    // published bound of the duration and a reason using every character the class allows.
    let accepted_rows: Vec<(&str, Option<Value>)> = vec![
        ("no encounter context at all", None),
        (
            "a reason using every allowed character class",
            Some(json!({ "encounterReason": "Annual check-up 2026, part 2 - routine." })),
        ),
        (
            "a duration at the member's minimum",
            Some(json!({ "encounterDurationMinutes": 1 })),
        ),
        (
            "a duration at the member's maximum",
            Some(json!({ "encounterDurationMinutes": 1440 })),
        ),
        (
            "a reason and a duration the members both admit",
            Some(json!({
                "encounterReason": "Sore throat",
                "encounterDurationMinutes": 30,
                "encounterType": "IN_PERSON",
            })),
        ),
    ];
    for (case, context) in &accepted_rows {
        let before = stored_jobs(&emulator, &domain_id);
        let (status, started) = emulator
            .send(
                "POST",
                &coding_jobs_path(&domain_id),
                Some(&coding_job_body(context.clone())),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start accepted, got {status} with {started}"
        );
        assert_eq!(
            stored_jobs(&emulator, &domain_id),
            before + 1,
            "case {case:?}: an accepted start must persist its job"
        );
        // Read the job back through its own reader: the start's answer is backed by state.
        let job_id = string_at(&started, "jobId");
        let (status, fetched) = emulator
            .send("GET", &coding_job_path(&domain_id, &job_id), None)
            .await;
        assert_eq!(
            (status, string_at(&fetched, "jobId").as_str()),
            (200, job_id.as_str()),
            "case {case:?}: the started job must be readable, got {status} with {fetched}"
        );
    }
}
