// SPDX-License-Identifier: CC0-1.0

//! A named project's trusted access program enrollment WRITE, driven over HTTP through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rule
//!
//! **`PutTrustedAccessProgramProjectEnrollment` stores the preference the request names at the
//! addressed project scope and reports the row it left behind — the stored `optIn` with that
//! row's own `updatedAt`, which moves only where the VALUE does — refusing a scope it cannot
//! write and refusing a transition to `enabled` wherever no applicable approval reaches that
//! scope, in which case the stored row is preserved.** Five parts, each exercised below:
//!
//! * what the write stores is what the next read reports, so every row below is read back
//!   through `GetTrustedAccessProgramProjectEnrollment`;
//! * `updatedAt` is the row's own instant: "Changing the preference records a new updatedAt.
//!   Repeating the same stored preference preserves updatedAt"
//!   (`smithy_query(query="operation",
//!   operation="PutTrustedAccessProgramProjectEnrollment")`);
//! * both spellings of each identifier address the one row: a program's own id and the
//!   system-owned global ARN that names it, a project's id and its ARN;
//! * the scopes this write will not take: the account's default project, which the member
//!   documents is not supported; a project ARN from another account, Region or partition, which
//!   the member documents as a `ValidationException`; a project of this endpoint that does not
//!   exist, which it documents as a `ResourceNotFoundException`; an ARCHIVED project, because
//!   "archived projects reject all writes with ValidationException"; and a program ARN of
//!   another partition, which `TrustedAccessProgramIdentifier` requires to be "this request's
//!   AWS partition";
//! * the approval: "Enabling requires applicable project, account, or organization approval and
//!   no applicable revocation, including when repeating an enabled setting; otherwise returns
//!   ConflictException and preserves the stored setting", while "authorized disable and inherit
//!   writes are allowed while ineligible or revoked".
//!
//! # What the tables below generalise over
//!
//! [`the_write_stores_the_preference_and_the_read_reports_it`] drives one row per combination of
//! the preference stored (`disabled`, `inherit`, and `enabled` on a program open to every
//! account), the program it is stored for (one the catalog publishes with automatic eligibility,
//! one it publishes by application, and one it does not publish at all) and the spelling of each
//! identifier — over published rows the issue cited none of.
//!
//! [`the_stored_instant_moves_only_where_the_preference_does`] drives the two writes that can
//! reach a row already stored at a known instant: one repeating its preference and one changing
//! it, for each preference a row can hold.
//!
//! [`a_scope_this_write_cannot_take_is_refused`] drives the default project in both spellings, an
//! id no project of this account carries, the ARNs of a project in another Region, of another
//! account and of another partition, an archived project, and a program ARN of another
//! partition — each refusal class this write states.
//!
//! [`enabling_requires_an_applicable_approval`] drives one row per combination of the program's
//! own approval (open to every account, granted by application, and one the catalog does not
//! publish, which no approval reaches) with each preference a request can store, including an
//! `enabled` write repeating a stored `enabled` setting.
//!
//! [`a_scope_holds_no_more_rows_than_the_bound_admits`] fills one scope to the bound this
//! emulator caps it at and drives the next write of a program already stored beside one of a
//! program that is not.

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::state::{
    trusted_access_program_arn, TrustedAccessEnrollment, TrustedAccessEnrollmentScope,
    MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE, TRUSTED_ACCESS_OPT_IN_DISABLED,
    TRUSTED_ACCESS_OPT_IN_ENABLED, TRUSTED_ACCESS_OPT_IN_INHERIT, TRUSTED_ACCESS_PROGRAMS,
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

/// The sentence this write refuses the account's DEFAULT project with. The model states the rule
/// — "The default project is not supported; use PutTrustedAccessProgramAccountEnrollment for
/// account-level enrollment" — and the sentence is spelled out here rather than read off the
/// crate, so a re-wording fails this suite instead of following it; it carries nothing of the
/// request.
const DEFAULT_PROJECT_SENTENCE: &str = "The default project is not supported; use \
     PutTrustedAccessProgramAccountEnrollment for account-level enrollment.";

/// The sentence a `projectIdentifier` naming no project of this account is refused with,
/// pinned here for the same reason.
const PROJECT_NOT_FOUND_SENTENCE: &str = "The requested project was not found.";

/// The sentence a project ARN from another account, Region or partition is refused with — what
/// this service states for an ARN it read and could not resolve to a resource of this endpoint —
/// pinned here for the same reason.
const FOREIGN_ARN_SENTENCE: &str = "The provided ARN is invalid.";

/// The sentence a value this service could not read as a trusted access program identifier is
/// refused with, pinned here for the same reason.
const PROGRAM_IDENTIFIER_SENTENCE: &str = "Invalid trusted access program identifier.";

/// The sentence a write that addresses a project that has been ARCHIVED is refused with — the
/// project's own lifecycle sentence — pinned here for the same reason.
const ARCHIVED_PROJECT_SENTENCE: &str = "cannot update an archived project";

/// `PUT /trusted-access-programs/{programIdentifier}/project-enrollment/{projectIdentifier}`
/// with `optIn`, each identifier percent-encoded the way an SDK writes one into a path label.
async fn write_enrollment(
    emulator: &Emulator,
    program: &str,
    project: &str,
    opt_in: &str,
) -> Reply {
    emulator
        .call(
            "PUT",
            &enrollment_uri(program, project),
            Some(json!({ "optIn": opt_in })),
        )
        .await
}

/// `GET` of the same resource, which is what the write's row must then be reported through.
async fn read_enrollment(emulator: &Emulator, program: &str, project: &str) -> Reply {
    emulator
        .call("GET", &enrollment_uri(program, project), None)
        .await
}

/// The URI both halves of the round trip address.
fn enrollment_uri(program: &str, project: &str) -> String {
    format!(
        "/trusted-access-programs/{}/project-enrollment/{}",
        label(program),
        label(project)
    )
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

/// `POST /projects/{projectIdentifier}/archive`, the lifecycle move that freezes a project's
/// mutable state.
async fn archive_project(emulator: &Emulator, project: &str) {
    let archived = emulator
        .call("POST", &format!("/projects/{}/archive", label(project)), None)
        .await;
    assert_eq!(
        archived.status, 200,
        "the fixture archive must answer 200, got {} {:?}",
        archived.status, archived.body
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

/// A program id the published catalog does NOT carry, in the form `TrustedAccessProgramId`
/// admits — a scope stores a preference for the program the caller named, and the catalog decides
/// which of those preferences may be `enabled` rather than which may be stored.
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

/// A fixed PAST instant a row is seeded at, so a reported `updatedAt` is the row's own stored
/// instant rather than whatever the clock said when the call ran.
fn stored_at() -> ::std::time::SystemTime {
    ::std::time::UNIX_EPOCH + ::std::time::Duration::from_millis(1_700_000_123_456)
}

/// [`stored_at`] as the epoch seconds a response carries it as.
fn stored_at_seconds() -> f64 {
    served_seconds(stored_at())
}

/// A stored instant as a response renders it: whole MILLISECONDS, the resolution a record of
/// this service holds, so an instant read out of the store compares with the one served for it.
fn served_seconds(at: ::std::time::SystemTime) -> f64 {
    let since = at
        .duration_since(::std::time::UNIX_EPOCH)
        .expect("a stored instant after the epoch");
    ::aws_smithy_types::DateTime::from_secs_and_nanos(
        i64::try_from(since.as_secs()).expect("a stored instant inside the wire's seconds"),
        since.subsec_millis() * 1_000_000,
    )
    .as_secs_f64()
}

/// How close two readings of ONE instant must be: a served instant carries whole milliseconds,
/// so half of one is finer than any difference the wire form can introduce and coarser than the
/// arithmetic of reading seconds and nanoseconds back as a float.
const ONE_INSTANT: f64 = 0.000_5;

/// Whether `left` and `right` are readings of the same served instant.
fn same_instant(left: f64, right: f64) -> bool {
    (left - right).abs() < ONE_INSTANT
}

/// One enrollment row, written straight into the store at a known instant.
///
/// The fixture a case needs when its rule is about what a write does to a row that is ALREADY
/// there: the write under test is what stores rows in anger, and seeding one at a fixed past
/// instant is what makes "preserves updatedAt" and "records a new updatedAt" decidable without
/// waiting for the clock.
fn seed_enrollment(
    emulator: &Emulator,
    scope: TrustedAccessEnrollmentScope,
    program_id: &str,
    opt_in: &str,
) {
    let state = bedrock::state::service_state(&*emulator.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    store.trusted_access_enrollments.insert(
        (scope, program_id.to_string()),
        TrustedAccessEnrollment {
            opt_in: opt_in.to_string(),
            updated_at: stored_at(),
        },
    );
}

/// The preference and instant the store itself holds for one scope and program.
fn stored_row(
    emulator: &Emulator,
    scope: &TrustedAccessEnrollmentScope,
    program_id: &str,
) -> Option<(String, f64)> {
    let state = bedrock::state::service_state(&*emulator.engine)
        .expect("the shared engine carries this service's store");
    let store = state.lock();
    store
        .trusted_access_enrollment(scope, program_id)
        .map(|row| (row.opt_in.clone(), served_seconds(row.updated_at)))
}

/// The body member `name` of `reply` as text, or `None` when the response omits it.
fn member(reply: &Reply, name: &str) -> Option<String> {
    reply
        .body
        .get(name)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Assert `reply` is a served write reporting `opt_in` with an `updatedAt` of its own.
fn assert_stored(case: &str, reply: &Reply, opt_in: &str) -> f64 {
    assert_eq!(
        reply.status, 200,
        "case {case}: the write must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        member(reply, "optIn").as_deref(),
        Some(opt_in),
        "case {case}: expected optIn {opt_in:?}, got {:?}",
        reply.body
    );
    // `updatedAt` is `@required` on this write's output, so a served write always carries one.
    reply.instant("updatedAt")
}

/// Assert `reply` is the refusal `status`/`code`/`sentence` names.
fn assert_refused(case: &str, reply: &Reply, status: u16, code: &str, sentence: &str) {
    assert_eq!(
        reply.status, status,
        "case {case}: expected {status}, got {} {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error.as_deref(),
        Some(code),
        "case {case}: expected {code}, got {:?}",
        reply.error
    );
    assert_eq!(
        member(reply, "message").as_deref(),
        Some(sentence),
        "case {case}: expected {sentence:?}, got {:?}",
        reply.body
    );
}

/// One row of the round-trip table: the program and preference written, and how each identifier
/// is spelled.
#[derive(Debug)]
struct Case {
    case: &'static str,
    program: &'static str,
    opt_in: &'static str,
    program_as_arn: bool,
    project_as_arn: bool,
}

/// RULE: the write stores the preference the request named at the addressed project scope and
/// reports the row it stored, which is the row the read then reports — whichever spelling of
/// either identifier the caller used.
#[tokio::test]
async fn the_write_stores_the_preference_and_the_read_reports_it() {
    let open_to_every_account = program_by_approval(true);
    let by_application = program_by_approval(false);
    let unpublished = program_outside_the_catalog();

    let cases = [
        Case {
            case: "disabled for a program open to every account",
            program: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            program_as_arn: false,
            project_as_arn: false,
        },
        Case {
            case: "enabled for a program open to every account",
            program: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            program_as_arn: false,
            project_as_arn: true,
        },
        Case {
            case: "inherit for a program open to every account",
            program: open_to_every_account,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            program_as_arn: true,
            project_as_arn: false,
        },
        Case {
            case: "disabled for a program granted by application",
            program: by_application,
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            program_as_arn: true,
            project_as_arn: true,
        },
        Case {
            case: "inherit for a program granted by application",
            program: by_application,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            program_as_arn: false,
            project_as_arn: true,
        },
        Case {
            case: "disabled for a program the catalog does not publish",
            program: unpublished,
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            program_as_arn: false,
            project_as_arn: false,
        },
        Case {
            case: "inherit for a program the catalog does not publish",
            program: unpublished,
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            program_as_arn: true,
            project_as_arn: true,
        },
    ];

    for case in &cases {
        let emulator = emulator();
        let (project_id, project_arn) = create_project(&emulator, "the suite's project").await;
        let program = match case.program_as_arn {
            true => trusted_access_program_arn(case.program),
            false => case.program.to_string(),
        };
        let project = match case.project_as_arn {
            true => project_arn.clone(),
            false => project_id.clone(),
        };

        let written = write_enrollment(&emulator, &program, &project, case.opt_in).await;
        let instant = assert_stored(case.case, &written, case.opt_in);

        // The row the write left behind is the row the READ reports, in both spellings.
        for (spelling, project) in [
            ("by the project's id", project_id.clone()),
            ("by the project's ARN", project_arn.clone()),
        ] {
            let read = read_enrollment(&emulator, &program, &project).await;
            let reported = assert_stored(case.case, &read, case.opt_in);
            assert!(
                same_instant(reported, instant),
                "case {}, read {spelling}: expected the written row's instant {instant}, got \
                 {reported}",
                case.case
            );
        }

        // And it is stored at the PROJECT scope, keyed by the program the request named, so the
        // scopes the resolution defers to hold nothing of this write.
        let scope = TrustedAccessEnrollmentScope::Project(project_arn.clone());
        assert_eq!(
            stored_row(&emulator, &scope, case.program).map(|row| row.0),
            Some(case.opt_in.to_string()),
            "case {}: expected the project scope to hold the written preference",
            case.case
        );
        for broader in [
            TrustedAccessEnrollmentScope::Account,
            TrustedAccessEnrollmentScope::Organization,
        ] {
            assert_eq!(
                stored_row(&emulator, &broader, case.program),
                None,
                "case {}: a project write stores nothing at {broader:?}",
                case.case
            );
        }
    }
}

/// RULE: `updatedAt` is the stored row's own instant — a write that CHANGES the preference
/// re-dates the row, and one repeating what the row already holds leaves its instant where it
/// was.
#[tokio::test]
async fn the_stored_instant_moves_only_where_the_preference_does() {
    let program = program_by_approval(true);

    // (the preference the row already holds, the preference the write stores, whether the value
    // changes)
    let rows = [
        (TRUSTED_ACCESS_OPT_IN_DISABLED, TRUSTED_ACCESS_OPT_IN_DISABLED, false),
        (TRUSTED_ACCESS_OPT_IN_ENABLED, TRUSTED_ACCESS_OPT_IN_ENABLED, false),
        (TRUSTED_ACCESS_OPT_IN_INHERIT, TRUSTED_ACCESS_OPT_IN_INHERIT, false),
        (TRUSTED_ACCESS_OPT_IN_DISABLED, TRUSTED_ACCESS_OPT_IN_ENABLED, true),
        (TRUSTED_ACCESS_OPT_IN_ENABLED, TRUSTED_ACCESS_OPT_IN_INHERIT, true),
        (TRUSTED_ACCESS_OPT_IN_INHERIT, TRUSTED_ACCESS_OPT_IN_DISABLED, true),
    ];

    for (held, written, changes) in rows {
        let case = format!("a row holding {held} written {written}");
        let emulator = emulator();
        let (_, project_arn) = create_project(&emulator, "the suite's project").await;
        let scope = TrustedAccessEnrollmentScope::Project(project_arn.clone());
        seed_enrollment(&emulator, scope.clone(), program, held);

        let reply = write_enrollment(&emulator, program, &project_arn, written).await;
        let instant = assert_stored(&case, &reply, written);
        match changes {
            // "Changing the preference records a new updatedAt": the row is re-dated by the
            // write, so its instant is later than the one it was seeded at.
            true => assert!(
                instant > stored_at_seconds(),
                "case {case}: expected an instant later than the seeded {}, got {instant}",
                stored_at_seconds()
            ),
            // "Repeating the same stored preference preserves updatedAt".
            false => assert!(
                same_instant(instant, stored_at_seconds()),
                "case {case}: expected the seeded instant {}, got {instant}",
                stored_at_seconds()
            ),
        }

        // The response is the row: the store holds exactly what the write reported.
        let row = stored_row(&emulator, &scope, program);
        assert_eq!(
            row.as_ref().map(|row| row.0.clone()),
            Some(written.to_string()),
            "case {case}: expected the store to hold the preference the write reported"
        );
        assert!(
            row.as_ref().is_some_and(|row| same_instant(row.1, instant)),
            "case {case}: expected the store to hold the instant the write reported {instant}, \
             got {row:?}"
        );
    }
}

/// RULE: a scope this write cannot take is refused with the class the operation states for it —
/// the default project, an ARN this endpoint does not serve, an archived project and a program
/// ARN of another partition are 400s, a project of this endpoint that does not exist is a 404 —
/// and the refusal stores nothing, so the project this account does hold still writes afterwards.
#[tokio::test]
async fn a_scope_this_write_cannot_take_is_refused() {
    let emulator = emulator();
    let (project_id, project_arn) = create_project(&emulator, "the addressed project").await;
    let program_id = program_by_approval(true);

    // A project this account really holds in ANOTHER Region, so the refusal is about the Region
    // the ARN carries rather than about a project that is not there.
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

    // A project of this account that has been archived, through the lifecycle move itself.
    let (_, archived_arn) = create_project(&emulator, "the archived project").await;
    let archived_scope = TrustedAccessEnrollmentScope::Project(archived_arn.clone());
    seed_enrollment(
        &emulator,
        archived_scope.clone(),
        program_id,
        TRUSTED_ACCESS_OPT_IN_DISABLED,
    );
    archive_project(&emulator, &archived_arn).await;

    /// One refusal: the identifiers and preference the request carries, and the answer the
    /// operation states for it.
    struct Refusal {
        case: String,
        program: String,
        project: String,
        opt_in: &'static str,
        status: u16,
        code: &'static str,
        sentence: &'static str,
    }
    let refusals = vec![
        Refusal {
            case: "the default project by its id".to_string(),
            program: program_id.to_string(),
            project: DEFAULT_PROJECT_ID.to_string(),
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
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
            opt_in: TRUSTED_ACCESS_OPT_IN_ENABLED,
            status: 400,
            code: "ValidationException",
            sentence: DEFAULT_PROJECT_SENTENCE,
        },
        Refusal {
            case: "an id no project of this account carries".to_string(),
            program: program_id.to_string(),
            project: "proj_notaprojectatallxyz".to_string(),
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            status: 404,
            code: "ResourceNotFoundException",
            sentence: PROJECT_NOT_FOUND_SENTENCE,
        },
        Refusal {
            case: "the ARN of a project this account holds in another Region".to_string(),
            program: program_id.to_string(),
            project: other_region_project.text("arn"),
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            status: 400,
            code: "ValidationException",
            sentence: FOREIGN_ARN_SENTENCE,
        },
        Refusal {
            case: "a project ARN of another account".to_string(),
            program: program_id.to_string(),
            project: format!("arn:aws:bedrock:{REGION}:999999999999:project/{project_id}"),
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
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
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            status: 400,
            code: "ValidationException",
            sentence: FOREIGN_ARN_SENTENCE,
        },
        Refusal {
            // `TrustedAccessProgramIdentifier`: "An ARN must use this request's AWS partition".
            case: "a program ARN of another partition".to_string(),
            program: format!("arn:aws-us-gov:bedrock::aws:trusted-access-program/{program_id}"),
            project: project_arn.clone(),
            opt_in: TRUSTED_ACCESS_OPT_IN_DISABLED,
            status: 400,
            code: "ValidationException",
            sentence: PROGRAM_IDENTIFIER_SENTENCE,
        },
        Refusal {
            case: "an archived project, which rejects all writes".to_string(),
            program: program_id.to_string(),
            project: archived_arn.clone(),
            opt_in: TRUSTED_ACCESS_OPT_IN_INHERIT,
            status: 400,
            code: "ValidationException",
            sentence: ARCHIVED_PROJECT_SENTENCE,
        },
    ];

    for refusal in refusals {
        let reply = write_enrollment(
            &emulator,
            &refusal.program,
            &refusal.project,
            refusal.opt_in,
        )
        .await;
        assert_refused(
            &refusal.case,
            &reply,
            refusal.status,
            refusal.code,
            refusal.sentence,
        );
    }

    // The archived project's stored setting is PRESERVED by the write it refused, and it stays
    // readable: "archived projects remain readable until they expire".
    let preserved = stored_row(&emulator, &archived_scope, program_id);
    assert_eq!(
        preserved.as_ref().map(|row| row.0.clone()),
        Some(TRUSTED_ACCESS_OPT_IN_DISABLED.to_string()),
        "case an archived project: the refused write must preserve the stored setting"
    );
    assert!(
        preserved
            .as_ref()
            .is_some_and(|row| same_instant(row.1, stored_at_seconds())),
        "case an archived project: the refused write must preserve the stored instant, got \
         {preserved:?}"
    );

    // Every refusal above read the request alone, so the active project of this account still
    // takes a write afterwards.
    let served = write_enrollment(
        &emulator,
        program_id,
        &project_arn,
        TRUSTED_ACCESS_OPT_IN_DISABLED,
    )
    .await;
    assert_stored(
        "after the refusals",
        &served,
        TRUSTED_ACCESS_OPT_IN_DISABLED,
    );
}

/// RULE: a write storing `enabled` is served only where an applicable approval reaches the scope,
/// "including when repeating an enabled setting"; `disabled` and `inherit` are stored whatever
/// the eligibility, and a refused write preserves the stored setting.
#[tokio::test]
async fn enabling_requires_an_applicable_approval() {
    let open_to_every_account = program_by_approval(true);
    let by_application = program_by_approval(false);
    let unpublished = program_outside_the_catalog();

    // (case, the program written, the preference written, the preference the row already holds,
    // whether the write is served)
    let rows: [(&str, &str, &str, Option<&str>, bool); 9] = [
        (
            "enabled for a program open to every account",
            open_to_every_account,
            TRUSTED_ACCESS_OPT_IN_ENABLED,
            None,
            true,
        ),
        (
            "enabled repeating a stored enabled setting, open to every account",
            open_to_every_account,
            TRUSTED_ACCESS_OPT_IN_ENABLED,
            Some(TRUSTED_ACCESS_OPT_IN_ENABLED),
            true,
        ),
        (
            "enabled for a program granted by application",
            by_application,
            TRUSTED_ACCESS_OPT_IN_ENABLED,
            None,
            false,
        ),
        (
            "enabled repeating a stored enabled setting, granted by application",
            by_application,
            TRUSTED_ACCESS_OPT_IN_ENABLED,
            Some(TRUSTED_ACCESS_OPT_IN_ENABLED),
            false,
        ),
        (
            "disabled for a program granted by application",
            by_application,
            TRUSTED_ACCESS_OPT_IN_DISABLED,
            None,
            true,
        ),
        (
            "inherit for a program granted by application",
            by_application,
            TRUSTED_ACCESS_OPT_IN_INHERIT,
            Some(TRUSTED_ACCESS_OPT_IN_DISABLED),
            true,
        ),
        (
            "enabled for a program the catalog does not publish",
            unpublished,
            TRUSTED_ACCESS_OPT_IN_ENABLED,
            None,
            false,
        ),
        (
            "disabled for a program the catalog does not publish",
            unpublished,
            TRUSTED_ACCESS_OPT_IN_DISABLED,
            None,
            true,
        ),
        (
            "inherit for a program the catalog does not publish",
            unpublished,
            TRUSTED_ACCESS_OPT_IN_INHERIT,
            None,
            true,
        ),
    ];

    for (case, program, written, held, served) in rows {
        let emulator = emulator();
        let (_, project_arn) = create_project(&emulator, "the suite's project").await;
        let scope = TrustedAccessEnrollmentScope::Project(project_arn.clone());
        if let Some(held) = held {
            seed_enrollment(&emulator, scope.clone(), program, held);
        }

        let reply = write_enrollment(&emulator, program, &project_arn, written).await;
        if served {
            assert_stored(case, &reply, written);
            assert_eq!(
                stored_row(&emulator, &scope, program).map(|row| row.0),
                Some(written.to_string()),
                "case {case}: expected the store to hold the written preference"
            );
        } else {
            // "Otherwise returns ConflictException and preserves the stored setting." The
            // sentence names the program the request carried and the scope it addressed.
            assert_refused(
                case,
                &reply,
                400,
                "ConflictException",
                &format!(
                    "No applicable approval for trusted access program {program} applies to this \
                     project."
                ),
            );
            assert_eq!(
                stored_row(&emulator, &scope, program).map(|row| row.0),
                held.map(ToString::to_string),
                "case {case}: the refused write must leave the stored setting as it was"
            );
        }
    }
}

/// RULE: one scope holds no more enrollment rows than this emulator's bound admits — a write that
/// would add one past it is refused, while a write that REPLACES a row the scope already holds is
/// served however full the scope is.
#[tokio::test]
async fn a_scope_holds_no_more_rows_than_the_bound_admits() {
    let emulator = emulator();
    let (_, project_arn) = create_project(&emulator, "the filled project").await;
    let scope = TrustedAccessEnrollmentScope::Project(project_arn.clone());

    // Fill the scope to the bound, which the write under test is what fills in anger; the rows
    // are seeded so the case stays a question about the bound rather than about the clock.
    let filled: Vec<String> = (0..MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE)
        .map(|ordinal| format!("zzz-bound-{ordinal}"))
        .collect();
    for program in &filled {
        seed_enrollment(
            &emulator,
            scope.clone(),
            program,
            TRUSTED_ACCESS_OPT_IN_DISABLED,
        );
    }

    // A write of a program the scope ALREADY holds replaces that row rather than adding one.
    let held = filled.first().expect("the bound admits at least one row");
    let replaced = write_enrollment(
        &emulator,
        held,
        &project_arn,
        TRUSTED_ACCESS_OPT_IN_INHERIT,
    )
    .await;
    assert_stored("a program the scope already holds", &replaced, TRUSTED_ACCESS_OPT_IN_INHERIT);

    // One the scope does not hold would be a further row, so it is refused.
    let refused = write_enrollment(
        &emulator,
        "zzz-bound-one-too-many",
        &project_arn,
        TRUSTED_ACCESS_OPT_IN_DISABLED,
    )
    .await;
    assert_refused(
        "a program past the bound",
        &refused,
        400,
        "ValidationException",
        &format!(
            "this scope already holds the maximum of \
             {MAX_TRUSTED_ACCESS_ENROLLMENTS_PER_SCOPE} trusted access program enrollment \
             settings"
        ),
    );
    assert_eq!(
        stored_row(&emulator, &scope, "zzz-bound-one-too-many"),
        None,
        "case a program past the bound: the refused write must store no row"
    );

    // And another scope is unaffected by the one that is full: the bound is per scope.
    let (_, other_arn) = create_project(&emulator, "another project").await;
    let other = write_enrollment(
        &emulator,
        "zzz-bound-one-too-many",
        &other_arn,
        TRUSTED_ACCESS_OPT_IN_DISABLED,
    )
    .await;
    assert_stored("another scope", &other, TRUSTED_ACCESS_OPT_IN_DISABLED);
}
