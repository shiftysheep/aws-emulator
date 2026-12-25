// SPDX-License-Identifier: CC0-1.0

//! HOW every paginated read of this service cuts ONE page out of its stored records, and
//! which token it owes afterwards.
//!
//! # The rule this module implements
//!
//! Each listing of this service walks its records in their own total order and serves one
//! page of them: it skips every record ordered BEFORE the position the request's
//! `nextToken` named, stops once the page holds the records the request asked for, and
//! owes the token of the FIRST record it did not serve — and no token at all when it
//! served the last one. Resuming is "at or after" the position the token names, never "at
//! it", so a record that left the sequence between two pages does not cut a listing short.
//!
//! The listings differ only in how a record is ORDERED, how its position is RENDERED as a
//! token, and which projection a page carries — so those three are what [`cut_page`]
//! takes, and the loop itself lives here ONCE. It sits beside the two neighbouring halves
//! of the same rule: [`crate::state::page_size`] resolves how many records a page holds,
//! and the per-listing token resolution (for example [`crate::state::decimal_id_resume`])
//! resolves the position a token names.
//!
//! Nothing here reads the clock or the request: it takes the stored records and the
//! resolved resume point, and returns what the listing reports.

/// One page of `records`, and the token that resumes after it.
///
/// * `records` are walked in the order they are held, which is the order the listing
///   serves and the order `resume_at` names a position in;
/// * `resume_at` is that position, `None` for the first page: a record whose `position`
///   orders strictly before it is skipped, so the page starts at the first record AT OR
///   AFTER it. A record `position` answers `None` for has no place in that order and is
///   therefore never skipped;
/// * `page_size` is how many records the page holds at most
///   ([`crate::state::page_size`]);
/// * `token` renders the record a later page resumes AT, which is the first record this
///   page did not serve;
/// * `summary` is the projection the page carries.
///
/// The token is `Some` only when a record is left after the page, so the last page of a
/// listing carries none and a client paging until the token is absent sees every record
/// exactly once. A listing that reports only SOME of its records (one restricted by a
/// filter the request carried) hands in the restricted sequence, so the records it does
/// not report are neither served nor named by a token.
pub fn cut_page<Item, Position, Summary>(
    records: impl IntoIterator<Item = Item>,
    resume_at: Option<Position>,
    page_size: usize,
    position: impl Fn(&Item) -> Option<Position>,
    token: impl Fn(&Item) -> String,
    summary: impl Fn(&Item) -> Summary,
) -> (Vec<Summary>, Option<String>)
where
    Position: Ord,
{
    let records = records.into_iter();
    // A page never holds more than `page_size` records, and never more than the sequence
    // itself holds where the walk knows how long that is.
    let capacity = page_size.min(records.size_hint().1.unwrap_or(page_size));
    let mut page = Vec::with_capacity(capacity);
    let mut next_token = None;
    for record in records {
        let before_resume = resume_at
            .as_ref()
            .is_some_and(|start| position(&record).is_some_and(|at| at < *start));
        if before_resume {
            continue;
        }
        if page.len() == page_size {
            next_token = Some(token(&record));
            break;
        }
        page.push(summary(&record));
    }
    (page, next_token)
}

#[cfg(test)]
mod tests {
    use super::cut_page;

    /// The records a case pages over: a position in the order, and the value a page
    /// carries.
    const RECORDS: [(u32, &str); 5] = [(2, "b"), (4, "d"), (6, "f"), (8, "h"), (10, "j")];

    /// One page of [`RECORDS`], with the position rendered as its decimal token.
    fn page(resume_at: Option<u32>, page_size: usize) -> (Vec<String>, Option<String>) {
        cut_page(
            RECORDS.iter(),
            resume_at,
            page_size,
            |(order, _)| Some(*order),
            |(order, _)| order.to_string(),
            |(_, value)| (*value).to_string(),
        )
    }

    /// Walking the tokens enumerates the sequence once, at any page size, and the token
    /// owed is always the one naming the first unserved record.
    #[test]
    fn every_page_size_walks_the_sequence_once() {
        for page_size in 1..=RECORDS.len() + 1 {
            let mut walked: Vec<String> = Vec::new();
            let mut resume_at = None;
            loop {
                let (served, next) = page(resume_at, page_size);
                assert!(
                    served.len() <= page_size,
                    "case page_size={page_size}: a page holds at most {page_size} records, \
                     got {served:?}"
                );
                walked.extend(served);
                let owed = RECORDS.get(walked.len()).map(|(order, _)| order.to_string());
                assert_eq!(
                    next, owed,
                    "case page_size={page_size}: expected the token of the first unserved \
                     record, got {next:?}"
                );
                match next {
                    None => break,
                    Some(token) => {
                        resume_at = Some(token.parse().expect("the token is a decimal position"));
                    }
                }
            }
            let expected: Vec<String> = RECORDS
                .iter()
                .map(|(_, value)| (*value).to_string())
                .collect();
            assert_eq!(
                walked, expected,
                "case page_size={page_size}: expected the whole sequence once, in order"
            );
        }
    }

    /// A resume point no record holds is resolved AT OR AFTER it: the page starts at the
    /// first record ordered past it, and a point past the whole sequence serves an empty
    /// last page.
    #[test]
    fn a_resume_point_no_record_holds_starts_at_the_next_record() {
        // Positions between two records, at a record, and past every record.
        let cases = [
            (0u32, vec!["b", "d", "f", "h", "j"]),
            (3, vec!["d", "f", "h", "j"]),
            (6, vec!["f", "h", "j"]),
            (9, vec!["j"]),
            (11, Vec::new()),
        ];
        for (resume_at, expected) in cases {
            let (served, next) = page(Some(resume_at), RECORDS.len());
            assert_eq!(
                served, expected,
                "case resume_at={resume_at}: expected the tail from the first record at or \
                 after it, got {served:?}"
            );
            assert_eq!(
                next, None,
                "case resume_at={resume_at}: a page holding the rest owes no token, got \
                 {next:?}"
            );
        }
    }
}
