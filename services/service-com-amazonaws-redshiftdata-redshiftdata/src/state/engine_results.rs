// SPDX-License-Identifier: CC0-1.0

//! Running ONE statement on the engine, and the rows it answered rendered as
//! the result set the Data API reports.
//!
//! The engine prepares the statement, binds the submission's parameters to it
//! and steps it; each value that comes back is rendered as the field its
//! column's declared type carries ([`field_from`]), and nothing is kept past
//! the caps one submission's result is held to.

use super::*;

/// Prepare, bind and run one statement on the engine, keeping no more of its
/// result than `budget` — its SUBMISSION's remaining retained-result budget —
/// still allows.
pub(super) fn execute_once(
    connection: &rusqlite::Connection,
    sql: &str,
    parameters: &[SqlParameter],
    binding: Binding,
    budget: &mut Retention,
) -> Result<Produced, ExecutionFailure> {
    let mut statement = connection.prepare(sql)?;

    // Redshift's `Parameters` are named (`:name`), and so are SQLite's, so the
    // names bind straight through. Which of them this statement gets is
    // [`Binding`]'s decision, and whether a name is in the statement at all is
    // the ENGINE's answer (`parameter_index`), never a scan of the SQL text.
    let names: Vec<String> = parameters
        .iter()
        .map(|parameter| format!(":{}", parameter.name))
        .collect();
    let mut bound: Vec<(&str, &dyn rusqlite::ToSql)> = Vec::with_capacity(names.len());
    for (name, parameter) in names.iter().zip(parameters.iter()) {
        if binding == Binding::Referenced && statement.parameter_index(name)?.is_none() {
            continue;
        }
        bound.push((name.as_str(), &parameter.value as &dyn rusqlite::ToSql));
    }

    if statement.column_count() == 0 {
        return affected_rows::produced(connection, &mut statement, bound.as_slice());
    }

    // Column names and declared types are read before the query starts, so the
    // immutable borrow of the prepared statement ends before `query` takes it
    // mutably.
    let columns: Vec<(String, Option<String>)> = statement
        .columns()
        .map(|column| {
            (
                column.name().to_string(),
                column.decl_type().map(str::to_ascii_lowercase),
            )
        })
        .collect();
    // What the STATEMENT says about those columns: the relation a column is
    // read from, with the nullability that relation declares for it, and the
    // type a computed column is cast to — neither of which the engine's
    // prepared statement exposes.
    let names: Vec<String> = columns.iter().map(|(name, _)| name.clone()).collect();
    let read = column_origins::result_columns(connection, sql, &names);
    // A column the engine declares a type for reports THAT type; a computed one
    // reports the type the statement casts it to, and one that is neither is
    // inferred from the values it produces.
    let declared: Vec<Option<ColumnType>> = columns
        .iter()
        .zip(read.iter())
        .map(|((_, decl), read)| {
            decl.as_deref()
                .map(ColumnType::from_declared)
                .or_else(|| read.declared.clone())
        })
        .collect();

    let mut rows = statement.query(bound.as_slice())?;
    let mut records: Vec<Vec<Field>> = Vec::new();
    // What HOLDING the result costs this process, which is what the retention
    // budget is counted in. The size the statement REPORTS is the size of the
    // result itself ([`result_size`]), a different number.
    let mut retained: usize = 0;
    let mut cells: usize = 0;
    let mut observed: Vec<Option<ColumnType>> = declared.clone();
    while let Some(row) = rows.next()? {
        if records.len() >= budget.rows_left {
            return Err(bound_reached(format!(
                "the result set exceeded the {} rows this submission may still retain, of this \
                 emulator's bound of {MAX_RESULT_ROWS}",
                budget.rows_left
            )));
        }
        if cells.saturating_add(columns.len()) > budget.cells_left {
            return Err(bound_reached(format!(
                "the result set exceeded the {} values this submission may still retain, of this \
                 emulator's bound of {MAX_RESULT_CELLS}",
                budget.cells_left
            )));
        }

        // Size the row BEFORE materialising any of it. `get_ref` borrows the
        // engine's own buffer and copies nothing, while `field_from` allocates an
        // owned copy of every value, so a row that would take the result set past
        // its budget is measured and then refused rather than allocated — one
        // very large value cannot be materialised by checking after the fact.
        let mut row_retained: usize = 0;
        for index in 0..columns.len() {
            let value = row.get_ref(index)?;
            row_retained = row_retained.saturating_add(value_bytes(value));
        }
        if retained.saturating_add(row_retained) > budget.bytes_left {
            return Err(bound_reached(format!(
                "the result set exceeded the {} bytes this submission may still retain, of this \
                 emulator's bound of {MAX_RESULT_BYTES}",
                budget.bytes_left
            )));
        }
        retained = retained.saturating_add(row_retained);
        cells += columns.len();

        let mut record = Vec::with_capacity(columns.len());
        for (index, declared_type) in declared.iter().enumerate() {
            let value = row.get_ref(index)?;
            // A column the engine declares a type for reports THAT type; one
            // without is inferred from the values it produces, and the inferred
            // type has to hold every one of them (see
            // [`ColumnType::widened_with`]), so every row is looked at rather
            // than only the first non-NULL one.
            if declared_type.is_none() {
                observed[index] = ColumnType::widened_with(observed[index].take(), value);
            }
            record.push(field_from(value, declared_type.as_ref()));
        }
        records.push(record);
    }

    let column_metadata: Vec<ColumnMetadata> = columns
        .iter()
        .zip(observed.iter())
        .zip(read.iter())
        .map(|(((name, _), column_type), read)| {
            column_metadata(name, column_type.as_ref(), read.origin.as_ref())
        })
        .collect();

    // The result is kept, so its cost is charged to the submission — only here,
    // on the path that returns it: a statement that failed above dropped every
    // row it had materialised and so spends nothing.
    budget.spend(records.len(), cells, retained);

    // What the statement REPORTS as its `ResultSize`: the bytes the warehouse
    // returned for the result, read off the result itself.
    let reported = result_size(&records);

    Ok(Produced::Rows(
        ResultSet {
            column_metadata,
            rows: records,
        },
        reported,
        retained,
    ))
}

