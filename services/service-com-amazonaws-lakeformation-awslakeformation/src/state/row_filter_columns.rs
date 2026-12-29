// SPDX-License-Identifier: CC0-1.0

//! The COLUMNS a data cells filter's ROW PREDICATE names, and the rule they are held to.
//!
//! RULE: a `RowFilter$FilterExpression` is "a PartiQL predicate" (`RowFilter`'s own
//! documentation, `smithy_query(query="shape",shape="RowFilter")`) over the rows of ONE Data
//! Catalog table, so every column the predicate addresses is a column of that table — the
//! same requirement the filter's two column lists are held to
//! ([`super::catalog_columns`]) — and a predicate naming a column the catalog does not record
//! for the table is refused with the modelled `InvalidInputException` (HTTP 400).
//!
//! WHICH NAMES the predicate addresses is read by PARSING it rather than by scanning its text:
//! the expression is read as an SQL-dialect predicate and the identifiers in the tree it
//! spells are the columns it addresses, so a function it calls, a string literal that happens
//! to spell a name, and a keyword of the grammar are not read as columns. A qualified,
//! dot-delimited path is answered WHOLE, because what its segments name depends on the table it
//! is read against: its first segment is a column of that table and the rest are attributes
//! inside that column's value ([`super::root_column_segment`]), unless the first segment is the
//! TABLE itself, which qualifies the column named after it.
//!
//! Nothing is refused where the predicate cannot be READ as such an expression: what columns
//! an unparseable predicate addresses is not known, and a refusal has to be grounded in
//! something a store or a parse says ([`super::missing_grant_entity`] gives the same reason for
//! a resource nothing is known about).

use ::std::ops::ControlFlow;

use ::sqlparser::ast::{Expr, Visit, Visitor};
use ::sqlparser::dialect::GenericDialect;
use ::sqlparser::parser::Parser;

/// How deeply the parser follows a predicate before it gives up on it.
///
/// CHOSEN, not an AWS limit: `FilterExpression` is bounded at 2048 characters
/// (`smithy_query(query="shape",shape="RowFilter")`), and a predicate that short can still
/// nest parentheses to that depth, so the recursion one parse spends is bounded here rather
/// than left to the text.
const MAX_PREDICATE_DEPTH: usize = 64;

/// Every column path the PartiQL predicate `expression` addresses, in the order it addresses
/// them — `None` when the text is no such predicate at all, about which nothing is known.
///
/// A path is answered as its segments, joined by the dot that delimits them and with the quotes
/// a segment may be written in taken off, so the reading of WHAT it names is left to the caller
/// that holds the table it is read against ([`super::unknown_filter_column`]).
pub fn row_filter_columns(expression: &str) -> Option<Vec<String>> {
    if expression.trim().is_empty() {
        return None;
    }
    let mut parser = Parser::new(&GenericDialect {})
        .with_recursion_limit(MAX_PREDICATE_DEPTH)
        .try_with_sql(expression)
        .ok()?;
    let parsed = parser.parse_expr().ok()?;
    // Everything the predicate says has to BE the expression: text left over past it is no
    // predicate whose remainder can be dropped.
    if parser.peek_token().token != ::sqlparser::tokenizer::Token::EOF {
        return None;
    }
    let mut addressed = Addressed(Vec::new());
    let _ = parsed.visit(&mut addressed);
    Some(addressed.0)
}

/// The columns one predicate addresses, collected as the parse tree is walked.
struct Addressed(Vec<String>);

impl Visitor for Addressed {
    type Break = ();

    fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<Self::Break> {
        match expr {
            // A bare name: the column itself.
            Expr::Identifier(identifier) => self.0.push(identifier.value.clone()),
            // A qualified path, answered whole: its segments are joined by the dot that
            // delimits them, so the caller reads what they name against the table.
            Expr::CompoundIdentifier(path) => {
                let segments: Vec<String> = path
                    .iter()
                    .map(|segment| segment.value.clone())
                    .collect();
                self.0.push(segments.join("."));
            }
            // Every other node either carries no name of its own or carries the expressions
            // the walk reaches next: a function's NAME is not an expression, so it is not read
            // as a column.
            _ => {}
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A predicate addresses the columns its identifiers name — and nothing a literal, a
    /// keyword or a function name spells.
    #[test]
    fn a_predicate_addresses_the_columns_its_identifiers_name() {
        let cases: [(&str, &str, Option<&[&str]>); 10] = [
            ("a comparison", "amount > 10", Some(&["amount"])),
            (
                "a conjunction of two columns",
                "amount > 10 AND region = 'us'",
                Some(&["amount", "region"]),
            ),
            (
                "a quoted identifier",
                "\"region\" = 'us'",
                Some(&["region"]),
            ),
            (
                "a qualified path is answered whole",
                "\"address\".\"zip\" = '98101'",
                Some(&["address.zip"]),
            ),
            (
                "a string literal spelling a name is no column",
                "region = 'amount'",
                Some(&["region"]),
            ),
            (
                "a function call names no column by its name",
                "lower(region) = 'us'",
                Some(&["region"]),
            ),
            ("the all-rows predicate", "TRUE", Some(&[])),
            (
                "a membership test",
                "region IN ('us', 'eu')",
                Some(&["region"]),
            ),
            (
                "a predicate over a parenthesised disjunction",
                "(region = 'us' OR region = 'eu') AND amount > 0",
                Some(&["region", "region", "amount"]),
            ),
            ("text that is no predicate at all", "= = =", None),
        ];
        for (case, expression, expected) in cases {
            let actual = row_filter_columns(expression);
            let expected = expected.map(|names| {
                names
                    .iter()
                    .map(|name| (*name).to_string())
                    .collect::<Vec<String>>()
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the columns {expected:?}, got {actual:?}"
            );
        }
    }
}
