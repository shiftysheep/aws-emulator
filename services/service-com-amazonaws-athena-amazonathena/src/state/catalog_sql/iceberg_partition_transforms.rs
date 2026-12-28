// SPDX-License-Identifier: CC0-1.0

//! The PARTITION TRANSFORMS a table of the Iceberg open table format is partitioned by, as a
//! `PARTITIONED BY (…)` clause writes them.
//!
//! Iceberg partitions a table by a TRANSFORM of one of its columns rather than by a column of
//! its own — `PARTITIONED BY (day(ts))` partitions by the UTC day of `ts`, the column itself
//! staying a column the table's records carry (hidden partitioning). The general SQL parser has
//! a production for a partition clause that declares COLUMNS, so a transform call inside that
//! clause stops the parse and the whole statement was refused as text that is no statement of
//! the language — while AWS performs it.
//!
//! What this module does is make such a definition READABLE without changing anything else
//! about the statement: the clause is read off the submitted tokens and then BLANKED in the
//! submitted text, space for space, so every byte after it stays where it was and every line
//! and column a later diagnostic reports is the submitted statement's own. The fields the
//! clause declared are handed back beside the readable statement, and the caller records them as
//! the table's partition spec — which is where a table of that format states what it is
//! partitioned by, there being no partition column to record.
//!
//! The reading is on the TOKENS, through the same lexer every other reading of a submitted
//! statement here goes through ([`super::grammar::significant_tokens`]), so what is located is
//! the clause itself and never a substring of the text.

use ::sqlparser::tokenizer::{Token, TokenWithSpan};

use super::grammar::{significant_tokens, word_is};
use super::hive_column_types::Offsets;

/// The first word of the clause.
const PARTITIONED: &str = "PARTITIONED";

/// The word after it.
const BY: &str = "BY";

/// The partition field id Iceberg assigns a spec's fields from: "partition field IDs must be
/// assigned from 1000".
///
/// Read through the workspace's one statement of what a partition spec holds
/// ([`::service_common::iceberg_partitioning`]), which is where the fields this clause declares
/// are read back from a table's metadata: the numbering a create writes and the numbering a
/// reader resolves cannot be two values.
const FIRST_PARTITION_FIELD_ID: i64 =
    ::service_common::iceberg_partitioning::FIRST_PARTITION_FIELD_ID;

/// One FIELD a partition spec holds: what it is named, which column it reads and the transform
/// it reads that column through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionField {
    /// The field's name, as Iceberg names a field of this transform over this column.
    pub name: String,
    /// The column the transform reads, folded the way the catalog folds a column name.
    pub column: String,
    /// The transform as a partition spec states it (`identity`, `day`, `bucket[16]`).
    pub transform: String,
}

impl PartitionField {
    /// The field id Iceberg gives the field at `position` of a spec.
    #[must_use]
    pub fn field_id(position: usize) -> i64 {
        FIRST_PARTITION_FIELD_ID.saturating_add(i64::try_from(position).unwrap_or(i64::MAX))
    }
}

/// The transforms a partition clause may write, each with the suffix Iceberg names the field it
/// produces by, the name a partition spec states the transform under, and whether it is written
/// with a WIDTH beside its column.
///
/// Source: the transforms Iceberg's own partition spec defines — `identity`, `year`, `month`,
/// `day`, `hour`, `bucket[N]`, `truncate[W]` and `void` — which are the calls Athena's
/// `PARTITIONED BY` takes for a table of that format, each producing the field Iceberg names
/// `<column>_<suffix>`. A call this table does not name is no transform of that spec, so a
/// statement writing one is not claimed here at all.
///
/// The `stated` spelling of each is the one a READER of the spec reads back
/// ([`::service_common::iceberg_partitioning::Transform::named`], which is what every reader and
/// every writer of such a table resolves a spec field by) — pinned against drift by this module's
/// own test.
const TRANSFORMS: &[Transform] = &[
    ("year", "year", "year", false),
    ("month", "month", "month", false),
    ("day", "day", "day", false),
    ("hour", "hour", "hour", false),
    ("void", "null", "void", false),
    ("bucket", "bucket", "bucket", true),
    ("truncate", "trunc", "truncate", true),
];

