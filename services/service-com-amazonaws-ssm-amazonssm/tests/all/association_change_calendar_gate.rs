// SPDX-License-Identifier: CC0-1.0

//! The CHANGE CALENDAR an association is gated under, end to end: what naming one costs at
//! the write, and what a CLOSED one does to the run.
//!
//! RULE 1: **`CalendarNames` names "the Change Calendar type documents your associations are
//! gated under", so every entry an `UpdateAssociation` supplies has to resolve to a Change
//! Calendar document of that endpoint. One that resolves to nothing — a name no document is
//! held under, or a document of another type — is refused (HTTP 400) with the calendar read's
//! own miss, and the refusal costs the association nothing: it keeps the version, and the
//! gates, it already had.**
//!
//! RULE 2: **"an OPEN calendar indicates that actions are allowed to proceed"
//! (`GetCalendarStateResponse$State`), so the gate is evaluated when State Manager comes to
//! dispatch the run: an association gated under a CLOSED calendar records the execution it did
//! NOT perform — `Skipped` / `ChangeCalendarStateClosed` — while the same association under an
//! OPEN calendar runs and reads `Success`.**
//!
//! Why it matters: a change-calendar freeze is how an account blocks automation during a
//! change window. A typo'd calendar persisted as a real gate leaves the association reporting
//! itself gated by nothing, and an association that runs inside the freeze cannot be told from
//! one that was skipped.
//!
//! Every case goes through the front door (`AmazonSSM.<Operation>` over `awsJson1_1`): each
//! calendar is written by `CreateDocument` and each association by `CreateAssociation`, so
//! nothing here reads or plants a record in the store.
//!
//! The rows differ along what the rules generalise over: WHAT the entry names (a name nothing
//! is held under, a document of another type, a calendar by name, a calendar by ARN), WHERE in
//! the list it sits, and WHICH state the gating calendar is in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_calendar_state::{calendar, create_calendar, DEFAULT_CLOSED, DEFAULT_OPEN};
use crate::state_manager_associations::{call, created, described, error_code, service, AGENT};

/// The account every ARN below carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request of this suite signs for, which is the one the shared harness
/// signs for.
const REGION: &str = "us-west-2";

/// The sentence a `CalendarNames` entry that names no Change Calendar document is refused
/// with: the calendar read's own miss around that name, inside the envelope this service
/// appends to a refusal it words itself. The request id inside it is minted per call, so a
/// case reads the fixed halves around it.
fn absent_calendar_halves(name: &str) -> (String, String) {
    (
        format!("The specified Change Calendar Document '{name}' does not exist. (Service: AmazonSSM; Status Code: 400; Error Code: InvalidDocument; Request ID: "),
        "; Proxy: null)".to_string(),
    )
}

/// An association of the published agent-update document, created with no gate at all, and
/// the id it is held under.
async fn association_without_a_gate(router: &MultiServiceRouter, case: &str) -> String {
    let description = created(router, case, &json!({ "Name": AGENT })).await;
    description["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create reports the association's id"))
        .to_string()
}

/// `UpdateAssociation` of `association_id` naming `calendars` as its gates.
async fn update_gates(
    router: &MultiServiceRouter,
    association_id: &str,
    calendars: &[String],
) -> (u16, Value) {
    call(
        router,
        "UpdateAssociation",
        &json!({ "AssociationId": association_id, "CalendarNames": calendars }),
    )
    .await
}

/// RULE 1: every `CalendarNames` entry an update supplies has to name a Change Calendar
/// document, and one that does not costs the association neither a version nor a gate.
#[tokio::test]
async fn an_update_takes_only_a_calendar_that_exists() {
    let (router, _engine) = service();
    let case = "the calendar-gate rows";
    create_calendar(
        &router,
        case,
        "freeze-window",
        &calendar(DEFAULT_OPEN, &[]),
    )
    .await;
    // A document of ANOTHER type, which holds no calendar entry at all.
    let (status, body) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": "not-a-calendar",
            "Content": "{\"schemaVersion\":\"2.2\",\"mainSteps\":[]}",
            "DocumentType": "Command",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the non-calendar document must be created, got {status} with {body}"
    );

    // (case, the gates the update names, the entry it must be refused for, or None when it
    // must be served)
    let rows: Vec<(&str, Vec<String>, Option<String>)> = vec![
        (
            "a name no document is held under",
            vec!["never-created".to_string()],
            Some("never-created".to_string()),
        ),
        (
            "a document of another type",
            vec!["not-a-calendar".to_string()],
            Some("not-a-calendar".to_string()),
        ),
        (
            "an absent entry behind a calendar that exists",
            vec!["freeze-window".to_string(), "also-never-created".to_string()],
            Some("also-never-created".to_string()),
        ),
        (
            "a calendar that exists",
            vec!["freeze-window".to_string()],
            None,
        ),
        (
            "the same calendar by its ARN",
            vec![format!(
                "arn:aws:ssm:{REGION}:{ACCOUNT}:document/freeze-window"
            )],
            None,
        ),
    ];

    for (row, calendars, refused_for) in rows {
        // Each row updates an association of its own, so one row's version cannot explain
        // another's.
        let association_id = association_without_a_gate(&router, row).await;
        let (status, body) = update_gates(&router, &association_id, &calendars).await;

        let held = described(&router, row, &json!({ "AssociationId": association_id })).await;
        match refused_for {
            Some(name) => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ValidationException"),
                    "case {row:?}: expected the update to be refused, got {status} with {body}"
                );
                let (opens, closes) = absent_calendar_halves(&name);
                let message = body["message"]
                    .as_str()
                    .or_else(|| body["Message"].as_str())
                    .unwrap_or_default();
                assert!(
                    message.starts_with(&opens) && message.ends_with(&closes),
                    "case {row:?}: expected the refusal to state {opens:?} … {closes:?}, got \
                     {message:?}"
                );
                // The refused update minted no version and stored no gate.
                assert_eq!(
                    (
                        held["AssociationVersion"].as_str(),
                        held.get("CalendarNames").cloned()
                    ),
                    (Some("1"), None),
                    "case {row:?}: expected the association to keep version 1 with no gate, \
                     got {held}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {row:?}: expected the update to be served, got {status} with {body}"
                );
                assert_eq!(
                    (
                        held["AssociationVersion"].as_str(),
                        held["CalendarNames"].clone()
                    ),
                    (Some("2"), json!(calendars)),
                    "case {row:?}: expected the gates the update named to be in force at \
                     version 2, got {held}"
                );
            }
        }
    }
}

