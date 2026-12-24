// SPDX-License-Identifier: CC0-1.0

//! The clause a `CREATE TABLE … AS <query>` closes with to say whether the rows that query
//! produced are WRITTEN at all: `WITH NO DATA` defines the table from the query's schema
//! alone, and `WITH DATA` — what a statement that states nothing does — writes them.
//!
//! Neither parser this crate reads a statement with has a production for the clause, so it is
//! read off the SUBMITTED TOKENS here and taken out of the text those parsers are handed,
//! exactly as the other clause of this language they have none for is
//! ([`super::iceberg_time_travel`]): a statement carrying it would otherwise be no statement
//! of this grammar at all. Each clause is replaced by exactly as many spaces as it held, so
//! every line and column the parse reports, and every position a refusal names, is the
//! position the submitted text has.
//!
//! The clause is claimed only WHERE the grammar has it: at the very end of a table definition
//! that states its rows as a query (`CREATE [OR REPLACE] TABLE <name> … AS <query>`). Text
//! that closes with those words anywhere else is handed to the parsers exactly as it was
//! submitted, and so is read — or refused — exactly as it was.

use ::sqlparser::dialect::GenericDialect;
use ::sqlparser::tokenizer::{Token, Tokenizer};

/// The words the clause is written with, in order: `WITH`, the optional negation, and the
/// subject.
const WITH: &str = "WITH";
/// See [`WITH`]: the word that makes the clause say the rows are NOT written.
const NO: &str = "NO";
/// See [`WITH`].
const DATA: &str = "DATA";

/// The words a table definition whose rows are a query opens with: `CREATE`, the optional
/// replacement clause, and the object.
const CREATE: &str = "CREATE";
/// See [`CREATE`]: the two words a definition that replaces an existing entry carries between
/// `CREATE` and the object.
const OR_REPLACE: [&str; 2] = ["OR", "REPLACE"];
/// See [`CREATE`].
const TABLE: &str = "TABLE";

/// The word that introduces the QUERY a table definition states its rows as, which is what
/// the clause read here closes.
const AS: &str = "AS";

/// What a table definition's closing clause says, and the text the parsers are handed once it
/// is taken out.
#[derive(Debug, Clone)]
pub struct DataClause {
    /// The submitted text with the clause blanked, which is the text a parser reads.
    pub sql: String,
    /// Whether the rows the query produced are WRITTEN: `WITH DATA` says they are, and
    /// `WITH NO DATA` that the table is defined from the query's schema alone.
    pub writes_rows: bool,
}

/// The closing clause `sql` carries, or `None` for text that carries none this reader claims.
///
/// `None` as well for text whose tokens this reader could not put back exactly as they were
/// written: what is handed to the parsers then is the submitted text itself, so a statement is
/// never changed in a way this reader cannot account for.
#[must_use]
pub fn read(sql: &str) -> Option<DataClause> {
    let tokens = Tokenizer::new(&GenericDialect {}, sql).tokenize().ok()?;
    // The tokens put back together ARE the submitted text, which is what makes blanking a
    // clause inside them a change to nothing else.
    let rendered: String = tokens.iter().map(Token::to_string).collect();
    if rendered != sql {
        return None;
    }
    let significant: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| !matches!(token, Token::Whitespace(..)))
        .map(|(at, _)| at)
        .collect();
    // A statement separator written after the clause closes the statement rather than the
    // clause, so the clause is read in front of it.
    let statement = match significant.split_last() {
        Some((last, before)) if matches!(tokens.get(*last), Some(Token::SemiColon)) => before,
        _ => significant.as_slice(),
    };
    let word = |at: &usize, named: &str| {
        tokens.get(*at).is_some_and(|token| word_is(token, named))
    };
    // The clause itself: the two words of the form that writes the rows, and the three of
    // the form that writes none.
    let (clause, writes_rows): (Vec<usize>, bool) = match statement {
        [.., with, data] if word(with, WITH) && word(data, DATA) => (vec![*with, *data], true),
        [.., with, no, data] if word(with, WITH) && word(no, NO) && word(data, DATA) => {
            (vec![*with, *no, *data], false)
        }
        _ => return None,
    };
    // And the statement it closes: a table definition whose rows are stated as a query. The
    // clause belongs to no other statement of this grammar, so nothing else is claimed.
    let opening = statement.get(..statement.len().saturating_sub(clause.len()))?;
    if !defines_a_table_from_a_query(&tokens, opening) {
        return None;
    }
    let sql = tokens
        .iter()
        .enumerate()
        .map(|(at, token)| {
            let text = token.to_string();
            if clause.contains(&at) {
                " ".repeat(text.len())
            } else {
                text
            }
        })
        .collect();
    Some(DataClause { sql, writes_rows })
}

/// Whether the significant tokens `opening` are a table definition that states its rows as a
/// QUERY: `CREATE [OR REPLACE] TABLE` … `AS` …, which is the one statement this clause closes.
fn defines_a_table_from_a_query(tokens: &[Token], opening: &[usize]) -> bool {
    let word = |at: Option<&usize>, named: &str| {
        at.and_then(|at| tokens.get(*at))
            .is_some_and(|token| word_is(token, named))
    };
    if !word(opening.first(), CREATE) {
        return false;
    }
    let mut after = 1usize;
    if OR_REPLACE
        .iter()
        .enumerate()
        .all(|(held, named)| word(opening.get(after + held), named))
    {
        after += OR_REPLACE.len();
    }
    if !word(opening.get(after), TABLE) {
        return false;
    }
    // The query the table's rows are stated as is introduced by `AS`, which every form of
    // this statement that the clause can close carries.
    opening
        .get(after + 1..)
        .is_some_and(|rest| rest.iter().any(|at| word(Some(at), AS)))
}

