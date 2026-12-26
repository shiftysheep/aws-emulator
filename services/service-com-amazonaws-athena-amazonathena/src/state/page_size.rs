// SPDX-License-Identifier: CC0-1.0

//! The page-size bound this service states as a RULE OF ITS OWN at the LOW end: a request
//! asking a listing for a page of no results at all.
//!
//! # The rule
//!
//! A listing returns a page of at least one result, so a `MaxResults` below that asks for
//! something no page of this service is ([`SMALLEST_PAGE`]). Athena states that bound as a
//! sentence of its own — naming the member as the model spells it and the MINIMUM its shape
//! declares ([`max_results_below_the_minimum`]) — rather than as the generic constraint clause
//! a value outside a declared bound is refused in
//! ([`crate::service::input_validation`]), exactly as it states the bound at the HIGH end of a
//! page of a query's results
//! ([`crate::ops::get_query_results::max_results_above_the_maximum`]).
//!
//! WHICH listings reach it: the ones whose `MaxResults` shape ADMITS a page of no results, so
//! the framework's own walk hands such a request to the handler. Every other listing of this
//! service is bounded by a shape whose minimum is one result or more, so a request for no
//! results never reaches a handler at all — it is refused at the boundary in the validation
//! wording, naming that shape's own number. The bound is therefore read off each listing's own
//! member rather than assumed here: a handler states the minimum its member's shape declares.

/// The smallest page a listing of this service returns: one result.
///
/// A `MaxResults` below it asks for a page no listing has, which is what makes such a request
/// the refusal below rather than an empty answer.
pub const SMALLEST_PAGE: i32 = 1;

/// The sentence a request asking a listing for FEWER results than it pages at is refused with.
///
/// Fixed text naming the member as the model spells it and `minimum`, which is the `@range`
/// minimum of the shape the addressed listing's `MaxResults` targets — so the sentence states
/// the bound the model publishes for that member and cannot state a number no shape declares.
#[must_use]
pub fn max_results_below_the_minimum(minimum: i32) -> String {
    format!("MaxResults is less than minimum allowed length {minimum}")
}

/// The sentence a listing refuses `max_results` with, and `None` for a page size that asks for
/// at least one result (a request naming no page size among them, which pages at the listing's
/// own default).
///
/// `minimum` is the `@range` minimum of the shape that listing's `MaxResults` targets, stated
/// by the caller because it is a property of THAT member's shape; the comparison is against
/// [`SMALLEST_PAGE`], the smallest page any listing of this service returns.
#[must_use]
pub fn page_size_below_the_minimum(max_results: Option<i32>, minimum: i32) -> Option<String> {
    max_results
        .filter(|requested| *requested < SMALLEST_PAGE)
        .map(|_| max_results_below_the_minimum(minimum))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a page size below the smallest page a listing returns is refused in the service's
    /// own sentence, naming the minimum the addressed member's shape declares; every page size
    /// that asks for at least one result is admitted.
    ///
    /// The rows span both sides of the bound, the largest page the model admits, a request
    /// naming no page size, and the two minima the listings of this service declare.
    #[test]
    fn only_a_page_of_no_results_is_refused() {
        // (case, the page size the request named, the minimum the member's shape declares,
        //  the sentence it is refused with)
        let rows: &[(&str, Option<i32>, i32, Option<&str>)] = &[
            (
                "a page of no results at all",
                Some(0),
                0,
                Some("MaxResults is less than minimum allowed length 0"),
            ),
            (
                "the same page under a member whose shape declares another minimum",
                Some(0),
                1,
                Some("MaxResults is less than minimum allowed length 1"),
            ),
            ("the smallest page a listing returns", Some(1), 0, None),
            ("a page of several results", Some(25), 0, None),
            ("the largest page the model admits", Some(50), 0, None),
            ("a request naming no page size", None, 0, None),
        ];
        for (case, requested, minimum, expected) in rows {
            let stated = page_size_below_the_minimum(*requested, *minimum);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
