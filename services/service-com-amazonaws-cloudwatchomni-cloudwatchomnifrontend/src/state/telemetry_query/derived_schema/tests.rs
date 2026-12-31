// SPDX-License-Identifier: CC0-1.0

//! Which column references the reading refuses, and which it leaves to the run.
//!
//! The cases span what the rule generalises over: WHERE the relation is defined (a sub-query in
//! a `FROM` clause, a joined sub-query, a common table expression), how its columns are fixed (by
//! the projection's aliases, by the columns its alias declares), how many columns it produces,
//! and the cases where the statement fixes no column list at all — each of which is left for the
//! run rather than refused.

use super::*;

/// The one query `text` is, as the admission reads it.
fn statement_of(text: &str) -> Statement {
    crate::state::one_query_of(text).unwrap_or_else(|| panic!("{text:?} is one query"))
}

/// What the reading of `text` answers, as `(qualified column, valid fields)`.
fn read(text: &str) -> Option<(String, Vec<String>)> {
    unproduced_column(&statement_of(text))
}

#[test]
fn a_column_a_relation_the_statement_defines_does_not_produce_is_named_with_that_relations_own() {
    for (case, text, expected) in [
        (
            "a sub-query read under a name, producing one column",
            "SELECT sum(picks.lane) AS s FROM (SELECT unnest(range(0, 6)) AS slot FROM default) \
             picks",
            ("picks.lane", vec!["picks.slot"]),
        ),
        (
            "the same relation, producing several columns in projection order",
            "SELECT counted.missing FROM (SELECT count(*) AS n, min(service) AS first, \
             max(service) AS last FROM default) counted",
            (
                "counted.missing",
                vec!["counted.n", "counted.first", "counted.last"],
            ),
        ),
        (
            "a relation whose own alias declares the column names",
            "SELECT bounds.absent FROM (SELECT min(latency), max(latency) FROM default) \
             bounds (low, high)",
            ("bounds.absent", vec!["bounds.low", "bounds.high"]),
        ),
        (
            "a common table expression",
            "WITH counted AS (SELECT count(*) AS n FROM default) SELECT counted.other FROM \
             counted",
            ("counted.other", vec!["counted.n"]),
        ),
        (
            "a sub-query the statement JOINS to",
            "SELECT left_side.a FROM default CROSS JOIN (SELECT count(*) AS k FROM default) \
             right_side WHERE right_side.missing > 0",
            ("right_side.missing", vec!["right_side.k"]),
        ),
        (
            "a reference inside the relation's own projection",
            "SELECT picks.slot FROM (SELECT other.k AS slot FROM (SELECT count(*) AS n FROM \
             default) other) picks",
            ("other.k", vec!["other.n"]),
        ),
    ] {
        let read = read(text);
        let expected = Some((
            expected.0.to_string(),
            expected.1.iter().map(|named| (*named).to_string()).collect(),
        ));
        assert_eq!(
            read, expected,
            "case {case:?}: expected {expected:?}, got {read:?}"
        );
    }
}

#[test]
fn a_reference_the_statement_does_not_fix_the_columns_of_is_left_to_the_run() {
    for (case, text) in [
        (
            "a column the relation does produce",
            "SELECT sum(picks.slot) AS s FROM (SELECT unnest(range(0, 6)) AS slot FROM default) \
             picks",
        ),
        (
            "the same column spelled in another case",
            "SELECT sum(PICKS.Slot) AS s FROM (SELECT unnest(range(0, 6)) AS slot FROM default) \
             picks",
        ),
        (
            "a column of a table the store resolves, read under an alias",
            "SELECT d.anything FROM default d",
        ),
        (
            "a sub-query read under no name at all",
            "SELECT anything FROM (SELECT count(*) AS n FROM default)",
        ),
        (
            "a relation whose projection carries a wildcard",
            "SELECT everything.whatever FROM (SELECT * FROM default) everything",
        ),
        (
            "a relation with an item carrying no name of its own",
            "SELECT computed.whatever FROM (SELECT count(*) FROM default) computed",
        ),
        (
            "a name the statement defines twice",
            "SELECT outer_read.b FROM (SELECT count(*) AS a FROM (SELECT count(*) AS b FROM \
             default) outer_read) outer_read",
        ),
        (
            "a name read as a plain table's alias in another scope",
            "SELECT picks.anything FROM default picks UNION ALL SELECT picks.slot FROM (SELECT \
             unnest(range(0, 6)) AS slot FROM default) picks",
        ),
        (
            "a statement that defines no relation of its own",
            "SELECT count(*) AS n FROM default WHERE `@timestamp` BETWEEN 0 AND 1",
        ),
        (
            "a bare column of a relation the statement defines",
            "SELECT slot FROM (SELECT unnest(range(0, 6)) AS slot FROM default) picks",
        ),
    ] {
        let read = read(text);
        assert!(
            read.is_none(),
            "case {case:?}: expected nothing refused, got {read:?}"
        );
    }
}
