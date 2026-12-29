// SPDX-License-Identifier: CC0-1.0

//! Evidence documents of a project, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: a document is read back through
//! `GetEvidence` rather than from what the add answered.
//!
//! The rules these cases pin:
//!
//! * an add stores the document under the project it names and answers with the id and the
//!   version number it stored; new evidence derives its id from its title, in the form the
//!   model states (`assurance://{sanitized-title}`), and a document supplied as a link that
//!   carries no title is titled by the name of the document the link addresses;
//! * every later add against one id appends the NEXT version of that document, keeps the
//!   purpose every version of it shares, and leaves the earlier versions readable exactly as
//!   they were — a read that names no version is served the newest;
//! * the document comes either as content or as a link to it and never as both or neither, a
//!   purpose AWS Assurance sets itself cannot be requested, a document's purpose cannot be
//!   changed by a new version, and only control evidence carries control links;
//! * an environment, a project or an evidence id nothing was stored under is reported as not
//!   found rather than minted.

use service_com_amazonaws_assurance_assurance::ops::types::{
    ControlReference, ControlReferenceDetail, CreateProjectInput, GetEvidenceInput,
    GetEvidenceOutput, PutEvidenceInput, PutEvidenceOutput, CREATE_PROJECT_INPUT_SCHEMA,
    GET_EVIDENCE_INPUT_SCHEMA, PUT_EVIDENCE_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The project every case in this suite adds evidence to.
const PROJECT: &str = "payments-prod";

/// The error class every refused request in this suite is answered with.
const VALIDATION: &str = "ValidationException";

/// The error class every reference to something nothing created is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The document the cases that upload content carry: the content of the model's own
/// `PutEvidence` example, whose base64 `JVBERi0xLjQK` is these nine bytes.
const DOCUMENT: &[u8] = b"%PDF-1.4\n";

/// Ask this service to add one document.
async fn put_evidence(emulator: &Assurance, input: &PutEvidenceInput) -> Answer {
    emulator
        .call("PutEvidence", PUT_EVIDENCE_INPUT_SCHEMA, input)
        .await
}

/// Read one evidence item back, at the version the request names — or at the newest one when
/// it names none.
async fn get_evidence(
    emulator: &Assurance,
    environment: &str,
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
                project: PROJECT.to_string(),
            },
        )
        .await
}

/// One environment with [`PROJECT`] created under it, which is what every case starts from.
async fn environment_with_project(emulator: &Assurance, name: &str) -> String {
    let environment_arn = emulator.environment(name).await;
    let created = emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                resource_filters: None,
            },
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "creating the project {PROJECT:?} expected 200, got {} with body {}",
        created.status,
        created.render()
    );
    environment_arn
}

/// An add that was served, with the id and the version it reports.
async fn put_ok(emulator: &Assurance, case: &str, input: &PutEvidenceInput) -> PutEvidenceOutput {
    let added = put_evidence(emulator, input).await;
    assert_eq!(
        added.status,
        200,
        "case {case:?}: expected HTTP 200 from the add, got {} with body {}",
        added.status,
        added.render()
    );
    assert_envelope(case, &added);
    added.decode::<PutEvidenceOutput>(case)
}

/// A read that was served, with the evidence it reports.
async fn get_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    evidence_id: &str,
    evidence_version: Option<i32>,
) -> GetEvidenceOutput {
    let read = get_evidence(emulator, environment, evidence_id, evidence_version).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected HTTP 200 from the read, got {} with body {}",
        read.status,
        read.render()
    );
    assert_envelope(case, &read);
    read.decode::<GetEvidenceOutput>(case)
}

/// The control one case links its document to.
fn control_reference() -> ControlReference {
    ControlReference {
        framework: "AWS:PCI-DSS".to_string(),
        framework_version: "4".to_string(),
        control_id: "8.2.1".to_string(),
    }
}

