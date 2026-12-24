// SPDX-License-Identifier: CC0-1.0

//! A named project's STORED trusted access program enrollment, read over HTTP through the
//! same `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **`GetTrustedAccessProgramProjectEnrollment` reports the enrollment row the store holds at
//! the addressed PROJECT scope for the program the request named — the stored `optIn` with
//! that row's own `updatedAt` — and `inherit` without `updatedAt` where no row is stored; it
//! refuses only what it could not read, and it writes nothing.** Four parts, each exercised
//! below:
//!
//! * the row is the PROJECT scope's own: a preference stored for the account or its
//!   organization is what the resolved participation
//!   (`ListTrustedAccessPrograms`, `GetTrustedAccessProgram`) is resolved over, so it changes
//!   nothing about the row this read reports, and an explicitly stored `inherit` is a row like
//!   any other — "present whenever a row exists, including an explicitly stored inherit
//!   setting" (`smithy_query(query="operation",
//!   operation="GetTrustedAccessProgramProjectEnrollment")`);
//! * both spellings of each identifier address the same row: a program's own id and the
//!   system-owned global ARN that names it, a project's id and its ARN;
//! * the refusals: the account's default project, which the member documents is not supported;
//!   a project ARN from another account, Region or partition, which the member documents as a
//!   `ValidationException`; a project of this endpoint that does not exist, which it documents
//!   as a `ResourceNotFoundException`; and a program ARN of another partition, which
//!   `TrustedAccessProgramIdentifier` requires to be "this request's AWS partition";
//! * the read reports and never writes, so reading a scope that holds no row leaves it holding
//!   none.
//!
//! # What the tables below generalise over
//!
//! [`the_stored_project_scope_row_is_what_this_read_reports`] drives one row per combination
//! of the scope holding an enrollment (none, the organization, the account, the project, and
//! the project under an account that stored the other preference), the preference stored there
//! (`enabled`, `disabled` and an explicitly stored `inherit`) and the program it is stored for
//! (one the catalog publishes with automatic eligibility, one it publishes by application, one
//! it does not publish at all, and a row stored for ANOTHER program) — over published rows the
//! issue cited none of.
//!
//! [`both_spellings_of_each_identifier_address_the_one_stored_row`] drives the four
//! combinations of the two spellings `TrustedAccessProgramIdentifier` admits with the two
//! `ProjectIdentifier` admits.
//!
//! [`an_identifier_this_read_cannot_use_is_refused`] drives the default project in both
//! spellings, an id no project of this account carries, the ARNs of a project in another
//! Region, of another account and of another partition, and a program ARN of another
//! partition — each refusal class the two members document.
//!
//! [`an_archived_project_still_reads_and_the_read_writes_nothing`] drives the project statuses
//! a project can hold, because "archived projects remain readable until they expire", and
//! repeats each read to pin that reporting the row changes nothing a later caller sees.

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::state::{
    trusted_access_program_arn, TrustedAccessEnrollment, TrustedAccessEnrollmentScope,
    TRUSTED_ACCESS_OPT_IN_DISABLED, TRUSTED_ACCESS_OPT_IN_ENABLED, TRUSTED_ACCESS_OPT_IN_INHERIT,
    TRUSTED_ACCESS_PROGRAMS,
};

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// The URI `CreateProject` is bound to, which this suite's project fixtures go through.
const PROJECTS_URI: &str = "/projects";

/// A Region this suite does NOT sign for, so a project created there is one of another
/// account-region of this endpoint's partition.
const OTHER_REGION: &str = "eu-central-1";

/// The `ProjectResourceId` of the account's default project: `ProjectResourceId` documents
/// "the account's default project uses `default`".
const DEFAULT_PROJECT_ID: &str = "default";

/// The sentence this operation refuses the account's DEFAULT project with. The model states
/// the rule — "The default project is not supported; use
/// GetTrustedAccessProgramAccountEnrollment for account-level enrollment" — and the sentence
/// is spelled out here rather than read off the crate, so a re-wording fails this suite instead
/// of following it; it carries nothing of the request.
const DEFAULT_PROJECT_SENTENCE: &str = "The default project is not supported; use \
     GetTrustedAccessProgramAccountEnrollment for account-level enrollment.";

