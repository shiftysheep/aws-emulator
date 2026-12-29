// SPDX-License-Identifier: CC0-1.0

//! What an evidence read REPORTS about the document it was stored with, and what an update of
//! that evidence changes, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: the evidence is read back through
//! `GetEvidence` rather than taken from what the write answered.
//!
//! The rules these cases pin:
//!
//! * the checksum a read reports is the SHA-256 digest of the stored content in the standard,
//!   padded base64 alphabet, so a client decodes it and compares it against a digest of its
//!   own — the digest is computed here, independently of the service, from the bytes the
//!   upload carried;
//! * a read reports the SIZE of the stored content beside that digest, as the byte length of
//!   the document the upload supplied, and reports no size for evidence supplied as a link,
//!   which holds no content here at all;
//! * a control-evidence upload that supplies the document itself and names no linking mode is
//!   stored under the mode AWS Assurance analyses content under, which starts the automatic
//!   linking analysis of that version: the read reports the analysed status and the instant
//!   the analysis started. A mode the request named stands, and a document supplied as a link
//!   has no content here for an analysis to read;
//! * `UpdateEvidence` rewrites the stored evidence in place — the next read reports the new
//!   title, description and control links, at the version the evidence already carried — and
//!   a member the request omits is left exactly as it was.

use service_com_amazonaws_assurance_assurance::ops::types::{
    ControlReference, CreateProjectInput, GetEvidenceInput, GetEvidenceOutput, PutEvidenceInput,
    PutEvidenceOutput, UpdateEvidenceInput, CREATE_PROJECT_INPUT_SCHEMA, GET_EVIDENCE_INPUT_SCHEMA,
    PUT_EVIDENCE_INPUT_SCHEMA, UPDATE_EVIDENCE_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_failure, Answer, Assurance};

/// The project every case in this suite stores its evidence under.
const PROJECT: &str = "payments-prod";

/// The error class a refused request in this suite is answered with.
const VALIDATION: &str = "ValidationException";

/// The error class a reference to evidence nothing holds is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The member a read reports the size of the stored content in, which this checkout's Smithy
/// model does not declare — so it is read off the ANSWERED body rather than through the
/// generated deserializer of the output shape.
const CONTENT_SIZE_BYTES: &str = "contentSizeBytes";

/// One environment with [`PROJECT`] created under it, which every case starts from.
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

/// Add one document, which must be served.
async fn put_ok(emulator: &Assurance, case: &str, input: &PutEvidenceInput) -> PutEvidenceOutput {
    let added = emulator
        .call("PutEvidence", PUT_EVIDENCE_INPUT_SCHEMA, input)
        .await;
    assert_eq!(
        added.status,
        200,
        "case {case:?}: expected HTTP 200 from the add, got {} with body {}",
        added.status,
        added.render()
    );
    added.decode::<PutEvidenceOutput>(case)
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

/// A read that was served: the answer itself, so a case can read both the modelled members
/// and the one the wire carries beside them.
async fn get_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    evidence_id: &str,
    evidence_version: Option<i32>,
) -> Answer {
    let read = get_evidence(emulator, environment, evidence_id, evidence_version).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected HTTP 200 from the read, got {} with body {}",
        read.status,
        read.render()
    );
    read
}

/// Ask this service to update one evidence item.
async fn update_evidence(emulator: &Assurance, input: &UpdateEvidenceInput) -> Answer {
    emulator
        .call("UpdateEvidence", UPDATE_EVIDENCE_INPUT_SCHEMA, input)
        .await
}

/// The digest a CLIENT computes of the content it uploaded, in the alphabet it decodes the
/// reported checksum from: the SHA-256 of the bytes, standard base64, padding and all.
fn digest_of(content: &[u8]) -> String {
    use base64::Engine as _;
    use sha2::Digest as _;
    base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(content))
}

