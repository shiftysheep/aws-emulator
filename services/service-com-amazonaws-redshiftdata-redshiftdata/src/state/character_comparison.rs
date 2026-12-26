// SPDX-License-Identifier: CC0-1.0

//! How the warehouse COMPARES two character values: a value's trailing blanks
//! are no part of what it is.
//!
//! A data warehouse states (the *Character types* chapter, "Significance of
//! trailing blanks") that the trailing blanks of a `CHAR` or `VARCHAR` value are
//! insignificant when two values are compared, so two character values that
//! differ only in the length of a blank tail are the SAME value to every
//! comparison the warehouse makes of them: an equality, an inequality, an
//! ordering, a join predicate, a grouping key, a `DISTINCT`. That is what makes
//! the three forms one value takes in three differently-wide columns — the same
//! text cut to each column's width, which is exactly what a blank overflow
//! stores ([`super::character_width`]) — compare equal to each other and to the
//! text with no tail at all.
//!
//! The engine behind this service compares the stored BYTES, so a padded value
//! never equals its unpadded form and a predicate over character columns of
//! different declared widths silently answers no row.
//!
//! So the comparison is put where the engine has none, the same way the width
//! constraint is ([`super::character_width`]): the engine carries a COLLATING
//! SEQUENCE per character column, and the one that ignores a value's trailing
//! blanks is declared on every character column a statement creates
//! ([`collated`]). From there the engine itself applies it wherever two values
//! of such a column are COMPARED — an equality or an inequality in a `WHERE` or
//! a join's `ON`, the keys of a `GROUP BY`, a `DISTINCT`, an `ORDER BY`, the
//! list of an `IN` — rather than this crate rewriting each of those places, and
//! a value is STORED exactly as the column takes it: a collating sequence
//! decides how values compare and never what they are. A PATTERN predicate
//! (`LIKE`, `SIMILAR TO`) is the pattern operator's own reading of the value
//! rather than a comparison of two values, so a collating sequence governs none
//! of those, here or on the warehouse.
//!
//! The declaration is made on the PARSE — the statement is re-rendered from the
//! tree it changed — so nothing is spliced into the submitted text, and a column
//! whose statement already names a collating sequence keeps the one it named.
//!
//! It reaches every column a statement DECLARES a character type for: the
//! columns of a `CREATE TABLE`, and a column an `ALTER TABLE` adds. A relation
//! whose columns the ENGINE derives instead — one created from a query, whose
//! projection declares no type at all — carries no character declaration to
//! collate, which is the same boundary the width constraint beside this one has.

use sqlparser::ast::{
    AlterTableOperation, ColumnDef, ColumnOption, ColumnOptionDef, Ident, ObjectName,
    ObjectNamePart, Statement,
};

/// The collating sequence that ignores a value's trailing blanks, under the name
/// the engine carries it under: comparing two values under it disregards the
/// blank tail of either, which is what the warehouse's character types do. One
/// of the engine's own three built-in sequences, so a column declares it without
/// anything being registered for it.
const BLANK_TAIL_COLLATION: &str = "RTRIM";

/// Declare that collating sequence on every CHARACTER column `statement`
/// creates, and report whether anything was declared.
///
/// A column of any other type is left alone: a collating sequence says how
/// character values compare, and the warehouse's rule about trailing blanks is a
/// rule about its character types. Which declarations are character ones is read
/// from the one catalogue of them this crate keeps
/// ([`super::character_width::declared`]), so the width constraint and the
/// comparison cover exactly the same types.
pub fn collated(statement: &mut Statement) -> bool {
    let mut changed = false;
    match statement {
        Statement::CreateTable(create) => {
            for column in &mut create.columns {
                changed |= collate(column);
            }
        }
        // A column ADDED to a table is created exactly as one declared with the
        // table is.
        Statement::AlterTable { operations, .. } => {
            for operation in operations.iter_mut() {
                if let AlterTableOperation::AddColumn { column_def, .. } = operation {
                    changed |= collate(column_def);
                }
            }
        }
        _ => {}
    }
    changed
}

