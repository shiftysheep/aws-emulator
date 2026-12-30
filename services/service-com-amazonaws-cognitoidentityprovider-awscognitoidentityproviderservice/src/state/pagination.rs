// SPDX-License-Identifier: CC0-1.0

//! How every paginated listing of this service pages: over a stable ascending order of
//! keys, with an OPAQUE `NextToken` naming the key the next page resumes strictly after.
//!
//! One concern of [`super`]'s store, in its own file: the bound, the token's own form and
//! the page it cuts are reached as `crate::state::…` because the parent re-exports them,
//! so every listing pages one way and a token one listing minted names no page of
//! another.

/// The most items one page of a paginated listing holds, and what a request
/// that asks for no page size gets: `QueryLimitType`'s modelled range is 0..60
/// (this service's model, e.g. `AdminListGroupsForUser.Limit`), so 60 is the
/// most a caller can ask for.
pub const MAX_QUERY_LIMIT: i32 = 60;

/// Marks a `NextToken` as one THIS service minted, so a token it never minted
/// is refused on its prefix rather than on whether its bytes happen to decode.
const PAGE_TOKEN_PREFIX: &str = "cognito-idp-page-1:";

/// Separates a page token's listing scope from the key it resumes after. ASCII
/// unit separator: `PaginationKey`'s pattern is `^[\S]+$`, but the token is
/// base64-encoded before it reaches the wire, so the separator only has to be a
/// byte no scope carries.
const PAGE_TOKEN_SEPARATOR: char = '\u{1f}';

/// A `NextToken` that resumes `scope`'s listing strictly after `last_key`.
///
/// `scope` names the listing the token belongs to — the operation plus the
/// resource whose items it pages — so a token one listing issued names no page
/// of another. The token is base64-encoded with `aws_smithy_types::base64`, the
/// codec the wire protocols already carry, which keeps it opaque to the caller
/// and free of the whitespace `PaginationKey`'s pattern `^[\S]+$` excludes.
#[must_use]
pub fn encode_page_token(scope: &str, last_key: &str) -> String {
    ::aws_smithy_types::base64::encode(format!(
        "{PAGE_TOKEN_PREFIX}{scope}{PAGE_TOKEN_SEPARATOR}{last_key}"
    ))
}

/// The key `token` resumes `scope`'s listing after, or `None` when `token` is
/// not a token this service minted for that listing.
#[must_use]
pub fn decode_page_token(scope: &str, token: &str) -> Option<String> {
    let decoded = String::from_utf8(::aws_smithy_types::base64::decode(token).ok()?).ok()?;
    let body = decoded.strip_prefix(PAGE_TOKEN_PREFIX)?;
    let (token_scope, last_key) = body.split_once(PAGE_TOKEN_SEPARATOR)?;
    (token_scope == scope).then(|| last_key.to_string())
}

/// One page of a paginated listing: the keys it serves and the `NextToken` the
/// page after it resumes at, absent when this page is the last one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub keys: Vec<String>,
    pub next_token: Option<String>,
}

/// The message an `InvalidParameterException` carries for a pagination token that
/// names no page of the listing it was presented to.
///
/// Amazon Cognito reports a token it cannot resume a listing from in FIXED text
/// that names neither the token nor the resource the listing was over: a token is
/// a value the caller holds already and the pool it belonged to is not something
/// the refusal discloses. It does not word that sentence identically in every list
/// API — the group listing answers
/// [`PAGINATION_TOKEN_INVALID_RETRY_MESSAGE`] — so an operation names the sentence
/// ITS OWN API answers, and this is the one the rest of them answer.
pub const PAGINATION_TOKEN_INVALID_MESSAGE: &str = "Invalid pagination token given.";

/// The same refusal as the group listing (`ListGroups`) words it: the sentence that
/// also tells the caller what to do about it. See
/// [`PAGINATION_TOKEN_INVALID_MESSAGE`].
pub const PAGINATION_TOKEN_INVALID_RETRY_MESSAGE: &str =
    "Provided pagination token is invalid. Check the token and try your request again.";

/// The same refusal as the terms listing words it: the sentence that reports the token
/// as one the listing was PROVIDED rather than one it was given, and carries no full
/// stop. See [`PAGINATION_TOKEN_INVALID_MESSAGE`].
pub const PAGINATION_TOKEN_INVALID_PROVIDED_MESSAGE: &str = "Invalid pagination token provided";

/// The same refusal as the SESSION listings word it: the sentence that names the member
/// the token arrived in and states what a usable one is — a token a PRIOR response of the
/// listing returned. Fixed text in full, naming neither the token nor the user or pool
/// whose sessions were listed. See [`PAGINATION_TOKEN_INVALID_MESSAGE`].
pub const PAGINATION_TOKEN_NOT_FROM_A_PRIOR_RESPONSE_MESSAGE: &str =
    "NextToken was invalid. Only include a token that was returned in a prior response.";

