// SPDX-License-Identifier: CC0-1.0

//! What TYPE one expression of a submitted statement has, resolved against the Data Catalog
//! while the statement is PLANNED.
//!
//! A query's `typeof(<expression>)` answers the type of the expression, not of the value it
//! evaluated to: it is resolved once, when the statement is analysed, so it is the same
//! answer for every row — including for a column whose every field reads as NULL, which has
//! the type the catalog declares for it all the same.
//!
//! The engine under [`crate::state::query_engine`] cannot answer that question: it is handed
//! the rows a catalog table was materialised as and knows only the storage class each value
//! is held in. So the question is answered HERE, where the catalog has just said what each
//! column of each relation the statement reads is declared as
//! ([`super::hive_types::reported_type`]), by resolving each such call in the PARSE of the
//! statement before the engine is handed anything.
//!
//! What is resolved is only what the catalog decides: a reference to a column of a relation
//! the statement reads, and the type a `CAST` names. An expression whose type neither of
//! those fixes — a literal, an arithmetic or function result — is left exactly as the
//! statement wrote it, because nothing here may invent a type the catalog did not state.

use ::std::collections::HashMap;
use ::std::ops::ControlFlow;

use ::service_com_amazonaws_glue_awsglue::state as glue_state;
use ::sqlparser::ast::{
    Expr, Function, FunctionArg, FunctionArgExpr, FunctionArguments, SelectItem, SetExpr,
    Statement as SqlStatement, TableFactor, Value as SqlValue,
};

use super::hive_types;
use super::statement::{DeclaredColumn, Position};
use crate::state::sql_walk::{walk, Expressions, SqlReader};

/// The function whose answer is the TYPE of its one argument, as Athena's SQL names it.
const TYPE_OF: &str = "typeof";

/// The readings whose answer is an ARRAY BUILT out of the values they are given, so the
/// elements of that array are of their argument's own type.
///
/// Source: Trino's aggregate-functions chapter, `array_agg(x) → array(T)` — "an array created
/// from the input x elements".
const ARRAY_BUILDING_READINGS: &[&str] = &["array_agg"];

/// The readings whose answer is an array of the ELEMENTS of the array they are given, so its
/// type is that argument's own type.
///
/// Source: Trino's array-functions chapter — `array_sort(x) → array(T)`,
/// `array_distinct(x) → array(T)` and `slice(x, start, length) → array(T)` each answer an array
/// of the elements x holds.
const ARRAY_PRESERVING_READINGS: &[&str] = &["array_sort", "array_distinct", "slice"];

/// What type each column the statement can read is declared as.
///
/// Keyed by the column name folded the way the catalog folds one, because a statement
/// resolves a column name without regard to case. The value is the type name a query
/// reports for that column, and `None` where no single name is reported for it — which is
/// also what a name two relations of the statement declare DIFFERENTLY resolves to, since
/// such a reference is not one column's.
#[derive(Debug, Default, Clone)]
pub struct ColumnTypes {
    /// Folded column name -> the reported type name, where exactly one is known.
    held: HashMap<String, Option<String>>,
    /// Folded column name -> the RECORD type it is declared as, for a column whose values are
    /// a structure: such a column reports no single type name of its own, and a reading INTO
    /// it answers the type of the field it reads ([`ColumnTypes::field_type`]).
    nested: HashMap<String, String>,
}

