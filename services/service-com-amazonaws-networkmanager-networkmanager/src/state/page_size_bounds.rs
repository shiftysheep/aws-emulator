// SPDX-License-Identifier: CC0-1.0

//! The page SIZE each paginated listing of this service accepts, and the words it refuses one
//! outside that bound with.
//!
//! # The rule
//!
//! Every listing of this service pages with `MaxResults`, modelled `@range` 1..500
//! (`smithy_query query="shape" shape="MaxResults"`), and that modelled range is the page size
//! EVERY listing accepts unless the recordings of ONE listing show it enforcing something
//! else: a bound narrower than the model's, or a refusal body of its own, belongs to the
//! operation whose recorded answers state it and is not carried to its neighbours, because a
//! listing the recordings show ANSWERING a page size must not be refused one. This module is
//! where each such listing's own reading is stated:
//!
//! * `ListSseConnects` reads the page size off the request line itself, before the model's own
//!   bound is reached: it pages by a positive page size no greater than
//!   [`SSE_PAGE_SIZE_MAX`], refuses one ABOVE that cap with the sentence
//!   [`sse_page_size_message`] — naming the parameter as the query string spells it and the
//!   interval it pages by, and nothing of the value sent — and reads one that is not positive
//!   as NO page size at all, answering as it answers a request that asks for none. That last
//!   reading is the one this service gives every member whose value names nothing it can use
//!   (an empty `NextToken` is no token: [`super::page_start_or_reject`]).
//! * The network-scope listings — the one surface of this service whose refusals carry a
//!   prerequisite code of their own ("Only the network scope operations return this value":
//!   `smithy_query query="shape" shape="ValidationException"`, member `ReasonCode`) — pages by
//!   the whole range its `MaxResults` documentation publishes ("The maximum number of results
//!   to return. Valid values are from 1 to 500.": `smithy_query query="doc"
//!   shape="ListNetworkScopesRequest" member="MaxResults"`), and refuses a value outside it in
//!   this service's field-validation envelope — [`REASON_FIELD_VALIDATION_FAILED`] over one
//!   `Fields` entry — with the sentence [`page_size_range_message`], which names the member as
//!   the API spells it and the interval it admits.
//!
//! Every other listing — the rest of the SSE-connect slice included — keeps the modelled range
//! and the constraint walk's own clause over it, which `crate::service`'s refusal renderer
//! already words as AWS words it.
//!
//! # Where the rule is enforced
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate step
//! enforces the modelled `@range` before any handler runs: a handler can therefore neither
//! serve a page size the model's bound has refused nor refuse one it admits. The one seam
//! ahead of that walk is the operation `Service::override_operation` hands back, so the reading
//! above is applied there (`crate::service`'s page-size front), over the names and the
//! sentences stated here.

use super::{field_rejection, REASON_FIELD_VALIDATION_FAILED};
use crate::ops::types::ValidationException;

/// The smallest page size any listing of this service pages by: the minimum the shared
/// `MaxResults` member declares.
pub const PAGE_SIZE_MIN: i32 = 1;

/// The greatest page size the listing of SSE CONNECTS pages by, which is narrower than the
/// modelled maximum: the cap its own recorded refusal names.
pub const SSE_PAGE_SIZE_MAX: i32 = 100;

/// The member a listing carries its page size in, as the QUERY STRING spells it
/// (`@httpQuery("maxResults")` on each listing's request shape) — the spelling the capped
/// listing's sentence names the parameter with, because it reads the value off the request
/// line. The field-validation envelope names it as the API spells the MEMBER instead, which is
/// read off the model rather than written here (`crate::service`'s page-size front).
pub const FIELD_MAX_RESULTS: &str = "maxResults";

/// Whether `listing` is one whose page size is read off the request line against
/// [`SSE_PAGE_SIZE_MAX`]: the listing of SSE CONNECTS, the one listing of this service whose
/// recorded answers state a bound narrower than the model's range.
///
/// Its neighbours on the same slice are deliberately absent. The listing of an SSE connect's
/// transit gateway attachments ANSWERS a page size above that cap, so the cap is not a fact of
/// the slice and carrying it there would refuse a request the service serves; the Region
/// listing and `GetSseConnectRoutes` have no recorded page-size refusal of their own either.
/// All three therefore page by the range their `MaxResults` declares, like every listing of
/// every other slice.
///
/// Stated as the operation NAMES the framework resolves a request to, because the bound
/// belongs to the operation and not to a member: the shared `MaxResults` carries one `@range`
/// for all of them.
pub fn caps_page_size(listing: &str) -> bool {
    matches!(listing, "ListSseConnects")
}

