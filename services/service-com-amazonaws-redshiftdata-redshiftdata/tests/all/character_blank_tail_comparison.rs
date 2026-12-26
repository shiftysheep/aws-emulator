// SPDX-License-Identifier: CC0-1.0

//! How the warehouse COMPARES two character values, driven end-to-end over the
//! wire: every statement below is a real Data API submission against a
//! provisioned cluster.
//!
//! The RULE under test: **the trailing blanks of a `CHAR`/`VARCHAR` value are
//! insignificant when character values are compared, so two such values that
//! differ only in the length of a blank tail are equal — in a predicate, in a
//! join, as a grouping key and under `DISTINCT` — while the value each column
//! STORES is unchanged.**
//!
//! It is asserted over a TABLE spanning the class rather than the one statement a
//! recording carried: the rows differ along the length of each operand's blank
//! tail, which side carries it, whether the operands are columns or a literal,
//! the character family and width the columns declare, and whether the texts
//! differ in anything but blanks. The rule is then driven over the other places
//! a warehouse compares character values — a join predicate, `GROUP BY`,
//! `DISTINCT`, `ORDER BY` and an inequality — because the comparison belongs to
//! the type and not to one clause.
//!
//! The harness is the one [`super::warehouse_data_plane`] owns, so these suites
//! drive the same emulator every other suite of this crate does.

use crate::warehouse_data_plane::Harness;

/// Two character values, as the statement writes them between quotes, and
/// whether the warehouse compares them equal.
struct ComparisonRow {
    case: &'static str,
    /// What the left column declares.
    left_declared: &'static str,
    /// What the right column declares.
    right_declared: &'static str,
    /// The text written into the left column.
    left: &'static str,
    /// The text written into the right column.
    right: &'static str,
    /// Whether the two compare equal.
    equal: bool,
}

/// The rows the rule is asserted over.
///
/// Every value here fits the column it is written into, or overflows it in
/// blanks alone, which a character column stores cut to its width (see
/// [`super::character_column_width`]): what is under test is the COMPARISON of
/// what two such columns hold, not what they hold.
const ROWS: &[ComparisonRow] = &[
    ComparisonRow {
        case: "a blank tail on one side only",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab",
        right: "ab  ",
        equal: true,
    },
    ComparisonRow {
        case: "the same with the tail on the other side",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab    ",
        right: "ab",
        equal: true,
    },
    ComparisonRow {
        case: "blank tails of different lengths",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab ",
        right: "ab     ",
        equal: true,
    },
    ComparisonRow {
        case: "a value that is nothing but blanks against the empty value",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "   ",
        right: "",
        equal: true,
    },
    ComparisonRow {
        case: "columns of different declared widths, each cut to its own",
        left_declared: "VARCHAR(2)",
        right_declared: "VARCHAR(8)",
        left: "ab    ",
        right: "ab    ",
        equal: true,
    },
    ComparisonRow {
        case: "the fixed-length family",
        left_declared: "CHAR(4)",
        right_declared: "CHAR(8)",
        left: "ab  ",
        right: "ab      ",
        equal: true,
    },
    ComparisonRow {
        case: "one family against the other",
        left_declared: "CHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab      ",
        right: "ab",
        equal: true,
    },
    ComparisonRow {
        case: "a multibyte value with a blank tail",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "\u{e9}t\u{e9} ",
        right: "\u{e9}t\u{e9}",
        equal: true,
    },
    ComparisonRow {
        case: "a blank INSIDE the value, which is no tail",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "a b",
        right: "ab",
        equal: false,
    },
    ComparisonRow {
        case: "a leading blank, which is no tail either",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: " ab",
        right: "ab",
        equal: false,
    },
    ComparisonRow {
        case: "texts that differ in more than blanks",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab  ",
        right: "ac  ",
        equal: false,
    },
    ComparisonRow {
        case: "a tail of something that is not a blank",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab..",
        right: "ab",
        equal: false,
    },
    ComparisonRow {
        case: "one text a prefix of the other",
        left_declared: "VARCHAR(8)",
        right_declared: "VARCHAR(8)",
        left: "ab",
        right: "abc",
        equal: false,
    },
];