/// One entry of [`TRANSFORMS`]: the call as a statement writes it, the suffix of the field it
/// produces, the name the spec states it under, and whether it takes a width.
type Transform = (&'static str, &'static str, &'static str, bool);

/// `sql` with its `PARTITIONED BY (…)` clause blanked, and the fields that clause declared — or
/// `None` for a statement whose clause declares no transform at all, which is every statement
/// the general parser already reads.
#[must_use]
pub fn readable(sql: &str) -> Option<(String, Vec<PartitionField>)> {
    let tokens = significant_tokens(sql);
    let (from, to, entries) = clause(&tokens)?;
    let fields: Option<Vec<PartitionField>> = entries.iter().map(|entry| field_of(entry)).collect();
    let fields = fields?;
    // A clause that writes no CALL declares columns, which the general parser reads as written.
    if !fields.iter().any(|field| field.transform != "identity") {
        return None;
    }
    let offsets = Offsets::of(sql);
    let (start, end) = (
        offsets.byte_at((from.span.start.line, from.span.start.column))?,
        offsets.byte_at((to.span.end.line, to.span.end.column))?,
    );
    let span = end.checked_sub(start)?;
    let mut readable = sql.to_string();
    readable.replace_range(start..end, &" ".repeat(span));
    Some((readable, fields))
}

/// The `PARTITIONED BY (…)` clause of `tokens`: its first token, the `)` that closes it, and
/// the entries it holds, each as the tokens between the commas of its own level.
///
/// `None` for tokens that carry no such clause, and for a clause whose parentheses do not
/// close — text this reader does not claim.
fn clause(
    tokens: &[TokenWithSpan],
) -> Option<(&TokenWithSpan, &TokenWithSpan, Vec<Vec<&TokenWithSpan>>)> {
    let at = tokens.iter().enumerate().position(|(at, token)| {
        word_is(token, PARTITIONED)
            && tokens.get(at + 1).is_some_and(|next| word_is(next, BY))
            && tokens
                .get(at + 2)
                .is_some_and(|next| matches!(next.token, Token::LParen))
    })?;
    let opens = tokens.get(at)?;
    let mut depth = 0usize;
    let mut entries: Vec<Vec<&TokenWithSpan>> = vec![Vec::new()];
    for token in tokens.iter().skip(at + 2) {
        match token.token {
            Token::LParen => {
                depth = depth.saturating_add(1);
                if depth > 1 {
                    entries.last_mut()?.push(token);
                }
            }
            Token::RParen => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    // The entries of a clause that holds nothing at all are no entries.
                    entries.retain(|entry| !entry.is_empty());
                    return Some((opens, token, entries));
                }
                entries.last_mut()?.push(token);
            }
            Token::Comma if depth == 1 => entries.push(Vec::new()),
            _ => entries.last_mut()?.push(token),
        }
    }
    None
}

/// The partition field one entry of the clause declares, or `None` for an entry this reader
/// does not claim: a call the spec defines no transform for, one whose arguments are not a
/// column and a width, and anything that is neither a call nor a column name.
fn field_of(entry: &[&TokenWithSpan]) -> Option<PartitionField> {
    let (named, rest) = entry.split_first()?;
    let Token::Word(word) = &named.token else {
        return None;
    };
    if rest.is_empty() {
        // A bare column name partitions by the column's own value, which Iceberg states as the
        // identity transform over it.
        return Some(PartitionField {
            name: fold(&word.value),
            column: fold(&word.value),
            transform: "identity".to_string(),
        });
    }
    let (suffix, stated, widthed) = TRANSFORMS
        .iter()
        .find(|(name, _, _, _)| word.value.eq_ignore_ascii_case(name))
        .map(|(_, suffix, stated, widthed)| (*suffix, *stated, *widthed))?;
    // The call's own parentheses are not part of the arguments; the reader of the clause keeps
    // every nested token, so they are the first and the last of what is left.
    let inner = rest
        .split_first()
        .filter(|(first, _)| matches!(first.token, Token::LParen))
        .map(|(_, rest)| rest)?;
    let inner = inner
        .split_last()
        .filter(|(last, _)| matches!(last.token, Token::RParen))
        .map(|(_, rest)| rest)?;
    let mut column: Option<String> = None;
    let mut width: Option<String> = None;
    for argument in inner.split(|token| matches!(token.token, Token::Comma)) {
        match argument {
            [only] => match &only.token {
                Token::Word(name) if column.is_none() => column = Some(fold(&name.value)),
                Token::Number(digits, _) if width.is_none() => width = Some(digits.clone()),
                _ => return None,
            },
            _ => return None,
        }
    }
    let column = column?;
    // A bucketing or truncating transform states its width inside the brackets of its own name,
    // which is how a partition spec writes one; every other transform states none.
    let transform = match (widthed, width) {
        (true, Some(width)) => format!("{stated}[{width}]"),
        (true, None) | (false, Some(_)) => return None,
        (false, None) => stated.to_string(),
    };
    Some(PartitionField {
        name: format!("{column}_{suffix}"),
        column,
        transform,
    })
}