/// The sentence a `projectIdentifier` naming no project of this account is refused with,
/// pinned here for the same reason.
const PROJECT_NOT_FOUND_SENTENCE: &str = "The requested project was not found.";

/// The sentence a project ARN from another account, Region or partition is refused with — what
/// this service states for an ARN it read and could not resolve to a resource of this endpoint
/// — pinned here for the same reason.
const FOREIGN_ARN_SENTENCE: &str = "The provided ARN is invalid.";

/// The sentence a value this service could not read as a trusted access program identifier is
/// refused with, pinned here for the same reason.
const PROGRAM_IDENTIFIER_SENTENCE: &str = "Invalid trusted access program identifier.";

/// `GET /trusted-access-programs/{programIdentifier}/project-enrollment/{projectIdentifier}`,
/// each identifier percent-encoded the way an SDK writes one into a path label.
async fn read_enrollment(emulator: &Emulator, program: &str, project: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!(
                "/trusted-access-programs/{}/project-enrollment/{}",
                label(program),
                label(project)
            ),
            None,
        )
        .await
}

/// `POST /projects` with `name`, answering the created project's `(id, arn)`.
async fn create_project(emulator: &Emulator, name: &str) -> (String, String) {
    let created = emulator
        .call("POST", PROJECTS_URI, Some(json!({ "name": name })))
        .await;
    assert_eq!(
        created.status, 200,
        "the fixture create must answer 200, got {} {:?}",
        created.status, created.body
    );
    (created.text("id"), created.text("arn"))
}

/// One enrollment row, written straight into the store.
///
/// Written here rather than through an enrollment write because the operation that writes one
/// is scaffolded under its own stub issue
/// (`issues/…-bedrock-puttrustedaccessprogramprojectenrollment-stub.md`); what this suite is
/// about is that the READ reports whatever that write stores, which the store answers whether
/// or not a writer for it exists yet.
fn store_enrollment(
    emulator: &Emulator,
    scope: TrustedAccessEnrollmentScope,
    program_id: &str,
    opt_in: &str,
    updated_at: ::std::time::SystemTime,
) {
    let state = bedrock::state::service_state(&*emulator.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    store.trusted_access_enrollments.insert(
        (scope, program_id.to_string()),
        TrustedAccessEnrollment {
            opt_in: opt_in.to_string(),
            updated_at,
        },
    );
}

/// A published program open to every account, and one granted by application: the two approval
/// forms the catalog spans, read off the catalog itself so the rows are not pinned to one
/// program's id.
fn program_by_approval(automatic: bool) -> &'static str {
    TRUSTED_ACCESS_PROGRAMS
        .iter()
        .find(|program| program.automatic_eligibility == automatic)
        .unwrap_or_else(|| {
            panic!("the published catalog must publish a program with automatic={automatic}")
        })
        .program_id
}

/// A program id the published catalog does NOT carry, in the form
/// `TrustedAccessProgramId` admits — the enrollment a scope stores is keyed by the program the
/// caller named, and this read documents no refusal of its own for that member.
fn program_outside_the_catalog() -> &'static str {
    let id = "zzz-unpublished-program";
    assert!(
        !TRUSTED_ACCESS_PROGRAMS
            .iter()
            .any(|program| program.program_id == id),
        "the published catalog must not carry {id:?}"
    );
    id
}

/// A fixed instant for every stored row, so the reported `updatedAt` is the STORED one rather
/// than whatever the clock said when the read ran: the row's instant is state, not a per-call
/// value.
fn stored_at() -> ::std::time::SystemTime {
    ::std::time::UNIX_EPOCH + ::std::time::Duration::from_millis(1_700_000_123_456)
}