/// That same control as a read reports the link to it: the caller named it, so the link's
/// source is the manual one.
fn manual_link() -> ControlReferenceDetail {
    ControlReferenceDetail {
        framework: "AWS:PCI-DSS".to_string(),
        framework_version: "4".to_string(),
        control_id: "8.2.1".to_string(),
        link_source: Some(state::evidence::LINK_SOURCE_MANUAL.to_string()),
    }
}

/// One add to drive through the whole round trip, with what the store must hold afterwards.
struct AddCase {
    case: &'static str,
    input: PutEvidenceInput,
    /// The id the add answers with: the one the title derives, which the read is addressed by.
    evidence_id: String,
    /// The title the version carries — the one supplied, or the referenced document's name.
    title: String,
    /// The digest of the document, which only a direct upload carries.
    checksum: Option<String>,
    /// The linking mode the evidence ends up in, which its purpose can decide for it.
    link_mode: &'static str,
    /// The lifecycle status the stored version reaches — the analysed one for a version AWS
    /// Assurance analysed the content of.
    status: &'static str,
    /// Whether an automatic linking analysis of the version started, which is what the read
    /// reports a start instant for.
    analysed: bool,
    /// What the evidence is for.
    purpose: &'static str,
    /// The controls the version is linked to.
    linked_controls: Vec<ControlReferenceDetail>,
}

/// The adds the round trip spans, differing along how the document is supplied (content or a
/// link), which optional members the request carries, what the evidence is for, and the FORM
/// of the title — which is what the evidence id is derived from.
fn add_cases(environment_arn: &str) -> Vec<AddCase> {
    let base = PutEvidenceInput {
        environment_arn: environment_arn.to_string(),
        project: PROJECT.to_string(),
        ..Default::default()
    };
    let digest = state::evidence::content_checksum(DOCUMENT);
    vec![
        AddCase {
            case: "the direct upload of the model's own example",
            input: PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("PCI-DSS user access review.pdf".to_string()),
                ..base.clone()
            },
            evidence_id: "assurance://PCI-DSS-user-access-review.pdf".to_string(),
            title: "PCI-DSS user access review.pdf".to_string(),
            // The digest the model's own `GetEvidenceContent` example serves for this
            // document, in the base64 alphabet a read reports it in: these 44 characters
            // decode to the 32 bytes that example publishes as hexadecimal.
            checksum: Some("5cYt9dq1yHtqAV7z1DWXB00e7EM7FfUa7GO4WC0OSrQ=".to_string()),
            // The add supplied the content itself and named no mode, so AWS Assurance
            // analyses it and the version carries the status of an analysed one.
            link_mode: state::evidence::LINK_MODE_AUTO,
            status: state::evidence::STATUS_VALID_AUTO_ANALYZED,
            analysed: true,
            purpose: state::evidence::PURPOSE_CONTROL_EVIDENCE,
            linked_controls: Vec::new(),
        },
        AddCase {
            case: "a described, typed upload linked to a control",
            input: PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("access-review.csv".to_string()),
                description: Some("The quarterly review of who can reach the cardholder \
                                   environment."
                    .to_string()),
                content_mime_type: Some("text/csv".to_string()),
                control_references: Some(vec![control_reference()]),
                link_mode: Some(state::evidence::LINK_MODE_MANUAL.to_string()),
                purpose: Some(state::evidence::PURPOSE_CONTROL_EVIDENCE.to_string()),
                ..base.clone()
            },
            evidence_id: "assurance://access-review.csv".to_string(),
            title: "access-review.csv".to_string(),
            checksum: Some(digest.clone()),
            // The add asked for the manual mode, so nothing analyses the document.
            link_mode: state::evidence::LINK_MODE_MANUAL,
            status: state::evidence::STATUS_VALID,
            analysed: false,
            purpose: state::evidence::PURPOSE_CONTROL_EVIDENCE,
            linked_controls: vec![manual_link()],
        },
        AddCase {
            case: "an object in Amazon S3 with no title of its own",
            input: PutEvidenceInput {
                reference: Some("s3://evidence-bucket/reviews/q3-access-review.pdf".to_string()),
                ..base.clone()
            },
            evidence_id: "assurance://q3-access-review.pdf".to_string(),
            title: "q3-access-review.pdf".to_string(),
            checksum: None,
            // The document is a LINK, which this service reads nothing through, so there is
            // no content here for an analysis to read.
            link_mode: state::evidence::LINK_MODE_MANUAL,
            status: state::evidence::STATUS_VALID,
            analysed: false,
            purpose: state::evidence::PURPOSE_CONTROL_EVIDENCE,
            linked_controls: Vec::new(),
        },
        AddCase {
            case: "a file in GitHub read through a connection",
            input: PutEvidenceInput {
                reference: Some(
                    "https://github.com/octo/repo/blob/main/docs/policy.md".to_string(),
                ),
                title: Some("Policy baseline".to_string()),
                connection_id: Some("3f1a9c52-7b64-4f1e-9d2a-0b5c6d7e8f90".to_string()),
                ..base.clone()
            },
            evidence_id: "assurance://Policy-baseline".to_string(),
            title: "Policy baseline".to_string(),
            checksum: None,
            link_mode: state::evidence::LINK_MODE_MANUAL,
            status: state::evidence::STATUS_VALID,
            analysed: false,
            purpose: state::evidence::PURPOSE_CONTROL_EVIDENCE,
            linked_controls: Vec::new(),
        },
        AddCase {
            case: "the document a custom framework is created from",
            input: PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("control catalog.xlsx".to_string()),
                purpose: Some("FRAMEWORK_SOURCE".to_string()),
                ..base.clone()
            },
            evidence_id: "assurance://control-catalog.xlsx".to_string(),
            title: "control catalog.xlsx".to_string(),
            checksum: Some(digest.clone()),
            // Evidence whose purpose is not control evidence can carry no links at all, so
            // the mode is the disabled one whatever the request named, and nothing analyses
            // the document for links it could not carry.
            link_mode: state::evidence::LINK_MODE_DISABLED,
            status: state::evidence::STATUS_VALID,
            analysed: false,
            purpose: "FRAMEWORK_SOURCE",
            linked_controls: Vec::new(),
        },
        AddCase {
            case: "a title at its published maximum length",
            input: PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                // `EvidenceTitle` is modelled `length 1..1024`
                // (`smithy_query(query="shape",shape="EvidenceTitle")`).
                title: Some("t".repeat(1024)),
                ..base
            },
            evidence_id: format!("{}{}", state::evidence::EVIDENCE_ID_PREFIX, "t".repeat(1024)),
            title: "t".repeat(1024),
            checksum: Some(digest),
            link_mode: state::evidence::LINK_MODE_AUTO,
            status: state::evidence::STATUS_VALID_AUTO_ANALYZED,
            analysed: true,
            purpose: state::evidence::PURPOSE_CONTROL_EVIDENCE,
            linked_controls: Vec::new(),
        },
    ]
}

