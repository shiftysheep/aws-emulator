// SPDX-License-Identifier: CC0-1.0

//! The opaque `nextToken` the three paginated operations share.
//!
//! `ListPaymentInstruments`, `ListFinancialRecords` and `GetAccountBalance` all
//! document the same contract for it: "the pagination token from the `nextToken` of
//! the previous response. Omit it to get the first page. Tokens expire. If the token
//! is malformed or expired, or doesn't match the original request, the request fails
//! with `ValidationException` and the reason `INVALID_PAGINATION_TOKEN`." One
//! implementation serves all three, so their `nextToken` semantics cannot drift
//! apart.
//!
//! The token itself is minted and read by [`service_common::page_tokens`], the one
//! way the emulator's services tell a token they ISSUED from one a caller built: the
//! cursor travels inside the token under an HMAC the issuing store holds the key for
//! ([`service_common::page_tokens::PageTokenKey`]), so a caller cannot name a
//! position this service never offered, and a token minted by another store — another
//! emulator process, a restarted one — names no position either. What THIS module
//! adds is the cursor's own two parts: which listing, under which filters and
//! ordering, the token was minted for ([`scope_digest`] of a query scope), and the
//! position in that listing's results the next page starts at. The scope is what
//! makes "doesn't match the original request" decidable — a token minted for one
//! filter set does not resume another one, so a caller cannot page half of one
//! listing into the middle of a different one.
//!
//! The page SIZE each of the three answers with is this module's too ([`PageSize`]),
//! for the same reason: the three document one rule for `maxResults` — "the maximum
//! number of results to return in one page" — and only the maximum itself differs
//! between them, so the rule is written once here and each operation names its own
//! modelled maximum where it reads it off the model.

use service_common::page_tokens::{page_cursor, page_token, scope_digest, PageTokenKey};

/// The byte the cursor's two parts are separated by, and which no part contains: the
/// scope digest is hexadecimal and the position decimal.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The byte the parts of a query SCOPE are separated by, so that two different
/// queries cannot describe themselves with the same text.
const SCOPE_SEPARATOR: char = '\u{1e}';

/// The text describing one query: which listing, under which filters and ordering, a
/// token was minted for.
///
/// `parts` must start with the operation's name and then state every request member
/// that selects or orders the results, each in a canonical form, so that two requests
/// describe the same scope exactly when they ask the same question.
///
/// The page SIZE is deliberately not part of it: `maxResults` is "the maximum number
/// of results to return in one page", a property of the response and not of the
/// query, so a caller may ask for a different page size as it pages.
pub fn query_scope(parts: &[&str]) -> String {
    parts.join(&SCOPE_SEPARATOR.to_string())
}

/// The request named a `nextToken` this listing cannot resume from.
///
/// Carries no detail because the three operations state it identically, in the one
/// modelled form their models give it: a `ValidationException` whose `reason` is
/// [`Self::REASON`] and whose `message` is [`Self::MESSAGE`]. That exception is
/// assembled in one place, beside the other refusals more than one handler states
/// ([`crate::state::refusals::invalid_pagination_token`]), so the three cannot word
/// one failure three ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPaginationToken;

impl InvalidPaginationToken {
    /// `ValidationExceptionReason$INVALID_PAGINATION_TOKEN`.
    pub const REASON: &'static str = "INVALID_PAGINATION_TOKEN";

    /// The sentence the service refuses such a token with: wholly fixed text, with
    /// the token itself never quoted back.
    ///
    /// NOT the model's documentation of [`Self::REASON`] ("the `nextToken` is
    /// malformed or expired, or doesn't match the original request. Start again from
    /// the first page."): that prose says what the reason MEANS, which a caller reads
    /// off the `reason` member it is documentation for, while the message is the
    /// sentence the service states on the wire.
    pub const MESSAGE: &'static str = "Invalid or expired pagination token";
}

/// How many items one page carries: between one and the operation's modelled
/// maximum, whatever `maxResults` reaches the handler.
///
/// The one place the page-size rule lives, so a page of none and a page larger than
/// the response can describe are both impossible for every paginated operation at
/// once. [`page`] takes this rather than a bare count, so there is no second place
/// left to re-state either bound.
///
/// * Upper bound: the operation's own modelled maximum, which the caller passes to
///   [`PageSize::of`] — the three operations' `maxResults` ranges end at different
///   values, and the output list each one carries is bounded alongside it, so a page
///   never carries more than the response can describe.
/// * Lower bound: at least one item, whatever arrives. A page of none would hand back
///   a token that makes no progress, so a caller paging the listing would never reach
///   its end. The model's own `maxResults` ranges all start at 1, and the framework
///   refuses a value outside the modelled range before a handler runs, so the bounds
///   only keep a page inside the range whatever reaches them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageSize(usize);

