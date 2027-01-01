// SPDX-License-Identifier: CC0-1.0

//! The modelled REFUSALS of the inventory task starters, reached on a client's first request
//! after its onboarding call — nothing else called on the emulator ahead of it — end to end over
//! HTTP.
//!
//! THE RULE UNDER TEST: an account a concluded `InitializeService` recorded is one Application
//! Migration Service is
//! INITIALIZED in, so every operation whose model declares `UninitializedAccountException`
//! answers a request acting on that account by the operation's OWN contract from the client's
//! first call after it — its refusals included. For `StartExport` that own contract refuses a
//! destination
//! `s3Key` outside the model's `^[^\x00]{1,1020}\.csv$` pattern with the front end's
//! `BadRequestException` (HTTP 400, the fixed sentence `Invalid request body`) and records no
//! export, while a key inside the pattern starts the export; for `StartImport`, whose
//! `clientToken` is `@idempotencyToken`, a token replayed with a DIFFERENT source object is
//! refused `ConflictException` (HTTP 409) and starts nothing, while the token replayed unchanged
//! answers the FIRST import's id. Neither answer may be the account refusal.
//!
//! The rows differ along what the rule generalises over: WHICH task starter is called, HOW the
//! destination key falls outside or inside the modelled pattern (another suffix, the suffix in
//! another case, the suffix inside the key, an empty key, and each published length bound and one
//! past it), and WHICH argument a replayed idempotency token differs in.
//!
//! What this suite adds to its siblings: `inventory_export.rs` and `import_runs_without_onboarding.rs`
//! assert the same two refusals over longer sequences, and
//! `inventory_tasks_need_no_onboarding.rs` drives only the successes. The rows here make no call
//! but the onboarding ahead of the probe, which is the position every
//! client of this emulator starts its work in, so what they pin is that an operation's own
//! refusals are
//! reachable from a first request.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what a refusal did NOT write is
//! read back through this service's own store and out of the object store itself. The harness
//! (`Imports`, which mounts the object store beside this service on one engine) is the one
//! `inventory_import.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT};
use crate::inventory_export::{is_export_id, settled as export_settled, start_export};
use crate::inventory_import::{is_import_id, Imports, BUCKET};

/// The refusal a request acting on the account this emulator serves must never be answered with,
/// the status the model states for it
/// (`smithy_query(query="operation",operation="StartImport,StartExport")`:
/// `UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";

/// The code MGN's REST front end refuses a body failing the model's member value constraints
/// with, its status, and the one sentence it states the failure with (`src/service.rs` owns the
/// rule, `tests/all/request_body_validation.rs` states it).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_MESSAGE: &str = "Invalid request body";

/// The modelled refusal of an idempotent request whose arguments differ from the ones the token
/// was first used with, and its status
/// (`smithy_query(query="shape",shape="ConflictException")`: `errorKind` client, `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// AWS's fixed sentence for an idempotent request carrying arguments inconsistent with the ones
/// the token was first used with; it names no request value.
const INCONSISTENT_ARGUMENTS: &str = "Arguments on this idempotent request are inconsistent with \
                                      arguments used in previous request(s).";

/// The status the model states for a started task
/// (`smithy_query(query="operation",operation="StartImport,StartExport")`: `http.code` 202).
const STARTED_STATUS: u16 = 202;

/// The destination keys the model's `S3Key` pattern (`smithy_query(query="shape",shape="S3Key")`:
/// `^[^\x00]{1,1020}\.csv$`) rejects, each differing in HOW it falls outside the pattern — the
/// last row one character past the published maximum.
fn refused_keys() -> Vec<(&'static str, String)> {
    vec![
        (
            "a key naming another file type",
            "reports/inventory.txt".to_string(),
        ),
        (
            "the suffix in upper case, which the pattern does not match",
            "reports/inventory.CSV".to_string(),
        ),
        (
            "the suffix inside the key rather than ending it",
            "reports/inventory.csv.gz".to_string(),
        ),
        ("a key that is the suffix alone", ".csv".to_string()),
        ("an empty key", String::new()),
        (
            "one character past the modelled maximum before the suffix",
            format!("{}.csv", "x".repeat(1021)),
        ),
    ]
}

/// The destination keys it allows, at each published bound of the same pattern: the shortest key
/// it matches, a prefixed one, and one at the maximum length.
fn accepted_keys() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest key the pattern allows", "a.csv".to_string()),
        ("a prefixed key", "reports/inventory.csv".to_string()),
        (
            "a key at the modelled maximum before the suffix",
            format!("{}.csv", "x".repeat(1020)),
        ),
    ]
}