/// RULE 1, the bound on it: a gate list is read again on every run State Manager dispatches, so
/// a write holds it to the number of calendars ONE read of this service may name — this
/// emulator's own bound (`state::change_calendar::MAX_CALENDARS_PER_READ`), the same one
/// `GetCalendarState` holds a request to.
///
/// The rows differ along the length of the list: the bound itself, and one entry past it.
#[tokio::test]
async fn an_update_takes_at_most_as_many_gates_as_one_read_may_name() {
    let (router, _engine) = service();
    let case = "the gate-count rows";
    create_calendar(&router, case, "counted-calendar", &calendar(DEFAULT_OPEN, &[])).await;
    let most = service_com_amazonaws_ssm_amazonssm::state::change_calendar::MAX_CALENDARS_PER_READ;

    // (case, how many gates the update names, whether it is served)
    for (row, gates, served) in [
        ("as many gates as one read may name", most, true),
        ("one gate past that bound", most + 1, false),
    ] {
        let association_id = association_without_a_gate(&router, row).await;
        let named: Vec<String> = (0..gates).map(|_| "counted-calendar".to_string()).collect();
        let (status, body) = update_gates(&router, &association_id, &named).await;
        let held = described(&router, row, &json!({ "AssociationId": association_id })).await;
        if served {
            assert_eq!(
                (status, held["AssociationVersion"].as_str()),
                (200, Some("2")),
                "case {row:?}: expected {gates} gates to be taken, got {status} with {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str(), held["AssociationVersion"].as_str()),
                (400, "ValidationException", Some("1")),
                "case {row:?}: expected {gates} gates to be refused with the association \
                 unchanged, got {status} with {body}"
            );
        }
    }
}

/// The `(Status, DetailedStatus)` the association's one execution reports.
async fn execution_of(router: &MultiServiceRouter, case: &str, association_id: &str) -> (String, String) {
    let (status, body) = call(
        router,
        "DescribeAssociationExecutions",
        &json!({ "AssociationId": association_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the executions of {association_id} must be served, got {status} with \
         {body}"
    );
    let executions = body["AssociationExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        executions.len(),
        1,
        "case {case:?}: expected the create's one execution, got {body}"
    );
    (
        executions[0]["Status"].as_str().unwrap_or("<unset>").to_string(),
        executions[0]["DetailedStatus"]
            .as_str()
            .unwrap_or("<unset>")
            .to_string(),
    )
}

/// RULE 2: the state of the calendars an association is gated under decides whether its run is
/// performed at all.
#[tokio::test]
async fn a_closed_calendar_skips_the_run_it_gates() {
    let (router, _engine) = service();
    let case = "the gated-run rows";
    // A calendar with no events is in its default state at every instant, so neither row
    // depends on how fast the host runs.
    create_calendar(&router, case, "closed-calendar", &calendar(DEFAULT_CLOSED, &[])).await;
    create_calendar(&router, case, "open-calendar", &calendar(DEFAULT_OPEN, &[])).await;

    // (case, the gates the create names, what its execution reports)
    let rows: Vec<(&str, Vec<&str>, (&str, &str))> = vec![
        (
            "no gate at all",
            Vec::new(),
            ("Success", "Success"),
        ),
        (
            "an open calendar",
            vec!["open-calendar"],
            ("Success", "Success"),
        ),
        (
            "a closed calendar",
            vec!["closed-calendar"],
            ("Skipped", "ChangeCalendarStateClosed"),
        ),
        (
            // "the command returns the status of OPEN only if all calendars in the request
            // are open", so one closed calendar beside an open one closes the gate.
            "an open calendar beside a closed one",
            vec!["open-calendar", "closed-calendar"],
            ("Skipped", "ChangeCalendarStateClosed"),
        ),
    ];

    for (row, calendars, (reaches, detailed)) in rows {
        let mut body = json!({ "Name": AGENT });
        if !calendars.is_empty() {
            body["CalendarNames"] = json!(calendars);
        }
        let description = created(&router, row, &body).await;
        let association_id = description["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {row:?}: a create reports the association's id"))
            .to_string();
        assert_eq!(
            execution_of(&router, row, &association_id).await,
            (reaches.to_string(), detailed.to_string()),
            "case {row:?}: expected the execution the create dispatched to report what the \
             calendars it is gated under allow"
        );
    }
}