/// The listing a device page token belongs to, as the refusal of a token that does not
/// decode NAMES it ([`pagination_token_decode_failure_message`]): the device listing
/// itself, which is the operation the administrative wrapper lists through as well.
pub const DEVICE_LISTING_OPERATION: &str = "ListDevices";

/// The message an `InvalidParameterException` carries for a pagination token the
/// listing `operation` could not DECODE — as against one whose VALUE the listing
/// read and found names no page of it ([`PAGINATION_TOKEN_INVALID_MESSAGE`]).
///
/// A pagination token is an opaque value this service encoded, so a token inside
/// the member's modelled bounds that does not decode at all is reported as that:
/// the failure is named per operation, with the listing the token was presented
/// to quoted in it, and the rest of the sentence is fixed. An administrative
/// wrapper over a listing names the listing operation, which is the one the token
/// indexes into.
#[must_use]
pub fn pagination_token_decode_failure_message(operation: &str) -> String {
    format!(
        "Pagination token exception in operation '{operation}': \
         decoding error; possible tampering detected"
    )
}

/// How many items a listing serves for `limit`.
///
/// `QueryLimitType`'s modelled range (0..60) is refused at the boundary before
/// a handler runs, so the cap here never changes a request the framework
/// accepted. A request that asks for no limit takes the modelled maximum, and
/// so does one that asks for `0`: a page that may hold no item terminates no
/// pagination loop, and this service's model already reads a submitted `0` as
/// "no value" elsewhere (`PasswordPolicyType.TemporaryPasswordValidityDays`).
#[must_use]
pub fn page_size(limit: Option<i32>) -> usize {
    let maximum = MAX_QUERY_LIMIT as usize;
    match limit {
        Some(limit) if limit > 0 => (limit as usize).min(maximum),
        _ => maximum,
    }
}

/// The page of `keys` that `limit` and `next_token` ask for in `scope`'s
/// listing, or `None` when `next_token` is not a token this listing minted —
/// which the calling operation refuses with its own modelled error.
///
/// `keys` must be in the listing's stable ASCENDING order; the page resumes at
/// the first key strictly after the one the token names, so a key deleted
/// between two pages neither repeats nor skips the keys around it.
#[must_use]
pub fn page_of(
    scope: &str,
    keys: &[String],
    limit: Option<i32>,
    next_token: Option<&str>,
) -> Option<Page> {
    page_of_up_to(scope, keys, page_size(limit), next_token)
}

/// The same page for a listing whose page size its own MODEL fixes rather than a
/// request's `Limit` member: at most `size` keys, resumed from `next_token` the
/// way [`page_of`] resumes one.
#[must_use]
pub fn page_of_up_to(
    scope: &str,
    keys: &[String],
    size: usize,
    next_token: Option<&str>,
) -> Option<Page> {
    let start = match next_token {
        None => 0,
        Some(token) => {
            let after = decode_page_token(scope, token)?;
            keys.partition_point(|key| key <= &after)
        }
    };
    Some(page_from(scope, keys, size, start))
}

/// The page of `keys` that `limit` and `next_token` ask for in `scope`'s
/// listing, for a listing whose stable order is NOT the keys' own ascending
/// order — one the service publishes an order of its own for, such as newest
/// first — or `None` when `next_token` names no key of this listing.
///
/// `keys` must be in the order the listing REPORTS them; the page resumes at the
/// position after the key the token names, which is the same page boundary
/// [`page_of`] cuts and the only reading of a token that holds when the order is
/// not the keys' own. A listing whose items are never removed therefore pages
/// exactly as that one does; a token naming a key the listing no longer carries
/// resumes nothing, which the calling operation refuses with its own modelled
/// error.
#[must_use]
pub fn page_of_ordered(
    scope: &str,
    keys: &[String],
    limit: Option<i32>,
    next_token: Option<&str>,
) -> Option<Page> {
    let start = match next_token {
        None => 0,
        Some(token) => {
            let after = decode_page_token(scope, token)?;
            keys.iter().position(|key| *key == after)?.saturating_add(1)
        }
    };
    Some(page_from(scope, keys, page_size(limit), start))
}

/// The FIRST page of `keys` for `limit` in `scope`'s listing: the page a request
/// that resumes from no token asks for.
///
/// The same page [`page_of`] answers a request carrying no `NextToken`, without
/// the `Option` a token that resumes nothing would be reported through — for the
/// listing whose whole set is one page, which mints no token to resume from.
#[must_use]
pub fn first_page_of(scope: &str, keys: &[String], limit: Option<i32>) -> Page {
    page_from(scope, keys, page_size(limit), 0)
}

/// The page of `keys` holding at most `size` of them that begins at `start`,
/// with the token the page after it resumes at.
fn page_from(scope: &str, keys: &[String], size: usize, start: usize) -> Page {
    let end = start.saturating_add(size).min(keys.len());
    let served = keys.get(start..end).unwrap_or_default().to_vec();
    let next_token = match served.last() {
        Some(last) if end < keys.len() => Some(encode_page_token(scope, last)),
        _ => None,
    };
    Page {
        keys: served,
        next_token,
    }
}