/// Every member the top-level map of an answered body carries, in the order it carries them.
///
/// A success body of this wire is one CBOR map, and a member this checkout's model does not
/// declare is not a field of the output shape — so whether the answer carries it at all is
/// read here rather than through the generated deserializer.
fn reported_members(body: &[u8]) -> Vec<String> {
    use aws_smithy_cbor::data::Type;

    let mut decoder = aws_smithy_cbor::Decoder::new(body);
    let declared = decoder.map().expect("a success body is a CBOR map");
    let mut members: Vec<String> = Vec::new();
    loop {
        match declared {
            Some(count) if members.len() as u64 == count => break,
            None if matches!(decoder.datatype().expect("a readable item"), Type::Break) => {
                decoder.skip().expect("the break item");
                break;
            }
            _ => {}
        }
        members.push(decoder.string().expect("a member name"));
        decoder.skip().expect("the member's value");
    }
    members
}

/// The whole number the top-level map of `body` carries at `member`, and `None` when it
/// carries no such member.
fn reported_number(body: &[u8], member: &str) -> Option<i64> {
    use aws_smithy_cbor::data::Type;

    let mut decoder = aws_smithy_cbor::Decoder::new(body);
    let declared = decoder.map().expect("a success body is a CBOR map");
    let mut read: u64 = 0;
    loop {
        match declared {
            Some(count) if read == count => break,
            None if matches!(decoder.datatype().expect("a readable item"), Type::Break) => {
                decoder.skip().expect("the break item");
                break;
            }
            _ => {}
        }
        let key = decoder.string().expect("a member name");
        read += 1;
        if key == member {
            return Some(decoder.long().expect("a whole number"));
        }
        decoder.skip().expect("the member's value");
    }
    None
}

/// RULE: the checksum a read reports is the base64 of the SHA-256 of the stored content, and
/// the size it reports beside it is that content's byte length.
///
/// The rows differ along what the rule generalises over: the length of the document (one
/// byte, the shortest `EvidenceContent` admits, through a few kilobytes), its kind (a PDF
/// header, text, bytes that are no text at all) and whether the request declared a MIME type
/// for it.
#[tokio::test]
async fn a_read_reports_the_digest_and_the_size_of_the_stored_content() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-digest-and-size").await;

    // (case, the title the add carries, the document it uploads, its declared MIME type)
    let rows: Vec<(&str, &str, Vec<u8>, Option<String>)> = vec![
        (
            "a one-byte document",
            "one-byte.txt",
            b"a".to_vec(),
            Some("text/plain".to_string()),
        ),
        (
            "the document of the model's own example",
            "example.pdf",
            b"%PDF-1.4\n".to_vec(),
            Some("application/pdf".to_string()),
        ),
        (
            "a line of text with no declared type",
            "signed-off.txt",
            b"Access review signed off by the CISO.\n".to_vec(),
            None,
        ),
        (
            "bytes that are no text at all",
            "bytes.bin",
            (0u8..=255).collect::<Vec<u8>>(),
            Some("application/octet-stream".to_string()),
        ),
        (
            "a few kilobytes of one repeated byte",
            "padded.bin",
            vec![b'x'; 4096],
            Some("application/octet-stream".to_string()),
        ),
    ];

    for (case, title, content, content_mime_type) in rows {
        let added = put_ok(
            &emulator,
            case,
            &PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                content: Some(content.clone()),
                title: Some(title.to_string()),
                content_mime_type,
                ..Default::default()
            },
        )
        .await;

        let read = get_ok(&emulator, case, &environment_arn, &added.evidence_id, None).await;
        let reported = read.decode::<GetEvidenceOutput>(case);
        let expected = digest_of(&content);
        assert_eq!(
            reported.checksum.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the checksum {expected:?}, got {:?}",
            reported.checksum
        );

        let size = reported_number(read.body(), CONTENT_SIZE_BYTES);
        let uploaded = i64::try_from(content.len()).expect("a document fits in i64");
        assert_eq!(
            size,
            Some(uploaded),
            "case {case:?}: expected {CONTENT_SIZE_BYTES} {uploaded}, got {size:?} in {}",
            read.render()
        );
    }
}

