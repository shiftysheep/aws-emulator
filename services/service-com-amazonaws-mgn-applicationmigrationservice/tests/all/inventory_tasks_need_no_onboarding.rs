// SPDX-License-Identifier: CC0-1.0

//! The BULK migration-planning surface and the onboarding call it needs, end to end over
//! HTTP.
//!
//! THE RULE UNDER TEST: the account this emulator serves is one this service is initialized in
//! from the moment the store comes up, and an account a concluded `InitializeService` recorded is
//! one as well,
//! so every operation of the bulk surface whose model declares `UninitializedAccountException`
//! answers a request acting on it by the operation's
//! OWN contract — `CreateWave` mints its wave, `StartImport` starts the import of the object it
//! was pointed at, `StartExport` starts the export of the account's records, and the listings
//! answer their items list — while an
//! account this store holds no initialization of is refused, which is where the served account's
//! record taken back out leaves it.
//!
//! The rows differ along what the rule generalises over: WHICH gated entry point of the bulk
//! surface is called (a create, the two task starters, three listings), the FORM of the request
//! (members present or absent, a `clientToken`, tags, the destination key), WHICH answer the
//! operation owes it (a 201, the modelled 202 with a task, a 200 items list), HOW MANY records
//! the sheet an import places and WHETHER the account's initialization is recorded.
//!
//! What this suite adds to its siblings is the BULK surface read as one table:
//! `import_runs_without_onboarding.rs`
//! and `export_runs_without_onboarding.rs` drive one flow each in depth, and
//! `served_account_is_onboarded_without_a_call.rs` drives the
//! per-resource creates and listings. Every assertion goes through the router's `dispatch`, so
//! it exercises the
//! same restJson1 deserialize → handle → serialize path a client drives, and every record a task
//! placed or delivered is read back through this service's own listings and out of the object
//! store itself. The harness (`Imports`) is the one `inventory_import.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT};
use crate::inventory_export::{
    is_export_id, settled as export_settled, start_export, TEMPLATE_HEADER,
};
use crate::inventory_import::{by_name, counts, is_import_id, Imports, BUCKET, RUNNING_STATUSES};

/// The modelled refusal of an account this service holds no initialization of, the status the
/// model states for it (`smithy_query(query="operation",operation="CreateWave,StartImport,
/// StartExport")`: `UninitializedAccountException`, `httpError` 400) and the one sentence it
/// carries, which names no request value.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The key every row below stages its inventory sheet under. `.csv`, as the modelled `S3Key`
/// pattern (`^[^\x00]{1,1020}\.csv$`) requires of an import source.
const SHEET_KEY: &str = "inventory/first-call.csv";

/// The sheet staged under [`SHEET_KEY`], in the import template's own headings.
const SHEET: &str = "mgn:wave:name,mgn:app:name,mgn:app:description\n\
                     cutover-wave,billing,the billing application\n";

/// One gated call of the bulk surface: the case, the operation, the request and the status the
/// operation owes the account this emulator serves
/// (`smithy_query(query="operation",operation="CreateWave,StartImport,StartExport,ListImports,
/// ListExports,ListWaves")`: `http.code` 201, 202, 202, 200, 200, 200).
struct BulkCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    served_status: u16,
}

/// The gated calls of the bulk surface this suite spans: the wave create the plan starts from,
/// the two task starters in two request forms each, and the three listings that report what they
/// did — each well formed against a staged object and a held bucket, so the only thing that could
/// refuse one is the account precondition.
fn bulk_calls() -> Vec<BulkCall> {
    vec![
        BulkCall {
            case: "CreateWave, a name only",
            operation: "CreateWave",
            body: json!({"name": "cutover-wave"}),
            served_status: 201,
        },
        BulkCall {
            case: "CreateWave, a name, a description and tags",
            operation: "CreateWave",
            body: json!({
                "name": "wave two",
                "description": "the second wave",
                "tags": {"env": "dev"},
            }),
            served_status: 201,
        },
        BulkCall {
            case: "StartImport, the staged sheet and no optional members",
            operation: "StartImport",
            body: json!({"s3BucketSource": {"s3Bucket": BUCKET, "s3Key": SHEET_KEY}}),
            served_status: 202,
        },
        BulkCall {
            case: "StartImport, a clientToken and tags",
            operation: "StartImport",
            body: json!({
                "s3BucketSource": {"s3Bucket": BUCKET, "s3Key": SHEET_KEY},
                "clientToken": "the-very-first-call",
                "tags": {"team": "migration"},
            }),
            served_status: 202,
        },
        BulkCall {
            case: "StartExport, a destination key only",
            operation: "StartExport",
            body: json!({"s3Bucket": BUCKET, "s3Key": "exports/plan.csv"}),
            served_status: 202,
        },
        BulkCall {
            case: "StartExport, the caller's own account as the destination's owner",
            operation: "StartExport",
            body: json!({
                "s3Bucket": BUCKET,
                "s3Key": "exports/owned.csv",
                "s3BucketOwner": EMULATOR_ACCOUNT,
            }),
            served_status: 202,
        },
        BulkCall {
            case: "ListImports, no filters",
            operation: "ListImports",
            body: json!({}),
            served_status: 200,
        },
        BulkCall {
            case: "ListExports, a page size",
            operation: "ListExports",
            body: json!({"maxResults": 10}),
            served_status: 200,
        },
        BulkCall {
            case: "ListWaves, no filters",
            operation: "ListWaves",
            body: json!({}),
            served_status: 200,
        },
    ]
}