impl ColumnTypes {
    /// The types the columns `columns` declare, as the catalog recorded them.
    pub fn of<'c>(columns: impl IntoIterator<Item = &'c DeclaredColumn>) -> Self {
        let mut types = Self::default();
        for column in columns {
            types.declare(&column.name, &column.data_type);
        }
        types
    }

    /// Record that the column `name` is declared as the catalog type `data_type`.
    ///
    /// A name already recorded under ANOTHER type carries no type after this: a reference to
    /// it names no one column, so the statement's own text decides nothing about its type.
    fn declare(&mut self, name: &str, data_type: &str) {
        if hive_types::is_nested(data_type) {
            self.nested
                .insert(glue_state::fold_name(name), data_type.to_string());
        }
        self.record(name, hive_types::reported_type(data_type));
    }

    /// The type a READING INTO a column whose values are a structure answers: the type of the
    /// field the reading addresses, resolved through the record type that column is declared
    /// as.
    ///
    /// `parts` are the parts of the qualified name the statement wrote, in order: the FIRST
    /// part naming such a column is the structure, and every part after it is a step into it —
    /// which is the same reading the statement's own values are resolved by
    /// ([`super::nested_values`]). `None` where the name steps into no structure at all, and
    /// where the field it reaches is itself a structure, whose SQL name is written out of its
    /// own fields.
    fn field_type(&self, parts: &[::sqlparser::ast::Ident]) -> Option<String> {
        let at = parts
            .iter()
            .position(|part| self.nested.contains_key(&glue_state::fold_name(&part.value)))?;
        let mut declared = self
            .nested
            .get(&glue_state::fold_name(&parts.get(at)?.value))?
            .clone();
        let steps = parts.get(at + 1..)?;
        if steps.is_empty() {
            return None;
        }
        for step in steps {
            declared = hive_types::field_type(&declared, &step.value)?;
        }
        hive_types::reported_type(&declared)
    }

    /// Record that the column `name` is REPORTED as the type `reported`.
    ///
    /// The seam for a column no catalog entry declares: a VIEW's columns are the ones its own
    /// query projects, each with the type that query's own signature gives it
    /// (`super::super::query_engine::projected_columns`), so a statement that reads one of them
    /// reads a column of that type. A name two relations report differently carries none, as a
    /// declared one does ([`Self::declare`]).
    pub fn report(&mut self, name: &str, reported: &str) {
        self.record(name, Some(reported.to_string()));
    }

    /// Record `reported` as the type of the column `name`; see [`Self::declare`].
    fn record(&mut self, name: &str, reported: Option<String>) {
        self.held
            .entry(glue_state::fold_name(name))
            .and_modify(|held| {
                if *held != reported {
                    *held = None;
                }
            })
            .or_insert(reported);
    }

    /// The type name reported for the column `name`, where exactly one is known.
    fn reported(&self, name: &str) -> Option<&str> {
        self.held.get(&glue_state::fold_name(name))?.as_deref()
    }

    /// These types, together with the ones the statement's OWN TEXT fixes for the columns of a
    /// relation it WRITES OUT: an inline table whose rows the statement writes
    /// (`FROM (VALUES …) AS t(x)`) and a derived query whose projection names one column each.
    ///
    /// No catalog entry declares such a column — the relation is the statement's own — so what
    /// types it is the expressions standing in it, read exactly as the type of any other
    /// expression is ([`type_of`]). A name the catalog declares AND such a relation carries
    /// under another type reports neither, as two catalog declarations of one name do
    /// ([`Self::declare`]).
    ///
    /// The same relations are read for the type a RESULT COLUMN reports
    /// (`super::super::query_engine::projection`), and the two readings answer in the two type
    /// vocabularies those questions are asked in: a result column reports the Athena type name
    /// and the precision and scale `ColumnInfo` carries, while what is wanted here is the full
    /// type name Athena's SQL WRITES — a length, a precision and a collection's element types
    /// included — which is what `typeof` answers with.
    #[must_use]
    fn with_written_relations(&self, statement: &SqlStatement) -> Self {
        let mut held = self.clone();
        let mut reading = WrittenRelations { into: &mut held };
        walk(statement, &mut reading);
        held
    }
}

/// Records the columns of every relation a statement WRITES OUT, under the names its alias
/// gives them ([`ColumnTypes::with_written_relations`]).
struct WrittenRelations<'t> {
    /// Where the columns are recorded.
    into: &'t mut ColumnTypes,
}

impl SqlReader for WrittenRelations<'_> {
    fn read_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<()> {
        let TableFactor::Derived {
            subquery,
            alias: Some(alias),
            ..
        } = factor
        else {
            return ControlFlow::Continue(());
        };
        // Only the columns the relation's own alias NAMES are recorded: they are the names the
        // rest of the statement reads them under, and a relation that names none carries no
        // name for a reference to resolve against.
        let named = written_column_types(subquery);
        if alias.columns.is_empty() || named.len() != alias.columns.len() {
            return ControlFlow::Continue(());
        }
        for (column, reported) in alias.columns.iter().zip(named) {
            if let Some(reported) = reported {
                self.into.report(&column.name.value, &reported);
            }
        }
        ControlFlow::Continue(())
    }
}

