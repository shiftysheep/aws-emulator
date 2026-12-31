// SPDX-License-Identifier: CC0-1.0

//! The ORDER this API states the field violations of one refusal in.
//!
//! # The rule
//!
//! The framework's constraint walk reports violations in the order it REACHED them — the
//! input shape's member order, and within one member the bounds it checks before an
//! expression. This API does not state them in that order: its refusals are stated in the
//! order the validator's own HASH TABLE holds them, which is where the clauses of one
//! request are collected (two violations stating the identical clause are reported once,
//! which is what such a table does with a repeated key). So the clauses of one member can be
//! stated expression-first or bound-first depending on nothing but the text of the clause,
//! and two members' clauses can interleave.
//!
//! The table is the one every hashed order of this tree reads — a power-of-two width that
//! doubles past three quarters full, with a key's bucket taken from the shared string hash
//! folded by its own high half
//! ([`::service_common::submitted_collections::map_entry_bucket`], the single home for that
//! arithmetic) — read forwards, bucket by bucket, with the clauses of one bucket in the order
//! they were added. The one thing stated here is the width it starts at
//! ([`STATED_TABLE_MIN_BUCKETS`]) and that the KEY is the clause itself.
//!
//! Only the ORDER changes: every clause, its member path and its requirement are stated
//! exactly as [`super::modelled_refusals`] words them, so nothing about what a refusal SAYS
//! is decided here.

use ::std::collections::HashSet;

use crate::ops::types::ValidationExceptionField;

/// How many buckets the table holding one refusal's clauses starts with, before it has grown.
///
/// Read off the recorded refusals of this API: the order its clauses are stated in is the
/// order this width puts them in, where no other width of the shared table puts them in that
/// order — a refusal of two members whose expression clause is stated before a third clause,
/// and one of a single member whose bound clause is stated before its expression clause, are
/// both answered by it.
const STATED_TABLE_MIN_BUCKETS: usize = 8;

/// How wide the table holding `clauses` clauses is: it starts at
/// [`STATED_TABLE_MIN_BUCKETS`] and doubles whenever what is put into it passes three
/// quarters of its width, so the width is a power of two decided by the clause COUNT alone.
///
/// The growth rule is the shared table's
/// (`::service_common::submitted_collections::map_entry_table_buckets`); only the width it
/// starts at is this API's.
fn stated_table_buckets(clauses: usize) -> usize {
    let mut buckets = STATED_TABLE_MIN_BUCKETS;
    // `buckets` is a power of two, so three quarters of it is exact; the guard keeps the
    // doubling inside `usize` for a clause count no refusal could carry anyway.
    while buckets / 4 * 3 < clauses && buckets <= usize::MAX / 2 {
        buckets *= 2;
    }
    buckets
}

/// `entries` in the order this API states them: by ascending bucket of the table that holds
/// them, keyed on the clause each states.
///
/// STABLE, so two clauses sharing a bucket are stated in the order they were collected —
/// which is the order a hash table's own bucket holds them in. The entries are already
/// collapsed to one per clause by the body that builds them
/// ([`super::modelled_refusals`]), which is what a table keyed on the clause does with a
/// repeated key, so the width below counts the keys the table really holds.
pub(super) fn in_stated_table_order(entries: &mut [ValidationExceptionField]) {
    let buckets = stated_table_buckets(entries.len());
    entries.sort_by_key(|entry| stated_bucket(&entry.message, buckets));
}

/// [`in_stated_table_order`] over the clauses alone, for the seam that states a refusal's
/// sentence without the modelled entries beside it
/// ([`super::modelled_refusals::refused_constraint`]) — the same table, so the two seams
/// cannot state one refusal's clauses in two orders.
///
/// A repeated clause is COLLAPSED here, as the table does with a repeated key and as the
/// entry-building body does for the modelled envelope: the width is then taken from the keys
/// the table holds, so a repeat cannot widen the table and re-bucket every other clause.
pub(super) fn clauses_in_stated_table_order(clauses: &mut Vec<String>) {
    let mut held: HashSet<String> = HashSet::with_capacity(clauses.len());
    clauses.retain(|clause| held.insert(clause.clone()));
    let buckets = stated_table_buckets(clauses.len());
    clauses.sort_by_key(|clause| stated_bucket(clause, buckets));
}

