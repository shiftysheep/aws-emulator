// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `fileFormat` a `CreateExport` request may ask for.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket, so the restJson1 routing, the modelled constraints and the error envelopes are
//! exercised exactly as a client sees them. The harness, the bot, the locales and the custom
//! vocabulary are the other suites', reused rather than copied.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one case: the definition
//! files of an export are written in the format the KIND of resource its
//! `resourceSpecification` names is exported in — "the TSV format is required to export a
//! custom vocabulary only; otherwise use LexJson format"
//! (`smithy_query(query="doc",shape="UpdateExportResponse",member="fileFormat")`) — so a
//! `fileFormat` outside the set that specification admits is refused with the modelled
//! `ValidationException`, naming the format the request asked for and the specification it
//! was asked for, and records no job at all.
//!
//! The rows span every kind of resource this control plane can export and every member of
//! the modelled `ImportExportFileFormat` enum
//! (`smithy_query(query="shape",shape="ImportExportFileFormat")`: LexJson | TSV | CSV), so
//! each kind is asserted on the format it admits AND on both formats it does not. The fourth
//! specification the model carries, a test set, is not a row: an export of one resolves
//! against no record of this slice and is refused for the resource before the format is
//! looked at (the exports suite asserts that).
//!
//! The second rule under test: the archive an export hands out holds ONE directory, named
//! after the bot the definition was taken from, and an export of a custom vocabulary writes
//! the locale's phrases inside it as the tab-separated file that format names, which is the
//! only document of that archive.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, emulator, error_code, member, text};
use crate::export_archive::{archive_entries, fetch};
use crate::exports::{
    export_body, export_uri, exportable_bot, list_exports, listed_ids, settled_export,
};

/// The locale every resource of this suite is defined in.
const LOCALE: &str = "en_US";

/// The phrases the custom vocabulary of that locale is created with: rows differ in whether
/// they carry a weight and a display form at all, and one of them carries the delimiter of
/// the file they are exported as.
const PHRASES: [(&str, Option<i32>, Option<&str>); 3] = [
    ("tulip", Some(2), Some("Tulip")),
    ("peony", None, None),
    ("white\tlily", Some(1), None),
];

/// `CreateExport`'s URI (`PUT /exports`).
const EXPORTS_URI: &str = "/exports";

/// Every member of the modelled `ImportExportFileFormat` enum, written out here rather than
/// read off the crate so the table pins the set independently of the code under test.
const FILE_FORMATS: [&str; 3] = ["LexJson", "TSV", "CSV"];

/// The sentence AWS refuses an unsupported format with: the format the request asked for and
/// the specification it was asked for, around fixed text. Written out here rather than taken
/// from the crate, so the wording itself is what is asserted.
fn not_supported_sentence(file_format: &str, specification: &str) -> String {
    format!(
        "Export format {file_format} is not supported for {specification} export specification."
    )
}