/// The type each column of a relation the statement writes out has, in column order — `None`
/// for a column whose type its own text fixes none of, and an EMPTY list for a relation whose
/// columns this reading does not name at all.
fn written_column_types(query: &::sqlparser::ast::Query) -> Vec<Option<String>> {
    let empty = ColumnTypes::default();
    match query.body.as_ref() {
        // A derived query's columns are the expressions it projects, each typed as it stands.
        SetExpr::Select(select) => select
            .projection
            .iter()
            .map(|item| match item {
                SelectItem::UnnamedExpr(expression) => type_of(expression, &empty),
                SelectItem::ExprWithAlias { expr, .. } => type_of(expr, &empty),
                // A wildcard stands for as many columns as the relation it reads holds, so the
                // columns cannot be matched up with the names the alias gives them.
                SelectItem::Wildcard(..) | SelectItem::QualifiedWildcard(..) => None,
            })
            .collect(),
        // An INLINE TABLE's columns are the values its rows hold, by position: a column every
        // row types the same way has that type, and one two rows type DIFFERENTLY has none. A
        // row whose expression fixes no type says nothing about the column — a value of a
        // declared type and a computed one stand in the same column — so it is passed over.
        SetExpr::Values(values) => {
            let width = values.rows.iter().map(Vec::len).max().unwrap_or_default();
            (0..width)
                .map(|position| {
                    let mut held: Option<String> = None;
                    for row in &values.rows {
                        let Some(found) =
                            row.get(position).and_then(|value| type_of(value, &empty))
                        else {
                            continue;
                        };
                        if held.as_deref().is_some_and(|held| held != found) {
                            return None;
                        }
                        held = Some(found);
                    }
                    held
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Resolve every `typeof(<expression>)` in `statement` whose answer the catalog fixes to the
/// type name itself.
///
/// The call is replaced in the PARSE, by a character literal of that one type name, so the
/// statement the engine is handed carries the answer the analysis reached and nothing is
/// spliced into the submitted text. A call this resolution cannot answer is left as it
/// stands.
pub fn resolve(statement: &mut SqlStatement, types: &ColumnTypes) {
    let _ = resolved_any(statement, types);
}

/// The same, answering whether anything was resolved at all.
fn resolved_any(statement: &mut SqlStatement, types: &ColumnTypes) -> bool {
    // Beside the columns the catalog declares, the ones the statement's OWN TEXT fixes: a
    // relation the statement writes out carries columns no catalog entry declares, and a
    // reference to one of them has the type that relation gives it.
    let types = types.with_written_relations(statement);
    // Walked through the one walk over a statement's expressions in this crate.
    super::statement::replace_expressions(statement, &mut |expression| {
        resolved_call(expression, &types)
            .map(|named| Expr::Value(SqlValue::SingleQuotedString(named).with_empty_span()))
    })
}

/// `sql` with every such call resolved, or `None` when the statement carries none this
/// resolution can answer — in which case the submitted text is what runs.
///
/// The text seam, for a statement whose relations are never resolved against the catalog at
/// all: one that names NO relation is handed straight to the engine, and the type of an
/// expression its own text fixes — a literal, a cast, a reading whose signature fixes its
/// result type — is an answer the engine cannot give either.
#[must_use]
pub fn resolved_text(sql: &str, types: &ColumnTypes) -> Option<String> {
    let mut statements = super::statement::parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    let mut statement = statements.remove(0);
    resolved_any(&mut statement, types).then(|| statement.to_string())
}

/// The type name `expression` answers, when it is a `typeof` call this resolution can
/// answer.
fn resolved_call(expression: &Expr, types: &ColumnTypes) -> Option<String> {
    let Expr::Function(function) = expression else {
        return None;
    };
    let name = folded_function_name(function)?;
    if name != TYPE_OF {
        return None;
    }
    let FunctionArguments::List(arguments) = &function.args else {
        return None;
    };
    let [FunctionArg::Unnamed(FunctionArgExpr::Expr(argument))] = arguments.args.as_slice() else {
        return None;
    };
    type_of(argument, types)
}

/// The name of `function` as a call is matched by: the LAST part of its name — a qualified name
/// names the same function — read without its quoting and folded, because a function name is
/// matched without regard to case.
fn folded_function_name(function: &Function) -> Option<String> {
    Some(
        function
            .name
            .0
            .last()?
            .to_string()
            .trim_matches('"')
            .to_ascii_lowercase(),
    )
}

/// The types whose name carries a FRACTIONAL-SECOND PRECISION, by the word their name starts
/// with: the time of day and the timestamp, each written with or without a zone.
///
/// Source: Athena's "Data types in Amazon Athena" reference, which gives the two as
/// `time(precision)` and `timestamp(precision)` (also with a time zone) and states that
/// precision as optional — the engine's own parameter, which a name that does not write it
/// still has ([`DEFAULT_FRACTIONAL_PRECISION`]).
const FRACTIONAL_SECOND_TYPES: &[&str] = &["time", "timestamp"];

/// The fractional-second precision a type of [`FRACTIONAL_SECOND_TYPES`] HAS where no name
/// writes one: milliseconds, which is the precision that reference states the engine's
/// `timestamp` and `time` default to.
const DEFAULT_FRACTIONAL_PRECISION: u32 = 3;

/// `reported` as the engine's SQL WRITES that type's name.
///
/// A type that carries a parameter has it in its name wherever that name is written out, so a
/// name the catalog or the statement wrote WITHOUT one still carries the parameter the type
/// has: the two fractional-second types above are named with their precision — the one written
/// where one is written, and the default where none is
/// ([`DEFAULT_FRACTIONAL_PRECISION`]) — while the name a RESULT COLUMN reports keeps the
/// unparameterised form `ColumnInfo$Type` carries, which is the other vocabulary the same type
/// is named in (see [`ColumnTypes::with_written_relations`]).
///
/// The parameter goes where the name writes it: after the type's first word, so a name that
/// carries words after it reads back as one name again (`timestamp(3) with time zone`). A name
/// that already writes its parameter carries it in that first word and is answered as it
/// stands, which makes this idempotent over a name built out of other names.
fn sql_type_name(reported: &str) -> String {
    let (head, tail) = reported.split_once(' ').unwrap_or((reported, ""));
    if !FRACTIONAL_SECOND_TYPES.contains(&head) {
        return reported.to_string();
    }
    let precision = DEFAULT_FRACTIONAL_PRECISION;
    if tail.is_empty() {
        format!("{head}({precision})")
    } else {
        format!("{head}({precision}) {tail}")
    }
}

/// The type `expression` has by what the catalog declared or the statement wrote, or `None`
/// where neither fixes one — named as the engine's SQL writes that type ([`sql_type_name`]).
fn type_of(expression: &Expr, types: &ColumnTypes) -> Option<String> {
    named_type(expression, types).map(|named| sql_type_name(&named))
}

/// The type `expression` has, as the catalog reports it and the statement's own text names
/// it — the reading [`type_of`] names the answer of.
fn named_type(expression: &Expr, types: &ColumnTypes) -> Option<String> {
    match expression {
        // A parenthesised expression is the expression inside it.
        Expr::Nested(inner) => type_of(inner, types),
        Expr::Identifier(ident) => types.reported(&ident.value).map(str::to_string),
        // A qualified name's LAST part is the column; the ones in front of it name the
        // relation it is read from — unless one of them names a column whose values are a
        // STRUCTURE, in which case the parts after it step INTO that structure and the
        // reading answers the type of the field it reaches.
        Expr::CompoundIdentifier(parts) => types.field_type(parts).or_else(|| {
            types
                .reported(&parts.last()?.value)
                .map(str::to_string)
        }),
        // A conversion has the type it converts TO, which the statement wrote down.
        Expr::Cast { data_type, .. } => hive_types::reported_type(&data_type.to_string()),
        // A CALL whose own signature fixes a result type has that type, whatever it is applied
        // to: the one place that signature is written down is the projection's own reading of
        // it (`super::super::query_engine::signature_type_name`), so the type a column of such
        // a call reports and the type `typeof` answers for it are one answer.
        Expr::Function(function) => call_type(function, types),
        // An ARRAY the statement WRITES OUT is an array OF the type its elements have, every
        // one of which has to be that one type for the collection to be named at all.
        Expr::Array(array) => element_type(&array.elem, types).map(|element| array_of(&element)),
        // A LITERAL has the type its own text names: a character literal the character type
        // of its own length, and a number written without a point one of the whole-number
        // types by the width it needs.
        Expr::Value(value) => literal_type(&value.value),
        _ => None,
    }
}

/// The type the CALL `function` answers.
///
/// A call that answers a COLLECTION is named with its ELEMENT type too, which is how Athena's
/// SQL names a collection type — `array(integer)` rather than the bare `array`, since what a
/// collection IS is fixed by what it holds. The element type is the one the call's own argument
/// has: the values a reading BUILDS an array out of, or the array whose elements a reading
/// answers. A call whose element type nothing fixes is named by its own type name alone.
fn call_type(function: &Function, types: &ColumnTypes) -> Option<String> {
    let named = folded_function_name(function)?;
    let signature = crate::state::query_engine::signature_type_name(&named);
    if signature == Some(hive_types::ARRAY_TYPE) {
        if let Some(parameterized) = array_type_of(&named, function, types) {
            return Some(parameterized);
        }
    }
    signature.map(str::to_string)
}

/// The PARAMETERIZED name of the array the reading `named` answers, where the statement fixes
/// what its elements are — and `None` where it does not, which leaves the reading named by its
/// collection type alone.
fn array_type_of(named: &str, function: &Function, types: &ColumnTypes) -> Option<String> {
    let FunctionArguments::List(arguments) = &function.args else {
        return None;
    };
    let [FunctionArg::Unnamed(FunctionArgExpr::Expr(argument)), ..] = arguments.args.as_slice()
    else {
        return None;
    };
    let argument = type_of(argument, types)?;
    if ARRAY_BUILDING_READINGS.contains(&named) {
        return Some(array_of(&argument));
    }
    // A reading that answers the elements of the array it is given answers an array of exactly
    // those elements, so its type is the argument's own — where that argument IS an array.
    if ARRAY_PRESERVING_READINGS.contains(&named) {
        return argument
            .starts_with(&format!("{}(", hive_types::ARRAY_TYPE))
            .then_some(argument);
    }
    None
}

/// The ONE type every expression of `elements` has, and `None` where they do not all have one
/// type the statement fixes.
fn element_type(elements: &[Expr], types: &ColumnTypes) -> Option<String> {
    let mut held: Option<String> = None;
    for element in elements {
        let found = type_of(element, types)?;
        if held.as_deref().is_some_and(|held| held != found) {
            return None;
        }
        held = Some(found);
    }
    held
}

/// The name of the collection type whose values are a list of `element`, as Athena's SQL writes
/// it.
fn array_of(element: &str) -> String {
    format!("{}({element})", hive_types::ARRAY_TYPE)
}

/// The type a literal has, as Athena's own SQL types it, or `None` for a literal this reader
/// names no type for.
fn literal_type(value: &SqlValue) -> Option<String> {
    match value {
        SqlValue::SingleQuotedString(text)
        | SqlValue::DoubleQuotedString(text)
        | SqlValue::EscapedStringLiteral(text) => {
            Some(format!("varchar({})", text.chars().count()))
        }
        SqlValue::Boolean(..) => Some("boolean".to_string()),
        SqlValue::Number(digits, ..) => {
            if digits.contains('.') || digits.to_ascii_lowercase().contains('e') {
                return Some("double".to_string());
            }
            match digits.parse::<i32>() {
                Ok(_) => Some("integer".to_string()),
                Err(_) => digits.parse::<i64>().ok().map(|_| "bigint".to_string()),
            }
        }
        _ => None,
    }
}

/// A TERM of a logical expression whose type is not a boolean.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicalTerm {
    /// The type the term has, as the catalog or the term's own text fixes it.
    pub actual: String,
    /// Where the term was written, for a term the parse recorded a span for.
    pub at: Option<Position>,
}

/// The FIRST term of a logical expression in `node` whose type is not a boolean, or `None`
/// where every such term is one.
///
/// What is judged is what the CATALOG and the statement's own literals fix: a logical
/// connective — `AND`, `OR`, `XOR` and the negation — is defined over TRUTH VALUES alone, so a
/// statement that applies one to a term of another type is a failure of Athena's type
/// analysis rather than a query whose engine reads that term as a truth value. A term whose
/// type neither the catalog nor the text fixes is judged against nothing: nothing here invents
/// a type.
///
/// Taken over any node of a parse, because the terms this judges are written in two places: in
/// the statement that was planned, and in the VALUES bound to its placeholders, which Athena
/// analyses as the arguments of the execution it runs (see [`super::bound_parameters`]).
#[must_use]
pub fn logical_term<N: ::sqlparser::ast::Visit>(
    node: &N,
    types: &ColumnTypes,
) -> Option<LogicalTerm> {
    use ::sqlparser::ast::{BinaryOperator, UnaryOperator};

    let mut found: Option<LogicalTerm> = None;
    let judge = |found: &mut Option<LogicalTerm>, term: &Expr| {
        if found.is_some() {
            return;
        }
        let Some(named) = type_of(term, types) else {
            return;
        };
        if family(&named) == Family::Boolean {
            return;
        }
        *found = Some(LogicalTerm {
            actual: named,
            at: term_position(term),
        });
    };
    let mut reading = |expression: &Expr| {
        if found.is_some() {
            return ControlFlow::Break(());
        }
        match expression {
            Expr::BinaryOp {
                left,
                op: BinaryOperator::And | BinaryOperator::Or | BinaryOperator::Xor,
                right,
            } => {
                judge(&mut found, left);
                judge(&mut found, right);
            }
            Expr::UnaryOp {
                op: UnaryOperator::Not,
                expr,
            } => judge(&mut found, expr),
            _ => {}
        }
        if found.is_some() {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    };
    walk(node, &mut Expressions(&mut reading));
    found
}

/// Where one term was written, for a term the parse recorded a span for: a reference to a
/// column, a literal, and the expressions those sit inside.
fn term_position(expression: &Expr) -> Option<Position> {
    match expression {
        Expr::Nested(inner) | Expr::Cast { expr: inner, .. } => term_position(inner),
        Expr::Identifier(ident) => Position::at_span(ident.span),
        Expr::CompoundIdentifier(parts) => Position::at_span(parts.first()?.span),
        Expr::Value(value) => Position::at_span(value.span),
        _ => None,
    }
}

/// An operator one statement applies to operands of types it is not defined between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    /// The column the LEFT operand reads, where it reads one — what locates the operator in
    /// the submitted text.
    pub left_column: Option<String>,
    /// The operator, as the statement wrote it.
    pub operator: String,
    /// The type of its left operand.
    pub left: String,
    /// The type of its right operand.
    pub right: String,
}

/// The FIRST operator in `statement` whose operand types no such operator is defined
/// between, or `None` for a statement whose types are all consistent.
///
/// What is judged is what the CATALOG and the statement's own literals fix: an arithmetic
/// operator is defined between two numbers, between two instants and between a date and an
/// interval — never between a number and character data — and a statement that applies one
/// across those families is a failure of Athena's type analysis rather than a query whose
/// engine reads one operand as the other. An operand whose type neither the catalog nor the
/// statement fixes is judged against nothing: nothing here invents a type.
#[must_use]
pub fn mismatch(statement: &SqlStatement, types: &ColumnTypes) -> Option<Mismatch> {
    use ::sqlparser::ast::BinaryOperator;

    let mut found: Option<Mismatch> = None;
    let mut reading = |expression: &Expr| {
        if found.is_some() {
            return ControlFlow::Break(());
        }
        let Expr::BinaryOp { left, op, right } = expression else {
            return ControlFlow::Continue(());
        };
        if !matches!(
            op,
            BinaryOperator::Plus
                | BinaryOperator::Minus
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Modulo
        ) {
            return ControlFlow::Continue(());
        }
        let (Some(left_type), Some(right_type)) =
            (type_of(left, types), type_of(right, types))
        else {
            return ControlFlow::Continue(());
        };
        if !across_number_and_character(family(&left_type), family(&right_type)) {
            return ControlFlow::Continue(());
        }
        found = Some(Mismatch {
            left_column: named_column(left),
            operator: op.to_string(),
            left: left_type,
            right: right_type,
        });
        ControlFlow::Break(())
    };
    walk(statement, &mut Expressions(&mut reading));
    found
}

/// The column one operand reads, where it reads one.
fn named_column(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Nested(inner) => named_column(inner),
        Expr::Identifier(ident) => Some(ident.value.clone()),
        Expr::CompoundIdentifier(parts) => parts.last().map(|part| part.value.clone()),
        _ => None,
    }
}

/// Whether one operand is a NUMBER and the other CHARACTER data: the pairing arithmetic is
/// defined between neither way round, whichever side each is on.
///
/// Only this pairing is judged. The families this reader cannot place — the calendar and
/// interval types, over which arithmetic IS defined — and two operands of one family are
/// left to the engine, because what is wanted here is the failure Athena's analysis is
/// certain of and never a refusal of a statement it runs.
fn across_number_and_character(left: Family, right: Family) -> bool {
    matches!(
        (left, right),
        (Family::Number, Family::Character) | (Family::Character, Family::Number)
    )
}

/// The FAMILY one type name belongs to: what decides whether an operator is defined between
/// two types at all.
fn family(reported: &str) -> Family {
    let head = reported
        .split_once('(')
        .map_or(reported, |(head, _)| head)
        .trim();
    match head {
        "tinyint" | "smallint" | "integer" | "bigint" | "real" | "double" | "decimal" => {
            Family::Number
        }
        "varchar" | "char" | "json" => Family::Character,
        "boolean" => Family::Boolean,
        "varbinary" => Family::Binary,
        _ => Family::Other,
    }
}

/// The families a type name belongs to, for the one question asked of them: whether an
/// operator applies across two of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// Every numeric type, exact or approximate.
    Number,
    /// Character data.
    Character,
    /// A boolean.
    Boolean,
    /// Binary data.
    Binary,
    /// Everything else — the calendar and interval types among them — which this reader
    /// judges nothing about, so two of them never mismatch.
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::statement::parse_statements;

    /// The columns the cases below read, as a catalog table declares them.
    fn declared() -> Vec<DeclaredColumn> {
        [
            ("day", "date"),
            ("sc_bytes", "bigint"),
            ("time_taken", "double"),
            ("sc_status", "int"),
            ("label", "string"),
            ("tags", "array<string>"),
        ]
        .iter()
        .map(|(name, data_type)| DeclaredColumn {
            name: (*name).to_string(),
            data_type: (*data_type).to_string(),
            comment: None,
        })
        .collect()
    }

    /// The statement `sql` with every answerable `typeof` resolved, rendered back as SQL.
    fn resolved(sql: &str) -> String {
        let columns = declared();
        let types = ColumnTypes::of(columns.iter());
        let mut statement = parse_statements(sql)
            .and_then(|mut statements| (statements.len() == 1).then(|| statements.remove(0)))
            .expect("the case parses as one statement");
        resolve(&mut statement, &types);
        statement.to_string()
    }

    /// The type name the FIRST projected expression of `sql` resolved to, and `None` where the
    /// resolution could not answer it — in which case the call is still standing there.
    fn answered(sql: &str) -> Option<String> {
        let columns = declared();
        answered_against(sql, &ColumnTypes::of(columns.iter()))
    }

    /// The same, against the columns `types` carries rather than the table above.
    fn answered_against(sql: &str, types: &ColumnTypes) -> Option<String> {
        let mut statement = parse_statements(sql)
            .and_then(|mut statements| (statements.len() == 1).then(|| statements.remove(0)))
            .expect("the case parses as one statement");
        resolve(&mut statement, types);
        let SqlStatement::Query(query) = &statement else {
            return None;
        };
        let SetExpr::Select(select) = query.body.as_ref() else {
            return None;
        };
        let projected = match select.projection.first()? {
            SelectItem::UnnamedExpr(expression) => expression,
            SelectItem::ExprWithAlias { expr, .. } => expr,
            _ => return None,
        };
        let Expr::Value(value) = projected else {
            return None;
        };
        match &value.value {
            SqlValue::SingleQuotedString(named) => Some(named.clone()),
            _ => None,
        }
    }

    /// RULE: `typeof` answers the expression's own type name, and the name of a CONTAINER type
    /// carries the type of its elements — so an array of whole numbers is named `array(integer)`
    /// and never the bare `array`.
    ///
    /// The rows span what the rule generalises over: the element type (both integer widths,
    /// character data of a stated length), how the array comes about (a fold over a column of a
    /// relation the statement writes out, an array written out, a reading over another array),
    /// the relation the elements are read from, and the expressions that carry no element type
    /// at all.
    #[test]
    fn a_typeof_over_a_container_names_the_type_of_its_elements() {
        // (case, the statement, the type name its first projected call answers)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "an array a fold built out of an inline table's whole numbers",
                "SELECT typeof(array_agg(x)) FROM (VALUES (1), (2)) AS t(x)",
                Some("array(integer)"),
            ),
            (
                "the same fold over the distinct values of that column",
                "SELECT typeof(array_agg(DISTINCT x)) FROM (VALUES (1), (1), (2)) AS t(x)",
                Some("array(integer)"),
            ),
            (
                "the same fold over values no 32-bit integer holds",
                "SELECT typeof(array_agg(x)) FROM (VALUES (4294967296)) AS t(x)",
                Some("array(bigint)"),
            ),
            (
                "the same fold over character values of one length",
                "SELECT typeof(array_agg(x)) FROM (VALUES ('ab'), ('cd')) AS t(x)",
                Some("array(varchar(2))"),
            ),
            (
                "a fold over a catalog column of whole numbers",
                "SELECT typeof(array_agg(sc_bytes)) FROM logs",
                Some("array(bigint)"),
            ),
            (
                "an array the statement writes out",
                "SELECT typeof(ARRAY[3, 4])",
                Some("array(integer)"),
            ),
            (
                "a reading that answers the elements of another array",
                "SELECT typeof(array_sort(array_agg(x))) FROM (VALUES (1)) AS t(x)",
                Some("array(integer)"),
            ),
            (
                "a column of a relation the statement writes out, named directly",
                "SELECT typeof(x) FROM (VALUES (CAST(NULL AS date))) AS t(x)",
                Some("date"),
            ),
            (
                "an expression whose type carries no element at all",
                "SELECT typeof(CAST(1 AS bigint))",
                Some("bigint"),
            ),
            (
                // A collection type's element types are written out of a declaration this
                // resolution does not render, so the fold over one is named by its own
                // collection type alone.
                "a fold over a catalog column of a collection type",
                "SELECT typeof(array_agg(tags)) FROM logs",
                Some("array"),
            ),
            (
                "a fold over a column no relation of the statement carries",
                "SELECT typeof(array_agg(unknown_column)) FROM logs",
                Some("array"),
            ),
            (
                "a reading over an array whose own elements nothing names",
                "SELECT typeof(array_sort(tags)) FROM logs",
                Some("array"),
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = answered(sql);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected the resolved type {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the type of a reference to a catalog column is the type the catalog declares
    /// for that column, resolved when the statement is planned — so the call is answered
    /// before a single value is read.
    ///
    /// The rows span what the rule generalises over: the declared type (a date, the two
    /// integer widths, an approximate type, the unbounded character type), how the column is
    /// written (bare, quoted, qualified, parenthesised), where the call sits in the statement
    /// (the projection, a predicate), how many calls one statement carries, and the
    /// expressions whose type the catalog does NOT fix.
    #[test]
    fn a_typeof_over_a_catalog_column_answers_the_declared_type() {
        // (case, the statement, the statement after the resolution)
        let cases: Vec<(&str, &str, &str)> = vec![
            (
                "a column of dates",
                "SELECT typeof(day) FROM logs",
                "SELECT 'date' FROM logs",
            ),
            (
                "a quoted column name",
                "SELECT typeof(\"sc_bytes\") FROM logs",
                "SELECT 'bigint' FROM logs",
            ),
            (
                "a column written in another case",
                "SELECT typeof(SC_Status) FROM logs",
                "SELECT 'integer' FROM logs",
            ),
            (
                "a qualified column reference",
                "SELECT typeof(logs.time_taken) FROM logs",
                "SELECT 'double' FROM logs",
            ),
            (
                "the function written in upper case",
                "SELECT TYPEOF(label) FROM logs",
                "SELECT 'varchar' FROM logs",
            ),
            (
                "a parenthesised column reference",
                "SELECT typeof((sc_bytes)) FROM logs",
                "SELECT 'bigint' FROM logs",
            ),
            (
                "every column of the table at once",
                "SELECT typeof(day), typeof(sc_bytes), typeof(time_taken), typeof(sc_status) \
                 FROM logs",
                "SELECT 'date', 'bigint', 'double', 'integer' FROM logs",
            ),
            (
                "a call in a predicate rather than the projection",
                "SELECT label FROM logs WHERE typeof(sc_bytes) = 'bigint'",
                "SELECT label FROM logs WHERE 'bigint' = 'bigint'",
            ),
            (
                "the type a conversion names",
                "SELECT typeof(CAST(label AS bigint)) FROM logs",
                "SELECT 'bigint' FROM logs",
            ),
            (
                // A collection type's own name is written out of its element types, which
                // this resolution does not render, so the call is left to the engine.
                "a column of a collection type",
                "SELECT typeof(tags) FROM logs",
                "SELECT typeof(tags) FROM logs",
            ),
            (
                "a column no relation of the statement declares",
                "SELECT typeof(unknown_column) FROM logs",
                "SELECT typeof(unknown_column) FROM logs",
            ),
            (
                "an expression whose type nothing declared",
                "SELECT typeof(sc_bytes + 1) FROM logs",
                "SELECT typeof(sc_bytes + 1) FROM logs",
            ),
            (
                "another function over the same column",
                "SELECT max(sc_bytes) FROM logs",
                "SELECT max(sc_bytes) FROM logs",
            ),
            (
                "a call carrying no argument at all",
                "SELECT typeof() FROM logs",
                "SELECT typeof() FROM logs",
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = resolved(sql);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the planned statement {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a column name two relations of one statement declare under DIFFERENT types
    /// names no one column, so nothing is resolved for it — while one they declare alike
    /// still carries that type.
    #[test]
    fn a_column_two_relations_declare_differently_resolves_to_no_type() {
        let mut types = ColumnTypes::default();
        types.declare("id", "int");
        types.declare("id", "string");
        types.declare("agreed", "bigint");
        types.declare("agreed", "bigint");

        assert_eq!(
            types.reported("id"),
            None,
            "case \"two declarations\": a name declared under two types reports none, got {:?}",
            types.reported("id")
        );
        assert_eq!(
            types.reported("agreed"),
            Some("bigint"),
            "case \"one declaration twice\": expected bigint, got {:?}",
            types.reported("agreed")
        );
    }

    /// RULE: `typeof` answers the type name as the engine's SQL WRITES it, so a type that
    /// carries a fractional-second precision is named WITH that precision — the one the name
    /// writes where one is written, and the default of 3 where none is — while a type that
    /// carries no such parameter is named as it stands.
    ///
    /// The rows span what the rule generalises over: which fractional-second type it is (the
    /// timestamp and the time of day, neither of which the issue's own case covers for the
    /// time), whether a zone is part of the name, where the type comes from (a declared
    /// column, a column a VIEW reports, a conversion the statement writes, a reading whose
    /// signature fixes it), whether a precision is written out, the precision written, the
    /// container a value of the type sits in, and the types that carry no precision at all.
    #[test]
    fn a_typeof_over_a_fractional_second_type_carries_its_precision() {
        // The columns the cases read, as a catalog table declares them: the type text is
        // Hive's, which is the vocabulary a catalog column's type is held in.
        let declared: &[(&str, &str)] = &[
            ("ts", "timestamp"),
            ("micros", "timestamp(6)"),
            ("zoned", "timestamp with local time zone"),
            ("day", "date"),
            ("label", "string"),
        ];
        let mut types = ColumnTypes::default();
        for (name, data_type) in declared {
            types.declare(name, data_type);
        }
        // And the column a VIEW reports, which no catalog entry declares: its type is the one
        // the view's own query gives it, reported in Athena's SQL names.
        types.report("view_ts", "timestamp");

        // (case, the statement, the type name its first projected call answers)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "a declared column of timestamps",
                "SELECT typeof(ts) FROM logs",
                Some("timestamp(3)"),
            ),
            (
                "a column a view reports as a timestamp",
                "SELECT typeof(view_ts) FROM trunc_view",
                Some("timestamp(3)"),
            ),
            (
                "a declared column whose precision is written out",
                "SELECT typeof(micros) FROM logs",
                Some("timestamp(6)"),
            ),
            (
                "a declared column of zoned timestamps",
                "SELECT typeof(zoned) FROM logs",
                Some("timestamp(3) with time zone"),
            ),
            (
                "a conversion to a timestamp",
                "SELECT typeof(CAST(label AS timestamp)) FROM logs",
                Some("timestamp(3)"),
            ),
            (
                "a conversion to a timestamp of a written precision",
                "SELECT typeof(CAST(label AS timestamp(1))) FROM logs",
                Some("timestamp(1)"),
            ),
            (
                "a conversion to a time of day",
                "SELECT typeof(CAST(label AS time)) FROM logs",
                Some("time(3)"),
            ),
            (
                "a reading whose signature answers a zoned timestamp",
                "SELECT typeof(from_iso8601_timestamp(label)) FROM logs",
                Some("timestamp(3) with time zone"),
            ),
            (
                "a reading whose signature answers a timestamp",
                "SELECT typeof(from_unixtime(sc_bytes)) FROM logs",
                Some("timestamp(3)"),
            ),
            (
                "an array of timestamps a fold built",
                "SELECT typeof(array_agg(ts)) FROM logs",
                Some("array(timestamp(3))"),
            ),
            (
                "a declared column of calendar days, which carries no precision",
                "SELECT typeof(day) FROM logs",
                Some("date"),
            ),
            (
                "a declared column of character data, which carries none either",
                "SELECT typeof(label) FROM logs",
                Some("varchar"),
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = answered_against(sql, &types);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected the resolved type {expected:?}, got {actual:?}"
            );
        }
    }
}