/// RULE: every gated entry point of the bulk surface answers the account whose initialization
/// this service holds a record of by the operation's own contract — the record being what decides
/// it — and answers the account refusal while it holds none: the served account comes up holding
/// one, the client's own call records it again, and taking it back out is what refuses the same
/// calls.
#[tokio::test]
async fn the_bulk_surface_serves_the_account_this_emulator_serves() {
    // (how the store stands, whether it holds the account's initialization)
    for (precondition, onboarded) in [
        ("a store nothing has been called on", true),
        ("the client's own onboarding call made", true),
        ("the account's record taken back out", false),
    ] {
        for call in bulk_calls() {
            // A fresh emulator per row: what answers the request is the initialization record
            // this row's precondition left in the store.
            let emulator = Imports::fresh().await;
            emulator.stage(SHEET_KEY, SHEET).await;
            if precondition != "a store nothing has been called on" {
                emulator.initialize().await;
            }
            if !onboarded {
                // A store comes up holding the served account's initialization, so a row about
                // an account holding none takes that record back out.
                emulator.withdraw_initialization();
            }

            let (status, answer) = emulator.call(call.operation, &call.body).await;
            if !onboarded {
                assert_eq!(
                    (status, error_code(&answer)),
                    (UNINITIALIZED_STATUS, UNINITIALIZED),
                    "case {:?} ({precondition}): an account holding no onboarding must be refused \
                     about the account, got {status} with {answer:?}",
                    call.case
                );
                assert_eq!(
                    answer["message"].as_str(),
                    Some(UNINITIALIZED_MESSAGE),
                    "case {:?} ({precondition}): expected this service's fixed sentence, got {:?}",
                    call.case,
                    answer["message"]
                );
                continue;
            }
            assert_eq!(
                status, call.served_status,
                "case {:?} ({precondition}): the onboarded account must be answered {}, got \
                 {status} with {answer:?}",
                call.case, call.served_status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} ({precondition}): an onboarded account must never be told it is \
                 uninitialized, got {answer:?}",
                call.case
            );
        }
    }
}