/// Create the custom vocabulary of `bot_id`'s draft locale, so an export of one resolves.
async fn create_vocabulary(router: &MultiServiceRouter, bot_id: &str) {
    let items: Vec<Value> = PHRASES
        .iter()
        .map(|(phrase, weight, display_as)| {
            let mut entry = json!({ "phrase": phrase });
            let object = entry.as_object_mut().expect("the entry is a JSON object");
            if let Some(weight) = weight {
                object.insert("weight".to_string(), json!(weight));
            }
            if let Some(display_as) = display_as {
                object.insert("displayAs".to_string(), json!(display_as));
            }
            entry
        })
        .collect();
    let (status, created) = call(
        router,
        "PUT",
        &format!(
            "/bots/{bot_id}/botversions/DRAFT/botlocales/{LOCALE}\
             /customvocabulary/DEFAULT/batchcreate"
        ),
        Some(json!({ "customVocabularyItemList": items })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup BatchCreateCustomVocabularyItem: expected 200, got {status} {created:?}"
    );
}

/// One row of the table: the specification, the shape name a refusal states for it, and the
/// one `fileFormat` an export of that resource is written in.
struct Row {
    case: &'static str,
    specification: Value,
    specification_shape: &'static str,
    supported: &'static str,
}

#[tokio::test]
async fn an_export_is_written_only_in_the_format_its_resource_is_exported_in() {
    let router = emulator();
    let (bot_id, bot_version) = exportable_bot(&router, "ExportFormatBot", &[LOCALE]).await;
    create_vocabulary(&router, &bot_id).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a whole bot at its draft version",
            specification: json!({
                "botExportSpecification": { "botId": &bot_id, "botVersion": "DRAFT" },
            }),
            specification_shape: "BotExportSpecification",
            supported: state::EXPORT_FILE_FORMAT_LEX_JSON,
        },
        Row {
            case: "a whole bot at a numbered version",
            specification: json!({
                "botExportSpecification": { "botId": &bot_id, "botVersion": &bot_version },
            }),
            specification_shape: "BotExportSpecification",
            supported: state::EXPORT_FILE_FORMAT_LEX_JSON,
        },
        Row {
            case: "one locale of the draft",
            specification: json!({
                "botLocaleExportSpecification": {
                    "botId": &bot_id,
                    "botVersion": "DRAFT",
                    "localeId": LOCALE,
                },
            }),
            specification_shape: "BotLocaleExportSpecification",
            supported: state::EXPORT_FILE_FORMAT_LEX_JSON,
        },
        Row {
            case: "the custom vocabulary of that locale",
            specification: json!({
                "customVocabularyExportSpecification": {
                    "botId": &bot_id,
                    "botVersion": "DRAFT",
                    "localeId": LOCALE,
                },
            }),
            specification_shape: "CustomVocabularyExportSpecification",
            supported: state::EXPORT_FILE_FORMAT_TSV,
        },
    ];

    let mut served: Vec<(&'static str, String, &'static str)> = Vec::new();
    for row in &rows {
        for file_format in FILE_FORMATS {
            let case = format!("{} as {file_format}", row.case);
            let request = export_body(row.specification.clone(), file_format, json!({}));
            let (status, answer) = call(&router, "PUT", EXPORTS_URI, Some(request)).await;

            if file_format == row.supported {
                assert_eq!(
                    status, 202,
                    "case {case:?}: the format this resource is exported in must be served, \
                     got {status} {answer:?}"
                );
                assert_eq!(
                    text(&answer, "fileFormat"),
                    file_format,
                    "case {case:?}: the job must report the format asked for, got {answer:?}"
                );
                served.push((row.case, text(&answer, "exportId"), file_format));
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: a format this resource is not exported in must be refused, \
                 got {status} {answer:?}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?}: expected the modelled validation error, got {answer:?}"
            );
            assert_eq!(
                text(&answer, "message"),
                not_supported_sentence(file_format, row.specification_shape),
                "case {case:?}: expected the sentence naming the format and the \
                 specification, got {answer:?}"
            );
        }
    }

    // Exactly the served formats recorded a job: a refused create is terminal and leaves
    // nothing behind, so the account's exports are the ones that were accepted.
    let listed = list_exports(&router, &json!({ "maxResults": 100 })).await;
    let mut recorded = listed_ids(&listed);
    recorded.sort();
    let mut accepted: Vec<String> = served
        .iter()
        .map(|(_, export_id, _)| export_id.clone())
        .collect();
    accepted.sort();
    assert_eq!(
        recorded, accepted,
        "only the creates that were served may have recorded a job, got {listed:?}"
    );

    // And each recorded job reads back with the format it was asked for.
    for (case, export_id, file_format) in &served {
        let (status, described) = call(&router, "GET", &export_uri(export_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the recorded job must read back, got {status} {described:?}"
        );
        assert_eq!(
            text(&described, "fileFormat"),
            *file_format,
            "case {case:?}: a read must report the format the job was asked for, got \
             {described:?}"
        );
        assert_eq!(
            member(&described, "failureReasons"),
            Value::Null,
            "case {case:?}: a job that was served reports no failure reason, got {described:?}"
        );
    }
}