/// RULE: on a client's first request after its onboarding call, `StartExport` answers a
/// destination outside the
/// model's own key pattern with the front end's value refusal — never with the account
/// refusal — and records no export, while a destination inside the pattern starts the export
/// the first request asked for.
#[tokio::test]
async fn a_destination_outside_the_modeled_pattern_is_refused_on_a_first_request() {
    for (case, key) in refused_keys() {
        // A fresh emulator per row with nothing but the onboarding called on it, so the answer
        // below is the one a client's first request after that call gets.
        let emulator = Imports::fresh().await;
        emulator.initialize().await;

        let (status, answer) = start_export(&emulator, &key, json!({})).await;
        assert_eq!(
            (status, error_code(&answer)),
            (BAD_REQUEST_STATUS, BAD_REQUEST),
            "case {case:?}: a key outside the modelled pattern must be the value refusal on a \
             first request, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(BAD_REQUEST_MESSAGE),
            "case {case:?}: expected the front end's fixed sentence, got {:?}",
            answer["message"]
        );

        let state = emulator.store();
        let store = state.lock();
        assert!(
            store.exports_of(EMULATOR_ACCOUNT).is_empty(),
            "case {case:?}: a refused key records no export, got {:?}",
            store.exports_of(EMULATOR_ACCOUNT).len()
        );
    }

    for (case, key) in accepted_keys() {
        let emulator = Imports::fresh().await;
        emulator.initialize().await;

        let (status, answer) = start_export(&emulator, &key, json!({})).await;
        assert_eq!(
            status, STARTED_STATUS,
            "case {case:?}: a key inside the modelled pattern must start the export a first \
             request asked for, got {status} with {answer:?}"
        );
        assert_ne!(
            error_code(&answer),
            UNINITIALIZED,
            "case {case:?}: an onboarded account must never be told it is uninitialized, got \
             {answer:?}"
        );

        let task = answer["exportTask"].clone();
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        assert!(
            is_export_id(&export_id),
            "case {case:?}: expected an exportID matching ^export-[0-9a-zA-Z]{{17}}$, got \
             {export_id:?}"
        );
        assert_eq!(
            (task["s3Bucket"].as_str(), task["s3Key"].as_str()),
            (Some(BUCKET), Some(key.as_str())),
            "case {case:?}: the task must echo the destination it was pointed at, got {task:?}"
        );

        // And the export a first request started is backed by state: it settles, and the object
        // store that took its sheet serves the key it was pointed at.
        let settled_task = export_settled(&emulator, case, &export_id).await;
        assert_eq!(
            settled_task["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: an export the store took settles SUCCEEDED, got {settled_task:?}"
        );
        let (status, delivered) = emulator.object(&key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the exported object must be served, got {status} with {delivered:?}"
        );
    }
}

/// The sheet every object below is staged with, in the import template's own headings.
const SHEET: &str = "mgn:wave:name,mgn:app:name,mgn:app:description\n\
                     cutover-wave,billing,the billing application\n";

/// RULE: the `@idempotencyToken` contract is reachable from a client's first request after its
/// onboarding call — the
/// first `StartImport` is the import, the token replayed with a different source object is
/// refused the modelled conflict with AWS's fixed sentence and starts nothing, and the token
/// replayed unchanged answers the first import's id rather than minting a second one.
#[tokio::test]
async fn an_idempotency_token_holds_from_a_clients_first_request() {
    const FIRST_KEY: &str = "plan/first.csv";
    const TOKEN: &str = "an-idempotency-token";

    for (case, key) in [
        ("the token replayed for another object", "plan/second.csv"),
        (
            "the token replayed for an object under another prefix",
            "inventory/2026/plan.csv",
        ),
    ] {
        // A fresh emulator per row with nothing but the onboarding called on it: the import
        // below is the client's first request after that call.
        let emulator = Imports::fresh().await;
        emulator.initialize().await;
        emulator.stage(FIRST_KEY, SHEET).await;
        emulator.stage(key, SHEET).await;

        let (status, answer) = emulator
            .start(FIRST_KEY, json!({"clientToken": TOKEN}))
            .await;
        assert_eq!(
            status, STARTED_STATUS,
            "case {case:?}: a client's first request must start the import, got {status} with \
             {answer:?}"
        );
        assert_ne!(
            error_code(&answer),
            UNINITIALIZED,
            "case {case:?}: an onboarded account must never be told it is uninitialized, got \
             {answer:?}"
        );
        let import_id = answer["importTask"]["importID"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            is_import_id(&import_id),
            "case {case:?}: expected an importID matching ^import-[0-9a-zA-Z]{{17}}$, got \
             {import_id:?}"
        );

        let (status, refused) = emulator.start(key, json!({"clientToken": TOKEN})).await;
        assert_eq!(
            (status, error_code(&refused)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: a token replayed for another source must be the modelled conflict, \
             got {status} with {refused:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(INCONSISTENT_ARGUMENTS),
            "case {case:?}: expected AWS's fixed sentence, got {:?}",
            refused["message"]
        );
        let listed = emulator.list_imports(&json!({})).await;
        assert_eq!(
            listed["items"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: a refused replay starts no import, got {listed:?}"
        );

        let (status, replayed) = emulator
            .start(FIRST_KEY, json!({"clientToken": TOKEN}))
            .await;
        assert_eq!(
            (status, replayed["importTask"]["importID"].as_str()),
            (STARTED_STATUS, Some(import_id.as_str())),
            "case {case:?}: the token replayed unchanged must answer the first import, got \
             {status} with {replayed:?}"
        );
        let listed = emulator.list_imports(&json!({})).await;
        assert_eq!(
            listed["items"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: an unchanged replay mints no second import, got {listed:?}"
        );

        // And the import a first request started is backed by state: it settles reporting what
        // its sheet placed, and the records are the ones this service's own listings report.
        let settled = emulator.settled(case, &import_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: an import whose sheet was served settles SUCCEEDED, got {settled:?}"
        );
        let waves = names(&emulator.waves().await);
        assert_eq!(
            waves,
            vec!["cutover-wave".to_string()],
            "case {case:?}: the import must place the wave its sheet names, got {waves:?}"
        );
        let applications = names(&emulator.applications().await);
        assert_eq!(
            applications,
            vec!["billing".to_string()],
            "case {case:?}: the import must place the application its sheet names, got \
             {applications:?}"
        );
    }
}

/// The names the records of a listing carry, in the order it reported them.
fn names(records: &[Value]) -> Vec<String> {
    records
        .iter()
        .filter_map(|record| record["name"].as_str().map(ToString::to_string))
        .collect()
}
