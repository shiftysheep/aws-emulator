// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateExport` and for the password that protects an export's
//! zip archive.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket — the modelled operations and the archive's own pre-signed address alike — so
//! the routing, the error envelopes and the bytes are exercised exactly as a client sees
//! them. The harness, the bot, the locales and the fetch of an announced address are the
//! other suites', reused rather than copied.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one case:
//!
//! * the password in force on an export protects the archive served at the address
//!   `DescribeExport` announces — "updates the password used to protect an export zip
//!   archive … This is the archive that is available at the pre-signed S3 URL provided by the
//!   DescribeExport operation" — so a client needs that password to read any entry of it, and
//!   a call that supplies NONE leaves the plain archive served again; whichever way round,
//!   the archive holds the same definition files, because the password protects the snapshot
//!   the job assembled rather than replacing it — the protected copy being that whole archive
//!   placed inside a directory named after the job that assembled it;
//! * the call reports the stored job back — what it exports, the format, the status and the
//!   instant it was created — and a later read agrees with it;
//! * an `exportId` naming no job this store holds is refused with the sentence this service
//!   states for a resource it does not hold, and protects nothing;
//! * a `filePassword` outside the modelled `@length(1..1024)` is refused at the boundary and
//!   the archive is served exactly as it was.
//!
//! The rows differ in how the password came to be in force (supplied by the create, put in
//! force by an update, replaced by a second update, taken off again) and in the shape and
//! length of the password itself, including both published bounds of the modelled shape.

use std::io::Cursor;

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, seconds, text};
use crate::export_archive::{archive_entries, fetch};
use crate::exports::{export_body, export_uri, exportable_bot, settled_export};

/// The locale the exported bot is defined in.
const LOCALE: &str = "en_US";

/// `CreateExport`'s URI (`PUT /exports`).
const EXPORTS_URI: &str = "/exports";

/// One row of the password table.
struct Row {
    case: &'static str,
    /// The `filePassword` the create carried, if any.
    created_with: Option<String>,
    /// The `UpdateExport` calls made once the archive was ready, in order — each the
    /// `filePassword` it carried, or `None` for a call that carries none.
    updates: Vec<Option<String>>,
    /// The password a download needs afterwards, or `None` when the archive is plain.
    reads_with: Option<String>,
}

/// A password of `length` characters that satisfies the modelled shape (`@length(1..1024)`,
/// `smithy_query(query="shape",shape="ImportExportFilePassword")`).
fn password_of_length(length: usize) -> String {
    "p".repeat(length)
}

/// `UpdateExport`'s URI: `PUT /exports/{exportId}`.
fn update_uri(export_id: &str) -> String {
    export_uri(export_id)
}

/// Put `file_password` in force on one export and answer the response.
async fn update_export(
    router: &MultiServiceRouter,
    export_id: &str,
    file_password: Option<&str>,
) -> (u16, Value) {
    let body = match file_password {
        Some(password) => json!({ "filePassword": password }),
        None => json!({}),
    };
    call(router, "PUT", &update_uri(export_id), Some(body)).await
}

/// Download the archive of a completed export and answer its bytes.
async fn archive_of(router: &MultiServiceRouter, case: &str, described: &Value) -> Vec<u8> {
    let url = text(described, "downloadUrl");
    assert!(
        url.starts_with("https://"),
        "case {case:?}: a completed export must announce an address for its archive, got \
         {described:?}"
    );
    let fetched = fetch(router, &url).await;
    assert_eq!(
        (fetched.status, fetched.media_type.as_str()),
        (200, state::EXPORT_ARCHIVE_MEDIA_TYPE),
        "case {case:?}: expected the archive at {url:?}, got {} {:?}",
        fetched.status,
        String::from_utf8_lossy(&fetched.body)
    );
    fetched.body
}

/// Every entry of an archive as `(path, text)`, read with `password` where one is in force —
/// the archive-reading the suite over the archive itself does, in the order the paths sort so
/// two archives of one tree compare.
fn entries(case: &str, bytes: &[u8], password: Option<&str>) -> Vec<(String, String)> {
    let mut read = archive_entries(case, bytes, password);
    read.sort();
    read
}