/// Report a retention bound as a statement failure.
pub(super) fn bound_reached(message: String) -> ExecutionFailure {
    ExecutionFailure::Bound(message)
}

/// What HOLDING one value costs this process: the bytes the engine spends on it,
/// which is what the retained-result bounds are counted in.
///
/// NOT the size a statement reports for its result ([`result_size`]): that is the
/// size of the RESULT — the bytes the warehouse returned for its rows — and a
/// value's storage class in this process is no part of it.
pub(super) fn value_bytes(value: rusqlite::types::ValueRef<'_>) -> usize {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => 0,
        ValueRef::Integer(_) => std::mem::size_of::<i64>(),
        ValueRef::Real(_) => std::mem::size_of::<f64>(),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes.len(),
    }
}

/// Map one engine value onto the modelled `Field` union.
///
/// The column's TYPE decides the member, not the storage class the engine
/// happened to use: `longValue` and `booleanValue` are stored identically by
/// SQLite, and an EXACT-numeric column (`DECIMAL`/`NUMERIC`) is reported under
/// `stringValue` carrying the value at the column's declared scale. A JSON
/// number cannot carry that scale, and rendering it would round-trip the value
/// through binary floating point, so `doubleValue` is for the APPROXIMATE
/// numeric types (`REAL`, `DOUBLE PRECISION`) alone. The exact INTEGER types
/// keep their own member, `longValue`, which loses nothing. A SEMI-STRUCTURED
/// column is reported under `stringValue` carrying the value's JSON text
/// ([`semi_structured`]), which is the form the warehouse prints such a value
/// in and the only member the union has for it.
pub(super) fn field_from(value: rusqlite::types::ValueRef<'_>, column_type: Option<&ColumnType>) -> Field {
    use rusqlite::types::ValueRef;
    if let Some(column_type) = column_type.filter(|column_type| column_type.is_exact_numeric()) {
        if let Some(rendered) = exact_numeric(value, column_type.declared_scale()) {
            return Field::stringValue(rendered);
        }
    }
    // A SEMI-STRUCTURED column carries its value's JSON text, which the union
    // has no member of its own for ([`semi_structured`]).
    if column_type.is_some_and(ColumnType::is_semi_structured) {
        if let Some(json) = semi_structured::json_text(value) {
            return Field::stringValue(json);
        }
    }
    match value {
        ValueRef::Null => Field::isNull(true),
        ValueRef::Integer(integer) => {
            if column_type.is_some_and(|column_type| column_type.name == "bool") {
                Field::booleanValue(integer != 0)
            } else {
                Field::longValue(integer)
            }
        }
        ValueRef::Real(double) => Field::doubleValue(double),
        ValueRef::Text(bytes) => Field::stringValue(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => Field::blobValue(bytes.to_vec()),
    }
}

/// Render one value of an exact-numeric column as the decimal text that
/// column's declaration calls for: the value with exactly `scale` digits after
/// the decimal point.
///
/// `None` for a value that is not one of the column's numbers — a NULL, or text
/// or bytes the engine kept verbatim — which is reported under the member that
/// matches what it actually is rather than dressed up as a number.
///
/// The rendered text is BOUNDED here as well as where the scale is read
/// ([`ColumnType::declared_scale`]): a declaration naming more digits than an
/// exact-numeric column can have ([`MAX_NUMERIC_SCALE`]) renders at that many,
/// so one value's text is its own digits plus at most that many however the
/// engine spells the type the caller declared.
pub(super) fn exact_numeric(value: rusqlite::types::ValueRef<'_>, scale: usize) -> Option<String> {
    use rusqlite::types::ValueRef;
    let scale = scale.min(usize::try_from(MAX_NUMERIC_SCALE).unwrap_or(0));
    match value {
        // Scaled from the INTEGER itself rather than through a float, so a
        // value past what a double can hold exactly keeps every digit.
        ValueRef::Integer(integer) if scale == 0 => Some(integer.to_string()),
        ValueRef::Integer(integer) => Some(format!("{integer}.{}", "0".repeat(scale))),
        ValueRef::Real(double) => Some(format!("{double:.scale$}")),
        ValueRef::Null | ValueRef::Text(_) | ValueRef::Blob(_) => None,
    }
}