/// Assert `read` is the version `expected` describes, at `version`.
fn assert_matches_add(case: &str, read: &GetEvidenceOutput, expected: &AddCase, version: i32) {
    assert_eq!(
        read.evidence_id, expected.evidence_id,
        "case {case:?}: expected the id {:?}, got {:?}",
        expected.evidence_id, read.evidence_id
    );
    assert_eq!(
        read.version, version,
        "case {case:?}: expected version {version}, got {}",
        read.version
    );
    assert_eq!(
        read.title, expected.title,
        "case {case:?}: expected the title {:?}, got {:?}",
        expected.title, read.title
    );
    assert_eq!(
        read.description, expected.input.description,
        "case {case:?}: expected the description {:?}, got {:?}",
        expected.input.description, read.description
    );
    assert_eq!(
        read.reference, expected.input.reference,
        "case {case:?}: expected the reference {:?}, got {:?}",
        expected.input.reference, read.reference
    );
    assert_eq!(
        read.checksum, expected.checksum,
        "case {case:?}: expected the checksum {:?}, got {:?}",
        expected.checksum, read.checksum
    );
    assert_eq!(
        read.status.as_deref(),
        Some(expected.status),
        "case {case:?}: stored evidence is {:?}, got {:?}",
        expected.status,
        read.status
    );
    assert_eq!(
        read.link_mode.as_deref(),
        Some(expected.link_mode),
        "case {case:?}: expected the linking mode {:?}, got {:?}",
        expected.link_mode,
        read.link_mode
    );
    assert_eq!(
        read.purpose.as_deref(),
        Some(expected.purpose),
        "case {case:?}: expected the purpose {:?}, got {:?}",
        expected.purpose,
        read.purpose
    );
    let linked: Vec<(String, String, String, Option<String>)> = read
        .linked_controls
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|link| {
            (
                link.framework,
                link.framework_version,
                link.control_id,
                link.link_source,
            )
        })
        .collect();
    let expected_links: Vec<(String, String, String, Option<String>)> = expected
        .linked_controls
        .iter()
        .map(|link| {
            (
                link.framework.clone(),
                link.framework_version.clone(),
                link.control_id.clone(),
                link.link_source.clone(),
            )
        })
        .collect();
    assert_eq!(
        linked, expected_links,
        "case {case:?}: expected the links {expected_links:?}, got {linked:?}"
    );
    assert_eq!(
        read.uploaded_by.as_deref(),
        Some(service_common::caller_principal::ambient_user_arn().as_str()),
        "case {case:?}: expected the calling principal to have supplied it, got {:?}",
        read.uploaded_by
    );
    assert!(
        read.created_at.is_some(),
        "case {case:?}: expected a creation timestamp, got {:?}",
        read.created_at
    );
    assert_eq!(
        read.last_auto_analysis_started_at.is_some(),
        expected.analysed,
        "case {case:?}: expected an analysis to have started: {}, got {:?}",
        expected.analysed,
        read.last_auto_analysis_started_at
    );
}

