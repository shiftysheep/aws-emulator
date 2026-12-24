// SPDX-License-Identifier: CC0-1.0

//! What a `COPY` does with source bytes that are not the UTF-8 text it expects.
//!
//! "COPY … expects the source data to be character-delimited UTF-8 text", so a
//! field whose bytes are not valid UTF-8 is an ENCODING error: the load rejects
//! the row under the published code for a string carrying invalid UTF-8 code
//! points, names the sequence that broke the decoding in hexadecimal, names
//! which way it broke it, and names the TARGET COLUMN the field belongs to —
//! unless `ACCEPTINVCHARS` names the character to replace each invalid sequence
//! with, which loads the row with that character in their place and logs the
//! replacement.
//!
//! Both rules are asserted over a table of inputs that differ in the way the
//! bytes fail UTF-8, which field of the record carries them, which line of the
//! object that record is, and the format the object is read in.
//!
//! The harness is the one `warehouse_data_plane` owns, so these suites drive the
//! same emulator every other suite of this crate does.

use crate::warehouse_data_plane::{allow_policy, create_role, field_text, Harness};

/// The bucket every object these suites load lives in.
const BUCKET: &str = "load-encoding";

/// The fixed text the reason of a rejected row carries, whatever the bytes
/// were.
const INVALID_UTF8_TEXT: &str = "String contains invalid or unsupported UTF8 codepoints.";

/// The published code a row carrying invalid UTF-8 is rejected under.
const INVALID_UTF8_CODE: &str = "1220";

/// One load of an object whose bytes are not all valid UTF-8.
struct EncodingRow {
    case: &'static str,
    /// The columns the target declares.
    declared: &'static str,
    /// The object's body, as bytes: these are not all UTF-8 text, which is the
    /// point of them.
    body: &'static [u8],
    /// The clause the `COPY` carries after its `IAM_ROLE`.
    options: &'static str,
    /// The target column the rejected row must name.
    column: &'static str,
    /// The offending sequence the reason must name, in hexadecimal.
    sequence: &'static str,
    /// The ordinal of the way those bytes fail UTF-8 the reason must name.
    ordinal: u8,
    /// The line of the object the rejected row must name.
    line: &'static str,
}