/// Declare it on one column, and report whether it was declared.
fn collate(column: &mut ColumnDef) -> bool {
    if super::character_width::declared(&column.data_type.to_string()).is_none() {
        return false;
    }
    // A statement that names a collating sequence of its own has said how this
    // column's values compare, and nothing here overrides it.
    if column
        .options
        .iter()
        .any(|option| matches!(option.option, ColumnOption::Collation(_)))
    {
        return false;
    }
    column.options.push(ColumnOptionDef {
        name: None,
        option: ColumnOption::Collation(ObjectName(vec![ObjectNamePart::Identifier(Ident::new(
            BLANK_TAIL_COLLATION,
        ))])),
    });
    true
}

#[cfg(test)]
mod tests {
    use sqlparser::dialect::RedshiftSqlDialect;
    use sqlparser::parser::Parser;

    use super::*;

    /// The statement as the engine runs it, once the collating sequence has been
    /// declared on whatever character columns it creates.
    fn rendered(sql: &str) -> (String, bool) {
        let dialect = RedshiftSqlDialect {};
        let mut statements =
            Parser::parse_sql(&dialect, sql).unwrap_or_else(|error| panic!("{sql:?}: {error}"));
        let [statement] = statements.as_mut_slice() else {
            panic!("{sql:?}: one statement");
        };
        let changed = collated(statement);
        (statement.to_string(), changed)
    }

    /// RULE: every character column a statement creates carries the collating
    /// sequence that ignores trailing blanks, and no other column does.
    ///
    /// The rows span both character families and their aliases, a declaration
    /// naming no length, the types that are not character types at all, the
    /// statement that ADDS a column to an existing table, and a declaration that
    /// already names a collating sequence of its own.
    #[test]
    fn every_character_column_created_compares_without_its_blank_tails() {
        let cases = [
            ("CREATE TABLE t (v VARCHAR(2))", 1, 1),
            ("CREATE TABLE t (v CHAR(8))", 1, 1),
            ("CREATE TABLE t (v NCHAR(2))", 1, 1),
            ("CREATE TABLE t (v NVARCHAR(2))", 1, 1),
            ("CREATE TABLE t (v CHARACTER VARYING(2))", 1, 1),
            // A declaration naming no length is a character column all the same.
            ("CREATE TABLE t (v TEXT)", 1, 1),
            ("CREATE TABLE t (v VARCHAR)", 1, 1),
            ("CREATE TABLE t (v BPCHAR)", 1, 1),
            // One per character column, and none for the others.
            (
                "CREATE TABLE t (id INT NOT NULL, narrow VARCHAR(2), wide VARCHAR(4), n DECIMAL(10, 2))",
                2,
                1,
            ),
            ("CREATE TABLE t (id INTEGER, n DECIMAL(10, 2), b BOOLEAN)", 0, 0),
            ("CREATE TABLE t (d DATE, s SUPER, v VARBYTE(64))", 0, 0),
            // A column ADDED to a table, and one added that is not a character
            // column.
            ("ALTER TABLE t ADD COLUMN v VARCHAR(4)", 1, 1),
            ("ALTER TABLE t ADD COLUMN n BIGINT", 0, 0),
            // Nothing to declare it on, and nothing that creates a column.
            ("SELECT * FROM t WHERE v = 'ab'", 0, 0),
            ("INSERT INTO t (v) VALUES ('ab  ')", 0, 0),
        ];
        for (sql, declarations, changed) in cases {
            let (rendered, reported) = rendered(sql);
            let declared = rendered.matches("COLLATE RTRIM").count();
            assert_eq!(
                declared, declarations,
                "case {sql:?}: expected {declarations} collated columns, got {declared} in \
                 {rendered:?}"
            );
            assert_eq!(
                usize::from(reported),
                changed,
                "case {sql:?}: the statement is re-rendered exactly when a column was collated, \
                 got {reported}"
            );
        }
    }

    /// RULE, on a declaration that names a collating sequence of its own: it is
    /// kept, and no second one is declared beside it.
    #[test]
    fn a_declared_collating_sequence_is_left_as_the_statement_named_it() {
        let sql = "CREATE TABLE t (v VARCHAR(4) COLLATE NOCASE)";
        let (rendered, changed) = rendered(sql);
        assert!(
            !changed,
            "case {sql:?}: a column that names its own collating sequence changes nothing, got \
             {rendered:?}"
        );
        assert!(
            !rendered.contains("RTRIM"),
            "case {sql:?}: the named collating sequence is the one kept, got {rendered:?}"
        );
    }
}
