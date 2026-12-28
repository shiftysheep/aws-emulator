// SPDX-License-Identifier: CC0-1.0

//! What a delete of one evidence item leaves behind, end to end over this service's own
//! `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: the evidence is asked for again through
//! `GetEvidence` after the delete rather than inferred from what the delete answered.
//!
//! The rules these cases pin:
//!
//! * `DeleteEvidence` REMOVES the evidence item from the store the evidence reads consult, so
//!   every later read of it — of the newest version and of each version it used to hold —
//!   reports the modelled `ResourceNotFoundException`, and nothing of the item survives: a
//!   later add under the same id creates it afresh at its first version;
//! * a delete reports on the evidence it was addressed at, so an address that resolves no
//!   evidence — an environment or a project no create minted, an id the project holds nothing
//!   under, the id a delete has already removed — is that same modelled not-found;
//! * the refusal that reports evidence which did not resolve is the fixed text of its error
//!   class alone, with no identifier from the request interpolated into it;
//! * the delete reaches only the item it is addressed at: a sibling document of the same
//!   project, and evidence of the same id in another project, stay exactly as they were.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateProjectInput, DeleteEvidenceInput, GetEvidenceInput, GetEvidenceOutput, PutEvidenceInput,
    PutEvidenceOutput, CREATE_PROJECT_INPUT_SCHEMA, DELETE_EVIDENCE_INPUT_SCHEMA,
    GET_EVIDENCE_INPUT_SCHEMA, PUT_EVIDENCE_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The project every case in this suite adds its evidence to.
const PROJECT: &str = "payments-prod";

/// The error class every reference to evidence nothing holds is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The document the cases that upload content carry.
const DOCUMENT: &[u8] = b"%PDF-1.4\n";

/// Ask this service to add one document.
async fn put_evidence(emulator: &Assurance, input: &PutEvidenceInput) -> Answer {
    emulator
        .call("PutEvidence", PUT_EVIDENCE_INPUT_SCHEMA, input)
        .await
}

/// Read one evidence item of `project` back, at the version the request names — or at the
/// newest one when it names none.
async fn get_evidence(
    emulator: &Assurance,
    environment: &str,
    project: &str,
    evidence_id: &str,
    evidence_version: Option<i32>,
) -> Answer {
    emulator
        .call(
            "GetEvidence",
            GET_EVIDENCE_INPUT_SCHEMA,
            &GetEvidenceInput {
                environment_arn: environment.to_string(),
                evidence_id: evidence_id.to_string(),
                evidence_version,
                project: project.to_string(),
            },
        )
        .await
}

/// Ask this service to remove one evidence item of `project`.
async fn delete_evidence(
    emulator: &Assurance,
    environment: &str,
    project: &str,
    evidence_id: &str,
) -> Answer {
    emulator
        .call(
            "DeleteEvidence",
            DELETE_EVIDENCE_INPUT_SCHEMA,
            &DeleteEvidenceInput {
                environment_arn: environment.to_string(),
                evidence_id: evidence_id.to_string(),
                project: project.to_string(),
            },
        )
        .await
}

/// Create one project under `environment`.
async fn create_project(emulator: &Assurance, environment: &str, project: &str) {
    let created = emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
                resource_filters: None,
            },
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "creating the project {project:?} expected 200, got {} with body {}",
        created.status,
        created.render()
    );
}

/// One environment with [`PROJECT`] created under it, which is what every case starts from.
async fn environment_with_project(emulator: &Assurance, name: &str) -> String {
    let environment_arn = emulator.environment(name).await;
    create_project(emulator, &environment_arn, PROJECT).await;
    environment_arn
}

/// Assert `answer` was served, in this protocol's own envelope.
fn assert_served(case: &str, what: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200 from {what}, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_envelope(case, answer);
}

/// An add that was served, with the id and the version it reports.
async fn put_ok(emulator: &Assurance, case: &str, input: &PutEvidenceInput) -> PutEvidenceOutput {
    let added = put_evidence(emulator, input).await;
    assert_served(case, "the add", &added);
    added.decode::<PutEvidenceOutput>(case)
}

/// A read that was served, with the evidence it reports.
async fn get_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    project: &str,
    evidence_id: &str,
    evidence_version: Option<i32>,
) -> GetEvidenceOutput {
    let read = get_evidence(emulator, environment, project, evidence_id, evidence_version).await;
    assert_served(case, "the read", &read);
    read.decode::<GetEvidenceOutput>(case)
}

