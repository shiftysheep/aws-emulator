// SPDX-License-Identifier: CC0-1.0

//! Reading caller-supplied text as the ONE SQL query it has to be.
//!
//! Two surfaces of this service take SQL from a caller — a view's `definition` and a
//! telemetry query's `queryString` — and both admit exactly one thing: a single statement
//! that is a query. Each words its refusals its own way, but WHICH of them a piece of text
//! earns is one reading, so the reading lives here and each caller maps the outcome to its
//! own wording. Two surfaces cannot then disagree about whether a piece of text is one
//! query.
//!
//! The text is PARSED, never matched: `sqlparser` reads it, so a query is admitted for
//! being a query rather than for the shape of its source. The parse is bounded three times
//! over — the modelled `@length` of each member caps the text the tokenizer walks, the
//! parser's own recursion limit ends a deeply nested expression with an error rather than a
//! deep stack, and a statement nesting deeper than this store walks
//! (`MAX_STATEMENT_NESTING`) is refused here, so no later walk of an admitted
//! statement — this store's readings of it, or the rewriting the engine is handed — can
//! descend further than that. Nothing here can panic on caller text: the parser returns its
//! failures, and they are what classes the reading.

use ::sqlparser::ast::Statement;
use ::sqlparser::dialect::GenericDialect;
use ::sqlparser::parser::{Parser, ParserError};

/// What reading a piece of caller-supplied SQL found.
#[derive(Debug, Clone)]
pub enum OneQuery {
    /// Exactly one statement, and it is a query.
    Query(Box<Statement>),
    /// Exactly one statement, of another kind — a mutation, a definition, a transaction
    /// control.
    NotAQuery,
    /// Any other number of statements: more than one, or none at all.
    NotOneStatement,
    /// Text no SQL parser can read as statements, carrying the parser's own diagnosis of it
    /// verbatim — what it expected, the token it stopped on and that token's line and
    /// column.
    Unreadable(String),
}

/// Read `text` as the one query it has to be.
pub fn read_one_query(text: &str) -> OneQuery {
    let statements = match Parser::parse_sql(&GenericDialect {}, text) {
        Ok(statements) => statements,
        Err(error) => return OneQuery::Unreadable(error.to_string()),
    };
    match statements.as_slice() {
        // A statement nesting deeper than this store walks is past the depth any reading of
        // it may descend to, which is the same fault the parser's own recursion limit
        // reports — and is reported in the parser's own words, so one surface's refusal of a
        // too-deep statement reads like the other's.
        [statement] if super::telemetry_query::nests_too_deeply(statement) => {
            OneQuery::Unreadable(ParserError::RecursionLimitExceeded.to_string())
        }
        [statement @ Statement::Query(_)] => OneQuery::Query(Box::new(statement.clone())),
        [_] => OneQuery::NotAQuery,
        _ => OneQuery::NotOneStatement,
    }
}

/// `text` as the one query it is, or `None` when it is anything else — for a caller that
/// has nothing different to say about the ways it can be anything else.
pub fn one_query_of(text: &str) -> Option<Statement> {
    match read_one_query(text) {
        OneQuery::Query(statement) => Some(*statement),
        _ => None,
    }
}

/// The prefix `sqlparser` writes in front of its diagnostics, which names the parser rather
/// than the fault.
const PARSER_ERROR_PREFIX: &str = "sql parser error: ";