/// One name as the catalog folds a column name, which is how a partition field names the column
/// it reads.
fn fold(name: &str) -> String {
    ::service_com_amazonaws_glue_awsglue::state::fold_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every transform this clause may write is stated in the spelling a READER of a
    /// partition spec reads back, so what a create records and what a read of the table resolves
    /// cannot be two vocabularies.
    ///
    /// The widths are written the way a spec writes them, so a widthed transform is checked under
    /// a width of its own.
    #[test]
    fn every_transform_is_stated_in_the_spelling_a_spec_is_read_by() {
        for (call, _, stated, widthed) in TRANSFORMS {
            let written = if *widthed {
                format!("{stated}[16]")
            } else {
                (*stated).to_string()
            };
            let read = ::service_common::iceberg_partitioning::Transform::named(&written);
            assert!(
                read.is_some(),
                "case the {call} transform: {written:?} must be a spelling a partition spec is \
                 read by, got {read:?}"
            );
        }
        // And the identity field a bare column declares is stated in that vocabulary too.
        let identity = ::service_common::iceberg_partitioning::Transform::named("identity");
        assert!(
            identity.is_some(),
            "case an identity field: its spelling must be one a partition spec is read by"
        );
    }

    /// One row of the table below: what the row is, the statement submitted, the CLAUSE this
    /// reader must blank in it (`None` where it claims the statement not at all) and the fields
    /// that clause declared as `(name, column, transform)`.
    type Case = (
        &'static str,
        &'static str,
        Option<&'static str>,
        Vec<(&'static str, &'static str, &'static str)>,
    );

    /// A `PARTITIONED BY` clause that writes a transform is read off the statement and blanked
    /// in place, and the fields it declared are handed back.
    ///
    /// The rows differ along what the rule generalises over: which transform is written, how
    /// many fields the clause declares, whether a width is written and in which order its
    /// arguments are, the case the call is written in, and the clauses that declare no
    /// transform at all.
    #[test]
    fn a_partition_clause_states_the_fields_its_transforms_declare() {
        let cases: Vec<Case> = vec![
            (
                "a day transform, the recorded form",
                "CREATE TABLE t (id string, ts timestamp) PARTITIONED BY (day(ts)) \
                 LOCATION 's3://b/p/'",
                Some("PARTITIONED BY (day(ts))"),
                vec![("ts_day", "ts", "day")],
            ),
            (
                "the other time transforms, in another case",
                "CREATE TABLE t (ts timestamp) PARTITIONED BY (YEAR(ts), Month(ts), hour(ts))",
                Some("PARTITIONED BY (YEAR(ts), Month(ts), hour(ts))"),
                vec![
                    ("ts_year", "ts", "year"),
                    ("ts_month", "ts", "month"),
                    ("ts_hour", "ts", "hour"),
                ],
            ),
            (
                "a bucketing transform beside an identity field",
                "CREATE TABLE t (id string, ts timestamp) PARTITIONED BY (id, bucket(16, ts))",
                Some("PARTITIONED BY (id, bucket(16, ts))"),
                vec![("id", "id", "identity"), ("ts_bucket", "ts", "bucket[16]")],
            ),
            (
                "a truncating transform whose column is written first",
                "CREATE TABLE t (name string) PARTITIONED BY (truncate(name, 4))",
                Some("PARTITIONED BY (truncate(name, 4))"),
                vec![("name_trunc", "name", "truncate[4]")],
            ),
            (
                "a clause that declares columns, which the parser already reads",
                "CREATE EXTERNAL TABLE t (id string) PARTITIONED BY (dt string)",
                None,
                Vec::new(),
            ),
            (
                "a call the partition spec defines no transform for",
                "CREATE TABLE t (ts timestamp) PARTITIONED BY (decade(ts))",
                None,
                Vec::new(),
            ),
            (
                "a width written where the transform takes none",
                "CREATE TABLE t (ts timestamp) PARTITIONED BY (day(ts, 4))",
                None,
                Vec::new(),
            ),
            (
                "a statement with no such clause at all",
                "SELECT 1",
                None,
                Vec::new(),
            ),
        ];

        for (case, sql, clause, declared) in cases {
            let read = readable(sql);
            let text = read.as_ref().map(|(text, _)| text.clone());
            // The readable statement IS the submitted one with that clause blanked, space for
            // space, so every byte after it stays where it was.
            let expected = clause.map(|clause| sql.replace(clause, &" ".repeat(clause.len())));
            assert_eq!(
                text, expected,
                "case {case:?}: expected the parser to read {expected:?}, got {text:?}"
            );
            let fields: Vec<(String, String, String)> = read
                .as_ref()
                .map(|(_, fields)| {
                    fields
                        .iter()
                        .map(|field| {
                            (
                                field.name.clone(),
                                field.column.clone(),
                                field.transform.clone(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let wanted: Vec<(String, String, String)> = declared
                .iter()
                .map(|(name, column, transform)| {
                    (
                        (*name).to_string(),
                        (*column).to_string(),
                        (*transform).to_string(),
                    )
                })
                .collect();
            assert_eq!(
                fields, wanted,
                "case {case:?}: expected the fields {wanted:?}, got {fields:?}"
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