/// Whether `listing` is one of the network-scope listings, whose page-size refusal carries
/// this service's field-validation envelope over [`page_size_range_message`]. See the module
/// docs.
pub fn states_page_size_range(listing: &str) -> bool {
    matches!(listing, "ListNetworkScopes" | "ListNetworkScopePrincipals")
}

/// What the capped listing makes of the page size it was asked for. See the module docs: the
/// cap is a bound on the REQUEST, while a value naming no page at all is read as an absent
/// member rather than refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CappedPageSize {
    /// The listing pages by the size it was asked for.
    AsAsked,
    /// The value names no page at all, so the listing answers as it answers a request that
    /// asks for no page size.
    NoPageSize,
    /// Above the cap this surface pages by: refused with [`sse_page_size_refusal`].
    AboveTheCap,
}

/// How the capped listing reads the page size `requested`.
pub fn read_capped_page_size(requested: i32) -> CappedPageSize {
    if requested < PAGE_SIZE_MIN {
        CappedPageSize::NoPageSize
    } else if requested > SSE_PAGE_SIZE_MAX {
        CappedPageSize::AboveTheCap
    } else {
        CappedPageSize::AsAsked
    }
}

/// The sentence the capped listing refuses a page size above its cap with: the parameter as
/// the query string spells it and the interval it pages by, and nothing of the value the
/// caller sent.
pub fn sse_page_size_message() -> String {
    format!("Invalid {FIELD_MAX_RESULTS}; must be between {PAGE_SIZE_MIN} and {SSE_PAGE_SIZE_MAX}.")
}

/// The modelled `ValidationException` (HTTP 400) the capped listing answers for a page size
/// above its cap: the sentence alone, with no `Reason` and no `Fields` — it is that listing's
/// own request-line reader refusing the request, not the field validator whose envelope
/// [`page_size_range_refusal`] carries.
pub fn sse_page_size_refusal() -> ValidationException {
    ValidationException {
        message: sse_page_size_message(),
        reason: None,
        reason_code: None,
        fields: None,
    }
}

/// The sentence the network-scope listings refuse a page size with: the member as the API
/// spells it and the interval it admits, both read off the model by the caller, and nothing of
/// the value the caller sent.
pub fn page_size_range_message(member: &str, min: &str, max: &str) -> String {
    format!("The value for {member} isn't valid. Specify a value from {min} to {max}.")
}