/// The parser's diagnosis without the crate-level prefix that names the parser rather than
/// the fault — for a surface whose recorded refusal carries the fault alone.
pub fn parser_detail(diagnosis: &str) -> &str {
    diagnosis
        .strip_prefix(PARSER_ERROR_PREFIX)
        .unwrap_or(diagnosis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_reading_classes_every_piece_of_sql_a_caller_can_submit() {
        // Rows span the classes the reading has, each in more than one form, because both
        // surfaces that take SQL map these same classes to their own wording.
        for (case, text, expected) in [
            ("a select", "SELECT * FROM logs", "query"),
            ("a select with a trailing semicolon", "SELECT 1;", "query"),
            (
                "a select behind a comment",
                "-- the day's errors\nSELECT count(*) FROM logs",
                "query",
            ),
            (
                "a common table expression",
                "WITH errors AS (SELECT * FROM logs) SELECT count(*) FROM errors",
                "query",
            ),
            ("a set operation", "SELECT 1 UNION SELECT 2", "query"),
            ("a mutation", "DELETE FROM logs", "not a query"),
            ("a definition", "CREATE TABLE logs (id INT)", "not a query"),
            ("a transaction control", "COMMIT", "not a query"),
            ("no statement at all", ";", "not one statement"),
            (
                "a query followed by a mutation",
                "SELECT * FROM logs; DROP TABLE logs",
                "not one statement",
            ),
            ("a truncated query", "SELECT * FROM", "unreadable"),
            ("an unclosed string", "SELECT * FROM logs WHERE a = 'b", "unreadable"),
            ("a misspelled keyword", "SELEC 1", "unreadable"),
        ] {
            let read = read_one_query(text);
            let class = match &read {
                OneQuery::Query(_) => "query",
                OneQuery::NotAQuery => "not a query",
                OneQuery::NotOneStatement => "not one statement",
                OneQuery::Unreadable(_) => "unreadable",
            };
            assert_eq!(
                class, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
            assert_eq!(
                one_query_of(text).is_some(),
                expected == "query",
                "case {case:?}: only one query reads as one"
            );
            if let OneQuery::Unreadable(diagnosis) = read {
                let detail = parser_detail(&diagnosis);
                assert!(
                    !detail.is_empty() && !detail.contains("sql parser error:"),
                    "case {case:?}: the detail names the fault rather than the parser, got \
                     {detail:?}"
                );
            }
        }
    }

    /// A statement nesting deeper than this store walks is refused at admission, and one
    /// within that depth is admitted — so no later walk of an admitted statement descends
    /// further than the store's own bound.
    ///
    /// The rows differ along how the text nests: a chain of set operations, which the parser
    /// builds without recursion of its own, and a chain of sub-queries, each at a length just
    /// inside the bound and at one far past it.
    #[test]
    fn a_statement_nesting_past_the_stores_bound_is_not_admitted() {
        /// One branch of a chained set operation.
        fn chained(branches: usize) -> String {
            vec!["SELECT 1"; branches].join(" UNION ")
        }
        /// `depth` sub-queries, one reading the next.
        fn nested(depth: usize) -> String {
            let mut text = "SELECT 1".to_string();
            for _ in 0..depth {
                text = format!("SELECT * FROM ({text})");
            }
            text
        }
        /// One predicate per condition, chained with `OR` — which the parser reads without
        /// recursion of its own, so what bounds the tree it builds is this store's own bound.
        fn conditions(count: usize) -> String {
            format!("SELECT 1 WHERE {}", vec!["1 = 1"; count].join(" OR "))
        }

        for (case, text, admitted) in [
            ("a short chain of set operations", chained(8), true),
            (
                "a chain just inside the bound",
                chained(super::super::telemetry_query::MAX_STATEMENT_NESTING - 1),
                true,
            ),
            (
                "a chain past the bound",
                chained(super::super::telemetry_query::MAX_STATEMENT_NESTING + 2),
                false,
            ),
            ("a few nested sub-queries", nested(8), true),
            ("a few chained conditions", conditions(8), true),
            (
                "conditions chained past the bound",
                conditions(super::super::telemetry_query::MAX_STATEMENT_NESTING + 2),
                false,
            ),
        ] {
            let read = read_one_query(&text);
            assert_eq!(
                matches!(read, OneQuery::Query(_)),
                admitted,
                "case {case:?}: expected admitted {admitted}, got {read:?}"
            );
            if !admitted {
                // Refused for the depth, in the parser's own words for exactly that fault —
                // whether this store's bound or the parser's own recursion limit stopped it.
                let OneQuery::Unreadable(diagnosis) = read else {
                    panic!("case {case:?}: expected the depth refusal")
                };
                assert!(
                    parser_detail(&diagnosis).contains("recursion limit exceeded"),
                    "case {case:?}: expected the recursion-limit diagnosis, got {diagnosis:?}"
                );
            }
        }
    }
}