/// A document added to a project is stored there and read back whole, for every way of
/// supplying it and every form of title the model admits.
#[tokio::test]
async fn a_document_added_to_a_project_is_stored_and_read_back() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-round-trip").await;

    for expected in add_cases(&environment_arn) {
        let case = expected.case;
        let added = put_ok(&emulator, case, &expected.input).await;
        assert_eq!(
            added.evidence_id, expected.evidence_id,
            "case {case:?}: expected the add to report the id {:?}, got {:?}",
            expected.evidence_id, added.evidence_id
        );
        assert_eq!(
            added.version,
            state::evidence::FIRST_EVIDENCE_VERSION,
            "case {case:?}: new evidence is created at version {}, got {}",
            state::evidence::FIRST_EVIDENCE_VERSION,
            added.version
        );

        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            &added.evidence_id,
            None,
        )
        .await;
        assert_matches_add(case, &read, &expected, added.version);
        assert_eq!(
            read.updated_at, read.created_at,
            "case {case:?}: evidence nobody added a version to was last updated when it was \
             created, got created {:?} and updated {:?}",
            read.created_at, read.updated_at
        );

        // `EnvironmentArn` names an environment either by its whole ARN or by its bare id, so
        // both forms reach the same document.
        let by_id = get_ok(
            &emulator,
            case,
            state::environment_id_of(&environment_arn),
            &added.evidence_id,
            None,
        )
        .await;
        assert_matches_add(case, &by_id, &expected, added.version);
    }
}

