// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ONE entry that makes a downloaded archive a Lex V2 export
//! archive: the `manifest.json` it describes itself with.
//!
//! RULE: an export archive self-describes at its OWN ROOT — exactly one root entry named
//! `manifest.json`, stating the export's file format and the kind of resource exported —
//! and the per-resource definition documents sit beside it, under a directory named after
//! the bot the definition was taken from, every variable segment of their paths read from
//! the exported bot's stored state.
//!
//! The rule is asserted over a TABLE of exports that differ in the kind of resource
//! exported, in the bot version it is taken from, in which locale it names and in what that
//! locale holds. The harness, the bot and the intents are the other suites', reused rather
//! than copied.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, member, text};
use crate::export_archive::{archive_entries, fetch};
use crate::exports::{export_body, exportable_bot, settled_export};
use crate::intents_and_builds::{create_intent, intent_body};

/// `CreateExport`'s URI (`PUT /exports`).
const EXPORTS_URI: &str = "/exports";

/// The locale the exported bot takes its numbered version from, and the intent created in
/// it: the locale id and the intent name are both path segments of the archive's tree, so
/// the rows below differ in them.
const FIRST_LOCALE: &str = "en_US";

/// See [`FIRST_LOCALE`] — a second locale, carrying an intent of its own under a different
/// name.
const SECOND_LOCALE: &str = "de_DE";

/// The intent created in [`FIRST_LOCALE`].
const FIRST_INTENT: &str = "ReturnItem";

/// The intent created in [`SECOND_LOCALE`].
const SECOND_INTENT: &str = "BestellungAufgeben";

/// One row of the table: what is exported, and the documented paths the archive must carry
/// beside its root manifest.
struct Row {
    case: &'static str,
    /// The `resourceSpecification` of the `CreateExport` request.
    specification: Value,
    /// The `fileFormat` asked for, which the manifest states back.
    file_format: &'static str,
    /// The kind of resource exported, as the `ExportResourceType` filter names it — the
    /// manifest states the export format's own spelling of it.
    resource_type: &'static str,
    /// Paths the archive must carry, relative to the directory named after the bot.
    documented: Vec<String>,
    /// Paths the archive must NOT carry, relative to that same directory.
    absent: Vec<String>,
}

/// The documented path of one locale's own definition document.
fn locale_document(locale_id: &str) -> String {
    format!(
        "{}/{locale_id}/{}",
        state::BOT_LOCALES_DIRECTORY,
        state::BOT_LOCALE_DEFINITION_FILE
    )
}

/// The documented path of one intent's definition document, under the locale it is defined
/// in.
fn intent_document(locale_id: &str, intent_name: &str) -> String {
    format!(
        "{}/{locale_id}/{}/{intent_name}/{}",
        state::BOT_LOCALES_DIRECTORY,
        state::INTENTS_DIRECTORY,
        state::INTENT_DEFINITION_FILE
    )
}

/// The table every assertion runs over.
fn rows(bot_id: &str, numbered_version: &str) -> Vec<Row> {
    vec![
        Row {
            case: "a whole bot at its draft version",
            specification: json!({
                "botExportSpecification": { "botId": bot_id, "botVersion": "DRAFT" },
            }),
            file_format: state::EXPORT_FILE_FORMAT_LEX_JSON,
            resource_type: state::EXPORT_RESOURCE_TYPE_BOT,
            documented: vec![
                state::BOT_DEFINITION_FILE.to_string(),
                locale_document(FIRST_LOCALE),
                locale_document(SECOND_LOCALE),
                intent_document(FIRST_LOCALE, FIRST_INTENT),
                intent_document(SECOND_LOCALE, SECOND_INTENT),
            ],
            absent: Vec::new(),
        },
        Row {
            case: "a whole bot at a numbered version",
            specification: json!({
                "botExportSpecification": { "botId": bot_id, "botVersion": numbered_version },
            }),
            file_format: state::EXPORT_FILE_FORMAT_LEX_JSON,
            resource_type: state::EXPORT_RESOURCE_TYPE_BOT,
            documented: vec![state::BOT_DEFINITION_FILE.to_string()],
            absent: Vec::new(),
        },
        Row {
            case: "one locale of the draft version",
            specification: json!({
                "botLocaleExportSpecification": {
                    "botId": bot_id,
                    "botVersion": "DRAFT",
                    "localeId": FIRST_LOCALE,
                },
            }),
            file_format: state::EXPORT_FILE_FORMAT_LEX_JSON,
            resource_type: state::EXPORT_RESOURCE_TYPE_BOT_LOCALE,
            documented: vec![
                locale_document(FIRST_LOCALE),
                intent_document(FIRST_LOCALE, FIRST_INTENT),
            ],
            // An export of ONE locale carries neither the bot's own definition nor the
            // other locale of the same version.
            absent: vec![
                state::BOT_DEFINITION_FILE.to_string(),
                locale_document(SECOND_LOCALE),
            ],
        },
        Row {
            case: "the other locale of the same version",
            specification: json!({
                "botLocaleExportSpecification": {
                    "botId": bot_id,
                    "botVersion": "DRAFT",
                    "localeId": SECOND_LOCALE,
                },
            }),
            file_format: state::EXPORT_FILE_FORMAT_LEX_JSON,
            resource_type: state::EXPORT_RESOURCE_TYPE_BOT_LOCALE,
            documented: vec![
                locale_document(SECOND_LOCALE),
                intent_document(SECOND_LOCALE, SECOND_INTENT),
            ],
            absent: vec![
                state::BOT_DEFINITION_FILE.to_string(),
                locale_document(FIRST_LOCALE),
            ],
        },
    ]
}