/// Assert the evidence `evidence_id` of `project` does not resolve: the modelled not-found,
/// worded as the fixed text of its class with nothing from the request in it.
async fn assert_not_found(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    project: &str,
    evidence_id: &str,
    evidence_version: Option<i32>,
) {
    let read = get_evidence(emulator, environment, project, evidence_id, evidence_version).await;
    assert_failure(
        case,
        &read,
        404,
        NOT_FOUND,
        &state::evidence::evidence_not_found_message(),
    );
    assert!(
        !read.mentions(evidence_id),
        "case {case:?}: expected the refusal to interpolate no identifier from the request, \
         got {}",
        read.render()
    );
}

/// One evidence item to delete and add again, with how it was supplied and how many versions
/// it held before the delete.
struct DeletionCase {
    case: &'static str,
    /// The title every version of the document carries, which its id is derived from.
    title: &'static str,
    /// What the evidence is for, as the first add named it — `None` leaves the default.
    purpose: Option<&'static str>,
    /// The link the document is supplied as, for a row that supplies no content.
    reference: Option<&'static str>,
    /// How many versions the item holds when the delete is addressed at it.
    versions: i32,
}

/// The rows, differing along how the document is supplied (content or a link), how many
/// versions the item holds when it is deleted, and what the evidence is for — which is what
/// the rule generalises over. The first row is the shape the issue's recording exercised: one
/// uploaded version, deleted and added again.
fn deletion_cases() -> Vec<DeletionCase> {
    vec![
        DeletionCase {
            case: "an upload holding one version",
            title: "Vendor risk review",
            purpose: None,
            reference: None,
            versions: 1,
        },
        DeletionCase {
            case: "an upload holding three versions",
            title: "access-review.csv",
            purpose: None,
            reference: None,
            versions: 3,
        },
        DeletionCase {
            case: "a document supplied as a link",
            title: "policy.md",
            purpose: None,
            reference: Some("https://github.com/octo/repo/blob/main/docs/policy.md"),
            versions: 1,
        },
        DeletionCase {
            case: "a framework source holding two versions",
            title: "controls-catalog.xlsx",
            // `EvidencePurpose$FRAMEWORK_SOURCE`, which is one of the two purposes a caller
            // may name (`smithy_query(query="shape",shape="EvidencePurpose")`).
            purpose: Some("FRAMEWORK_SOURCE"),
            reference: None,
            versions: 2,
        },
    ]
}

impl DeletionCase {
    /// The add this row's versions are written by: the document, supplied the way the row
    /// supplies it.
    fn add(&self, environment: &str, project: &str, first: bool) -> PutEvidenceInput {
        PutEvidenceInput {
            environment_arn: environment.to_string(),
            project: project.to_string(),
            title: Some(self.title.to_string()),
            content: self.reference.is_none().then(|| DOCUMENT.to_vec()),
            reference: self.reference.map(str::to_string),
            // The purpose is set when the evidence is added and every later version keeps it,
            // so only the first add of a document may name one.
            purpose: first.then(|| self.purpose.map(str::to_string)).flatten(),
            ..Default::default()
        }
    }

    /// The id every version of this row's document is held under.
    fn evidence_id(&self) -> String {
        state::evidence::evidence_id_of_title(self.title)
    }
}

