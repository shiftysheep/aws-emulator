// SPDX-License-Identifier: CC0-1.0

//! What a SEARCH TERM a report carries may be, and the refusal a term outside that earns.
//!
//! A report's `SearchString` publishes `@length(0, 1024)` (`smithy_query(query="shape",
//! shape="SearchString")`) with a `@pattern` that admits every character, and Cost Explorer
//! refuses a term it will not search for with its own fixed sentence
//! ([`INVALID_QUERY_REFUSAL`]) rather than with a constraint report over the member.
//!
//! The length it refuses at is [`SEARCH_TERM_LENGTH_REFUSED_AT`], the published maximum
//! itself: the recording this rule is written from carries a term of exactly that many
//! characters and is answered 400 with that sentence, so the published number is the first
//! length the service rejects rather than the last it accepts. A term shorter than it is read
//! and searched for as before.
//!
//! That is why the member carries `skip_validation` where its input shape is declared: the
//! published clause, enforced at the boundary, admits the length the service refuses and
//! words the lengths past it as a constraint report, so without it one member would take two
//! different refusals depending on how far past the bound a term reached.

/// The term length a report refuses at — the first length the service rejects, so a term is
/// searched for while it is strictly SHORTER than this.
///
/// The number is `SearchString`'s own published maximum (`smithy_query(query="shape",
/// shape="SearchString")`: `@length(0, 1024)`). What the recorded response adds to it is the
/// side of the bound the maximum falls on: a term of exactly this many characters is refused,
/// which the clause by itself would admit.
pub const SEARCH_TERM_LENGTH_REFUSED_AT: usize = 1024;

/// The sentence Cost Explorer refuses a query it will not run with.
///
/// Wholly FIXED text for this refusal class — it names neither the member, nor the value,
/// nor any bound — and it is what the service answers a request whose query it rejects
/// outright, through the 400 `ValidationException` channel. Deliberately NOT a constraint
/// report: a constraint report states the clause the model declares, and the length this
/// service refuses a term at is one the clause admits.
pub const INVALID_QUERY_REFUSAL: &str =
    "The query is invalid. Please refer to the documentation and revise the query.";

/// Read a report's search term: `Ok` while it is shorter than
/// [`SEARCH_TERM_LENGTH_REFUSED_AT`], and otherwise [`INVALID_QUERY_REFUSAL`].
///
/// A request carrying no term searches for nothing and is admitted, as is one carrying the
/// empty term — the member's own floor is 0 and an empty term admits every candidate.
/// Length is counted in characters, the unit a `@length` clause counts a string in, so a
/// term of multi-byte characters is held to the same bound as an ASCII one.
pub fn validate_search_string(search: Option<&str>) -> Result<(), String> {
    match search {
        Some(term) if term.chars().count() >= SEARCH_TERM_LENGTH_REFUSED_AT => {
            Err(INVALID_QUERY_REFUSAL.to_string())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a search term is read exactly while it is shorter than the length the service
    /// refuses at, and a term that reaches that length is refused with the service's
    /// invalid-query sentence.
    ///
    /// The rows span the absent term, the empty one, a term well inside the bound, the
    /// longest term still read, the length the bound is stated at, one past it, and a term
    /// far past it — each in single-byte characters and, either side of the bound, in
    /// multi-byte ones, because the length is counted in characters and not in the bytes they
    /// encode to.
    #[test]
    fn a_search_term_is_read_while_it_is_shorter_than_the_length_refused_at() {
        let longest_read = "n".repeat(SEARCH_TERM_LENGTH_REFUSED_AT - 1);
        let wide_longest_read = "\u{20ac}".repeat(SEARCH_TERM_LENGTH_REFUSED_AT - 1);
        let at_the_bound = "n".repeat(SEARCH_TERM_LENGTH_REFUSED_AT);
        let wide_at_the_bound = "\u{20ac}".repeat(SEARCH_TERM_LENGTH_REFUSED_AT);
        let past_the_bound = "n".repeat(SEARCH_TERM_LENGTH_REFUSED_AT + 1);
        let far_past_the_bound = "n".repeat(SEARCH_TERM_LENGTH_REFUSED_AT * 4);

        let read: [Option<&str>; 5] = [
            None,
            Some(""),
            Some("Engineering"),
            Some(longest_read.as_str()),
            Some(wide_longest_read.as_str()),
        ];
        for term in read {
            assert_eq!(
                validate_search_string(term),
                Ok(()),
                "case \"a term of {:?} characters\": a term shorter than the length refused \
                 at is searched for, not refused",
                term.map(|term| term.chars().count())
            );
        }
        for term in [
            at_the_bound.as_str(),
            wide_at_the_bound.as_str(),
            past_the_bound.as_str(),
            far_past_the_bound.as_str(),
        ] {
            let read = validate_search_string(Some(term));
            assert_eq!(
                read.clone().err(),
                Some(INVALID_QUERY_REFUSAL.to_string()),
                "case \"a term of {} characters\": expected the invalid-query refusal, got \
                 {read:?}",
                term.chars().count()
            );
        }
    }
}