/// Which bucket of a table of `buckets` buckets the clause `clause` sits in: the shared
/// reading of that arithmetic, keyed on the clause itself.
fn stated_bucket(clause: &str, buckets: usize) -> usize {
    ::service_common::submitted_collections::map_entry_bucket(clause, buckets)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `fieldList` entry.
    fn entry(name: &str, message: &str) -> ValidationExceptionField {
        ValidationExceptionField {
            name: name.to_owned(),
            message: message.to_owned(),
        }
    }

    /// RULE: the entries are stated by ascending bucket of the table that holds them, keyed
    /// on the clause — so the clauses of ONE member are stated bound-first or
    /// expression-first depending on the clauses themselves, and the clauses of two members
    /// may interleave.
    ///
    /// The rows span what the rule generalises over: a member whose bound clause lands in an
    /// earlier bucket than its expression clause, one whose expression clause lands first,
    /// and a refusal of two members whose clauses are stated in neither the walk's order nor
    /// a per-member grouping.
    #[test]
    fn the_entries_are_stated_in_the_tables_own_order() {
        let name_floor = entry(
            "name",
            "Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member \
             must have length greater than or equal to 1",
        );
        let name_expression = entry(
            "name",
            "Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member \
             must satisfy regular expression pattern: [0-9a-zA-Z_]+",
        );
        let table_floor = entry(
            "tableName",
            "Value '' at 'tableReference.snowflake.tableName' failed to satisfy constraint: \
             Member must have length greater than or equal to 1",
        );
        let table_expression = entry(
            "tableName",
            "Value '' at 'tableReference.snowflake.tableName' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: \
             [\\p{L}\\p{M}\\p{N}\\p{Pc}\\p{Pd}\\p{Zs}]+",
        );
        let secret_expression = entry(
            "secretArn",
            "Value 'secret-reference-without-arn-form' at 'tableReference.snowflake.secretArn' \
             failed to satisfy constraint: Member must satisfy regular expression pattern: \
             arn:aws:secretsmanager:[a-z]{2}-[a-z]+-[0-9]:\\d{12}:secret:.*",
        );
        // (case, the clauses as the walk collected them, the clauses as they are stated)
        let rows: [(&str, Vec<ValidationExceptionField>, Vec<&str>); 3] = [
            (
                "one member, its bound clause stated first",
                vec![name_floor.clone(), name_expression.clone()],
                vec![&name_floor.message, &name_expression.message],
            ),
            (
                "one member, its expression clause stated first",
                vec![table_floor.clone(), table_expression.clone()],
                vec![&table_expression.message, &table_floor.message],
            ),
            (
                "two members, their clauses interleaved",
                vec![
                    secret_expression.clone(),
                    table_floor.clone(),
                    table_expression.clone(),
                ],
                vec![
                    &secret_expression.message,
                    &table_expression.message,
                    &table_floor.message,
                ],
            ),
        ];
        for (case, collected, expected) in rows {
            let mut stated = collected;
            in_stated_table_order(&mut stated);
            let messages: Vec<&String> = stated.iter().map(|entry| &entry.message).collect();
            assert_eq!(
                messages, expected,
                "case {case:?}: expected the clauses in the table's order, got {messages:?}"
            );
        }
    }

    /// RULE: the table starts at its stated width and doubles once what is put into it
    /// passes three quarters of that width.
    #[test]
    fn the_table_doubles_past_three_quarters_full() {
        // (clauses held, the table's width)
        let rows: [(usize, usize); 6] = [(0, 8), (1, 8), (6, 8), (7, 16), (12, 16), (13, 32)];
        for (clauses, expected) in rows {
            let buckets = stated_table_buckets(clauses);
            assert_eq!(
                buckets, expected,
                "case {clauses} clause(s): expected a width of {expected}, got {buckets}"
            );
        }
    }

    /// RULE: a clause stated twice is held once — a table keyed on the clause holds one entry
    /// per key — so the width is taken from the clauses the table really holds and a repeat
    /// cannot re-bucket the clauses around it.
    #[test]
    fn a_repeated_clause_is_held_once() {
        let first = "Value '3' at 'maxResults' failed to satisfy constraint: Member must have \
                     value greater than or equal to 1"
            .to_owned();
        let second = "Value '3' at 'membershipIdentifier' failed to satisfy constraint: Member \
                      must have length greater than or equal to 36"
            .to_owned();
        let mut clauses = vec![first.clone(), second.clone(), first.clone()];
        clauses_in_stated_table_order(&mut clauses);
        let mut ordered = vec![first.clone(), second.clone()];
        clauses_in_stated_table_order(&mut ordered);
        assert_eq!(
            clauses, ordered,
            "expected the repeated clause held once, and the others where the table of two \
             keys puts them, got {clauses:?}"
        );
    }
}