/// Every later add against one document appends the next version of it: the earlier versions
/// stay readable as they were, a read that names no version is served the newest, and the
/// document's purpose and its links carry across.
#[tokio::test]
async fn each_add_against_one_document_appends_the_next_version() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-versions").await;
    let title = "access review.pdf";
    let evidence_id = state::evidence::evidence_id_of_title(title);

    // The first version, linked to one control by the request.
    let first = put_ok(
        &emulator,
        "the first version",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(DOCUMENT.to_vec()),
            title: Some(title.to_string()),
            description: Some("As reviewed in the first quarter.".to_string()),
            control_references: Some(vec![control_reference()]),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        (first.evidence_id.as_str(), first.version),
        (evidence_id.as_str(), 1),
        "case the first version: expected {evidence_id:?} at version 1, got {:?} at {}",
        first.evidence_id,
        first.version
    );

    // A second add naming the id, and a third naming only the same TITLE — which derives the
    // same id — are both further versions of that one document.
    for (case, input, expected_version) in [
        (
            "a second version named by the evidence id",
            PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                content: Some(b"%PDF-1.5\n".to_vec()),
                title: Some(title.to_string()),
                evidence_id: Some(evidence_id.clone()),
                description: Some("As reviewed in the second quarter.".to_string()),
                ..Default::default()
            },
            2,
        ),
        (
            "a third version addressed by the same title",
            PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                reference: Some("s3://evidence-bucket/reviews/access-review.pdf".to_string()),
                title: Some(title.to_string()),
                ..Default::default()
            },
            3,
        ),
    ] {
        let added = put_ok(&emulator, case, &input).await;
        assert_eq!(
            (added.evidence_id.as_str(), added.version),
            (evidence_id.as_str(), expected_version),
            "case {case:?}: expected {evidence_id:?} at version {expected_version}, got {:?} \
             at {}",
            added.evidence_id,
            added.version
        );
    }

    // Each version still reports what its own add stored.
    for (case, version, description, checksum) in [
        (
            "the first version reads back",
            1,
            Some("As reviewed in the first quarter.".to_string()),
            Some(state::evidence::content_checksum(DOCUMENT)),
        ),
        (
            "the second version reads back",
            2,
            Some("As reviewed in the second quarter.".to_string()),
            Some(state::evidence::content_checksum(b"%PDF-1.5\n")),
        ),
        ("the third version reads back", 3, None, None),
    ] {
        let read = get_ok(&emulator, case, &environment_arn, &evidence_id, Some(version)).await;
        assert_eq!(
            (read.version, read.description.clone(), read.checksum.clone()),
            (version, description.clone(), checksum.clone()),
            "case {case:?}: expected version {version} described {description:?} with checksum \
             {checksum:?}, got {read:?}"
        );
        // The purpose is the document's, which every version of it keeps, and so are the
        // links a later version named none of its own.
        assert_eq!(
            read.purpose.as_deref(),
            Some(state::evidence::PURPOSE_CONTROL_EVIDENCE),
            "case {case:?}: expected the purpose the first add set, got {:?}",
            read.purpose
        );
        assert_eq!(
            read.linked_controls
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|link| link.control_id)
                .collect::<Vec<String>>(),
            vec!["8.2.1".to_string()],
            "case {case:?}: expected the control the document is linked to, got {:?}",
            read.linked_controls
        );
    }

    // A read that names no version is served the newest one, and the evidence was created
    // when its FIRST version was added rather than when the newest one was.
    let newest = get_ok(&emulator, "no version named", &environment_arn, &evidence_id, None).await;
    assert_eq!(
        newest.version, 3,
        "case {:?}: expected the newest version, got {}",
        "no version named", newest.version
    );
    let first_version = get_ok(
        &emulator,
        "the first version's timestamps",
        &environment_arn,
        &evidence_id,
        Some(1),
    )
    .await;
    assert_eq!(
        newest.created_at, first_version.created_at,
        "case {:?}: every version reports the instant the evidence was created, got {:?} and \
         {:?}",
        "the created instant", newest.created_at, first_version.created_at
    );

    // A version the document does not hold is not found, and reading changed nothing: the
    // newest version is still the third.
    let missing = get_evidence(&emulator, &environment_arn, &evidence_id, Some(4)).await;
    assert_failure(
        "a version nobody added",
        &missing,
        404,
        NOT_FOUND,
        &state::evidence::evidence_not_found_message(),
    );
    let again = get_ok(&emulator, "the read is repeated", &environment_arn, &evidence_id, None).await;
    assert_eq!(
        (again.version, again.title.clone()),
        (newest.version, newest.title.clone()),
        "case {:?}: a read changes nothing a later caller sees, got {again:?} after {newest:?}",
        "the read is repeated"
    );
}

