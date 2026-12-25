// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the bound `StartExportTask` holds its `ExportOnly` list to.
//!
//! THE RULE: `ExportOnly` is an unconstrained `StringList` in the model
//! (`smithy_query(query="operation", operation="StartExportTask")`), and what Amazon RDS bounds
//! it by is the SIZE of the list — 200 KB, the cap the export's own documentation publishes —
//! rather than the number of entries it was split into. A list past that size is refused
//! `InvalidParameterValue` (HTTP 400) with the fixed sentence `The ExportOnly list exceeds the
//! maximum allowed size of 200 KB.`, which has no variable part, and leaves no export task
//! behind; a list within it starts the export however many entries it names.
//!
//! The rows span what the rule generalises over: the number of entries against their size — one
//! entry, many short entries well inside the cap, a list exactly AT the published bound, and one
//! a single byte past it — so a row that passes can only pass by measuring the list rather than
//! counting it.
//!
//! Every call goes over the wire through the export harness `rds_s3_integration.rs` keeps (the
//! bucket, the KMS key, the role and a DB snapshot of a real instance), and the assertions read
//! the XML the emulator answers with.

use crate::db_instances::{call, expect_error, expect_ok, subtrees, text, texts};
use crate::rds_s3_integration::{export_fixture, ExportFixture};

/// The whole sentence a list past the cap is refused with, written out here rather than read
/// off the crate under test: the wording is part of what this suite pins.
const TOO_LARGE_MESSAGE: &str = "The ExportOnly list exceeds the maximum allowed size of 200 KB.";

/// The published cap on the list, in bytes: 200 KB.
const MAX_EXPORT_ONLY_BYTES: usize = 200 * 1024;

/// How long each entry of the rows that fill the cap is, in bytes — a selector of the
/// `database.table` form, padded out so a round number of them fills the bound exactly.
const WIDE_ENTRY_BYTES: usize = 128;

/// `WIDE_ENTRY_BYTES`-byte `database.table` selectors, `count` of them: the name is padded with
/// the digits and letters an export selector may carry, so every entry is one Amazon RDS reads.
fn wide_entries(count: usize) -> Vec<String> {
    (0..count)
        .map(|at| {
            let name = format!("t{at:0>width$}", width = WIDE_ENTRY_BYTES - "appdb.t".len());
            let entry = format!("appdb.{name}");
            assert_eq!(
                entry.len(),
                WIDE_ENTRY_BYTES,
                "every padded selector is {WIDE_ENTRY_BYTES} bytes long, got {entry:?}"
            );
            entry
        })
        .collect()
}

/// Short `database.table` selectors, `count` of them — many entries whose SIZE together stays
/// far inside the cap.
fn short_entries(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("appdb.s{at:0>6}")).collect()
}

/// The `ExportOnly` entries one answered or reported task carries.
fn export_only_of(xml: &str) -> Vec<String> {
    subtrees(xml, "ExportOnly")
        .iter()
        .flat_map(|list| texts(list, "member"))
        .collect()
}

/// One row: the `ExportOnly` list a `StartExportTask` carries, and whether the export starts.
struct Row {
    case: &'static str,
    identifier: &'static str,
    entries: Vec<String>,
    accepted: bool,
}

/// `StartExportTask` carrying `entries` as the awsQuery form of a list member
/// (`ExportOnly.member.<n>`, indexed from one).
async fn start_export(fixture: &ExportFixture, row: &Row) -> (u16, String) {
    let mut request: Vec<(String, String)> = vec![
        ("ExportTaskIdentifier".to_string(), row.identifier.to_string()),
        ("SourceArn".to_string(), fixture.snapshot_arn.clone()),
        ("S3BucketName".to_string(), fixture.bucket.clone()),
        ("IamRoleArn".to_string(), fixture.role_arn.clone()),
        ("KmsKeyId".to_string(), fixture.key_id.clone()),
    ];
    for (at, entry) in row.entries.iter().enumerate() {
        request.push((format!("ExportOnly.member.{}", at + 1), entry.clone()));
    }
    call(&fixture.router, "StartExportTask", &request).await
}

/// The export tasks `DescribeExportTasks` reports under `identifier`.
async fn reported_tasks(fixture: &ExportFixture, case: &str, identifier: &str) -> Vec<String> {
    let body = expect_ok(
        case,
        call(
            &fixture.router,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", identifier)],
        )
        .await,
    );
    subtrees(&body, "ExportTask")
}

#[tokio::test]
async fn export_only_is_bounded_by_the_size_of_the_list_and_not_by_its_entry_count() {
    let fixture = export_fixture("emu-export-only-size", "rds-export-only-size-role").await;

    // The entries that fill the published bound exactly, and the one byte that puts a list past
    // it: a single-character database name, the shortest selector there is.
    let at_the_bound = wide_entries(MAX_EXPORT_ONLY_BYTES / WIDE_ENTRY_BYTES);
    let mut one_byte_over = at_the_bound.clone();
    one_byte_over.push("a".to_string());

    let rows: Vec<Row> = vec![
        Row {
            case: "one entry",
            identifier: "emu-export-only-one",
            entries: short_entries(1),
            accepted: true,
        },
        Row {
            // Far more entries than the emulator used to serve, and a list whose size is a
            // fraction of the cap: the count is not the rule.
            case: "many short entries well inside the cap",
            identifier: "emu-export-only-many",
            entries: short_entries(400),
            accepted: true,
        },
        Row {
            case: "a list exactly at the published bound",
            identifier: "emu-export-only-at-bound",
            entries: at_the_bound.clone(),
            accepted: true,
        },
        Row {
            case: "a list one byte past the published bound",
            identifier: "emu-export-only-over",
            entries: one_byte_over,
            accepted: false,
        },
        Row {
            // Fewer entries than the row above, carrying more bytes: what is refused is the
            // size.
            case: "a shorter list of longer entries past the bound",
            identifier: "emu-export-only-long",
            entries: wide_entries(MAX_EXPORT_ONLY_BYTES / WIDE_ENTRY_BYTES + 8),
            accepted: false,
        },
    ];

    for row in &rows {
        let size: usize = row.entries.iter().map(String::len).sum();
        let answer = start_export(&fixture, row).await;
        if !row.accepted {
            let body = expect_error(row.case, answer, 400, "InvalidParameterValue");
            let message = text(&body, "Message");
            assert_eq!(
                message, TOO_LARGE_MESSAGE,
                "case {:?}: a {size}-byte list must be refused with the published sentence, got \
                 {message:?}",
                row.case
            );
            // The refusal left no export task behind: the identifier it named selects nothing.
            let reported = reported_tasks(&fixture, row.case, row.identifier).await;
            assert!(
                reported.is_empty(),
                "case {:?}: the refused export must have stored nothing, got {reported:?}",
                row.case
            );
            continue;
        }
        let accepted = expect_ok(row.case, answer);
        let carried = export_only_of(&accepted);
        assert_eq!(
            carried.len(),
            row.entries.len(),
            "case {:?}: a {size}-byte list of {} entries must start the export carrying every \
             one of them, got {} in the answer",
            row.case,
            row.entries.len(),
            carried.len()
        );
        // And the task it started is the one the service reports, with the list it was given.
        let reported = reported_tasks(&fixture, row.case, row.identifier).await;
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: the accepted export must be reported once, got {reported:?}",
            row.case
        );
        let stored = export_only_of(&reported[0]);
        assert_eq!(
            stored, row.entries,
            "case {:?}: the reported task must carry the ExportOnly entries the request named",
            row.case
        );
    }
}
