// SPDX-License-Identifier: CC0-1.0

//! The JSON EXTRACTION OPERATORS of the dialect this front end reads: `->`, `->>`, `#>` and
//! `#>>`.
//!
//! PostgreSQL's "JSON Functions and Operators" defines them as the four ways a statement
//! reads a value OUT of a document: `->` "extracts JSON object field … as json/jsonb" and
//! `->>` "… as text", each addressing one key or array index, and `#>` "extracts JSON
//! sub-object at the specified path" and `#>>` the same "as text", where "the path … is
//! given as a text array" (`'{a,b}'`). Three things follow, and this module is all three:
//!
//! * the engine behind this data plane has the single-key forms and NO path form, so a path
//!   read is RE-SPELLED as the chain of single-key reads it is ([`rewritten`]) — the same
//!   value, in the grammar the engine accepts, with nothing of the statement's text read to
//!   decide it;
//! * each of them answers in the type the OPERATOR names and not the one the document holds
//!   at that path ([`result_type`]): the `->` forms answer a DOCUMENT and the `->>` forms
//!   TEXT, which is what `columnMetadata` reports for such a column and what decides the
//!   `Field` member its values come back in (`crate::state::result_values::field_for`);
//! * each of them is defined on a DOCUMENT and on nothing else, so a statement applying one
//!   to a value of a type the catalog names and that is not a document is refused as
//!   PostgreSQL refuses an operator nothing defines ([`undefined_operator`]) — which is what
//!   tells a Data API client that its parameter reached the database as the TEXT an
//!   unhinted `stringValue` is sent as, rather than as the document it meant.

use std::collections::HashMap;
use std::ops::ControlFlow;

use sqlparser::ast::{BinaryOperator, Expr, Statement, Value};
use sqlparser::tokenizer::TokenWithSpan;

use super::{Catalog, PgType, SqlError, TypeClass};

/// What one of these operators ANSWERS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Extraction {
    /// `->` and `#>`: the value at that path, as the document it is.
    Document,
    /// `->>` and `#>>`: the TEXT of that value.
    Text,
}

/// The extraction `op` performs, and `None` for every other operator.
pub(super) fn extraction(op: &BinaryOperator) -> Option<Extraction> {
    match op {
        BinaryOperator::Arrow | BinaryOperator::HashArrow => Some(Extraction::Document),
        BinaryOperator::LongArrow | BinaryOperator::HashLongArrow => Some(Extraction::Text),
        _ => None,
    }
}

/// The type the operator `op` answers in, over a left operand of type `left`.
///
/// The OPERATOR names it, whatever the document holds at the path: a read "as text" is
/// `text` even where the value at that path is a number, and a read of the sub-object is of
/// the document type the operand is — PostgreSQL defines the pair over `json` and over
/// `jsonb`, each answering its own type — which is `jsonb` where nothing names the operand's
/// type, the spelling this front end's own catalog entry for a document is.
pub(super) fn result_type(op: &BinaryOperator, left: Option<&PgType>) -> Option<PgType> {
    Some(match extraction(op)? {
        Extraction::Document => {
            let document = left
                .filter(|pg| pg.document)
                .map_or(JSONB, |pg| pg.name.as_str());
            super::pg_type(document)
        }
        Extraction::Text => super::pg_type("text"),
    })
}

/// The document type a read answers where nothing names the operand's own.
const JSONB: &str = "jsonb";

/// `<document> #> <path>` and `<document> #>> <path>` as the engine spells them — the chain
/// of single-key reads the path IS, the last of them read as text for `#>>` — and the
/// single-key read a statement wrote as a CALL, and `None` for every other expression, which
/// the engine serves as the caller wrote it.
///
/// The keys are the elements of the path the statement states ([`path_keys`]); a path this
/// cannot read — one an expression or a parameter carries — is left exactly as written, for
/// the engine to answer.
pub(super) fn rewritten(expr: &Expr) -> Option<Expr> {
    if let Some(read) = read_as_a_call(expr) {
        return Some(read);
    }
    let Expr::BinaryOp { left, op, right } = expr else {
        return None;
    };
    let text = match op {
        BinaryOperator::HashArrow => false,
        BinaryOperator::HashLongArrow => true,
        _ => return None,
    };
    let keys = path_keys(right)?;
    let last = keys.len().saturating_sub(1);
    let mut built = operand(left);
    for (index, key) in keys.into_iter().enumerate() {
        built = Expr::BinaryOp {
            left: Box::new(built),
            op: match text && index == last {
                true => BinaryOperator::LongArrow,
                false => BinaryOperator::Arrow,
            },
            right: Box::new(key),
        };
    }
    Some(built)
}