/// Every request the rules of this operation refuse, and what the store holds afterwards:
/// nothing the refused add would have written.
#[tokio::test]
async fn a_request_outside_the_rules_of_an_add_is_refused_and_stores_nothing() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-refusals").await;
    let base = PutEvidenceInput {
        environment_arn: environment_arn.clone(),
        project: PROJECT.to_string(),
        ..Default::default()
    };

    for (case, input, message) in [
        (
            "the document supplied both ways",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                reference: Some("s3://evidence-bucket/reviews/both.pdf".to_string()),
                title: Some("both.pdf".to_string()),
                ..base.clone()
            },
            state::evidence::content_and_reference_message(),
        ),
        (
            "the document supplied neither way",
            PutEvidenceInput {
                title: Some("neither.pdf".to_string()),
                ..base.clone()
            },
            state::evidence::content_or_reference_message(),
        ),
        (
            "an upload with no title",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                ..base.clone()
            },
            state::evidence::title_required_for_content_message(),
        ),
        (
            "a reference that names no document and no title",
            PutEvidenceInput {
                reference: Some("https://contoso.sharepoint.com".to_string()),
                ..base.clone()
            },
            state::evidence::title_required_for_reference_message(),
        ),
        (
            "a title that derives no id",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("   ".to_string()),
                ..base.clone()
            },
            state::evidence::underivable_title_message(),
        ),
        (
            "the purpose AWS Assurance sets itself",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("scan.json".to_string()),
                purpose: Some(state::evidence::PURPOSE_SCAN_EVIDENCE.to_string()),
                ..base.clone()
            },
            state::evidence::scan_evidence_purpose_message(),
        ),
        (
            "control links on evidence that carries none",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("catalog.xlsx".to_string()),
                purpose: Some("FRAMEWORK_SOURCE".to_string()),
                control_references: Some(vec![control_reference()]),
                ..base.clone()
            },
            state::evidence::control_links_purpose_message(),
        ),
        (
            "automatic linking of evidence that carries no links",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("catalog.xlsx".to_string()),
                purpose: Some("FRAMEWORK_SOURCE".to_string()),
                link_mode: Some(state::evidence::LINK_MODE_AUTO.to_string()),
                ..base.clone()
            },
            state::evidence::auto_link_mode_message(),
        ),
        (
            "a connection named for a direct upload",
            PutEvidenceInput {
                content: Some(DOCUMENT.to_vec()),
                title: Some("uploaded.pdf".to_string()),
                connection_id: Some("3f1a9c52-7b64-4f1e-9d2a-0b5c6d7e8f90".to_string()),
                ..base.clone()
            },
            state::evidence::connection_id_message(),
        ),
    ] {
        let refused = put_evidence(&emulator, &input).await;
        assert_failure(case, &refused, 400, VALIDATION, &message);

        // The refused add stored nothing: the id its title would have derived holds no
        // evidence.
        if let Some(title) = input.title.as_deref() {
            let derived = state::evidence::evidence_id_of_title(title);
            let read = get_evidence(&emulator, &environment_arn, &derived, None).await;
            assert_failure(
                case,
                &read,
                404,
                NOT_FOUND,
                &state::evidence::evidence_not_found_message(),
            );
        }
    }
}