/// RULE: evidence that holds no content of its own — a document supplied as a LINK — is
/// reported with neither a digest nor a size, so "no content here" is not reported as a
/// zero-length document.
#[tokio::test]
async fn a_read_of_evidence_supplied_as_a_link_reports_no_content_size() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-linked-document").await;

    for (case, reference) in [
        (
            "an object in Amazon S3",
            "s3://evidence-bucket/reviews/q1-access-review.pdf",
        ),
        (
            "a file in GitHub",
            "https://github.com/octo/repo/blob/main/docs/policy.md",
        ),
    ] {
        let added = put_ok(
            &emulator,
            case,
            &PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                reference: Some(reference.to_string()),
                ..Default::default()
            },
        )
        .await;

        let read = get_ok(&emulator, case, &environment_arn, &added.evidence_id, None).await;
        let reported = read.decode::<GetEvidenceOutput>(case);
        assert_eq!(
            reported.checksum, None,
            "case {case:?}: expected no digest of a document this service holds nothing of, \
             got {:?}",
            reported.checksum
        );
        let members = reported_members(read.body());
        assert!(
            !members.iter().any(|member| member == CONTENT_SIZE_BYTES),
            "case {case:?}: expected no {CONTENT_SIZE_BYTES} member, got {members:?}"
        );
    }
}

/// RULE: a control-evidence add that supplies the document itself and names no linking mode
/// is stored under the mode AWS Assurance analyses content under, and the analysis of that
/// version starts as it is stored — the read reports the analysed status and the instant the
/// analysis started. A mode the request named stands, evidence that cannot be linked to
/// controls carries the disabled mode, and a document supplied as a link has no content here
/// for an analysis to read.
#[tokio::test]
async fn an_upload_that_names_no_mode_is_analysed_and_reports_when_its_analysis_started() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-auto-analysis").await;

    // (case, the add, the mode reported, the status reported, whether an analysis started)
    let rows: Vec<(&str, PutEvidenceInput, &str, &str, bool)> = vec![
        (
            "a content upload naming no mode",
            PutEvidenceInput {
                content: Some(b"Access review signed\n".to_vec()),
                title: Some("auto-upload.txt".to_string()),
                ..Default::default()
            },
            state::evidence::LINK_MODE_AUTO,
            state::evidence::STATUS_VALID_AUTO_ANALYZED,
            true,
        ),
        (
            "a content upload that asked for the analysing mode",
            PutEvidenceInput {
                content: Some(b"Access review signed\n".to_vec()),
                title: Some("asked-auto.txt".to_string()),
                link_mode: Some(state::evidence::LINK_MODE_AUTO.to_string()),
                ..Default::default()
            },
            state::evidence::LINK_MODE_AUTO,
            state::evidence::STATUS_VALID_AUTO_ANALYZED,
            true,
        ),
        (
            "a content upload that asked for the manual mode",
            PutEvidenceInput {
                content: Some(b"Access review signed\n".to_vec()),
                title: Some("asked-manual.txt".to_string()),
                link_mode: Some(state::evidence::LINK_MODE_MANUAL.to_string()),
                ..Default::default()
            },
            state::evidence::LINK_MODE_MANUAL,
            state::evidence::STATUS_VALID,
            false,
        ),
        (
            "the source document of a custom framework",
            PutEvidenceInput {
                content: Some(b"Control catalogue\n".to_vec()),
                title: Some("catalogue.xlsx".to_string()),
                purpose: Some("FRAMEWORK_SOURCE".to_string()),
                ..Default::default()
            },
            state::evidence::LINK_MODE_DISABLED,
            state::evidence::STATUS_VALID,
            false,
        ),
        (
            "a document supplied as a link, naming no mode",
            PutEvidenceInput {
                reference: Some("s3://evidence-bucket/reviews/linked.pdf".to_string()),
                ..Default::default()
            },
            state::evidence::LINK_MODE_MANUAL,
            state::evidence::STATUS_VALID,
            false,
        ),
    ];

    for (case, add, mode, status, analysed) in rows {
        let added = put_ok(
            &emulator,
            case,
            &PutEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                ..add
            },
        )
        .await;

        let read = get_ok(&emulator, case, &environment_arn, &added.evidence_id, None)
            .await
            .decode::<GetEvidenceOutput>(case);
        assert_eq!(
            read.link_mode.as_deref(),
            Some(mode),
            "case {case:?}: expected the linking mode {mode:?}, got {:?}",
            read.link_mode
        );
        assert_eq!(
            read.status.as_deref(),
            Some(status),
            "case {case:?}: expected the status {status:?}, got {:?}",
            read.status
        );
        assert_eq!(
            read.last_auto_analysis_started_at.is_some(),
            analysed,
            "case {case:?}: expected an analysis to have started: {analysed}, got {:?}",
            read.last_auto_analysis_started_at
        );
    }
}