/// The modelled `ValidationException` (HTTP 400) the network-scope listings answer for a page
/// size outside the range its `MaxResults` declares: this service's field-validation envelope
/// ([`field_rejection`]) over [`page_size_range_message`], so a client finds WHICH member it
/// must change in `Fields` without reading the prose.
pub fn page_size_range_refusal(member: &str, min: &str, max: &str) -> ValidationException {
    field_rejection(
        member,
        REASON_FIELD_VALIDATION_FAILED,
        page_size_range_message(member, min, max),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the capped listing pages by a positive page size no greater than its cap, refuses
    /// one above the cap and reads one that is not positive as no page size at all. The rows
    /// differ along where the value sits against each bound, including both bounds themselves
    /// and the modelled maximum.
    #[test]
    fn the_capped_listing_pages_by_a_positive_size_no_greater_than_its_cap() {
        // (case, requested page size, how it is read)
        let rows: &[(&str, i32, CappedPageSize)] = &[
            ("at the cap", SSE_PAGE_SIZE_MAX, CappedPageSize::AsAsked),
            ("one below the cap", SSE_PAGE_SIZE_MAX - 1, CappedPageSize::AsAsked),
            ("one above the cap", SSE_PAGE_SIZE_MAX + 1, CappedPageSize::AboveTheCap),
            ("at the modelled maximum", 500, CappedPageSize::AboveTheCap),
            ("above the modelled maximum", 100_000, CappedPageSize::AboveTheCap),
            ("at the smallest page", PAGE_SIZE_MIN, CappedPageSize::AsAsked),
            ("no page at all", 0, CappedPageSize::NoPageSize),
            ("below no page at all", -7, CappedPageSize::NoPageSize),
        ];

        for (case, requested, expected) in rows {
            let read = read_capped_page_size(*requested);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected the page size {requested} read as {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the sentence that listing refuses a page size above its cap with names the
    /// parameter and the interval it pages by, and carries neither a reason nor a field list.
    #[test]
    fn the_capped_refusal_states_the_sentence_alone() {
        let refusal = sse_page_size_refusal();
        assert_eq!(
            refusal.message, "Invalid maxResults; must be between 1 and 100.",
            "the sentence names the parameter and the bounds, got {refusal:?}"
        );
        assert!(
            refusal.reason.is_none() && refusal.fields.is_none(),
            "this surface states the sentence alone, got {refusal:?}"
        );
    }

    /// RULE: the field-validation refusal names the member and the interval it was handed, in
    /// both the message and its one `Fields` entry. The rows differ along the member and the
    /// bounds, which the caller reads off the model.
    #[test]
    fn the_range_refusal_names_the_member_and_the_interval() {
        // (case, member, min, max, the sentence expected)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "the page size member at the modelled range",
                "MaxResults",
                "1",
                "500",
                "The value for MaxResults isn't valid. Specify a value from 1 to 500.",
            ),
            (
                "another member and another interval",
                "Principals",
                "1",
                "100",
                "The value for Principals isn't valid. Specify a value from 1 to 100.",
            ),
        ];

        for (case, member, min, max, expected) in rows {
            let refusal = page_size_range_refusal(member, min, max);
            assert_eq!(
                refusal.message, *expected,
                "case {case:?}: expected the sentence {expected:?}, got {refusal:?}"
            );
            assert_eq!(
                refusal.reason.as_deref(),
                Some(REASON_FIELD_VALIDATION_FAILED),
                "case {case:?}: a member at fault classifies as a field validation, got {refusal:?}"
            );
            let fields = refusal.fields.clone().unwrap_or_default();
            assert_eq!(
                fields.len(),
                1,
                "case {case:?}: one member is at fault, so one Fields entry is due, got {refusal:?}"
            );
            assert_eq!(
                (fields[0].name.as_str(), fields[0].message.as_str()),
                (*member, *expected),
                "case {case:?}: the entry names the member and carries the sentence, got {refusal:?}"
            );
        }
    }

    /// RULE: a page size reading narrower than the model's range belongs to the listing whose
    /// recorded answers state it, so each listing reads its page size exactly one way and every
    /// listing the recordings place no reading on — the rest of the SSE-connect slice included
    /// — keeps the modelled range. The rows span the slice the cap was recorded on, the
    /// listings that state their range, and listings of other slices.
    #[test]
    fn each_listing_reads_its_page_size_exactly_one_way() {
        // (listing, whether it reads the page size against the cap, whether it states its range)
        let rows: &[(&str, bool, bool)] = &[
            ("ListSseConnects", true, false),
            ("ListSseConnectTransitGatewayAttachments", false, false),
            ("ListSSERegions", false, false),
            ("GetSseConnectRoutes", false, false),
            ("ListNetworkScopes", false, true),
            ("ListNetworkScopePrincipals", false, true),
            ("ListAttachments", false, false),
            ("DescribeGlobalNetworks", false, false),
        ];

        for (listing, capped, states_range) in rows {
            assert_eq!(
                caps_page_size(listing),
                *capped,
                "case {listing:?}: expected the cap read as {capped}, got {}",
                caps_page_size(listing)
            );
            assert_eq!(
                states_page_size_range(listing),
                *states_range,
                "case {listing:?}: expected the range stated as {states_range}, got {}",
                states_page_size_range(listing)
            );
            assert!(
                !(caps_page_size(listing) && states_page_size_range(listing)),
                "case {listing:?}: a listing reads its page size one way"
            );
        }
    }
}