/// A document's purpose is what every version of it is for, so a later version may not be
/// given another one — and the version that add would have written is not there.
#[tokio::test]
async fn a_new_version_cannot_change_what_the_evidence_is_for() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-purpose").await;
    let title = "catalog.xlsx";
    let evidence_id = state::evidence::evidence_id_of_title(title);

    put_ok(
        &emulator,
        "the first version",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(DOCUMENT.to_vec()),
            title: Some(title.to_string()),
            purpose: Some("FRAMEWORK_SOURCE".to_string()),
            ..Default::default()
        },
    )
    .await;

    let case = "a second version under another purpose";
    let refused = put_evidence(
        &emulator,
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(DOCUMENT.to_vec()),
            title: Some(title.to_string()),
            evidence_id: Some(evidence_id.clone()),
            purpose: Some(state::evidence::PURPOSE_CONTROL_EVIDENCE.to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_failure(
        case,
        &refused,
        400,
        VALIDATION,
        &state::evidence::purpose_change_message(),
    );

    // The document still holds its one version, under the purpose its first add set.
    let read = get_ok(&emulator, case, &environment_arn, &evidence_id, None).await;
    assert_eq!(
        (read.version, read.purpose.clone()),
        (1, Some("FRAMEWORK_SOURCE".to_string())),
        "case {case:?}: expected the one version the served add stored, got {read:?}"
    );
}

/// An environment, a project or an evidence id nothing was stored under is reported as not
/// found by both evidence operations, rather than minted for the caller — the ADD naming the
/// container it cannot add to, and the READ naming the evidence its address resolves nothing
/// under.
#[tokio::test]
async fn a_reference_to_something_nobody_created_is_not_found() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-unknown").await;
    // A reference `EnvironmentArn` admits that no create ever minted.
    let unknown_environment = "a9999999-0000-4000-8000-999999999999";
    let unknown_project = "no-such-project";
    let unknown_id = "assurance://nobody-added-this.pdf";

    for (case, input, status, code, message) in [
        (
            "adding under an unknown environment",
            PutEvidenceInput {
                environment_arn: unknown_environment.to_string(),
                project: PROJECT.to_string(),
                content: Some(DOCUMENT.to_vec()),
                title: Some("review.pdf".to_string()),
                ..Default::default()
            },
            404,
            NOT_FOUND,
            state::environment_not_found_message(unknown_environment),
        ),
        (
            "adding under an unknown project",
            PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: unknown_project.to_string(),
                content: Some(DOCUMENT.to_vec()),
                title: Some("review.pdf".to_string()),
                ..Default::default()
            },
            404,
            NOT_FOUND,
            state::project_not_found_message(unknown_project),
        ),
        (
            "adding a version of evidence nobody added",
            PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                content: Some(DOCUMENT.to_vec()),
                title: Some("review.pdf".to_string()),
                evidence_id: Some(unknown_id.to_string()),
                ..Default::default()
            },
            404,
            NOT_FOUND,
            state::evidence::evidence_not_found_message(),
        ),
    ] {
        let refused = put_evidence(&emulator, &input).await;
        assert_failure(case, &refused, status, code, &message);
    }

    // A READ reports on the evidence its whole address names, so every part of an address
    // that resolves to no evidence is answered about the evidence rather than about the part
    // that is missing.
    for (case, environment, project, evidence_id) in [
        (
            "reading under an unknown environment",
            unknown_environment,
            PROJECT,
            unknown_id,
        ),
        (
            "reading under an unknown project",
            environment_arn.as_str(),
            unknown_project,
            unknown_id,
        ),
        (
            "reading evidence nobody added",
            environment_arn.as_str(),
            PROJECT,
            unknown_id,
        ),
    ] {
        let read = emulator
            .call(
                "GetEvidence",
                GET_EVIDENCE_INPUT_SCHEMA,
                &GetEvidenceInput {
                    environment_arn: environment.to_string(),
                    evidence_id: evidence_id.to_string(),
                    evidence_version: None,
                    project: project.to_string(),
                },
            )
            .await;
        assert_failure(
            case,
            &read,
            404,
            NOT_FOUND,
            &state::evidence::evidence_not_found_message(),
        );
    }
}

