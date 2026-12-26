// SPDX-License-Identifier: CC0-1.0

//! What `STL_LOAD_ERRORS` records of the text a load rejected a row over,
//! driven end-to-end over the wire: every statement below is a real Data API
//! submission against a provisioned cluster, loading objects a real `PutObject`
//! staged.
//!
//! The RULE under test: **the load-error log holds the rejected row's raw text
//! BYTE-WISE — every byte outside ASCII rendered as its own `.` dot — so the
//! logged text spells out the length in BYTES of what the row was rejected
//! over, which is the length a character column's byte-counted declaration
//! refused it against.**
//!
//! It is asserted over a TABLE spanning the class rather than the one field a
//! recording carried: the rows differ along the number of bytes UTF-8 encodes
//! each character of the field in (one, two, three and four), where the ASCII
//! characters sit in it, the width the target column declares, and a field that
//! is pure ASCII and carries no dot at all.
//!
//! The harness is the one [`super::warehouse_data_plane`] owns, so these suites
//! drive the same emulator every other suite of this crate does.

use crate::warehouse_data_plane::{allow_policy, create_role, field_text, Harness};

/// The bucket the loads of this suite read.
const BUCKET: &str = "load-error-rendering";

/// One rejected field, and what the log must hold for it.
struct RenderedRow {
    case: &'static str,
    /// What the target column declares.
    declared: &'static str,
    /// The object's single field, which is also its single line.
    field: &'static str,
    /// The text the log must hold for that field.
    rendered: &'static str,
}

/// The rows the rule is asserted over.
const ROWS: &[RenderedRow] = &[
    RenderedRow {
        // Four two-byte characters and one ASCII character: nine bytes in five
        // characters, which eight bytes cannot hold.
        case: "two-byte characters followed by ASCII",
        declared: "VARCHAR(8)",
        field: "\u{e9}\u{e9}\u{e9}\u{e9}a",
        rendered: "........a",
    },
    RenderedRow {
        case: "three-byte characters alone",
        declared: "VARCHAR(8)",
        field: "\u{65e5}\u{672c}\u{8a9e}",
        rendered: ".........",
    },
    RenderedRow {
        case: "a four-byte character before ASCII",
        declared: "VARCHAR(4)",
        field: "\u{1f600}abc",
        rendered: "....abc",
    },
    RenderedRow {
        case: "ASCII around a two-byte character",
        declared: "VARCHAR(4)",
        field: "ab\u{e9}cd",
        rendered: "ab..cd",
    },
    RenderedRow {
        // Nothing outside ASCII: every byte is its own character already, so the
        // log holds the field as submitted.
        case: "a field of nothing but ASCII",
        declared: "VARCHAR(8)",
        field: "abcdefghi",
        rendered: "abcdefghi",
    },
];

/// RULE: the field a load rejected is logged byte-wise, one dot per byte outside
/// ASCII, beside the published code and the loader's reason for a field the
/// column's declaration is too narrow for.
#[tokio::test]
async fn a_rejected_field_is_logged_one_dot_per_byte_outside_ascii() {
    let harness = Harness::new();
    let cluster = "load-error-rendering";
    harness.create_cluster(cluster).await;
    harness.create_bucket(BUCKET).await;
    let role = create_role(
        &harness,
        "load-error-rendering-role",
        Some(&allow_policy(
            &["s3:GetObject", "s3:ListBucket"],
            &[
                &format!("arn:aws:s3:::{BUCKET}"),
                &format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        )),
    )
    .await;

    for (index, row) in ROWS.iter().enumerate() {
        let table = format!("overflows_{index}");
        let key = format!("overflows-{index}.txt");
        harness
            .put_object(BUCKET, &key, &format!("{}\n", row.field))
            .await;
        harness
            .run_ok(
                row.case,
                cluster,
                &format!("CREATE TABLE {table} (val {})", row.declared),
            )
            .await;
        let error = harness
            .run_failing(
                row.case,
                cluster,
                &format!("COPY {table} (val) FROM 's3://{BUCKET}/{key}' IAM_ROLE '{role}' CSV"),
            )
            .await;
        assert_eq!(
            error,
            format!(
                "ERROR: Load into table '{table}' failed.  Check 'stl_load_errors' system table \
                 for details."
            ),
            "case {:?}: the load must fail in the warehouse's own words",
            row.case
        );
        let logged = harness
            .query_rows(
                row.case,
                cluster,
                &format!(
                    "SELECT err_code, err_reason, line_number, colname, raw_field_value, raw_line \
                     FROM stl_load_errors WHERE filename LIKE '%{key}'"
                ),
            )
            .await;
        let reported: Vec<Vec<String>> = logged
            .iter()
            .map(|cells| cells.iter().map(field_text).collect())
            .collect();
        assert_eq!(
            reported,
            vec![vec![
                "1204".to_string(),
                "String length exceeds DDL length".to_string(),
                "1".to_string(),
                "val".to_string(),
                row.rendered.to_string(),
                // The row's raw LINE is the same text, rendered the same way:
                // the log holds one byte per position in both.
                row.rendered.to_string(),
            ]],
            "case {:?}: the log must hold the field as {:?}, one position per byte",
            row.case,
            row.rendered
        );
    }
}