impl PageSize {
    /// The page size a request asking for `max_results` is served at, for an
    /// operation whose model caps a page at `modelled_maximum` items.
    pub fn of(max_results: i32, modelled_maximum: i32) -> Self {
        // `min` then `max`, not `clamp`: the lower bound is applied last, so the
        // answer is at least one item even for a maximum below one, which `clamp`
        // would panic on.
        let items = max_results.min(modelled_maximum).max(1);
        Self(usize::try_from(items).unwrap_or(1))
    }

    /// How many items this page carries at most — never zero.
    pub fn items(self) -> usize {
        self.0
    }
}

/// One page of `items`: at most `page_size` of them starting where `next_token` left
/// off, and the token the NEXT page resumes from when more remain.
///
/// `next_token` of `None` is the first page. The answer carries a token only when
/// items remain after this page, which is how a caller "finds out whether more
/// results are available".
///
/// `key` is the issuing store's own ([`crate::state::ComAmazonawsPaymentsAwspaymentsState`]),
/// and `scope` the text [`query_scope`] built for this request.
pub fn page<T: Clone>(
    items: &[T],
    next_token: Option<&str>,
    page_size: PageSize,
    key: &PageTokenKey,
    scope: &str,
) -> Result<(Vec<T>, Option<String>), InvalidPaginationToken> {
    let start = match next_token {
        None => 0,
        Some(token) => resume_position(token, key, scope)?,
    };
    // Both bounds on the page size were applied where `page_size` was built, so there
    // is nothing to bound here: a `PageSize` carries at least one item.
    let end = start.saturating_add(page_size.items()).min(items.len());
    let page = items.get(start..end).unwrap_or_default().to_vec();
    let next = (end < items.len()).then(|| mint(key, scope, end));
    Ok((page, next))
}

/// The token a page of `scope` ending at `position` hands back.
fn mint(key: &PageTokenKey, scope: &str, position: usize) -> String {
    page_token(
        key,
        &format!("{}{CURSOR_SEPARATOR}{position}", scope_digest(scope)),
    )
}

/// The position `token` resumes `scope` at.
///
/// Three ways a value is refused, which is every way the model names: it is not a
/// token this store minted (`page_cursor` answers `None` — malformed, tampered with,
/// or minted by another store), it was minted for another query (its scope digest is
/// not this request's), or its position is not a position at all.
fn resume_position(
    token: &str,
    key: &PageTokenKey,
    scope: &str,
) -> Result<usize, InvalidPaginationToken> {
    let cursor = page_cursor(key, token).ok_or(InvalidPaginationToken)?;
    let (minted_for, position) = cursor
        .split_once(CURSOR_SEPARATOR)
        .ok_or(InvalidPaginationToken)?;
    if minted_for != scope_digest(scope) {
        return Err(InvalidPaginationToken);
    }
    position.parse().map_err(|_| InvalidPaginationToken)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page size is the request's `maxResults` held between one item and the
    /// operation's modelled maximum, for every value and every maximum.
    ///
    /// The maxima are the two this service's models declare (25 for
    /// `ListPaymentInstruments`, 100 for `ListFinancialRecords` and
    /// `GetAccountBalance`, as `smithy_query(query="operation", operation="...")`
    /// reports for each); the request values span inside the range, both bounds, one
    /// past each bound, and the values the framework refuses before a handler runs.
    #[test]
    fn a_page_carries_between_one_item_and_the_modelled_maximum() {
        for (max_results, maximum, expected) in [
            (1, 25, 1),
            (7, 25, 7),
            (25, 25, 25),
            (26, 25, 25),
            (0, 25, 1),
            (-3, 25, 1),
            (i32::MIN, 25, 1),
            (1, 100, 1),
            (99, 100, 99),
            (100, 100, 100),
            (101, 100, 100),
            (i32::MAX, 100, 100),
            (0, 100, 1),
        ] {
            let size = PageSize::of(max_results, maximum);
            assert_eq!(
                size.items(),
                expected,
                "case maxResults {max_results} under maximum {maximum}: expected a page of {expected} items, got {}",
                size.items()
            );
        }
    }

    /// A page is never empty and never longer than the size it was built with, and
    /// hands back a token exactly while items remain.
    #[test]
    fn a_page_is_bounded_by_the_page_size_it_was_built_with() {
        let key = PageTokenKey::new();
        let scope = query_scope(&["ListThings"]);
        let items: Vec<u32> = (0..7).collect();
        for max_results in [-1, 0, 1, 2, 7, 8, 100] {
            let size = PageSize::of(max_results, 25);
            let (first, next) = page(&items, None, size, &key, &scope)
                .expect("the first page names no token, so it cannot be refused");
            assert!(
                !first.is_empty() && first.len() <= size.items(),
                "case maxResults {max_results}: expected between 1 and {} items, got {first:?}",
                size.items()
            );
            assert_eq!(
                next.is_some(),
                first.len() < items.len(),
                "case maxResults {max_results}: a token must be handed back exactly while items remain, got {next:?} after {first:?}"
            );
        }
    }
}