/// One metadata update to drive through the round trip, with what the next read then
/// reports.
struct MetadataCase {
    case: &'static str,
    /// The title the update names, and `None` for an update that names none.
    title: Option<&'static str>,
    /// The description the update names, and `None` for an update that names none.
    description: Option<&'static str>,
    /// The title the read then reports.
    reported_title: &'static str,
    /// The description the read then reports.
    reported_description: &'static str,
}

/// RULE: an update rewrites the stored evidence in place, so the next read reports what it
/// wrote at the version the evidence already carried, and leaves every member the request
/// omitted exactly as it was.
///
/// The rows differ along which members one update carries: the title alone, the description
/// alone, both at once, and neither.
#[tokio::test]
async fn an_update_is_reported_by_the_next_read_at_the_same_version() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-metadata-update").await;
    let content = b"Access review evidence\n".to_vec();
    let added = put_ok(
        &emulator,
        "the evidence the updates are applied to",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(content.clone()),
            title: Some("Access review draft".to_string()),
            description: Some("First description".to_string()),
            ..Default::default()
        },
    )
    .await;

    let rows = [
        MetadataCase {
            case: "a new title alone",
            title: Some("Access review in review"),
            description: None,
            reported_title: "Access review in review",
            reported_description: "First description",
        },
        MetadataCase {
            case: "a new description alone",
            title: None,
            description: Some("Second description"),
            reported_title: "Access review in review",
            reported_description: "Second description",
        },
        MetadataCase {
            case: "a new title and description at once",
            title: Some("Access review signed"),
            description: Some("Signed off by the CISO"),
            reported_title: "Access review signed",
            reported_description: "Signed off by the CISO",
        },
        MetadataCase {
            case: "an update that names neither",
            title: None,
            description: None,
            reported_title: "Access review signed",
            reported_description: "Signed off by the CISO",
        },
    ];

    for row in rows {
        let MetadataCase {
            case,
            title,
            description,
            reported_title: expected_title,
            reported_description: expected_description,
        } = row;
        let updated = update_evidence(
            &emulator,
            &UpdateEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                evidence_id: added.evidence_id.clone(),
                title: title.map(ToString::to_string),
                description: description.map(ToString::to_string),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            updated.status,
            200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            updated.status,
            updated.render()
        );

        let read = get_ok(&emulator, case, &environment_arn, &added.evidence_id, None).await;
        let reported = read.decode::<GetEvidenceOutput>(case);
        assert_eq!(
            reported.title, expected_title,
            "case {case:?}: expected the title {expected_title:?}, got {:?}",
            reported.title
        );
        assert_eq!(
            reported.description.as_deref(),
            Some(expected_description),
            "case {case:?}: expected the description {expected_description:?}, got {:?}",
            reported.description
        );
        // An update adds no version: it rewrites the one the evidence already carried.
        assert_eq!(
            reported.version, added.version,
            "case {case:?}: expected version {} to be kept, got {}",
            added.version, reported.version
        );
        // Nothing about the DOCUMENT changed, so the digest and the size still describe the
        // bytes the add uploaded.
        let expected_digest = digest_of(&content);
        assert_eq!(
            reported.checksum.as_deref(),
            Some(expected_digest.as_str()),
            "case {case:?}: expected the digest of the stored content to survive the update, \
             got {:?}",
            reported.checksum
        );
        let size = reported_number(read.body(), CONTENT_SIZE_BYTES);
        let uploaded = i64::try_from(content.len()).expect("a document fits in i64");
        assert_eq!(
            size,
            Some(uploaded),
            "case {case:?}: expected {CONTENT_SIZE_BYTES} {uploaded} to survive the update, \
             got {size:?}"
        );
    }
}

/// One update of the control links to drive through the round trip, with the controls the
/// evidence is linked to afterwards.
struct LinkCase {
    case: &'static str,
    /// The controls the update links the evidence to.
    added: Vec<ControlReference>,
    /// The controls the update unlinks it from.
    removed: Vec<ControlReference>,
    /// The controls the next read then reports it linked to, in order.
    linked: Vec<&'static str>,
}