/// What one sheet places: the summary counts per part, the waves it must leave in the
/// account, and each application with its description and the name of the wave it sits in.
struct Placed {
    case: &'static str,
    sheet: &'static str,
    /// `(createdCount, modifiedCount)` per part.
    waves: (i64, i64),
    applications: (i64, i64),
    wave_names: Vec<&'static str>,
    applications_placed: Vec<(&'static str, Option<&'static str>, Option<&'static str>)>,
}

/// The sheets the import is driven with: they differ in which columns the sheet carries
/// and how many records each column places, so what is asserted is the contract rather than one
/// sheet's answer.
fn first_call_sheets() -> Vec<Placed> {
    vec![
        Placed {
            case: "the template's own headings, one row",
            sheet: SHEET,
            waves: (1, 0),
            applications: (1, 0),
            wave_names: vec!["cutover-wave"],
            applications_placed: vec![(
                "billing",
                Some("the billing application"),
                Some("cutover-wave"),
            )],
        },
        Placed {
            case: "a sheet naming waves only",
            sheet: "mgn:wave:name\nfirst-wave\nsecond-wave\n",
            waves: (2, 0),
            applications: (0, 0),
            wave_names: vec!["first-wave", "second-wave"],
            applications_placed: vec![],
        },
        Placed {
            case: "three rows across two waves",
            sheet: "mgn:wave:name,mgn:app:name,mgn:app:description\n\
                    cutover-wave,billing,the billing application\n\
                    cutover-wave,search,\n\
                    pilot-wave,reporting,reports\n",
            waves: (2, 0),
            applications: (3, 0),
            wave_names: vec!["cutover-wave", "pilot-wave"],
            applications_placed: vec![
                ("billing", Some("the billing application"), Some("cutover-wave")),
                ("search", None, Some("cutover-wave")),
                ("reporting", Some("reports"), Some("pilot-wave")),
            ],
        },
    ]
}

/// RULE: a bulk task an onboarded account is served is BACKED BY STATE — the import a
/// client starts places its sheet's rows in the account, settles `SUCCEEDED` with the
/// counts of what it placed, and the records it placed are the ones this service's own listings
/// report; the export that follows carries those same records out, settling `SUCCEEDED` with a
/// sheet in the object store that opens with the import template's header.
#[tokio::test]
async fn an_import_and_export_are_backed_by_state() {
    for Placed {
        case,
        sheet,
        waves: expected_waves,
        applications: expected_applications,
        wave_names,
        applications_placed,
    } in first_call_sheets()
    {
        // The client's own onboarding call, and the staging of the object: the import below is
        // the next call this client makes.
        let emulator = Imports::new().await;
        emulator.stage(SHEET_KEY, sheet).await;

        let (status, answer) = emulator.start(SHEET_KEY, json!({})).await;
        assert_eq!(
            status, 202,
            "case {case:?}: the import an onboarded account asked for must be started, got \
             {status} with {answer:?}"
        );
        let task = answer["importTask"].clone();
        let import_id = task["importID"].as_str().unwrap_or_default().to_string();
        assert!(
            is_import_id(&import_id),
            "case {case:?}: expected an importID matching ^import-[0-9a-zA-Z]{{17}}$, got \
             {import_id:?}"
        );
        assert!(
            RUNNING_STATUSES.contains(&task["status"].as_str().unwrap_or_default()),
            "case {case:?}: a task read straight after starting it is still running, got {:?}",
            task["status"]
        );

        let settled = emulator.settled(case, &import_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: an import whose sheet was served settles SUCCEEDED, got {settled:?}"
        );
        assert_eq!(
            (
                counts(&settled["summary"], "waves"),
                counts(&settled["summary"], "applications"),
            ),
            (expected_waves, expected_applications),
            "case {case:?}: expected the counts {:?}, got {settled:?}",
            (expected_waves, expected_applications)
        );

        // The records it placed are the ones this service's own listings report.
        let waves = emulator.waves().await;
        let names: Vec<&str> = waves
            .iter()
            .filter_map(|wave| wave["name"].as_str())
            .collect();
        assert_eq!(
            names, wave_names,
            "case {case:?}: expected the waves {wave_names:?}, got {names:?}"
        );
        let applications = emulator.applications().await;
        assert_eq!(
            applications.len(),
            applications_placed.len(),
            "case {case:?}: expected {} applications, got {applications:?}",
            applications_placed.len()
        );
        for (name, description, wave_name) in &applications_placed {
            let application = by_name(&applications, name).unwrap_or_else(|| {
                panic!("case {case:?}: the application {name:?} is not in {applications:?}")
            });
            let expected_wave_id = wave_name.and_then(|wave_name| {
                by_name(&waves, wave_name).and_then(|wave| wave["waveID"].as_str())
            });
            assert_eq!(
                (
                    application["description"].as_str(),
                    application["waveID"].as_str(),
                ),
                (*description, expected_wave_id),
                "case {case:?}: application {name:?} expected description {description:?} in wave \
                 {wave_name:?}, got {application:?}"
            );
        }

        // And the export carries those same records back out, on the same onboarded account.
        let export_key = "exports/first-call.csv";
        let (status, answer) = start_export(&emulator, export_key, json!({})).await;
        assert_eq!(
            status, 202,
            "case {case:?}: the export must be started too, got {status} with \
             {answer:?}"
        );
        let export_task = answer["exportTask"].clone();
        let export_id = export_task["exportID"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            is_export_id(&export_id),
            "case {case:?}: expected an exportID matching ^export-[0-9a-zA-Z]{{17}}$, got \
             {export_id:?}"
        );
        let settled_export = export_settled(&emulator, case, &export_id).await;
        assert_eq!(
            settled_export["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: an export the store took settles SUCCEEDED, got {settled_export:?}"
        );
        assert_eq!(
            (
                settled_export["summary"]["wavesCount"].as_i64(),
                settled_export["summary"]["applicationsCount"].as_i64(),
            ),
            (Some(expected_waves.0), Some(expected_applications.0)),
            "case {case:?}: the export must report the records the import placed, got \
             {settled_export:?}"
        );

        let (status, delivered) = emulator.object(export_key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the exported object must be served, got {status} with {delivered:?}"
        );
        let mut lines = delivered.lines().filter(|line| !line.is_empty());
        assert_eq!(
            lines.next(),
            Some(TEMPLATE_HEADER),
            "case {case:?}: the sheet opens with the template's header row, got {delivered:?}"
        );
        let rows: Vec<&str> = lines.collect();
        for wave_name in &wave_names {
            assert!(
                rows.iter().any(|row| row.contains(wave_name)),
                "case {case:?}: the exported sheet must carry the wave {wave_name:?}, got {rows:?}"
            );
        }
        for (name, _, _) in &applications_placed {
            assert!(
                rows.iter().any(|row| row.contains(name)),
                "case {case:?}: the exported sheet must carry the application {name:?}, got \
                 {rows:?}"
            );
        }
    }
}