/// Whether every entry of `bytes` can be read WITHOUT a password: what a client that was
/// given no password sees.
fn readable_unprotected(bytes: &[u8]) -> bool {
    let Ok(mut archive) = ::zip::ZipArchive::new(Cursor::new(bytes.to_vec())) else {
        return false;
    };
    let count = archive.len();
    (0..count).all(|index| {
        archive
            .by_index(index)
            .is_ok_and(|mut entry| ::std::io::copy(&mut entry, &mut ::std::io::sink()).is_ok())
    })
}

/// The `resourceSpecification` of every export this suite creates.
fn specification(bot_id: &str) -> Value {
    json!({ "botExportSpecification": { "botId": bot_id, "botVersion": "DRAFT" } })
}

#[tokio::test]
async fn the_password_in_force_protects_the_archive_the_download_serves() {
    let router = emulator();
    let (bot_id, _) = exportable_bot(&router, "ExportPasswordBot", &[LOCALE]).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "no password at all",
            created_with: None,
            updates: Vec::new(),
            reads_with: None,
        },
        Row {
            case: "a password the create supplied",
            created_with: Some("created-with-this".to_string()),
            updates: Vec::new(),
            reads_with: Some("created-with-this".to_string()),
        },
        Row {
            case: "a password an update put in force on an unprotected archive",
            created_with: None,
            updates: vec![Some("updated-to-this".to_string())],
            reads_with: Some("updated-to-this".to_string()),
        },
        Row {
            case: "a password a second update replaced",
            created_with: Some("the-first-one".to_string()),
            updates: vec![
                Some("the-second-one".to_string()),
                Some(password_of_length(1024)),
            ],
            reads_with: Some(password_of_length(1024)),
        },
        Row {
            case: "a password of the published minimum length",
            created_with: None,
            updates: vec![Some(password_of_length(1))],
            reads_with: Some(password_of_length(1)),
        },
        Row {
            case: "a password an update with none took off again",
            created_with: Some("taken-off-again".to_string()),
            updates: vec![None],
            reads_with: None,
        },
    ];

    // Every job is submitted first, so the span the clock owes each one runs alongside the
    // others rather than one after another.
    let mut submitted: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let extra = match &row.created_with {
            Some(password) => json!({ "filePassword": password }),
            None => json!({}),
        };
        let request = export_body(
            specification(&bot_id),
            state::EXPORT_FILE_FORMAT_LEX_JSON,
            extra,
        );
        let (status, created) = call(&router, "PUT", EXPORTS_URI, Some(request)).await;
        assert_eq!(
            status, 202,
            "case {:?}: expected CreateExport to answer 202, got {status} {created:?}",
            row.case
        );
        submitted.push((row, text(&created, "exportId")));
    }

    // The definition files the archive holds, read off the one job that carries no password
    // at all: the rows are asserted against these, so what a password protects is the same
    // archive rather than another one.
    let plain_row = &rows[0];
    let plain = settled_export(&router, plain_row.case, &submitted[0].1).await;
    let expected = entries(
        plain_row.case,
        &archive_of(&router, plain_row.case, &plain).await,
        None,
    );
    assert!(
        !expected.is_empty(),
        "the reference archive must hold the exported definition files"
    );

    for (row, export_id) in &submitted {
        let case = row.case;
        let described = settled_export(&router, case, export_id).await;

        for password in &row.updates {
            let (status, updated) = update_export(&router, export_id, password.as_deref()).await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected UpdateExport to answer 202, got {status} {updated:?}"
            );
            assert_eq!(
                (
                    text(&updated, "exportId"),
                    member(&updated, "resourceSpecification"),
                    text(&updated, "fileFormat"),
                    text(&updated, "exportStatus"),
                ),
                (
                    export_id.clone(),
                    specification(&bot_id),
                    state::EXPORT_FILE_FORMAT_LEX_JSON.to_string(),
                    state::EXPORT_STATUS_COMPLETED.to_string(),
                ),
                "case {case:?}: UpdateExport must report the stored job back, got {updated:?}"
            );
            assert!(
                (seconds(&updated, "creationDateTime") - seconds(&described, "creationDateTime"))
                    .abs()
                    < 1e-3,
                "case {case:?}: the job keeps the instant it was created at, got {updated:?}"
            );
            assert!(
                seconds(&updated, "lastUpdatedDateTime")
                    >= seconds(&updated, "creationDateTime"),
                "case {case:?}: lastUpdatedDateTime must not precede creationDateTime, got \
                 {updated:?}"
            );
        }

        // The job still exports what it was created for, whatever the password did.
        let (status, read_back) = call(&router, "GET", &export_uri(export_id), None).await;
        assert_eq!(
            (status, member(&read_back, "resourceSpecification")),
            (200, specification(&bot_id)),
            "case {case:?}: a read must agree with the update, got {status} {read_back:?}"
        );

        let archive = archive_of(&router, case, &read_back).await;
        assert_eq!(
            readable_unprotected(&archive),
            row.reads_with.is_none(),
            "case {case:?}: an archive must need a password exactly when one is in force"
        );
        // A protected archive is that same tree placed inside one directory of its own,
        // named after the job that assembled it; an unprotected one is the tree itself.
        let read = entries(case, &archive, row.reads_with.as_deref());
        let held: Vec<(String, String)> = match row.reads_with {
            Some(_) => read
                .into_iter()
                .map(|(path, document)| {
                    let (root, under) = path.split_once('/').unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: every entry of a protected archive sits in its \
                             directory, got {path:?}"
                        )
                    });
                    assert_eq!(
                        root,
                        export_id.as_str(),
                        "case {case:?}: the protected archive's directory must be named after \
                         the job, got {path:?}"
                    );
                    (under.to_string(), document)
                })
                .collect(),
            None => read,
        };
        assert_eq!(
            held, expected,
            "case {case:?}: the archive must hold the same definition files whether or not a \
             password protects it"
        );
    }
}