/// The document a chain of reads is built over, in a form that keeps its own shape when the
/// chain is rendered: an expression the grammar reads as one operand stands as it is, and
/// anything else is parenthesised, so an operator the caller wrote around it still binds the
/// way the caller's own statement bound it.
fn operand(expr: &Expr) -> Expr {
    match expr {
        Expr::Identifier(_)
        | Expr::CompoundIdentifier(_)
        | Expr::Value(_)
        | Expr::Function(_)
        | Expr::Nested(_)
        | Expr::Cast { .. } => expr.clone(),
        other => Expr::Nested(Box::new(other.clone())),
    }
}

/// How many keys one path may carry: a bound of this front end, well past any document a
/// client nests by hand, so no statement can make it render a chain without limit. It is also
/// what a statement is CHARGED for the operator before the tree exists
/// ([`super::levels_of`]), because the chain this renders is that many levels deep.
pub(super) const MAX_PATH_KEYS: usize = 32;

/// Whether `token` is an operator this module expands into a CHAIN of levels — the path reads,
/// each of which becomes one single-key read per key of its path.
///
/// Read on the TOKEN, before the statement is parsed at all, which is where the levels one
/// statement may ask for are counted ([`super::chained_levels`]).
pub(super) fn expands_into_a_chain(token: &::sqlparser::tokenizer::Token) -> bool {
    matches!(
        token,
        ::sqlparser::tokenizer::Token::HashArrow | ::sqlparser::tokenizer::Token::HashLongArrow
    )
}

/// The read a statement wrote as a CALL, as the engine's own operator for it.
///
/// `JSON_EXTRACT(<document>, <path>)` is the MySQL family's spelling of the single-key read:
/// its reference documents it as returning "data from a JSON document, selected from the
/// parts of the document matched by the path arguments" — a JSON VALUE, which is what the
/// engine's `->` answers and not what its own function of that name answers (an SQL value,
/// so a string would come back without the quotes that make it a document). The forms that
/// take SEVERAL paths answer an array of the values at them, which is not this read, and are
/// left to the engine.
fn read_as_a_call(expr: &Expr) -> Option<Expr> {
    let Expr::Function(function) = expr else {
        return None;
    };
    if !function
        .name
        .to_string()
        .trim_matches('"')
        .eq_ignore_ascii_case(EXTRACT_FUNCTION)
    {
        return None;
    }
    let ::sqlparser::ast::FunctionArguments::List(list) = &function.args else {
        return None;
    };
    let [document, path] = list.args.as_slice() else {
        return None;
    };
    let argument = |argument: &::sqlparser::ast::FunctionArg| match argument {
        ::sqlparser::ast::FunctionArg::Unnamed(
            ::sqlparser::ast::FunctionArgExpr::Expr(expr),
        ) => Some(expr.clone()),
        _ => None,
    };
    Some(Expr::BinaryOp {
        left: Box::new(operand(&argument(document)?)),
        op: BinaryOperator::Arrow,
        right: Box::new(argument(path)?),
    })
}

/// The function the MySQL family spells a single-key read as.
const EXTRACT_FUNCTION: &str = "json_extract";

/// The DOCUMENT type a function whose own definition answers a document answers in, and
/// `None` for every other function.
///
/// What this is for: the `Field` member a value comes back in follows the column's type, so a
/// column computed by one of these functions has to carry that function's DECLARED result
/// type — a document — and not the storage class the value at that place happens to have.
/// Each of the functions below is documented by one of these engines as answering a JSON
/// value: the MySQL Reference Manual's "Functions That Create JSON Values" and "Functions
/// That Search/Modify JSON Values", and PostgreSQL's "JSON Functions and Operators".
pub(super) fn document_valued(function: &str) -> Option<PgType> {
    DOCUMENT_VALUED_FUNCTIONS
        .iter()
        .any(|named| function.eq_ignore_ascii_case(named))
        .then(|| super::pg_type(DOCUMENT_FUNCTION_TYPE))
}