/// RULE: an update manages the control links of the evidence — the links it adds are reported
/// by the next read, the ones it removes are gone, adding a link twice adds it once, and a
/// mode of `AUTO` starts a new analysis of the latest version, which the read reports.
#[tokio::test]
async fn an_update_manages_the_control_links_and_can_start_a_new_analysis() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-link-update").await;
    let link = |control_id: &str| ControlReference {
        framework: "AWS:PCI-DSS".to_string(),
        framework_version: "4".to_string(),
        control_id: control_id.to_string(),
    };
    let added = put_ok(
        &emulator,
        "the evidence the links are managed on",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(b"Access review evidence\n".to_vec()),
            title: Some("linked-evidence.txt".to_string()),
            link_mode: Some(state::evidence::LINK_MODE_MANUAL.to_string()),
            control_references: Some(vec![link("8.2.1")]),
            ..Default::default()
        },
    )
    .await;

    let rows = [
        LinkCase {
            case: "one link added beside the one the add made",
            added: vec![link("8.3.1")],
            removed: Vec::new(),
            linked: vec!["8.2.1", "8.3.1"],
        },
        LinkCase {
            case: "the same link added again",
            added: vec![link("8.3.1")],
            removed: Vec::new(),
            linked: vec!["8.2.1", "8.3.1"],
        },
        LinkCase {
            case: "one link removed",
            added: Vec::new(),
            removed: vec![link("8.2.1")],
            linked: vec!["8.3.1"],
        },
        LinkCase {
            case: "a link the evidence does not carry removed",
            added: Vec::new(),
            removed: vec![link("1.1.1")],
            linked: vec!["8.3.1"],
        },
        LinkCase {
            case: "a link added and removed by one update",
            added: vec![link("9.9.9")],
            removed: vec![link("9.9.9")],
            linked: vec!["8.3.1"],
        },
    ];

    for row in rows {
        let LinkCase {
            case,
            added: added_links,
            removed: removed_links,
            linked: expected,
        } = row;
        let updated = update_evidence(
            &emulator,
            &UpdateEvidenceInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                evidence_id: added.evidence_id.clone(),
                add_control_reference_links: (!added_links.is_empty()).then_some(added_links),
                remove_control_reference_links: (!removed_links.is_empty())
                    .then_some(removed_links),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            updated.status,
            200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            updated.status,
            updated.render()
        );

        let reported = get_ok(&emulator, case, &environment_arn, &added.evidence_id, None)
            .await
            .decode::<GetEvidenceOutput>(case);
        let linked: Vec<String> = reported
            .linked_controls
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|detail| detail.control_id)
            .collect();
        assert_eq!(
            linked,
            expected
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {case:?}: expected the links {expected:?}, got {linked:?}"
        );
        // The mode stays the one the add set until an update names another.
        assert_eq!(
            reported.link_mode.as_deref(),
            Some(state::evidence::LINK_MODE_MANUAL),
            "case {case:?}: expected the mode the add set, got {:?}",
            reported.link_mode
        );
        assert!(
            reported.last_auto_analysis_started_at.is_none(),
            "case {case:?}: no analysis has been asked for yet, got {:?}",
            reported.last_auto_analysis_started_at
        );
    }

    // An update that asks for the analysing mode starts an analysis of the latest version.
    let analysing = update_evidence(
        &emulator,
        &UpdateEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            evidence_id: added.evidence_id.clone(),
            link_mode: Some(state::evidence::LINK_MODE_AUTO.to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        analysing.status,
        200,
        "case \"an analysis asked for\": expected HTTP 200, got {} with body {}",
        analysing.status,
        analysing.render()
    );
    let analysed = get_ok(
        &emulator,
        "an analysis asked for",
        &environment_arn,
        &added.evidence_id,
        None,
    )
    .await
    .decode::<GetEvidenceOutput>("an analysis asked for");
    assert_eq!(
        (
            analysed.link_mode.as_deref(),
            analysed.status.as_deref(),
            analysed.last_auto_analysis_started_at.is_some(),
        ),
        (
            Some(state::evidence::LINK_MODE_AUTO),
            Some(state::evidence::STATUS_VALID_AUTO_ANALYZED),
            true,
        ),
        "case \"an analysis asked for\": expected the analysing mode, the analysed status and \
         the instant the analysis started, got {analysed:?}"
    );
    // The analysis only ADDS links: the ones the evidence carried are still there.
    let linked: Vec<String> = analysed
        .linked_controls
        .unwrap_or_default()
        .into_iter()
        .map(|detail| detail.control_id)
        .collect();
    assert_eq!(
        linked,
        vec!["8.3.1".to_string()],
        "case \"an analysis asked for\": expected the existing links to be kept, got {linked:?}"
    );

    // Naming the manual mode runs no analysis, which is what omitting the member does too —
    // so it leaves the mode the evidence is in and the instant its last analysis started
    // exactly as they are.
    let unchanged = update_evidence(
        &emulator,
        &UpdateEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            evidence_id: added.evidence_id.clone(),
            link_mode: Some(state::evidence::LINK_MODE_MANUAL.to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        unchanged.status,
        200,
        "case \"no analysis asked for\": expected HTTP 200, got {} with body {}",
        unchanged.status,
        unchanged.render()
    );
    let after = get_ok(
        &emulator,
        "no analysis asked for",
        &environment_arn,
        &added.evidence_id,
        None,
    )
    .await
    .decode::<GetEvidenceOutput>("no analysis asked for");
    assert_eq!(
        (
            after.link_mode.as_deref(),
            after.status.as_deref(),
            after.last_auto_analysis_started_at,
        ),
        (
            Some(state::evidence::LINK_MODE_AUTO),
            Some(state::evidence::STATUS_VALID_AUTO_ANALYZED),
            analysed.last_auto_analysis_started_at,
        ),
        "case \"no analysis asked for\": expected the mode, the status and the start instant \
         of the last analysis to be left as they were, got {after:?}"
    );
}

/// RULE: a version is linked to at most as many controls as a read can report, so an update
/// that would take it past that bound is refused and links nothing — the links the evidence
/// already carried are exactly what the next read reports.
#[tokio::test]
async fn an_update_past_the_link_bound_of_a_version_is_refused() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-link-bound").await;
    let link = |control_id: String| ControlReference {
        framework: "AWS:PCI-DSS".to_string(),
        framework_version: "4".to_string(),
        control_id,
    };
    // A full version: the add names as many links as `ControlReferenceList` admits at once.
    let full: Vec<ControlReference> = (0..state::evidence::MAX_LINKED_CONTROLS_PER_VERSION)
        .map(|position| link(format!("8.2.{position}")))
        .collect();
    let added = put_ok(
        &emulator,
        "evidence linked to as many controls as a read reports",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(b"Access review evidence\n".to_vec()),
            title: Some("fully-linked.txt".to_string()),
            link_mode: Some(state::evidence::LINK_MODE_MANUAL.to_string()),
            control_references: Some(full.clone()),
            ..Default::default()
        },
    )
    .await;

    let refused = update_evidence(
        &emulator,
        &UpdateEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            evidence_id: added.evidence_id.clone(),
            add_control_reference_links: Some(vec![link("9.9.9".to_string())]),
            title: Some("renamed by a refused update".to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_failure(
        "one link past the bound",
        &refused,
        400,
        VALIDATION,
        &state::evidence::linked_control_quota_message(&added.evidence_id),
    );

    // Nothing the refused update named was written — not the link, and not the title it
    // carried beside it.
    let read = get_ok(
        &emulator,
        "one link past the bound",
        &environment_arn,
        &added.evidence_id,
        None,
    )
    .await
    .decode::<GetEvidenceOutput>("one link past the bound");
    assert_eq!(
        read.title, "fully-linked.txt",
        "case \"one link past the bound\": expected the stored title, got {:?}",
        read.title
    );
    let linked: Vec<String> = read
        .linked_controls
        .unwrap_or_default()
        .into_iter()
        .map(|detail| detail.control_id)
        .collect();
    assert_eq!(
        linked,
        full.iter()
            .map(|reference| reference.control_id.clone())
            .collect::<Vec<String>>(),
        "case \"one link past the bound\": expected the links the add made, got {} of them",
        linked.len()
    );

    // An update that adds a link the version ALREADY carries stays inside the bound: it adds
    // nothing, so a full version is still updatable.
    let served = update_evidence(
        &emulator,
        &UpdateEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            evidence_id: added.evidence_id.clone(),
            title: Some("renamed on a full version".to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case \"a full version renamed\": expected HTTP 200, got {} with body {}",
        served.status,
        served.render()
    );
}

/// RULE: an update is refused for an address that resolves no evidence, for a mode that turns
/// linking off, and for an analysis of evidence that cannot be linked to controls at all.
#[tokio::test]
async fn an_update_of_what_cannot_be_updated_is_refused() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_project(&emulator, "evidence-update-refusals").await;
    let added = put_ok(
        &emulator,
        "the evidence a refusal is stated about",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(b"Access review evidence\n".to_vec()),
            title: Some("refusals.txt".to_string()),
            ..Default::default()
        },
    )
    .await;
    let framework_source = put_ok(
        &emulator,
        "the source document of a custom framework",
        &PutEvidenceInput {
            environment_arn: environment_arn.clone(),
            project: PROJECT.to_string(),
            content: Some(b"Control catalogue\n".to_vec()),
            title: Some("catalogue.xlsx".to_string()),
            purpose: Some("FRAMEWORK_SOURCE".to_string()),
            ..Default::default()
        },
    )
    .await;
    let base = UpdateEvidenceInput {
        environment_arn: environment_arn.clone(),
        project: PROJECT.to_string(),
        evidence_id: added.evidence_id.clone(),
        ..Default::default()
    };

    for (case, input, status, code, message) in [
        (
            "an environment no create minted",
            UpdateEvidenceInput {
                environment_arn: "a9999999-0000-4000-8000-999999999999".to_string(),
                ..base.clone()
            },
            404,
            NOT_FOUND,
            state::environment_not_found_message("a9999999-0000-4000-8000-999999999999"),
        ),
        (
            "a project no create minted",
            UpdateEvidenceInput {
                project: "no-such-project".to_string(),
                ..base.clone()
            },
            404,
            NOT_FOUND,
            state::project_not_found_message("no-such-project"),
        ),
        (
            "an id the project holds nothing under",
            UpdateEvidenceInput {
                evidence_id: "assurance://nobody-added-this.pdf".to_string(),
                ..base.clone()
            },
            404,
            NOT_FOUND,
            state::evidence::evidence_not_found_message(),
        ),
        (
            "a mode that turns linking off",
            UpdateEvidenceInput {
                link_mode: Some(state::evidence::LINK_MODE_DISABLED.to_string()),
                ..base.clone()
            },
            400,
            VALIDATION,
            state::evidence::disabled_link_mode_message(),
        ),
        (
            "an analysis of evidence that carries no links",
            UpdateEvidenceInput {
                evidence_id: framework_source.evidence_id.clone(),
                link_mode: Some(state::evidence::LINK_MODE_AUTO.to_string()),
                ..base.clone()
            },
            400,
            VALIDATION,
            state::evidence::auto_link_mode_message(),
        ),
        (
            "control links on evidence that carries none",
            UpdateEvidenceInput {
                evidence_id: framework_source.evidence_id.clone(),
                add_control_reference_links: Some(vec![ControlReference {
                    framework: "AWS:PCI-DSS".to_string(),
                    framework_version: "4".to_string(),
                    control_id: "8.2.1".to_string(),
                }]),
                ..base
            },
            400,
            VALIDATION,
            state::evidence::control_links_purpose_message(),
        ),
    ] {
        let refused = update_evidence(&emulator, &input).await;
        assert_failure(case, &refused, status, code, &message);
    }

    // Nothing a refused update named was written: the evidence reads back exactly as it was
    // added.
    let read = get_ok(
        &emulator,
        "the evidence after the refusals",
        &environment_arn,
        &added.evidence_id,
        None,
    )
    .await
    .decode::<GetEvidenceOutput>("the evidence after the refusals");
    assert_eq!(
        (read.title.as_str(), read.link_mode.as_deref()),
        ("refusals.txt", Some(state::evidence::LINK_MODE_AUTO)),
        "case \"the evidence after the refusals\": expected the stored evidence untouched, \
         got {read:?}"
    );
}
