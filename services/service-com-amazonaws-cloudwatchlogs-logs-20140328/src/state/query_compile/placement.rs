// SPDX-License-Identifier: CC0-1.0

//! WHERE a command may stand in a CloudWatch Logs Insights QL pipeline, and how many times.
//!
//! A pipeline is an ORDER: each command reads the records the one before it produced, so a
//! command whose input the commands before it cannot have produced — and a command standing
//! where the grammar lets no further command follow — is a stage the compiler cannot build.
//! Such a query PARSES (every word is a command word, and each has the operand its own command
//! takes), so what is wrong is the SEQUENCE, which is judged here against the commands the
//! pipeline has read so far.
//!
//! The rules, each stated over the commands rather than over one query:
//!
//! * a command that removes the repeats of a value (`dedup`) decides which records are kept, so
//!   it is the last thing a pipeline does other than bounding how many rows it returns — and the
//!   grammar admits no command but that row bound and an AGGREGATION after it, so every other
//!   command written there is a symbol the parse cannot read rather than a rule the compiler
//!   states a sentence for;
//! * the command that selects the log groups a query reads (`SOURCE`) selects what the pipeline
//!   reads FROM, so it opens the pipeline: after any command the grammar reads no such command at
//!   all;
//! * a command the pipeline states ONCE cannot be stated twice over: clustering the records
//!   (`pattern`) produces the clusters the commands over them read, so a second clustering has no
//!   records of its own to cluster;
//! * ordering the records (`sort`) and bounding how many are kept (`limit`) also decide
//!   something about the RECORDS, and an aggregation after either folds those records into rows
//!   of its own — so each stands after the LAST aggregation of the pipeline and not before it;
//! * a command that compares the stage's clusters with the previous period's (`diff`) reads
//!   CLUSTERS, which only the clustering command produces, so it stands after one;
//! * how many aggregations one query may fold is bounded, and a pipeline writing one past that
//!   bound is not a query the service compiles.
//!
//! WHAT BOUNDS IT: one pass over the commands a query string already compiled to, which is at
//! most one command per stage of a query the model constrains to `@length(0..10000)`.

use super::QueryCompileFailure;

/// Why the command `command` may not stand where this stage writes it, as the failure the query
/// is refused with — `None` for a stage standing where the pipeline admits it, which is every
/// stage of a query that compiles.
///
/// `earlier` is the command of each stage the compiler has already read, in order, `clause`
/// is the span of the stage being read: the command word through the last character of what it
/// acts on, which is the text a failure about the command itself points at — and `word` is the
/// span of the command WORD alone, which is the text a failure about a symbol the parse could not
/// read points at.
pub(super) fn out_of_place(
    command: &str,
    earlier: &[String],
    clause: (usize, usize),
    word: (usize, usize),
) -> Option<QueryCompileFailure> {
    // Deduplicating the records decides which of them are kept, and every command the query
    // syntax writes after it but the row bound would read or fold those records again: a
    // deduplication is the last thing a pipeline does, other than bounding how many rows it
    // returns.
    if command != super::LIMIT && earlier.iter().any(|read| read == DEDUP) {
        // The grammar reads an AGGREGATION there — folding the records is written after a
        // deduplication and refused by the rule, so that refusal is the compile failure of the
        // command, naming the command written after the deduplication. Every OTHER command is a
        // word the parse cannot read where it stands, so the fault is the symbol itself: the
        // failure carries no sentence of its own and is stated as the symbol the parse stopped on
        // and where it sits ([`super::unexpected_symbol_at`], which the caller words from this
        // span).
        if command == super::STATS {
            return Some(failure(&dedup_before_message(command), clause));
        }
        return Some(unreadable_command(command, word));
    }
    // A comparison with the previous period compares the CLUSTERS of the two periods, so the
    // clusters have to be in hand: only the clustering command produces them.
    if command == super::DIFF && !earlier.iter().any(|read| read == super::PATTERN) {
        return Some(failure(DIFF_AFTER_PATTERN_MESSAGE, clause));
    }
    // The command that selects the log groups a query reads selects what the WHOLE pipeline reads
    // from — "the queryString must include a SOURCE command to select log groups for the query"
    // (`StartQuery`) — so it opens the pipeline. After a command the grammar reads no such
    // command, so the word is a symbol the parse cannot read where the stage writes it and the
    // fault is stated as that symbol ([`unreadable_command`]). A stage the compiler could not read
    // contributes no command to the pipeline, so a selection standing after one still opens the
    // pipeline the readable stages built.
    if command == super::SOURCE && !earlier.is_empty() {
        return Some(out_of_sequence(SOURCE_OPENS_THE_PIPELINE_MESSAGE, word));
    }
    // The clustering command is written ONCE in a pipeline: it clusters the records by the shape
    // of a field's text and the commands over those clusters read what it produced, so a second
    // clustering has no records of its own to cluster and the pipeline states one clustering twice
    // over.
    if command == super::PATTERN && earlier.iter().any(|read| read == super::PATTERN) {
        return Some(failure(PATTERN_REPEATED_MESSAGE, clause));
    }
    if command == super::STATS {
        let folded = earlier.iter().filter(|read| *read == super::STATS).count();
        if folded >= MAX_AGGREGATIONS {
            return Some(failure(&too_many_aggregations_message(), clause));
        }
        // Ordering the records and bounding how many are kept both decide something about the
        // RECORDS; an aggregation after either folds those records into rows of its own, so what
        // it decided is lost. Each stands after the LAST aggregation of the pipeline.
        if earlier
            .iter()
            .any(|read| read == SORT || read == super::LIMIT)
        {
            return Some(failure(SORT_AFTER_STATS_MESSAGE, clause));
        }
    }
    None
}

