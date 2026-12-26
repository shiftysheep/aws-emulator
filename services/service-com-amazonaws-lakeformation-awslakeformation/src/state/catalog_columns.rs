// SPDX-License-Identifier: CC0-1.0

//! The COLUMNS the Data Catalog records for a table, and the rule a data cells filter's
//! column lists are held to against them.
//!
//! RULE: a data cells filter is "A structure that describes certain columns on certain rows"
//! (`smithy_query(query="shape",shape="DataCellsFilter")`) OF one Data Catalog table, so the
//! columns it names are that table's own. Both lists a filter can name them in — `ColumnNames`
//! and the wildcard's `ExcludedColumnNames`, which target the same `ColumnNames` list shape
//! (`smithy_query(query="shape",shape="ColumnWildcard")`) — are checked against the column
//! list the catalog records for the table the filter is on, and a name that is not one of
//! those columns is refused with the modelled `InvalidInputException` (HTTP 400).
//!
//! WHERE IT IS APPLIED: every call that carries a whole `TableData` — `CreateDataCellsFilter`
//! and `UpdateDataCellsFilter` — before the filter's identity is weighed against this
//! service's own store, so a filter the table cannot carry is never stored and a repeat of one
//! is refused for the same reason the first was.
//!
//! The columns belong to GLUE, which owns the table definition, so they are read from its
//! store in the shared engine rather than kept a second time here
//! ([`recorded_table_columns`]). Nothing is refused where the catalog does not KNOW the table's
//! columns — a catalog this emulator holds no Data Catalog for, a database or table it does
//! not hold, or a table stored with no `StorageDescriptor` — for the reason
//! [`super::missing_grant_entity`] gives: a refusal has to be grounded in what a store says,
//! never assumed.

use super::*;

/// The columns the Data Catalog records for one table, in the order it records them — empty
/// when the catalog holds no such table or holds it with no column list at all.
///
/// Call this BEFORE locking this service's store: it takes Glue's lock itself, and never holds
/// the two at the same time.
pub fn recorded_table_columns<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    catalog_id: &str,
    database_name: &str,
    table_name: &str,
) -> Vec<String> {
    // A catalog id this emulator holds no Data Catalog under names one in another account,
    // whose contents nothing here knows ([`super::missing_grant_entity`] reads an id the same
    // way).
    if !glue_state::is_known_catalog(catalog_id) {
        return Vec::new();
    }
    let Some(catalog) = glue_state::service_state(engine) else {
        return Vec::new();
    };
    let catalog = catalog.lock();
    let Some(database) = catalog.database(region, catalog_id, database_name) else {
        return Vec::new();
    };
    let Some(stored) = database.tables.get(&glue_state::fold_name(table_name)) else {
        return Vec::new();
    };
    stored
        .storage_descriptor
        .as_ref()
        .and_then(|descriptor| descriptor.columns.as_ref())
        .map(|columns| {
            columns
                .iter()
                .map(|column| column.name.clone())
                .collect::<Vec<String>>()
        })
        .unwrap_or_default()
}

/// The TABLE COLUMN a qualified, dot-delimited column path names: the path's FIRST segment,
/// with the quotes the documented form writes a segment in taken off.
///
/// "When specifying nested attributes, use a qualified dot (.) delimited format such as
/// \"address\".\"zip\"" (`smithy_query(query="doc",shape="DataCellsFilter",
/// member="ColumnNames")`) — the nested attributes live INSIDE the outermost one's value, so
/// the first segment is the only part of a path the catalog's column list can be asked about.
/// A dot inside a quoted segment belongs to that segment rather than opening the next one,
/// which is how [`super::column_name_depth`] reads a path too.
pub fn root_column_segment(column: &str) -> String {
    let mut root = String::new();
    let mut quoted = false;
    for character in column.chars() {
        match character {
            '"' => quoted = !quoted,
            '.' if !quoted => break,
            _ => root.push(character),
        }
    }
    root
}

/// Whether `columns` — a table's own column list, as the catalog records it — holds the column
/// the path `column` names.
///
/// Compared without regard to ASCII case, the fold the Hive-compatible Data Catalog holds the
/// names it is addressed by under (`glue_state::fold_name`), so a path naming a column in
/// another casing names that same column.
fn records_column(columns: &[String], column: &str) -> bool {
    let root = root_column_segment(column);
    columns
        .iter()
        .any(|recorded| recorded.eq_ignore_ascii_case(&root))
}

/// The refusal a `TableData` naming a column the table does not have draws, or `None` when
/// every column it names is one the catalog records for that table — including when the
/// catalog records none, where nothing is known and so nothing is refused (see the module
/// docs).
///
/// The two lists are worded apart, each by its own sentence rather than by one sentence with
/// the list's name swapped into it, because a caller handed one refusal cannot otherwise tell
/// which of its lists the service read ([`super::INCLUDED_COLUMN_DOES_NOT_EXIST`] and
/// [`super::EXCLUDED_COLUMN_DOES_NOT_EXIST`]).
///
/// Call this BEFORE locking this service's store: it reads Glue's
/// ([`recorded_table_columns`]).
pub fn unknown_filter_column<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    filter: &DataCellsFilter,
) -> Option<String> {
    let columns = recorded_table_columns(
        engine,
        region,
        &filter.table_catalog_id,
        &filter.database_name,
        &filter.table_name,
    );
    if columns.is_empty() {
        return None;
    }
    if filter
        .column_names
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|column| !records_column(&columns, column))
    {
        return Some(INCLUDED_COLUMN_DOES_NOT_EXIST.to_string());
    }
    if filter
        .column_wildcard
        .as_ref()
        .and_then(|wildcard| wildcard.excluded_column_names.as_deref())
        .unwrap_or_default()
        .iter()
        .any(|column| !records_column(&columns, column))
    {
        return Some(EXCLUDED_COLUMN_DOES_NOT_EXIST.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path names the outermost attribute: the nested ones are inside that column's value,
    /// and a dot inside a quoted segment is part of the segment's own name.
    #[test]
    fn a_column_path_names_its_outermost_attribute() {
        let cases: [(&str, &str, &str); 7] = [
            ("a bare column", "card_number", "card_number"),
            ("a quoted column", "\"card_number\"", "card_number"),
            ("a nested attribute", "\"address\".\"zip\"", "address"),
            ("an unquoted nested attribute", "address.zip", "address"),
            (
                "a dot inside one quoted segment",
                "\"address.line\".\"zip\"",
                "address.line",
            ),
            ("the deepest documented nesting", "a.b.c.d.e", "a"),
            ("an empty path", "", ""),
        ];
        for (case, path, expected) in cases {
            let actual = root_column_segment(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the column {expected:?}, got {actual:?}"
            );
        }
    }

    /// A column the table records is named by any casing of it, and nothing else is.
    #[test]
    fn a_table_records_a_column_whatever_case_a_path_names_it_in() {
        let columns = vec!["card_number".to_string(), "address".to_string()];
        let cases: [(&str, &str, bool); 6] = [
            ("the column itself", "card_number", true),
            ("another casing of it", "Card_Number", true),
            ("a nested attribute of a column it has", "\"address\".\"zip\"", true),
            ("a column it does not have", "ssn", false),
            // The character range `ColumnNames` admits stops below this byte, so a name
            // carrying it can name no column of any table.
            ("the same name with a control byte", "card_number\u{1}", false),
            ("a nested attribute of a column it does not have", "ssn.area", false),
        ];
        for (case, path, expected) in cases {
            let actual = records_column(&columns, path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected recorded={expected}, got {actual}"
            );
        }
    }
}