/// The body member `name` of `reply` as text, or `None` when the response omits it.
fn member(reply: &Reply, name: &str) -> Option<String> {
    reply
        .body
        .get(name)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Assert a served read reports `opt_in`, and `updatedAt` exactly where a row supplied one.
fn assert_reports(case: &str, reply: &Reply, opt_in: &str, from_a_row: bool) {
    assert_eq!(
        reply.status, 200,
        "case {case}: the read must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        member(reply, "optIn").as_deref(),
        Some(opt_in),
        "case {case}: expected optIn {opt_in:?}, got {:?}",
        reply.body
    );
    match from_a_row {
        true => assert_eq!(
            reply.instant("updatedAt"),
            ::aws_smithy_types::DateTime::from(stored_at()).as_secs_f64(),
            "case {case}: expected the stored row's own instant, got {:?}",
            reply.body
        ),
        false => assert_eq!(
            member(reply, "updatedAt"),
            None,
            "case {case}: a scope holding no row reports no updatedAt, got {:?}",
            reply.body
        ),
    }
}

/// Which scope a row of a case sits at.
#[derive(Debug, Clone, Copy)]
enum Scope {
    Organization,
    Account,
    Project,
}

/// One stored row of a case: the scope it sits at, the program it is stored for and the
/// preference it holds.
#[derive(Debug)]
struct Stored {
    scope: Scope,
    program: &'static str,
    opt_in: &'static str,
}

/// One row of the table: what the store holds, which program is read, and what the read must
/// then report.
#[derive(Debug)]
struct Case {
    case: &'static str,
    stored: Vec<Stored>,
    read: &'static str,
    opt_in: &'static str,
    /// Whether a stored row supplied the answer, which is exactly when `updatedAt` is present.
    from_a_row: bool,
}

/// RULE: the read reports the row stored at the addressed PROJECT scope for the program named,
/// with that row's own `updatedAt`, and `inherit` without one where no such row is stored.
#[tokio::test]
async fn the_stored_project_scope_row_is_what_this_read_reports() {
    let open_to_every_account = program_by_approval(true);
    let by_application = program_by_approval(false);
    let unpublished = program_outside_the_catalog();

    let cases = vec![
        Case {
            case: "no enrollment stored anywhere",
            stored: vec![],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            from_a_row: false,
        },
        Case {
            case: "the project stored enabled",
            stored: vec![Stored {
                scope: Scope::Project,
                program: open_to_every_account,
                opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            }],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            from_a_row: true,
        },
        Case {
            case: "the project stored disabled for a program granted by application",
            stored: vec![Stored {
                scope: Scope::Project,
                program: by_application,
                opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            }],
            read: by_application,
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            from_a_row: true,
        },
        Case {
            case: "the project stored inherit explicitly",
            stored: vec![Stored {
                scope: Scope::Project,
                program: open_to_every_account,
                opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            }],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            // A row like any other: "present whenever a row exists, including an explicitly
            // stored inherit setting".
            from_a_row: true,
        },
        Case {
            case: "only the account stored a preference",
            stored: vec![Stored {
                scope: Scope::Account,
                program: open_to_every_account,
                opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            }],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            from_a_row: false,
        },
        Case {
            case: "only the organization stored a preference",
            stored: vec![Stored {
                scope: Scope::Organization,
                program: open_to_every_account,
                opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            }],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            from_a_row: false,
        },
        Case {
            case: "the project's row stands beside the account's other preference",
            stored: vec![
                Stored {
                    scope: Scope::Account,
                    program: open_to_every_account,
                    opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
                },
                Stored {
                    scope: Scope::Project,
                    program: open_to_every_account,
                    opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
                },
            ],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            from_a_row: true,
        },
        Case {
            case: "the project's row for another program decides nothing for this one",
            stored: vec![Stored {
                scope: Scope::Project,
                program: by_application,
                opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            }],
            read: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            from_a_row: false,
        },
        Case {
            case: "a program the catalog does not publish, with a row stored under it",
            stored: vec![Stored {
                scope: Scope::Project,
                program: unpublished,
                opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            }],
            read: unpublished,
            opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            from_a_row: true,
        },
        Case {
            case: "a program the catalog does not publish, with no row stored under it",
            stored: vec![],
            read: unpublished,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            from_a_row: false,
        },
    ];

    for case in cases {
        let emulator = emulator();
        let (_, project_arn) = create_project(&emulator, "the suite's project").await;
        for stored in &case.stored {
            let scope = match stored.scope {
                Scope::Organization => TrustedAccessEnrollmentScope::Organization,
                Scope::Account => TrustedAccessEnrollmentScope::Account,
                Scope::Project => TrustedAccessEnrollmentScope::Project(project_arn.clone()),
            };
            store_enrollment(&emulator, scope, stored.program, stored.opt_in, stored_at());
        }

        let reply = read_enrollment(&emulator, case.read, &project_arn).await;
        assert_reports(case.case, &reply, case.opt_in, case.from_a_row);
    }
}

/// RULE: both spellings each identifier admits address the one stored row, so a caller naming
/// the program by its ARN and the project by its id reads what a caller naming both by their
/// ids reads.
#[tokio::test]
async fn both_spellings_of_each_identifier_address_the_one_stored_row() {
    let emulator = emulator();
    let (project_id, project_arn) = create_project(&emulator, "the addressed project").await;
    let program_id = program_by_approval(true);
    store_enrollment(
        &emulator,
        TrustedAccessEnrollmentScope::Project(project_arn.clone()),
        program_id,
        TRUSTED_ACCESS_OPT_IN_ENABLED,
        stored_at(),
    );

    for (program_case, program) in [
        ("the bare program id", program_id.to_string()),
        (
            "the program's global ARN",
            trusted_access_program_arn(program_id),
        ),
    ] {
        for (project_case, project) in [
            ("the bare project id", project_id.clone()),
            ("the project ARN", project_arn.clone()),
        ] {
            let case = format!("{program_case} with {project_case}");
            let reply = read_enrollment(&emulator, &program, &project).await;
            assert_reports(&case, &reply, TRUSTED_ACCESS_OPT_IN_ENABLED, true);
        }
    }
}

/// RULE: an identifier this read cannot use is refused with the class its member documents —
/// the default project and an ARN this endpoint does not serve are 400s, a project of this
/// endpoint that does not exist is a 404 — and the refusal changes nothing, so the read still
/// serves afterwards.
#[tokio::test]
async fn an_identifier_this_read_cannot_use_is_refused() {
    let emulator = emulator();
    let (project_id, project_arn) = create_project(&emulator, "the addressed project").await;
    let program_id = program_by_approval(true);

    // A project this account really holds in ANOTHER Region, so the refusal is about the
    // Region the ARN carries rather than about a project that is not there.
    let other_region_project = emulator
        .call_in_region(
            OTHER_REGION,
            "POST",
            PROJECTS_URI,
            Some(json!({ "name": "a project of another region" })),
        )
        .await;
    assert_eq!(
        other_region_project.status, 200,
        "the fixture create in another region must answer 200, got {} {:?}",
        other_region_project.status, other_region_project.body
    );

    /// One refusal: the identifiers the request carries, and the answer the member documents.
    struct Refusal {
        case: String,
        program: String,
        project: String,
        status: u16,
        code: &'static str,
        sentence: &'static str,
    }
    let refusals = vec![
        Refusal {
            case: "the default project by its id".to_string(),
            program: program_id.to_string(),
            project: DEFAULT_PROJECT_ID.to_string(),
            status: 400,
            code: "ValidationException",
            sentence: DEFAULT_PROJECT_SENTENCE,
        },
        Refusal {
            case: "the default project by its ARN".to_string(),
            program: program_id.to_string(),
            project: format!(
                "arn:aws:bedrock:{REGION}:{}:project/{DEFAULT_PROJECT_ID}",
                ::engine::emulator_account_id()
            ),
            status: 400,
            code: "ValidationException",
            sentence: DEFAULT_PROJECT_SENTENCE,
        },
        Refusal {
            case: "an id no project of this account carries".to_string(),
            program: program_id.to_string(),
            project: "proj_notaprojectatallxyz".to_string(),
            status: 404,
            code: "ResourceNotFoundException",
            sentence: PROJECT_NOT_FOUND_SENTENCE,
        },
        Refusal {
            case: "the ARN of a project this account holds in another Region".to_string(),
            program: program_id.to_string(),
            project: other_region_project.text("arn"),
            status: 400,
            code: "ValidationException",
            sentence: FOREIGN_ARN_SENTENCE,
        },
        Refusal {
            case: "a project ARN of another account".to_string(),
            program: program_id.to_string(),
            project: format!("arn:aws:bedrock:{REGION}:999999999999:project/{project_id}"),
            status: 400,
            code: "ValidationException",
            sentence: FOREIGN_ARN_SENTENCE,
        },
        Refusal {
            case: "a project ARN of another partition".to_string(),
            program: program_id.to_string(),
            project: format!(
                "arn:aws-us-gov:bedrock:{REGION}:{}:project/{project_id}",
                ::engine::emulator_account_id()
            ),
            status: 400,
            code: "ValidationException",
            sentence: FOREIGN_ARN_SENTENCE,
        },
        Refusal {
            // `TrustedAccessProgramIdentifier`: "An ARN must use this request's AWS partition".
            case: "a program ARN of another partition".to_string(),
            program: format!("arn:aws-us-gov:bedrock::aws:trusted-access-program/{program_id}"),
            project: project_arn.clone(),
            status: 400,
            code: "ValidationException",
            sentence: PROGRAM_IDENTIFIER_SENTENCE,
        },
    ];

    for refusal in refusals {
        let case = &refusal.case;
        let reply = read_enrollment(&emulator, &refusal.program, &refusal.project).await;
        assert_eq!(
            reply.status, refusal.status,
            "case {case}: expected {}, got {} {:?}",
            refusal.status, reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some(refusal.code),
            "case {case}: expected {}, got {:?}",
            refusal.code,
            reply.error
        );
        assert_eq!(
            member(&reply, "message").as_deref(),
            Some(refusal.sentence),
            "case {case}: expected {:?}, got {:?}",
            refusal.sentence,
            reply.body
        );
    }

    // Every refusal above read the request alone, so the project this account does hold still
    // reads afterwards.
    let served = read_enrollment(&emulator, program_id, &project_arn).await;
    assert_reports(
        "after the refusals",
        &served,
        TRUSTED_ACCESS_OPT_IN_INHERIT,
        false,
    );
}

/// RULE: "archived projects remain readable until they expire", and the read reports rather
/// than writes — so reading a scope twice answers the same both times, whatever the project's
/// status, and reading a scope that holds no row leaves it holding none.
#[tokio::test]
async fn an_archived_project_still_reads_and_the_read_writes_nothing() {
    let program_id = program_by_approval(true);

    for (case, archived) in [
        ("an active project", false),
        ("an archived project", true),
    ] {
        let emulator = emulator();
        let (_, project_arn) = create_project(&emulator, "the suite's project").await;
        if archived {
            // `ArchiveProject` is scaffolded under its own stub issue, so the lifecycle this
            // case needs is set in the store the archive would write.
            let state = bedrock::state::service_state(&*emulator.engine)
                .expect("the shared engine carries this service's store");
            let mut store = state.lock();
            let project = store
                .projects
                .get_mut(&project_arn)
                .expect("the created project is in the store");
            project.status = bedrock::state::PROJECT_STATUS_ARCHIVED;
            project.archived_at = Some(stored_at());
        }

        // A scope holding no row reads `inherit`, twice over: the first read stored nothing
        // for the second to find.
        for attempt in ["the first read", "the second read"] {
            let reply = read_enrollment(&emulator, program_id, &project_arn).await;
            assert_reports(
                &format!("{case}, {attempt}, no row stored"),
                &reply,
                TRUSTED_ACCESS_OPT_IN_INHERIT,
                false,
            );
        }
        assert!(
            bedrock::state::service_state(&*emulator.engine)
                .expect("the shared engine carries this service's store")
                .lock()
                .trusted_access_enrollments
                .is_empty(),
            "case {case}: reading an enrollment must store none, got a row"
        );

        // And a scope holding one reads that row, twice over.
        store_enrollment(
            &emulator,
            TrustedAccessEnrollmentScope::Project(project_arn.clone()),
            program_id,
            TRUSTED_ACCESS_OPT_IN_ENABLED,
            stored_at(),
        );
        for attempt in ["the first read", "the second read"] {
            let reply = read_enrollment(&emulator, program_id, &project_arn).await;
            assert_reports(
                &format!("{case}, {attempt}, a row stored"),
                &reply,
                TRUSTED_ACCESS_OPT_IN_ENABLED,
                true,
            );
        }
    }
}