/// The command that keeps the FIRST record carrying each distinct combination of the fields it
/// names, lowercased the way a command is matched.
const DEDUP: &str = super::DEDUP;

/// The text a pipeline that writes the clustering command a second time is refused with, after
/// the prefix every compile failure of this service opens with ([`super::COMPILE_ERROR_PREFIX`]):
/// WHAT failed to compile, then the rule it broke. Fixed text — it names neither the stage's place
/// in the pipeline nor anything else of the query.
const PATTERN_REPEATED_MESSAGE: &str =
    "Pattern compilation Failed : pattern Operation cannot be repeated";

/// The compiler's own account of a selection of log groups standing after a command of the
/// pipeline, which the modelled detail carries. Fixed text — the symbol the parse stopped on is
/// stated beside it.
const SOURCE_OPENS_THE_PIPELINE_MESSAGE: &str =
    "The source command selects the log groups the pipeline reads, so it opens the pipeline.";

/// A command word the grammar does not read where the stage writes it, as the failure the query is
/// refused with: the fault is the WORD, so the failure carries the span of that word and no
/// sentence of its own — the caller states it as the symbol the parse stopped on and the place that
/// symbol sits at in the query it compiled, the way every syntax fault of this module is stated.
///
/// The modelled detail beside it carries the compiler's own account, which is `rule`.
fn out_of_sequence(rule: &str, word: (usize, usize)) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = word;
    QueryCompileFailure {
        message: rule.to_string(),
        refusal: None,
        start_char_offset,
        end_char_offset,
    }
}

/// The command that orders the records by the fields it names.
const SORT: &str = "sort";

/// The text a query whose deduplication is followed by the one command the grammar does read
/// there is refused with, after the prefix every compile failure of this service opens with
/// ([`super::COMPILE_ERROR_PREFIX`]): the rule it broke, naming the command written after the
/// deduplication — the one variable part, taken from the query itself.
fn dedup_before_message(command: &str) -> String {
    format!("Dedup cannot be used before {command}")
}

/// A command word the parse cannot read where the stage writes it, as the failure the query is
/// refused with: the fault is the WORD, so the failure carries the span of that word and no
/// sentence of its own — the caller states it as the symbol the parse stopped on and the place
/// that symbol sits at in the query it compiled, the way every syntax fault of this module is
/// stated.
///
/// The modelled detail beside it carries the compiler's own account, which names the command the
/// query spelled there.
fn unreadable_command(command: &str, word: (usize, usize)) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = word;
    QueryCompileFailure {
        message: format!("The {command} command cannot follow a {DEDUP} command."),
        refusal: None,
        start_char_offset,
        end_char_offset,
    }
}

/// The same for a comparison with the previous period that no clustering stands before.
const DIFF_AFTER_PATTERN_MESSAGE: &str =
    "Diff compilation Failed : Diff operation has to be used after Pattern";

/// The same for an ordering or a row bound standing before the last aggregation of the
/// pipeline. Fixed text — it names neither command nor anything else of the query.
const SORT_AFTER_STATS_MESSAGE: &str = "sort or limit must be used after last stats command";

/// How many aggregations one query may fold.
///
/// Source: the CloudWatch Logs Insights query syntax `StartQuery` refers to, which bounds how
/// many `stats` commands one query may write; a pipeline writing one past the bound is refused
/// (recorded: the eleventh is).
const MAX_AGGREGATIONS: usize = 10;