/// Download the archive a completed export announces, and answer every entry of it as
/// `(path, text)`.
async fn archive_of(router: &MultiServiceRouter, case: &str, described: &Value) -> Vec<(String, String)> {
    let url = text(described, "downloadUrl");
    assert!(
        !url.is_empty(),
        "case {case:?}: a completed export must announce an address for its archive, got \
         {described:?}"
    );
    let fetched = fetch(router, &url).await;
    assert_eq!(
        fetched.status, 200,
        "case {case:?}: expected the archive to be served, got {} {:?}",
        fetched.status,
        String::from_utf8_lossy(&fetched.body)
    );
    archive_entries(case, &fetched.body, None)
}

#[tokio::test]
async fn an_export_archive_states_what_it_holds_in_a_manifest_at_its_root() {
    let router = emulator();
    let bot_name = "ManifestExportBot";
    let (bot_id, numbered_version) =
        exportable_bot(&router, bot_name, &[FIRST_LOCALE, SECOND_LOCALE]).await;
    for (locale_id, intent_name) in [(FIRST_LOCALE, FIRST_INTENT), (SECOND_LOCALE, SECOND_INTENT)]
    {
        create_intent(
            &router,
            &bot_id,
            locale_id,
            &intent_body(
                intent_name,
                json!({ "sampleUtterances": [{ "utterance": "I want to return an item" }] }),
            ),
        )
        .await;
    }

    // Every row is submitted first, so the span the clock owes each job runs alongside the
    // others rather than one after another.
    let rows = rows(&bot_id, &numbered_version);
    let mut submitted: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let request = export_body(row.specification.clone(), row.file_format, json!({}));
        let (status, created) = call(&router, "PUT", EXPORTS_URI, Some(request)).await;
        assert_eq!(
            status, 202,
            "case {:?}: expected CreateExport to answer 202, got {status} {created:?}",
            row.case
        );
        submitted.push((row, text(&created, "exportId")));
    }

    for (row, export_id) in &submitted {
        let case = row.case;
        let described = settled_export(&router, case, export_id).await;
        assert_eq!(
            text(&described, "exportStatus"),
            state::EXPORT_STATUS_COMPLETED,
            "case {case:?}: expected the job to complete, got {described:?}"
        );
        let entries = archive_of(&router, case, &described).await;
        let paths: Vec<String> = entries.iter().map(|(path, _)| path.clone()).collect();

        // THE MANIFEST: exactly one entry of the archive is a manifest, and it sits at the
        // archive's own root rather than inside any directory of the tree.
        let manifests: Vec<&String> = paths
            .iter()
            .filter(|path| {
                path.rsplit('/')
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case(state::EXPORT_ARCHIVE_MANIFEST))
            })
            .collect();
        assert_eq!(
            manifests,
            vec![&state::EXPORT_ARCHIVE_MANIFEST.to_string()],
            "case {case:?}: the archive must carry exactly one manifest, at its root, got \
             {paths:?}"
        );

        // What it STATES: the format the job was asked for and the kind of resource it
        // exported, in the export format's own spelling of it.
        let manifest: Value = entries
            .iter()
            .find(|(path, _)| path == state::EXPORT_ARCHIVE_MANIFEST)
            .map(|(_, document)| {
                serde_json::from_str(document).unwrap_or_else(|error| {
                    panic!("case {case:?}: the manifest must be a JSON document ({error})")
                })
            })
            .unwrap_or_else(|| panic!("case {case:?}: the archive must carry a manifest"));
        let metadata = member(&manifest, state::EXPORT_ARCHIVE_MANIFEST_MEMBER);
        assert_eq!(
            (
                text(&metadata, "fileFormat"),
                text(&metadata, "resourceType"),
            ),
            (
                row.file_format.to_string(),
                state::archive_resource_type(row.resource_type),
            ),
            "case {case:?}: the manifest must state the export's own file format and the \
             kind of resource it holds, got {manifest:?}"
        );

        // THE TREE beside it: one directory, named after the exported bot, holding the
        // documented definition documents under the locale ids and intent names the store
        // holds for it.
        for document in &row.documented {
            let expected = format!("{bot_name}/{document}");
            assert!(
                paths.contains(&expected),
                "case {case:?}: the archive must carry {expected:?}, got {paths:?}"
            );
        }
        for document in &row.absent {
            let unexpected = format!("{bot_name}/{document}");
            assert!(
                !paths.contains(&unexpected),
                "case {case:?}: the archive must not carry {unexpected:?}, got {paths:?}"
            );
        }
        assert!(
            paths
                .iter()
                .all(|path| path == state::EXPORT_ARCHIVE_MANIFEST
                    || path.starts_with(&format!("{bot_name}/"))),
            "case {case:?}: every definition document must sit under the directory named \
             after the exported bot, got {paths:?}"
        );
    }
}