/// Whether one token is the WORD `named`, whatever case it is written in — and never a name
/// the statement QUOTED, which is an identifier rather than one of the clause's words.
fn word_is(token: &Token, named: &str) -> bool {
    match token {
        Token::Word(word) => word.quote_style.is_none() && word.value.eq_ignore_ascii_case(named),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: what the row is about, the submitted text, what the clause
    /// says about the rows (`None` where this reader claims the statement not at all), and the
    /// text the parsers are handed.
    type Case = (&'static str, &'static str, Option<bool>, Option<String>);

    /// The text the parsers read for a submission whose clause was taken out: what stands in
    /// front of the clause, the clause itself as the spaces it becomes, and what follows it.
    fn blanked(before: &str, clause: &str, after: &str) -> String {
        format!("{before}{}{after}", " ".repeat(clause.len()))
    }

    /// RULE: a table definition whose rows are a query may close with the clause that says
    /// whether those rows are written, which is read off the submitted text and taken out of
    /// the text the parsers read — and nothing else is claimed.
    ///
    /// The rows differ along which form the clause takes, the case it is written in, what the
    /// definition declares in front of it, whether a separator follows it, and the statements
    /// that close with those words without being a definition at all.
    #[test]
    fn the_closing_clause_of_a_table_definition_is_read_off_the_submitted_text() {
        let cases: Vec<Case> = vec![
            (
                "a definition that writes no rows",
                "CREATE TABLE db.t AS SELECT 1 AS id WITH NO DATA",
                Some(false),
                Some(blanked(
                    "CREATE TABLE db.t AS SELECT 1 AS id",
                    " WITH NO DATA",
                    "",
                )),
            ),
            (
                "a definition that writes them",
                "CREATE TABLE db.t AS SELECT 1 AS id WITH DATA",
                Some(true),
                Some(blanked(
                    "CREATE TABLE db.t AS SELECT 1 AS id",
                    " WITH DATA",
                    "",
                )),
            ),
            (
                "the same clause written in lower case",
                "create table db.t as select 1 as id with no data",
                Some(false),
                Some(blanked(
                    "create table db.t as select 1 as id",
                    " with no data",
                    "",
                )),
            ),
            (
                "a definition that declares properties of its own",
                "CREATE TABLE db.t WITH (format = 'TEXTFILE', external_location = 's3://b/t/') \
                 AS SELECT 1 AS id WITH NO DATA",
                Some(false),
                Some(blanked(
                    "CREATE TABLE db.t WITH (format = 'TEXTFILE', external_location = 's3://b/t/') \
                     AS SELECT 1 AS id",
                    " WITH NO DATA",
                    "",
                )),
            ),
            (
                "a definition tolerating an entry that is already there",
                "CREATE TABLE IF NOT EXISTS db.t AS SELECT 1 AS id WITH NO DATA",
                Some(false),
                Some(blanked(
                    "CREATE TABLE IF NOT EXISTS db.t AS SELECT 1 AS id",
                    " WITH NO DATA",
                    "",
                )),
            ),
            (
                "a clause closed by a statement separator",
                "CREATE TABLE db.t AS SELECT 1 AS id WITH NO DATA;",
                Some(false),
                Some(blanked(
                    "CREATE TABLE db.t AS SELECT 1 AS id",
                    " WITH NO DATA",
                    ";",
                )),
            ),
            (
                "a definition that states no clause at all",
                "CREATE TABLE db.t AS SELECT 1 AS id",
                None,
                None,
            ),
            (
                "a read that closes with those words as a value",
                "SELECT * FROM t WHERE note = 'with no data'",
                None,
                None,
            ),
            (
                "a statement that is no table definition",
                "SELECT 1 WITH NO DATA",
                None,
                None,
            ),
            (
                "a table definition that states no query",
                "CREATE TABLE db.t (id int) WITH NO DATA",
                None,
                None,
            ),
            (
                "a property list that is not the clause",
                "CREATE TABLE db.t WITH (format = 'TEXTFILE') AS SELECT 1 AS id",
                None,
                None,
            ),
        ];

        for (case, sql, writes_rows, text) in cases {
            let read = read(sql);
            let actual = read.as_ref().map(|clause| clause.writes_rows);
            assert_eq!(
                actual, writes_rows,
                "case {case:?}: expected {writes_rows:?}, got {actual:?}"
            );
            let read_sql = read.as_ref().map(|clause| clause.sql.clone());
            assert_eq!(
                read_sql, text,
                "case {case:?}: expected the parser to read {text:?}, got {read_sql:?}"
            );
            if let Some(text) = text {
                assert_eq!(
                    text.len(),
                    sql.len(),
                    "case {case:?}: blanking the clause must hold every position the \
                     submitted text has"
                );
            }
        }
    }
}