/// The table: a delete removes the evidence and every version of it, each later read of it is
/// the modelled not-found, and the add that follows creates the document afresh at its first
/// version.
#[tokio::test]
async fn a_deleted_evidence_item_is_gone_and_a_later_add_restarts_its_versions() {
    for row in deletion_cases() {
        let case = row.case;
        let emulator = Assurance::new();
        let environment = environment_with_project(&emulator, "evidence-deletion").await;
        let evidence_id = row.evidence_id();

        for version in 1..=row.versions {
            let added = put_ok(
                &emulator,
                case,
                &row.add(&environment, PROJECT, version == 1),
            )
            .await;
            assert_eq!(
                (added.evidence_id.as_str(), added.version),
                (evidence_id.as_str(), version),
                "case {case:?}: expected version {version} of {evidence_id:?}, got {added:?}"
            );
        }

        // It is there to begin with: the rule is about evidence the store HELD.
        let before = get_ok(&emulator, case, &environment, PROJECT, &evidence_id, None).await;
        assert_eq!(
            before.version, row.versions,
            "case {case:?}: expected the newest version {} before the delete, got {}",
            row.versions, before.version
        );

        assert_served(
            case,
            "the delete",
            &delete_evidence(&emulator, &environment, PROJECT, &evidence_id).await,
        );

        // Nothing of the document resolves any more: neither the newest version nor any
        // version it used to hold.
        assert_not_found(&emulator, case, &environment, PROJECT, &evidence_id, None).await;
        for version in 1..=row.versions {
            assert_not_found(
                &emulator,
                case,
                &environment,
                PROJECT,
                &evidence_id,
                Some(version),
            )
            .await;
        }

        // The delete repeated leaves the same state behind and reports the evidence it was
        // addressed at, which is no longer there.
        let repeated = delete_evidence(&emulator, &environment, PROJECT, &evidence_id).await;
        assert_failure(
            case,
            &repeated,
            404,
            NOT_FOUND,
            &state::evidence::evidence_not_found_message(),
        );
        assert!(
            !repeated.mentions(evidence_id.as_str()),
            "case {case:?}: expected the refusal to interpolate no identifier from the request, \
             got {}",
            repeated.render()
        );
        assert_not_found(&emulator, case, &environment, PROJECT, &evidence_id, None).await;

        // The add that follows creates the document AFRESH: the version counter the deleted
        // item had reached went with it.
        let again = put_ok(&emulator, case, &row.add(&environment, PROJECT, true)).await;
        assert_eq!(
            (again.evidence_id.as_str(), again.version),
            (evidence_id.as_str(), state::evidence::FIRST_EVIDENCE_VERSION),
            "case {case:?}: expected the add after the delete to create {evidence_id:?} at its \
             first version, got {again:?}"
        );
        let read_back = get_ok(&emulator, case, &environment, PROJECT, &evidence_id, None).await;
        assert_eq!(
            (read_back.version, read_back.title.as_str()),
            (state::evidence::FIRST_EVIDENCE_VERSION, row.title),
            "case {case:?}: expected the re-added document to read back at its first version, \
             got {read_back:?}"
        );
        // And the versions the deleted item held are not back either.
        for version in 2..=row.versions.max(2) {
            assert_not_found(
                &emulator,
                case,
                &environment,
                PROJECT,
                &evidence_id,
                Some(version),
            )
            .await;
        }
    }
}

/// A delete reaches only the evidence it is addressed at: a sibling document of the same
/// project, and evidence of the same id held by another project, stay exactly as they were.
#[tokio::test]
async fn a_deleted_evidence_item_leaves_every_other_document_readable() {
    let emulator = Assurance::new();
    let case = "one document of two projects holding three documents";
    let other_project = "payments-staging";
    let environment = environment_with_project(&emulator, "evidence-neighbours").await;
    create_project(&emulator, &environment, other_project).await;

    let doomed = state::evidence::evidence_id_of_title("review.pdf");
    let sibling = state::evidence::evidence_id_of_title("catalog.xlsx");
    for project in [PROJECT, other_project] {
        for title in ["review.pdf", "catalog.xlsx"] {
            put_ok(
                &emulator,
                case,
                &PutEvidenceInput {
                    environment_arn: environment.clone(),
                    project: project.to_string(),
                    title: Some(title.to_string()),
                    content: Some(DOCUMENT.to_vec()),
                    ..Default::default()
                },
            )
            .await;
        }
    }

    assert_served(
        case,
        "the delete",
        &delete_evidence(&emulator, &environment, PROJECT, &doomed).await,
    );

    assert_not_found(&emulator, case, &environment, PROJECT, &doomed, None).await;
    for (what, project, evidence_id) in [
        ("the sibling document of the same project", PROJECT, &sibling),
        (
            "the same document id held by another project",
            other_project,
            &doomed,
        ),
        (
            "the other project's other document",
            other_project,
            &sibling,
        ),
    ] {
        let read = get_ok(&emulator, what, &environment, project, evidence_id, None).await;
        assert_eq!(
            read.version,
            state::evidence::FIRST_EVIDENCE_VERSION,
            "case {case:?}: expected {what} to be readable as it was, got {read:?}"
        );
    }
}

/// The whole ADDRESS a delete names resolves the evidence it is addressed at, so an
/// environment or a project no create minted resolves no evidence either — and is reported as
/// the evidence that is not there rather than confirmed.
#[tokio::test]
async fn a_delete_under_an_address_that_resolves_no_evidence_is_not_found() {
    let emulator = Assurance::new();
    let environment = environment_with_project(&emulator, "evidence-delete-owners").await;
    let unknown_environment = "a9999999-0000-4000-8000-999999999999";

    for (case, environment, project) in [
        ("an environment nobody created", unknown_environment, PROJECT),
        (
            "a project nobody created",
            environment.as_str(),
            "no-such-project",
        ),
        ("evidence nobody added", environment.as_str(), PROJECT),
    ] {
        let refused = delete_evidence(&emulator, environment, project, "assurance://review.pdf").await;
        assert_failure(
            case,
            &refused,
            404,
            NOT_FOUND,
            &state::evidence::evidence_not_found_message(),
        );
    }
}