/// RULE: a row whose bytes are not valid UTF-8 is rejected under the published
/// code for invalid UTF-8 code points, with the offending byte sequence and the
/// way it fails in the reason and the target column it landed in named.
#[tokio::test]
async fn an_invalid_utf8_row_is_logged_as_an_encoding_error() {
    let harness = Harness::new();
    let cluster = "load-encoding";
    harness.create_cluster(cluster).await;
    harness.create_bucket(BUCKET).await;
    let role = granting_role(&harness, "load-encoding-role").await;

    let rows = [
        EncodingRow {
            case: "a byte no UTF-8 encoding carries, in a character column",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"1,a\xffb\n",
            options: "CSV",
            column: "val",
            sequence: "ff",
            ordinal: 1,
            line: "1",
        },
        EncodingRow {
            case: "a stray continuation byte",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"1,\xbf\n",
            options: "CSV",
            column: "val",
            sequence: "bf",
            ordinal: 3,
            line: "1",
        },
        EncodingRow {
            case: "a multi-byte sequence the record ends inside",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"1,ab\xe2\x82\n",
            options: "CSV",
            column: "val",
            sequence: "e2 82",
            ordinal: 2,
            line: "1",
        },
        EncodingRow {
            case: "a surrogate code point",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"1,x\xed\xa0\x80\n",
            options: "CSV",
            column: "val",
            sequence: "ed",
            ordinal: 4,
            line: "1",
        },
        EncodingRow {
            case: "the invalid bytes in the FIRST column of the target",
            declared: "val VARCHAR(32), note VARCHAR(32)",
            body: b"a\xffb,plain\n",
            options: "CSV",
            column: "val",
            sequence: "ff",
            ordinal: 1,
            line: "1",
        },
        EncodingRow {
            case: "the invalid bytes in a column that is not a character column",
            declared: "val INTEGER, note VARCHAR(32)",
            body: b"\xf8\x88,plain\n",
            options: "CSV",
            column: "val",
            sequence: "f8",
            ordinal: 1,
            line: "1",
        },
        EncodingRow {
            case: "an invalid row after a row that reads",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"1,alpha\n2,b\xffc\n",
            options: "CSV",
            column: "val",
            sequence: "ff",
            ordinal: 1,
            line: "2",
        },
        EncodingRow {
            case: "the default character-delimited format",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"1|a\xffb\n",
            options: "",
            column: "val",
            sequence: "ff",
            ordinal: 1,
            line: "1",
        },
        EncodingRow {
            // A JSON line that is not UTF-8 is not read as a document at all, so
            // the error is about the LINE: the column a field would be reported
            // against is itself read out of the document.
            case: "one JSON document per line",
            declared: "id INTEGER, val VARCHAR(32)",
            body: b"{\"id\":1,\"val\":\"a\xffb\"}\n",
            options: "JSON 'auto'",
            column: "",
            sequence: "ff",
            ordinal: 1,
            line: "1",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let table = format!("encoding_{index}");
        let key = format!("encoding-{index}.dat");
        put_bytes(&harness, &key, row.body).await;
        harness
            .run_ok(
                row.case,
                cluster,
                &format!("CREATE TABLE {table} ({})", row.declared),
            )
            .await;
        let error = harness
            .run_failing(
                row.case,
                cluster,
                &format!(
                    "COPY {table} FROM 's3://{BUCKET}/{key}' IAM_ROLE '{role}' {}",
                    row.options
                ),
            )
            .await;
        assert_eq!(
            error,
            format!(
                "ERROR: Load into table '{table}' failed.  Check 'stl_load_errors' system table \
                 for details."
            ),
            "case {:?}: a load whose row is not UTF-8 fails in the warehouse's own words, got \
             {error:?}",
            row.case
        );
        let stored = harness
            .one_value(row.case, cluster, &format!("SELECT count(*) FROM {table}"))
            .await;
        assert_eq!(
            stored, "0",
            "case {:?}: a failed load commits none of its rows, got {stored:?}",
            row.case
        );
        let logged = load_errors(&harness, cluster, row.case, &key).await;
        let expected = vec![vec![
            INVALID_UTF8_CODE.to_string(),
            format!(
                "{INVALID_UTF8_TEXT} Bad UTF8 hex sequence: {} (error {})",
                row.sequence, row.ordinal
            ),
            row.line.to_string(),
            row.column.to_string(),
        ]];
        assert_eq!(
            logged, expected,
            "case {:?}: stl_load_errors must hold {expected:?}, got {logged:?}",
            row.case
        );
    }
}

/// One load of an object `ACCEPTINVCHARS` lets through.
struct AcceptedRow {
    case: &'static str,
    /// The object's body, as bytes.
    body: &'static [u8],
    /// The clause the `COPY` carries after its `IAM_ROLE`.
    options: &'static str,
    /// The value the `val` column must hold once the load has run.
    stored: &'static str,
    /// What the replacement log must hold for the load: the line and the column
    /// of each field a sequence was replaced in.
    logged: &'static [(&'static str, &'static str)],
}

/// RULE: `ACCEPTINVCHARS` loads a row whose bytes are not valid UTF-8, with one
/// replacement character in place of each invalid sequence, rejects nothing, and
/// logs the line and the column of every field it replaced one in.
#[tokio::test]
async fn acceptinvchars_replaces_an_invalid_sequence_and_loads_the_row() {
    let harness = Harness::new();
    let cluster = "load-accepted";
    harness.create_cluster(cluster).await;
    harness.create_bucket(BUCKET).await;
    let role = granting_role(&harness, "load-accepted-role").await;

    let rows = [
        AcceptedRow {
            case: "the default replacement character",
            body: b"1,a\xffb\n",
            options: "CSV ACCEPTINVCHARS",
            stored: "a?b",
            logged: &[("1", "val")],
        },
        AcceptedRow {
            case: "a replacement character the statement names",
            body: b"1,a\xffb\n",
            options: "CSV ACCEPTINVCHARS AS '^'",
            stored: "a^b",
            logged: &[("1", "val")],
        },
        AcceptedRow {
            case: "a replacement character named without the noise word",
            body: b"1,a\xffb\n",
            options: "CSV ACCEPTINVCHARS '~'",
            stored: "a~b",
            logged: &[("1", "val")],
        },
        AcceptedRow {
            case: "two invalid sequences in one field",
            body: b"1,\xffa\xbf\n",
            options: "CSV ACCEPTINVCHARS",
            stored: "?a?",
            logged: &[("1", "val")],
        },
        AcceptedRow {
            case: "a multi-byte sequence the field ends inside",
            body: b"1,ab\xe2\x82\n",
            options: "CSV ACCEPTINVCHARS",
            stored: "ab?",
            logged: &[("1", "val")],
        },
        AcceptedRow {
            case: "the default character-delimited format",
            body: b"1|a\xffb\n",
            options: "ACCEPTINVCHARS",
            stored: "a?b",
            logged: &[("1", "val")],
        },
        AcceptedRow {
            // The document is read out of the LINE, so a replacement made in a
            // line that is not UTF-8 is not attributed to a column.
            case: "one JSON document per line",
            body: b"{\"id\":1,\"val\":\"a\xffb\"}\n",
            options: "JSON 'auto' ACCEPTINVCHARS",
            stored: "a?b",
            logged: &[("1", "")],
        },
        AcceptedRow {
            // Valid UTF-8 is loaded as it stands whether or not the option is
            // named: the replacement stands in for a sequence that is not text,
            // and multi-byte text is text.
            case: "valid multi-byte text under the option",
            body: "1,pr\u{fc}fung\n".as_bytes(),
            options: "CSV ACCEPTINVCHARS",
            stored: "pr\u{fc}fung",
            logged: &[],
        },
        AcceptedRow {
            case: "valid multi-byte text without the option",
            body: "1,pr\u{fc}fung\n".as_bytes(),
            options: "CSV",
            stored: "pr\u{fc}fung",
            logged: &[],
        },
        AcceptedRow {
            case: "a second row of the object the load also replaces in",
            body: b"1,a\xffb\n2,c\xbfd\n",
            options: "CSV ACCEPTINVCHARS",
            stored: "a?b",
            logged: &[("1", "val"), ("2", "val")],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let table = format!("accepted_{index}");
        let key = format!("accepted-{index}.dat");
        put_bytes(&harness, &key, row.body).await;
        harness
            .run_ok(
                row.case,
                cluster,
                &format!("CREATE TABLE {table} (id INTEGER, val VARCHAR(32))"),
            )
            .await;
        harness
            .run_ok(
                row.case,
                cluster,
                &format!(
                    "COPY {table} FROM 's3://{BUCKET}/{key}' IAM_ROLE '{role}' {}",
                    row.options
                ),
            )
            .await;
        let read = harness
            .one_value(
                row.case,
                cluster,
                &format!("SELECT val FROM {table} ORDER BY id"),
            )
            .await;
        assert_eq!(
            read, row.stored,
            "case {:?}: the load must store {:?}, got {read:?}",
            row.case, row.stored
        );
        let logged = load_errors(&harness, cluster, row.case, &key).await;
        assert!(
            logged.is_empty(),
            "case {:?}: a load that replaces invalid sequences rejects nothing, got {logged:?}",
            row.case
        );
        let replaced = harness
            .query_rows(
                row.case,
                cluster,
                &format!(
                    "SELECT line_number, colname FROM stl_replacements \
                     WHERE filename LIKE '%{key}%' ORDER BY line_number"
                ),
            )
            .await;
        let reported: Vec<Vec<String>> = replaced
            .iter()
            .map(|cells| cells.iter().map(field_text).collect())
            .collect();
        let expected: Vec<Vec<String>> = row
            .logged
            .iter()
            .map(|(line, column)| vec![line.to_string(), column.to_string()])
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: stl_replacements must hold {expected:?}, got {reported:?}",
            row.case
        );
    }
}

/// What `STL_LOAD_ERRORS` holds for the load of one object: the code, the
/// reason, the line and the column of each rejected row.
async fn load_errors(
    harness: &Harness,
    cluster: &str,
    case: &str,
    key: &str,
) -> Vec<Vec<String>> {
    harness
        .query_rows(
            case,
            cluster,
            &format!(
                "SELECT err_code, err_reason, line_number, colname FROM stl_load_errors \
                 WHERE filename LIKE '%{key}%' ORDER BY line_number"
            ),
        )
        .await
        .iter()
        .map(|cells| cells.iter().map(field_text).collect())
        .collect()
}

/// Stage one object whose body is BYTES, through Amazon S3's own `PutObject`.
async fn put_bytes(harness: &Harness, key: &str, body: &[u8]) {
    let (status, answered) = harness
        .s3("PUT", &format!("/{BUCKET}/{key}"), body.to_vec())
        .await;
    assert_eq!(
        status, 200,
        "PutObject {BUCKET}/{key}: got {status} {}",
        String::from_utf8_lossy(&answered)
    );
}

/// A role allowed to read the objects these loads name.
async fn granting_role(harness: &Harness, name: &str) -> String {
    create_role(
        harness,
        name,
        Some(&allow_policy(
            &["s3:GetObject", "s3:ListBucket"],
            &[
                &format!("arn:aws:s3:::{BUCKET}"),
                &format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        )),
    )
    .await
}