/// RULE: an export archive states what it holds in a `manifest.json` at its own ROOT, and
/// beside it holds ONE directory, named after the bot the definition was taken from, with the
/// definition files inside it — and an export OF a custom vocabulary carries the locale's
/// phrases as the tab-separated file the TSV format names.
#[tokio::test]
async fn a_custom_vocabulary_export_carries_the_phrases_as_one_tab_separated_file() {
    let router = emulator();
    let (bot_id, _) = exportable_bot(&router, "VocabularyExportBot", &[LOCALE]).await;
    create_vocabulary(&router, &bot_id).await;

    // The rows differ in the kind of resource exported, which decides both the format and
    // what the one tree holds: a whole bot (every definition document, the vocabulary among
    // them as a JSON document of the tree) and the vocabulary alone (one delimited file).
    let rows: Vec<(&str, Value, &str, usize)> = vec![
        (
            "the custom vocabulary of the locale",
            json!({
                "customVocabularyExportSpecification": {
                    "botId": &bot_id,
                    "botVersion": "DRAFT",
                    "localeId": LOCALE,
                },
            }),
            state::EXPORT_FILE_FORMAT_TSV,
            1,
        ),
        (
            "the whole bot the vocabulary belongs to",
            json!({
                "botExportSpecification": { "botId": &bot_id, "botVersion": "DRAFT" },
            }),
            state::EXPORT_FILE_FORMAT_LEX_JSON,
            0,
        ),
    ];

    for (case, specification, file_format, sheets_expected) in rows {
        let request = export_body(specification, file_format, json!({}));
        let (status, created) = call(&router, "PUT", EXPORTS_URI, Some(request)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected CreateExport to answer 202, got {status} {created:?}"
        );
        let export_id = text(&created, "exportId");
        let ready = settled_export(&router, case, &export_id).await;
        let fetched = fetch(&router, &text(&ready, "downloadUrl")).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected the archive to be served, got {}",
            fetched.status
        );
        let entries = archive_entries(case, &fetched.body, None);
        let paths: Vec<&String> = entries.iter().map(|(path, _)| path).collect();

        // The manifest at the ROOT, and ONE directory beside it, named after the bot,
        // holding the tree.
        assert!(
            paths
                .iter()
                .any(|path| **path == state::EXPORT_ARCHIVE_MANIFEST),
            "case {case:?}: the archive must state what it holds in a manifest at its root, \
             got {paths:?}"
        );
        let roots: Vec<&str> = {
            let mut roots: Vec<&str> = paths
                .iter()
                .filter(|path| ***path != *state::EXPORT_ARCHIVE_MANIFEST)
                .map(|path| path.split('/').next().unwrap_or_default())
                .collect();
            roots.sort_unstable();
            roots.dedup();
            roots
        };
        assert_eq!(
            roots,
            vec!["VocabularyExportBot"],
            "case {case:?}: every definition file must sit in the one directory the archive \
             holds, got {paths:?}"
        );

        // The delimited files: one for an export of the vocabulary, none for an export of
        // the bot, whose documents are the JSON definition files of the tree.
        let sheets: Vec<&&String> = paths
            .iter()
            .filter(|path| path.ends_with(".tsv"))
            .collect();
        assert_eq!(
            sheets.len(),
            sheets_expected,
            "case {case:?}: expected {sheets_expected} tab-separated file(s), got {paths:?}"
        );
        let Some(sheet) = sheets.first() else {
            continue;
        };
        let (_, document) = entries
            .iter()
            .find(|(path, _)| path == **sheet)
            .expect("the sheet is one of the entries");
        // Read with a real delimited-file reader, the way a client reads one: a cell
        // carrying the delimiter travels quoted and comes back whole.
        let mut reader = ::csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .has_headers(false)
            .from_reader(document.as_bytes());
        let rows: Vec<Vec<String>> = reader
            .records()
            .map(|row| {
                row.unwrap_or_else(|error| panic!("case {case:?}: the file must read ({error})"))
                    .iter()
                    .map(str::to_string)
                    .collect()
            })
            .collect();
        assert_eq!(
            rows.first().map(Vec::as_slice),
            Some(&state::CUSTOM_VOCABULARY_COLUMNS.map(str::to_string)[..]),
            "case {case:?}: the file must name its columns, got {document:?}"
        );
        assert_eq!(
            rows.len(),
            PHRASES.len() + 1,
            "case {case:?}: the file must hold one row per phrase, got {document:?}"
        );
        for (phrase, weight, display_as) in PHRASES {
            let expected = vec![
                phrase.to_string(),
                weight.map(|weight| weight.to_string()).unwrap_or_default(),
                display_as.unwrap_or_default().to_string(),
            ];
            assert!(
                rows[1..].contains(&expected),
                "case {case:?}: the file must state the phrase {phrase:?} with the weight \
                 and display form the locale holds, got {rows:?}"
            );
        }
    }
}