/// The text a query writing one aggregation too many is refused with: the rule it broke, with
/// the bound it broke stated as the number the rule holds the query to.
fn too_many_aggregations_message() -> String {
    format!("Maximum {MAX_AGGREGATIONS} stats commands are allowed")
}

/// One of those rules, as the failure the query is refused with.
///
/// Such a query PARSES — the command word is a legal command word and carries the operand its
/// command takes — so the diagnostic is the COMPILE FAILURE of that command rather than a symbol
/// the parser stopped on, which is the form this service states a compile failure in: what
/// failed to compile, then the rule it broke. The location is the clause at fault, the stage
/// whose command may not stand there.
fn failure(rule: &str, clause: (usize, usize)) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = clause;
    QueryCompileFailure {
        message: rule.to_string(),
        refusal: Some(format!("{}{rule}", super::COMPILE_ERROR_PREFIX)),
        start_char_offset,
        end_char_offset,
    }
}

#[cfg(test)]
mod tests {
    use super::out_of_place;

    /// The command of each stage of a pipeline, as the compiler records them.
    fn commands(read: &[&str]) -> Vec<String> {
        read.iter().map(|command| (*command).to_string()).collect()
    }

    /// RULE: a command stands where the commands before it leave it something to read, and
    /// nowhere else.
    #[test]
    fn a_command_is_refused_where_the_pipeline_admits_none() {
        // (case, the commands already read, the command being read, whether it is refused)
        let cases: [(&str, &[&str], &str, bool); 14] = [
            ("a deduplication followed by a row bound", &["dedup"], "limit", false),
            ("a deduplication followed by a projection", &["dedup"], "fields", true),
            ("a deduplication followed by an ordering", &["dedup"], "sort", true),
            (
                "a deduplication standing before an aggregation",
                &["dedup"],
                "stats",
                true,
            ),
            (
                "a deduplication reached through a row bound, then an aggregation",
                &["dedup", "limit"],
                "stats",
                true,
            ),
            ("a comparison after a clustering", &["pattern"], "diff", false),
            (
                "a comparison after a clustering and a projection",
                &["pattern", "fields"],
                "diff",
                false,
            ),
            ("a comparison with no clustering before it", &["fields"], "diff", true),
            ("the tenth aggregation", &["stats"; 9], "stats", false),
            ("the eleventh aggregation", &["stats"; 10], "stats", true),
            ("an aggregation after an ordering", &["stats", "sort"], "stats", true),
            (
                "an ordering after the last aggregation",
                &["stats", "sort"],
                "limit",
                false,
            ),
            ("an aggregation after a row bound", &["limit"], "stats", true),
            ("an aggregation with no ordering before it", &["fields"], "stats", false),
        ];
        for (case, earlier, command, refused) in cases {
            let answered = out_of_place(command, &commands(earlier), (0, 1), (0, 1));
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
        }
    }

    /// RULE: after a deduplication the grammar reads the row bound and the aggregation and no
    /// other command, so the aggregation is refused with the compile failure of that rule while
    /// every other command there is a symbol the parse could not read — a failure the caller
    /// states as that symbol and its place.
    #[test]
    fn a_command_after_a_deduplication_is_refused_as_the_grammar_reads_it() {
        // (case, the command being read, the sentence the refusal states, if it states one)
        let cases: [(&str, &str, Option<&str>); 6] = [
            (
                "an aggregation, which the grammar reads there",
                "stats",
                Some("Compile Error - Dedup cannot be used before stats"),
            ),
            ("an ordering", "sort", None),
            ("a projection", "fields", None),
            ("a selection", "filter", None),
            ("a clustering", "pattern", None),
            ("a second deduplication", "dedup", None),
        ];
        for (case, command, refusal) in cases {
            let answered = out_of_place(command, &commands(&["dedup"]), (0, 9), (0, 4))
                .unwrap_or_else(|| panic!("case {case:?}: the command is refused after a dedup"));
            assert_eq!(
                answered.refusal.as_deref(),
                refusal,
                "case {case:?}: expected the refusal {refusal:?}, got {answered:?}"
            );
            // A fault the parse could not read is placed at the command WORD, and one the
            // compiler states a rule for at the whole stage.
            let placed = (answered.start_char_offset, answered.end_char_offset);
            let expected = if refusal.is_some() { (0, 9) } else { (0, 4) };
            assert_eq!(
                placed, expected,
                "case {case:?}: expected the span {expected:?}, got {placed:?}"
            );
        }
    }
}