/// The functions that answer a document, by the names the engine behind this data plane has
/// them under (`crate::state::PERMITTED_FUNCTIONS`): a statement can call no other.
const DOCUMENT_VALUED_FUNCTIONS: &[&str] = &[
    "json",
    "json_array",
    "json_extract",
    "json_group_array",
    "json_group_object",
    "json_insert",
    "json_object",
    "json_patch",
    "json_quote",
    "json_remove",
    "json_replace",
    "json_set",
];

/// The document type they answer in: the one BOTH families spell a document as, which is the
/// type MySQL's own JSON functions answer and PostgreSQL's `json`-named ones do.
const DOCUMENT_FUNCTION_TYPE: &str = "json";

/// The keys of the path `expr` states, each already written as the key the engine reads it
/// by: an object field as the text it is, and a whole number as the ARRAY INDEX it is.
///
/// The forms read are the ones a path is written in: the text-array literal PostgreSQL
/// documents for it (`'{a,b}'`, "Array Input and Output Syntax") and the array a statement
/// constructs (`ARRAY['a','b']`), read by the ONE array-literal reader this service reads an
/// array value with. `None` for an empty path, for one longer than [`MAX_PATH_KEYS`], and
/// for a path this does not read — one whose elements an expression or a parameter carries,
/// or one carrying a NULL, which reads nothing.
fn path_keys(expr: &Expr) -> Option<Vec<Expr>> {
    let elements = match expr {
        Expr::Nested(inner) => return path_keys(inner),
        Expr::Value(literal) => match &literal.value {
            Value::SingleQuotedString(text) => crate::state::result_values::read_array(text)?
                .iter()
                .map(|element| match element {
                    ::serde_json::Value::String(text) => Some(text.clone()),
                    ::serde_json::Value::Number(number) => Some(number.to_string()),
                    _ => None,
                })
                .collect::<Option<Vec<String>>>()?,
            _ => return None,
        },
        Expr::Array(array) => array
            .elem
            .iter()
            .map(|element| match element {
                Expr::Value(literal) => match &literal.value {
                    Value::SingleQuotedString(text) => Some(text.clone()),
                    Value::Number(number, _) => Some(number.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect::<Option<Vec<String>>>()?,
        _ => return None,
    };
    if elements.is_empty() || elements.len() > MAX_PATH_KEYS {
        return None;
    }
    Some(elements.iter().map(|key| key_of(key)).collect())
}

/// One path key as the engine reads it: a whole number is the array index it is, and
/// everything else is the object field it names, written as the text it is.
fn key_of(key: &str) -> Expr {
    match key.parse::<i64>() {
        Ok(index) => Expr::Value(Value::Number(index.to_string(), false).with_empty_span()),
        Err(_) => Expr::Value(Value::SingleQuotedString(key.to_string()).with_empty_span()),
    }
}

/// One application of an extraction operator the statement writes, as the question "is this
/// operator defined over that operand" needs it.
#[derive(Debug, Clone)]
pub struct JsonOperand {
    /// The operator, as PostgreSQL spells it.
    pub operator: String,
    /// The 1-based CHARACTER position the operator is written at in the statement the engine
    /// receives, which is the place PostgreSQL reports a diagnostic about it at.
    pub position: Option<usize>,
    /// The type of the value it is applied TO, where the statement, the schema and the
    /// request settle one ([`super::operand_type`]).
    pub left: Option<PgType>,
    /// The type PostgreSQL words the RIGHT operand as, which its diagnostic names beside
    /// the left one.
    pub right_type: String,
}

/// The type PostgreSQL words an UNADORNED literal as, which is the type it words a value of
/// no settled type as: "unknown", the type a string literal has before anything resolves it.
pub const UNKNOWN_TYPE: &str = "unknown";

/// Every application of one of these operators the statement writes, with what each one is
/// applied TO.
///
/// Read off the parse as the caller wrote it — before the rewrites that re-spell a path read
/// — and off the TOKENS for the place each operator is written at, which is where the
/// position of anything in a statement comes from here ([`super::placeholder_positions`]
/// reads a placeholder's the same way). The applications of ONE operator are paired with the
/// places that operator is written at IN ORDER, so a statement applying the same operator
/// twice reports each of them where it stands rather than both at the first.
pub(super) fn json_operands(
    statement: &Statement,
    sql: &str,
    tokens: &[TokenWithSpan],
    catalog: &Catalog<'_>,
) -> Vec<JsonOperand> {
    let written_at = operator_positions(sql, tokens);
    let mut applied = HashMap::<String, usize>::new();
    let mut applications = Vec::new();
    let _ = super::for_each_expression(statement, &mut |expr| {
        if let Expr::BinaryOp { left, op, right } = expr {
            if extraction(op).is_some() {
                let operator = op.to_string();
                // Which application of THIS operator this is, counted as the walk reaches
                // them: the leftmost is the first, which is the order the places below are
                // read in.
                let nth = applied.entry(operator.clone()).or_insert(0);
                let position = written_at
                    .get(&operator)
                    .and_then(|places| places.get(*nth))
                    .copied();
                *nth += 1;
                applications.push(JsonOperand {
                    position,
                    operator,
                    left: super::operand_type(left, catalog),
                    right_type: right_type(right, catalog),
                });
            }
        }
        ControlFlow::<()>::Continue(())
    });
    applications
}

/// The type PostgreSQL words the RIGHT operand as: a literal written as text carries the
/// unresolved type a literal has, and anything else is named by the type the statement and
/// the schema give it.
fn right_type(expr: &Expr, catalog: &Catalog<'_>) -> String {
    if let Expr::Value(literal) = expr {
        if matches!(literal.value, Value::SingleQuotedString(_)) {
            return UNKNOWN_TYPE.to_string();
        }
    }
    super::operand_type(expr, catalog)
        .map_or_else(|| UNKNOWN_TYPE.to_string(), |pg| pg.worded_name().to_string())
}

/// Where each OPERATOR of the statement is written: the 1-based character positions of its
/// occurrences in the statement the ENGINE RECEIVES, in the order the statement writes them,
/// which is the place a diagnostic about one of them reports.
fn operator_positions(sql: &str, tokens: &[TokenWithSpan]) -> HashMap<String, Vec<usize>> {
    let places = super::Places::of(sql, tokens);
    let mut written_at: HashMap<String, Vec<usize>> = HashMap::new();
    for token in tokens {
        written_at
            .entry(token.token.to_string())
            .or_default()
            .push(places.of_token(token));
    }
    written_at
}

/// Refuse a statement that applies one of these operators to a value of a type the catalog
/// NAMES and that is not a document.
///
/// Every operand whose type the statement, the schema or the request settles is decided
/// here; one nothing settles decides nothing, exactly as an assignment of a value of no
/// settled type refuses nothing ([`super::assignable_to`]).
pub(super) fn require_document_operands(operands: &[JsonOperand]) -> Result<(), SqlError> {
    for operand in operands {
        let Some(pg) = &operand.left else {
            continue;
        };
        if let Some(refusal) = refusal_for(operand, pg) {
            return Err(SqlError::Engine(refusal));
        }
    }
    Ok(())
}

/// How this operator applied to a value of `pg` is refused, and `None` where `pg` is a type
/// it is defined over.
///
/// A DOCUMENT is what it is defined over, and a type the catalog does not name settles
/// nothing — this front end cannot type such a value, so it refuses nothing for it, exactly
/// as an assignment to a column of such a type refuses nothing ([`super::assignable_to`]).
fn refusal_for(operand: &JsonOperand, pg: &PgType) -> Option<String> {
    let names_no_type = pg.class == TypeClass::Other && pg.takes_text;
    if pg.document || names_no_type {
        return None;
    }
    Some(undefined_operator(
        pg.worded_name(),
        &operand.operator,
        &operand.right_type,
        operand.position,
    ))
}

/// How PostgreSQL states that no operator of that name is defined over operands of those
/// types: the operator between the two types it was given, the HINT it closes that sentence
/// with, where in the statement the operator is written, and the SQLSTATE of an undefined
/// function.
pub(super) fn undefined_operator(
    left: &str,
    operator: &str,
    right: &str,
    position: Option<usize>,
) -> String {
    super::postgresql_error_at(
        &format!("operator does not exist: {left} {operator} {right}; Hint: {NO_OPERATOR_HINT}"),
        position,
        super::SQLSTATE_UNDEFINED_FUNCTION,
    )
}

/// What PostgreSQL tells a caller whose operands no operator of that name takes.
const NO_OPERATOR_HINT: &str = "No operator matches the given name and argument types. You \
                                might need to add explicit type casts.";

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse one expression as this front end's own dialect reads it.
    fn expression(sql: &str) -> Expr {
        super::super::parse_expression(sql).expect("the case writes an expression")
    }

    /// RULE: a PATH read is the chain of single-key reads it is — every element of the path
    /// a key of its own, the last read AS TEXT for the `#>>` form — and every other
    /// expression is left exactly as the caller wrote it.
    ///
    /// The rows differ along which operator it is, how long the path is, whether an element
    /// is an object field or an array index, the form the path was written in, and the paths
    /// this does not read.
    #[test]
    fn a_path_read_is_the_chain_of_single_key_reads_it_is() {
        // (case, the expression, the expression the engine serves it by)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a path of two keys, read as a sub-object",
                "doc #> '{a,b}'",
                Some("doc -> 'a' -> 'b'"),
            ),
            (
                "the same path, read as text",
                "doc #>> '{a,b}'",
                Some("doc -> 'a' ->> 'b'"),
            ),
            ("a path of one key", "doc #>> '{a}'", Some("doc ->> 'a'")),
            (
                "a path through an array index",
                "doc #>> '{items,0,name}'",
                Some("doc -> 'items' -> 0 ->> 'name'"),
            ),
            (
                "a path the statement constructs",
                "doc #> ARRAY['a','b']",
                Some("doc -> 'a' -> 'b'"),
            ),
            (
                "a document an expression computes",
                "(doc -> 'a') #>> '{b}'",
                Some("(doc -> 'a') ->> 'b'"),
            ),
            ("a single-key read, which the engine has", "doc -> 'a'", None),
            (
                "the same read as text, which it has too",
                "doc ->> 'a'",
                None,
            ),
            ("a path a parameter carries", "doc #>> :path", None),
            ("an empty path", "doc #>> '{}'", None),
            ("a path that is no array at all", "doc #>> 'a'", None),
        ];
        for (case, written, expected) in rows {
            let built = rewritten(&expression(written)).map(|built| built.to_string());
            assert_eq!(
                built.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} from {written:?}, got {built:?}"
            );
        }
    }

    /// RULE: a read answers in the type the OPERATOR names — the `->` forms a document and
    /// the `->>` forms text — whatever the value at that path turns out to be.
    #[test]
    fn a_read_answers_in_the_type_the_operator_names() {
        let json = super::super::pg_type("json");
        // (case, the operator, the left operand's type, the type the read answers in)
        let rows: &[(&str, BinaryOperator, Option<&PgType>, Option<&str>)] = &[
            (
                "a single-key read of a sub-object",
                BinaryOperator::Arrow,
                None,
                Some("jsonb"),
            ),
            (
                "a path read of a sub-object",
                BinaryOperator::HashArrow,
                None,
                Some("jsonb"),
            ),
            (
                "a read of the other document type",
                BinaryOperator::Arrow,
                Some(&json),
                Some("json"),
            ),
            (
                "a single-key read as text",
                BinaryOperator::LongArrow,
                None,
                Some("text"),
            ),
            (
                "a path read as text",
                BinaryOperator::HashLongArrow,
                None,
                Some("text"),
            ),
            (
                "a read as text of the other document type",
                BinaryOperator::HashLongArrow,
                Some(&json),
                Some("text"),
            ),
            (
                "an operator that reads no document",
                BinaryOperator::Plus,
                None,
                None,
            ),
        ];
        for (case, op, left, expected) in rows {
            let answered = result_type(op, *left);
            assert_eq!(
                answered.as_ref().map(|pg| pg.name.as_str()),
                *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