/// The FIXED text of every message the evidence operations word, pinned as literals so a
/// change of wording fails this test instead of passing unnoticed. The variable parts are
/// interpolated from the request and the store, exactly where the handlers take them from.
#[test]
fn the_fixed_text_of_every_evidence_message_is_pinned() {
    for (case, worded, expected) in [
        (
            "evidence the project holds nothing under",
            state::evidence::evidence_not_found_message(),
            "Evidence not found".to_string(),
        ),
        (
            "the document supplied both ways",
            state::evidence::content_and_reference_message(),
            "Cannot provide both content and reference".to_string(),
        ),
        (
            "the document supplied neither way",
            state::evidence::content_or_reference_message(),
            "Provide either the file content in content or a link to the document in \
             reference."
                .to_string(),
        ),
        (
            "an upload with no title",
            state::evidence::title_required_for_content_message(),
            "title is required when you specify content.".to_string(),
        ),
        (
            "a reference that names no document",
            state::evidence::title_required_for_reference_message(),
            "title is required when the reference names no document.".to_string(),
        ),
        (
            "the purpose AWS Assurance sets itself",
            state::evidence::scan_evidence_purpose_message(),
            "You can't specify SCAN_EVIDENCE as the purpose.".to_string(),
        ),
        (
            "a new version under another purpose",
            state::evidence::purpose_change_message(),
            "You can't change the purpose in a new version.".to_string(),
        ),
        (
            "control links on evidence that carries none",
            state::evidence::control_links_purpose_message(),
            "You can specify control links only when purpose is CONTROL_EVIDENCE.".to_string(),
        ),
        (
            "automatic linking of evidence that carries no links",
            state::evidence::auto_link_mode_message(),
            "You can't specify AUTO for evidence whose purpose isn't CONTROL_EVIDENCE."
                .to_string(),
        ),
        (
            "a connection named for a direct upload",
            state::evidence::connection_id_message(),
            "Use connectionId only with reference.".to_string(),
        ),
        (
            "a project that holds as many documents as it may",
            state::evidence::evidence_quota_message("payments-prod"),
            format!(
                "The request would exceed the quota of {} evidence items for project \
                 payments-prod. Review your quota and request an increase if needed.",
                state::evidence::MAX_EVIDENCE_PER_PROJECT
            ),
        ),
        (
            "evidence that holds as many versions as it may",
            state::evidence::evidence_version_quota_message("assurance://review.pdf"),
            format!(
                "The request would exceed the quota of {} versions for evidence \
                 assurance://review.pdf. Review your quota and request an increase if needed.",
                state::evidence::MAX_EVIDENCE_VERSIONS
            ),
        ),
        (
            "a project that retains as much document content as it may",
            state::evidence::evidence_content_quota_message("payments-prod"),
            format!(
                "The request would exceed the quota of {} bytes of evidence content for \
                 project payments-prod. Review your quota and request an increase if needed.",
                state::evidence::MAX_EVIDENCE_CONTENT_BYTES_PER_PROJECT
            ),
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}

/// The evidence store does not grow without end: once a project holds as many documents as it
/// may, the next add is refused and stores nothing.
#[tokio::test]
async fn a_project_holds_a_bounded_number_of_documents() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-bound").await;

    for index in 0..state::evidence::MAX_EVIDENCE_PER_PROJECT {
        put_ok(
            &emulator,
            "filling the evidence store",
            &PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                content: Some(DOCUMENT.to_vec()),
                title: Some(format!("review-{index}.pdf")),
                ..Default::default()
            },
        )
        .await;
    }

    let case = "one document past the bound";
    let past = format!("review-{}.pdf", state::evidence::MAX_EVIDENCE_PER_PROJECT);
    let refused = put_evidence(
        &emulator,
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(DOCUMENT.to_vec()),
            title: Some(past.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_failure(
        case,
        &refused,
        400,
        VALIDATION,
        &state::evidence::evidence_quota_message(PROJECT),
    );

    // The refused add stored nothing, while a further VERSION of a document the project
    // already holds is still served: it does not grow the project.
    let read = get_evidence(
        &emulator,
        &environment_arn,
        &state::evidence::evidence_id_of_title(&past),
        None,
    )
    .await;
    assert_failure(
        case,
        &read,
        404,
        NOT_FOUND,
        &state::evidence::evidence_not_found_message(),
    );
    let held = put_ok(
        &emulator,
        "a version of a document the project already holds",
        &PutEvidenceInput {
            environment_arn,
            project: PROJECT.to_string(),
            content: Some(DOCUMENT.to_vec()),
            title: Some("review-0.pdf".to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        held.version, 2,
        "case {:?}: expected the next version of that document, got {}",
        "a version of a document the project already holds", held.version
    );
}