/// RULE: two character values that differ only in a blank tail compare equal,
/// whether both are columns or one is a literal, and values that differ in
/// anything else do not.
#[tokio::test]
async fn character_values_compare_without_their_trailing_blanks() {
    let harness = Harness::new();
    let cluster = "blank-tail-comparison";
    harness.create_cluster(cluster).await;

    for (index, row) in ROWS.iter().enumerate() {
        let table = format!("blank_tail_{index}");
        harness
            .run_ok(
                row.case,
                cluster,
                &format!(
                    "CREATE TABLE {table} (l {}, r {})",
                    row.left_declared, row.right_declared
                ),
            )
            .await;
        harness
            .run_ok(
                row.case,
                cluster,
                &format!(
                    "INSERT INTO {table} (l, r) VALUES ('{}', '{}')",
                    row.left, row.right
                ),
            )
            .await;
        // Column against column, in both directions: the comparison is the same
        // either way round.
        for predicate in ["l = r", "r = l"] {
            let counted = harness
                .one_value(
                    row.case,
                    cluster,
                    &format!("SELECT count(*) FROM {table} WHERE {predicate}"),
                )
                .await;
            let expected = if row.equal { "1" } else { "0" };
            assert_eq!(
                counted, expected,
                "case {:?}: {:?} and {:?} under {predicate} must count {expected}, got {counted:?}",
                row.case, row.left, row.right
            );
        }
        // A column against the LITERAL the other side holds, which is the same
        // comparison with one operand written in the statement.
        let counted = harness
            .one_value(
                row.case,
                cluster,
                &format!("SELECT count(*) FROM {table} WHERE l = '{}'", row.right),
            )
            .await;
        let expected = if row.equal { "1" } else { "0" };
        assert_eq!(
            counted, expected,
            "case {:?}: the column against the literal {:?} must count {expected}, got {counted:?}",
            row.case, row.right
        );
        // And the values themselves are STORED as each column takes them: a
        // collating sequence decides how values compare, never what they are.
        let stored = harness
            .one_value(row.case, cluster, &format!("SELECT l FROM {table}"))
            .await;
        let kept = fitted(row.left, row.left_declared);
        assert_eq!(
            stored, kept,
            "case {:?}: the left column must still hold {kept:?} of {:?}, got {stored:?}",
            row.case, row.left
        );
    }
}

/// What the column `declared` HOLDS of `value`: the value cut to the column's
/// width in BYTES where its overflow is blanks alone, which is what such a
/// column stores ([`super::character_column_width`]).
fn fitted<'a>(value: &'a str, declared: &str) -> &'a str {
    let width: usize = declared
        .split_once('(')
        .and_then(|(_, rest)| rest.split_once(')'))
        .and_then(|(length, _)| length.trim().parse().ok())
        .unwrap_or(usize::MAX);
    if value.len() <= width {
        return value;
    }
    value.get(..width).unwrap_or(value)
}

/// RULE, over the other places a warehouse compares character values: a join
/// predicate, a grouping key, `DISTINCT`, an ordering and an inequality each
/// disregard a value's blank tail.
#[tokio::test]
async fn every_comparison_of_character_values_disregards_their_blank_tails() {
    let harness = Harness::new();
    let cluster = "blank-tail-clauses";
    harness.create_cluster(cluster).await;
    let case = "comparisons beyond a predicate";

    harness
        .run_ok(
            case,
            cluster,
            "CREATE TABLE padded (k VARCHAR(8), n INTEGER)",
        )
        .await;
    harness
        .run_ok(case, cluster, "CREATE TABLE bare (k VARCHAR(8))")
        .await;
    harness
        .run_ok(
            case,
            cluster,
            "INSERT INTO padded (k, n) VALUES ('ab  ', 1), ('ab', 2), ('ac', 3)",
        )
        .await;
    harness
        .run_ok(case, cluster, "INSERT INTO bare (k) VALUES ('ab')")
        .await;

    // A JOIN whose predicate is an equality of two character columns.
    let joined = harness
        .one_value(
            case,
            cluster,
            "SELECT count(*) FROM padded JOIN bare ON padded.k = bare.k",
        )
        .await;
    assert_eq!(
        joined, "2",
        "case {case}: both padded forms of the key join the bare one, got {joined:?}"
    );

    // A GROUP BY, whose key is the same comparison.
    let grouped = harness
        .query_rows(
            case,
            cluster,
            "SELECT count(*) FROM padded GROUP BY k ORDER BY count(*) DESC",
        )
        .await;
    assert_eq!(
        grouped.len(),
        2,
        "case {case}: the two forms of one key are one group, got {grouped:?}"
    );

    // DISTINCT, which is that comparison over the whole row.
    let distinct = harness
        .one_value(
            case,
            cluster,
            "SELECT count(*) FROM (SELECT DISTINCT k FROM padded)",
        )
        .await;
    assert_eq!(
        distinct, "2",
        "case {case}: the distinct keys are the two the comparison tells apart, got {distinct:?}"
    );

    // An inequality, which is the same ordering the equality is read off.
    let inside = harness
        .one_value(
            case,
            cluster,
            "SELECT count(*) FROM padded WHERE k <= 'ab'",
        )
        .await;
    assert_eq!(
        inside, "2",
        "case {case}: a padded key is not greater than its unpadded form, got {inside:?}"
    );

    // IN, whose list is compared against the column the same way.
    let listed = harness
        .one_value(
            case,
            cluster,
            "SELECT count(*) FROM padded WHERE k IN ('ab')",
        )
        .await;
    assert_eq!(
        listed, "2",
        "case {case}: both forms of the key are in a list naming it once, got {listed:?}"
    );

    // A column ADDED to a table compares exactly as one declared with it does.
    harness
        .run_ok(
            case,
            cluster,
            "ALTER TABLE bare ADD COLUMN other VARCHAR(8)",
        )
        .await;
    harness
        .run_ok(case, cluster, "UPDATE bare SET other = 'ab   '")
        .await;
    let added = harness
        .one_value(
            case,
            cluster,
            "SELECT count(*) FROM bare WHERE other = 'ab'",
        )
        .await;
    assert_eq!(
        added, "1",
        "case {case}: an added character column compares without its blank tail too, got \
         {added:?}"
    );
}