#[tokio::test]
async fn an_update_of_an_export_this_store_does_not_hold_protects_nothing() {
    let router = emulator();
    let (bot_id, _) = exportable_bot(&router, "ExportPasswordMissingBot", &[LOCALE]).await;
    let (status, created) = call(
        &router,
        "PUT",
        EXPORTS_URI,
        Some(export_body(
            specification(&bot_id),
            state::EXPORT_FILE_FORMAT_LEX_JSON,
            json!({}),
        )),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateExport: expected 202, got {status} {created:?}"
    );
    let export_id = text(&created, "exportId");

    // The rows differ in why the id names no stored export: one was never minted, one is the
    // bot's own id — of the same modelled shape, but not an export's — and one names a job a
    // delete removed.
    let (status, deleted) = call(
        &router,
        "DELETE",
        &export_uri(&export_id),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "setup DeleteExport: expected 202, got {status} {deleted:?}"
    );
    for (case, id) in [
        ("an exportId that was never minted", "Zq7Lm4Xb2P"),
        ("an id of the same shape naming a bot", bot_id.as_str()),
        ("an exportId a delete removed", export_id.as_str()),
    ] {
        let (status, refused) = update_export(&router, id, Some("a-password")).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (
                404,
                "ResourceNotFoundException",
                state::RESOURCE_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: expected the service's not-found refusal, got {status} {refused:?}"
        );
    }
}

#[tokio::test]
async fn a_file_password_outside_the_modelled_length_is_refused() {
    let router = emulator();
    let (bot_id, _) = exportable_bot(&router, "ExportPasswordLengthBot", &[LOCALE]).await;
    let (status, created) = call(
        &router,
        "PUT",
        EXPORTS_URI,
        Some(export_body(
            specification(&bot_id),
            state::EXPORT_FILE_FORMAT_LEX_JSON,
            json!({}),
        )),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup CreateExport: expected 202, got {status} {created:?}"
    );
    let export_id = text(&created, "exportId");
    let ready = settled_export(&router, "the unprotected job", &export_id).await;

    // The rows are the values outside the modelled `@length(1..1024)`: an empty password and
    // one character past the maximum.
    for (case, password) in [
        ("an empty password", String::new()),
        ("a password past the maximum length", password_of_length(1025)),
    ] {
        let (status, refused) = update_export(&router, &export_id, Some(&password)).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException"),
            "case {case:?}: expected the boundary refusal, got {status} {refused:?}"
        );
        assert!(
            text(&refused, "message").contains("filePassword"),
            "case {case:?}: the refusal must name the member to fix, got {refused:?}"
        );
    }

    // Nothing was put in force: the archive is served exactly as it was.
    let archive = archive_of(&router, "after the refusals", &ready).await;
    assert!(
        readable_unprotected(&archive),
        "a refused password must leave the archive unprotected"
    );
}
