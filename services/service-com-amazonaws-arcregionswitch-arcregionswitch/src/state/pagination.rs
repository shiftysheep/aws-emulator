// SPDX-License-Identifier: CC0-1.0

//! How every paginated operation of this service pages a list.
//!
//! One token design for the whole of [`PAGINATED_OPERATIONS`]: a `nextToken` NAMES the
//! entry a walk resumes after — the identity of the last entry the previous page served —
//! rather than how far into the list that entry happened to sit. A listing is read from a
//! live store, so entries join and leave it between two pages of one walk; a token that
//! names an entry keeps the resume point attached to the list's own order, while a token
//! carrying an offset moves every later entry's place as soon as one entry before it is
//! gone.

use base64::Engine as _;
use sha2::{Digest, Sha256};

/// Every operation of this service that pages, and so the set the pagination rules of
/// this module govern.
///
/// The set is the operations this service's model marks `@paginated` — each with
/// `maxResults` as its `pageSize` and `nextToken` as both its input and its output token
/// (`smithy_query(query="digest", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
/// It is written here ONCE, named by the trait that defines it rather than by a reading
/// of which handlers happen to call a helper, and checked against the shipped model by
/// this crate's `paginated_operation_census` suite — so what the pagination rules govern
/// cannot drift from what pages.
///
/// A change to [`page_size`], [`next_token_key`], [`page_after`] or
/// [`undecodable_next_token_message`] is a change to every operation named here, save the
/// ones [`UNPAGED_OPERATIONS`] names, which serve no page at all.
pub const PAGINATED_OPERATIONS: [&str; 9] = [
    "GetPlanEvaluationStatus",
    "GetPlanExecution",
    "ListPlanExecutionEvents",
    "ListPlanExecutions",
    "ListPlans",
    "ListPlansInRegion",
    "ListRoute53HealthChecks",
    "ListRoute53HealthChecksInRegion",
    "ListServiceQuotaWarnings",
];

/// The operations of [`PAGINATED_OPERATIONS`] whose modelled pagination is INERT: the
/// service reports the WHOLE list on every call, hands out no `nextToken` and reads none.
///
/// A `@paginated` trait says a list CAN be served a page at a time; whether a service pages
/// one is the service's own behaviour, and `GetPlanExecution` does not page its step states
/// — a read of an execution reports every step of the run it pinned, in workflow order,
/// whatever `maxResults` asks for, so there is no page after it to name and a `nextToken`
/// names no step to resume after. Written here beside the set it is drawn from, so the
/// token and page-size rules below are known not to govern it.
pub const UNPAGED_OPERATIONS: [&str; 1] = ["GetPlanExecution"];

/// The page size a paginated operation of this service serves.
///
/// Every operation in [`PAGINATED_OPERATIONS`] constrains `maxResults` to
/// `@range(1..100)` — three of them carry `@default: 100` besides; an absent one asks for
/// as many as that range allows. One helper so the rule is written once, for the whole of
/// that set.
pub fn page_size(requested: Option<i32>) -> usize {
    const MAX_PAGE_SIZE: i32 = 100;
    let clamped = requested.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    usize::try_from(clamped).unwrap_or(1)
}

/// The message every paginated operation of this service renders for a `nextToken` it
/// cannot resolve to a page of its own issuing.
///
/// A pagination token of this service is one opaque value the service itself serialises
/// and protects, so a value no page of this service handed out carries nothing to
/// recover: the refusal says the token could not be decrypted or deserialized and names
/// the rejected value. Its fixed text is "Failed to decrypt or deserialize the token: "
/// and its only variable part is the `nextToken` the REQUEST carried, echoed exactly as
/// it carried it — nothing about the list, the page or the resource is interpolated,
/// since the service never decoded the token far enough to know any of it.
///
/// One function so the wording is written once, for every operation that pages — the
/// whole of [`PAGINATED_OPERATIONS`]. Each keeps the error shape its own model binds —
/// the message is the service's, the code is the operation's.
pub fn undecodable_next_token_message(next_token: &str) -> String {
    format!("Failed to decrypt or deserialize the token: {next_token}")
}

/// How many bytes of the key's digest an issued token carries in front of the key.
///
/// The tag is what makes a token this service's own: a value of the right shape but of
/// another maker's issuing does not carry its key's digest, so it is refused instead of
/// being read as a resume point. Eight bytes is far more than a developer's emulator
/// needs to tell its own serialisation from a forged or stale one.
const TOKEN_TAG_BYTES: usize = 8;

/// The greatest length a token of this service's issuing has.
///
/// `nextToken` carries the model's `NextToken` shape, constrained to 1..2048 characters
/// (`smithy_query(query="shape", shape="NextToken", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// and every key a listing of this service pages by serialises well inside it. A longer
/// value is therefore no token of this service's, and is refused on its length alone
/// rather than decoded.
pub const MAX_TOKEN_LENGTH: usize = 2048;

/// The coding a token's bytes leave this service in: one canonical spelling per value, in
/// an alphabet a `nextToken` can carry anywhere a caller puts it.
const TOKEN_ENCODING: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The `nextToken` this service hands out for a walk that resumes after the entry `key`
/// names.
///
/// The token is the key's digest followed by the key itself, base64 encoded: one opaque
/// value to the caller, which the service recovers the key from ([`next_token_key`]) and
/// nothing else can be forged into. Base64 keeps a token well inside the 2048 characters
/// `NextToken` is modelled with even for the longest key a listing of this service can
/// hand out, and the URL-safe alphabet without padding is one canonical spelling of one
/// value — so another spelling of the same bytes is a value this service never handed out,
/// exactly as a word is.
pub fn page_token(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    let mut tagged = digest[..TOKEN_TAG_BYTES].to_vec();
    tagged.extend_from_slice(key.as_bytes());
    TOKEN_ENCODING.encode(tagged)
}

/// The entry a `nextToken` names the resume point after, or
/// [`undecodable_next_token_message`] for a value this service could not have issued.
///
/// An absent token starts at the first entry of the list. A present one is a token this
/// service serialised, so a value that is not one is refused rather than silently read as
/// the first page — a caller replaying a stale or forged token is told so instead of
/// being handed results it did not ask for.
pub fn next_token_key(next_token: Option<&str>) -> Result<Option<String>, String> {
    match next_token {
        None => Ok(None),
        Some(token) => match serialised_key(token) {
            Some(key) => Ok(Some(key)),
            None => Err(undecodable_next_token_message(token)),
        },
    }
}

/// The key `token` carries, or `None` for a value this service could not have serialised
/// a key as.
///
/// A token is accepted only when re-serialising the key it carries writes that very
/// token back ([`page_token`]): that is one check for every way a value can fail to be
/// this service's own — a spelling the encoding never writes, a length no tag and key
/// have, bytes that are no text, and a tag that is not the key's digest.
fn serialised_key(token: &str) -> Option<String> {
    if token.len() > MAX_TOKEN_LENGTH {
        return None;
    }
    let decoded = TOKEN_ENCODING.decode(token).ok()?;
    let key = decoded.get(TOKEN_TAG_BYTES..).filter(|key| !key.is_empty())?;
    let key = std::str::from_utf8(key).ok()?;
    (page_token(key) == token).then(|| key.to_string())
}

/// The entry a request's `nextToken` names the resume point after, or the REFUSAL every
/// paginated operation of this service answers a value it could not have issued with.
///
/// One function for the refusal as a whole — the wording
/// ([`undecodable_next_token_message`]), the HTTP 400 and the error code — so every
/// operation that pages refuses an unusable page marker identically and a client can tell a
/// marker it must restart its walk from apart from any other refusal of the call. The code
/// is the one a page token this service never issued is refused under, which is the
/// validation code rather than the shape the model binds for an invalid argument: the token
/// is the service's own serialisation, and a caller carrying a stale or forged one has
/// nothing to correct in the rest of the request.
pub fn resume_after<E>(
    next_token: Option<&str>,
) -> Result<Option<String>, crate::scaffolded::Scaffolded<E>> {
    next_token_key(next_token).map_err(crate::scaffolded::Scaffolded::validation)
}

/// The direction a listing's keys run in the order it reports its entries: ascending for
/// a list ordered by its key, descending for one that reports the greatest key first (a
/// history newest first, say).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOrder {
    /// The listing reports entries in ascending key order.
    Ascending,
    /// The listing reports entries in descending key order.
    Descending,
}

impl KeyOrder {
    /// Whether an entry carrying `key` is one this listing reports AFTER the entry
    /// `resume_after` names — the only question a resumed walk has to answer, and the one
    /// it can answer whether or not the named entry is still stored.
    fn follows(self, key: &str, resume_after: &str) -> bool {
        match self {
            Self::Ascending => key > resume_after,
            Self::Descending => key < resume_after,
        }
    }
}

/// One page of `selected`, and the token the page after it resumes from.
///
/// `selected` is the whole list the operation reports, in the order it reports it, and
/// `keys` names each of those entries' identity within that list, in the same order — a
/// value belonging to the ENTRY, running as `order` says the listing's keys run. The page
/// starts at the first entry the listing reports after the one the request's token named
/// ([`next_token_key`]), so an entry the store gained or lost since that token was issued
/// moves no surviving entry's place in the walk: nothing a walk has not served is skipped
/// and nothing it has served arrives twice. A request carrying no token starts at the
/// first entry.
///
/// The second element of the pair is the token for the entry this page ENDS on, `None`
/// when the page reaches the end of the list — so a caller paginating until the token is
/// null terminates.
pub fn page_after<'a, T>(
    selected: &'a [T],
    keys: &[String],
    resume_after: Option<&str>,
    page_size: usize,
    order: KeyOrder,
) -> (&'a [T], Option<String>) {
    let (start, end) = page_bounds(keys, resume_after, page_size, order);
    // A page that ends before the list does ends ON an entry, and that entry is what the
    // page after it resumes from.
    let next_token = end
        .checked_sub(1)
        .filter(|_| end < keys.len())
        .and_then(|last| keys.get(last))
        .map(|key| page_token(key));
    (selected.get(start..end).unwrap_or_default(), next_token)
}

/// Where one page of a list whose entries carry `keys`, in the listing's own order,
/// starts and ends.
///
/// Written over the keys alone so the whole rule is compiled once however many listings
/// page through [`page_after`].
fn page_bounds(
    keys: &[String],
    resume_after: Option<&str>,
    page_size: usize,
    order: KeyOrder,
) -> (usize, usize) {
    let start = match resume_after {
        None => 0,
        Some(after) => keys
            .iter()
            .position(|key| order.follows(key, after))
            .unwrap_or(keys.len()),
    };
    let end = start.saturating_add(page_size).min(keys.len());
    (start, end)
}

/// The key of an entry a listing identifies by its ORDINAL — its place in a sequence the
/// store appends to and never reorders, such as the events of one execution or the
/// executions of one plan in the order they were started.
///
/// Rendered to a fixed width so the keys compare as the numbers do: an ordinal is a key
/// like any other, and [`page_after`] orders every key as text.
pub fn ordinal_key(ordinal: u64) -> String {
    format!("{ordinal:020}")
}

/// The keys of a whole list whose entries a listing identifies by their ordinal in it —
/// the step states one execution pinned, or the warnings one read derives from a plan in
/// one deterministic order.
pub fn ordinal_keys(entries: usize) -> Vec<String> {
    (0..u64::try_from(entries).unwrap_or(u64::MAX))
        .map(ordinal_key)
        .collect()
}

/// The key of an entry a listing identifies by several values at once — the plan and the
/// Region a service quota warning is about, say, or the hosted zone, record and Region of
/// a health check.
///
/// The parts are joined by a byte no value of this service carries and that sorts before
/// every character they can, so the keys compare exactly as the tuples of their parts do
/// and the listing's own ordering by those tuples is the ordering of its keys.
pub fn compound_key(parts: &[&str]) -> String {
    parts.join("\u{1f}")
}

#[cfg(test)]
mod pagination_token_form_tests {
    use super::*;

    /// Every key this service pages by round-trips through the token it writes for it: the
    /// table spans the kinds of key the listings of this service hand out — an ARN, an
    /// ordinal, a compound key, a value carrying the separator-adjacent punctuation an ARN
    /// is made of — beside the shortest and a long one.
    #[test]
    fn a_serialised_key_round_trips_through_its_token() {
        let long = format!(
            "arn:aws:arc-region-switch::000000000000:plan/{}:abc123",
            "p".repeat(128)
        );
        let keys: Vec<(&str, String)> = vec![
            (
                "a plan ARN",
                "arn:aws:arc-region-switch::000000000000:plan/orders:abc123".to_string(),
            ),
            ("the first ordinal", ordinal_key(0)),
            ("a later ordinal", ordinal_key(4_096)),
            ("the greatest ordinal", ordinal_key(u64::MAX)),
            (
                "a compound key",
                compound_key(&["Zalpha", "example.com", "us-east-1"]),
            ),
            ("a one-character key", "a".to_string()),
            ("a long key", long),
        ];
        for (case, key) in keys {
            let token = page_token(&key);
            let recovered = next_token_key(Some(&token));
            assert_eq!(
                recovered,
                Ok(Some(key.clone())),
                "case {case:?}: expected the key {key:?} back out of {token:?}, got \
                 {recovered:?}"
            );
        }
    }

    /// A value that is not this service's own serialisation of a key carries no key,
    /// whatever a reader that parses it some other way would read out of it: the table
    /// spans the forms a position-carrying token used to take (a bare decimal and its
    /// other spellings), values of another maker's shape, and the ways a value can look
    /// like a token of this service and not be one — another case, a tag that is another
    /// key's digest, a tampered tag, a truncation, and bytes that are no text.
    #[test]
    fn a_value_of_another_form_carries_no_key() {
        let plan = "arn:aws:arc-region-switch::000000000000:plan/orders:abc123";
        let issued = page_token(plan);
        // One issued token's tag in front of ANOTHER key: the shape of a token of this
        // service's issuing, carrying a key its tag does not belong to.
        let mut borrowed_tag = Sha256::digest(plan.as_bytes())[..TOKEN_TAG_BYTES].to_vec();
        borrowed_tag.extend_from_slice(b"arn:aws:arc-region-switch::000000000000:plan/other:abc123");
        let borrowed_tag = TOKEN_ENCODING.encode(borrowed_tag);
        // The same token with the first character of its tag changed.
        let mut tampered: Vec<char> = issued.chars().collect();
        tampered[0] = if tampered[0] == 'A' { 'B' } else { 'A' };
        let tampered_tag: String = tampered.into_iter().collect();
        let truncated = issued[..issued.len() / 2].to_string();
        let cases: Vec<(&str, String)> = vec![
            ("a word", "page-two".to_string()),
            ("the empty value", String::new()),
            ("the first position", "0".to_string()),
            ("a position", "1".to_string()),
            ("a negative position", "-1".to_string()),
            ("a position carrying a plus sign", "+1".to_string()),
            ("a position padded with a zero", "01".to_string()),
            ("the first position padded with a zero", "00".to_string()),
            ("a position padded with a space", " 1".to_string()),
            ("a decimal position", "1.5".to_string()),
            ("a hexadecimal position", "0x1".to_string()),
            ("a position with a thousands separator", "1,000".to_string()),
            ("a run of digits longer than any position", "9".repeat(40)),
            ("a value that is not ASCII", "jeton-contrôlé".to_string()),
            (
                "a value longer than any token this service issues",
                "z".repeat(MAX_TOKEN_LENGTH + 1),
            ),
            (
                "an opaque blob of another service's making",
                "eyJvZmZzZXQiOjF9".to_string(),
            ),
            (
                "a plan ARN unserialised",
                "arn:aws:arc-region-switch::000000000000:plan/orders:abc123".to_string(),
            ),
            ("an issued token in upper case", issued.to_uppercase()),
            ("a token carrying another key's tag", borrowed_tag),
            ("an issued token whose tag is tampered with", tampered_tag),
            ("an issued token with its key cut off", truncated),
            ("an issued token with one more byte", format!("{issued}ff")),
        ];
        for (case, token) in cases {
            let refused = next_token_key(Some(&token));
            assert_eq!(
                refused,
                Err(undecodable_next_token_message(&token)),
                "case {case:?}: expected {token:?} to be refused as undecodable, got {refused:?}"
            );
        }
    }

    /// RULE: an issued token is a value of the shape `nextToken` carries, which this
    /// service's model constrains to 1..2048 characters
    /// (`smithy_query(query="shape", shape="NextToken", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
    /// so even the longest key a listing of this service pages by serialises inside it.
    ///
    /// The longest is a health check's, whose key carries `hostedZoneId` (1..32),
    /// `recordName` (1..1024) and a Region
    /// (`smithy_query(query="shape", shape="Route53HealthCheck", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`);
    /// a plan ARN and an ordinal are both far shorter.
    #[test]
    fn an_issued_token_fits_the_modelled_next_token() {
        let longest_health_check =
            compound_key(&[&"z".repeat(32), &"r".repeat(1024), "ap-southeast-10"]);
        let keys: Vec<(&str, String)> = vec![
            ("the longest health check key", longest_health_check),
            (
                "the longest plan ARN key",
                format!(
                    "arn:aws:arc-region-switch::000000000000:plan/{}:abc123",
                    "p".repeat(32)
                ),
            ),
            ("the greatest ordinal key", ordinal_key(u64::MAX)),
        ];
        for (case, key) in keys {
            let token = page_token(&key);
            assert!(
                (1..=MAX_TOKEN_LENGTH).contains(&token.len()),
                "case {case:?}: expected a token of 1..={MAX_TOKEN_LENGTH} characters, got {} \
                 for a key of {} characters",
                token.len(),
                key.len()
            );
        }
    }

    /// A request carrying no `nextToken` asks for the first page rather than being refused.
    #[test]
    fn an_absent_token_starts_at_the_first_entry() {
        let first = next_token_key(None);
        assert_eq!(
            first,
            Ok(None),
            "case \"no token\": expected a walk starting at the first entry, got {first:?}"
        );
    }

    /// RULE: a page resumes after the ENTRY its token names, so an entry the list loses or
    /// gains between two pages changes neither which of the surviving entries a walk still
    /// has to serve nor how many times it serves one.
    ///
    /// The rows span what a list can do between two pages of a walk — lose the entry the
    /// token names, lose one before it, lose the one after it, gain one before it, gain one
    /// after it, lose every later one, and change nothing — over both directions a
    /// listing's keys can run in. An entry that JOINS after the named one is one the walk
    /// has not served, so it belongs on the page; an entry that joins or leaves before it
    /// is behind the walk and changes nothing about where the walk goes next.
    #[test]
    fn a_page_resumes_after_the_entry_its_token_names() {
        let order_cases = [
            (KeyOrder::Ascending, vec!["a", "b", "c", "d"]),
            (KeyOrder::Descending, vec!["d", "c", "b", "a"]),
        ];
        for (order, listing) in order_cases {
            // The walk's first page serves two entries and names the second in its token,
            // so the cases below can change the list on either side of that entry.
            let (page, token) = page_after(&listing, &keys_of(&listing), None, 2, order);
            let served = &listing[..2];
            assert_eq!(
                page, served,
                "case {order:?}: expected the first page to carry {served:?}, got {page:?}"
            );
            let token = token.expect("a list of four entries pages past its first two");

            let cases: Vec<(&str, Vec<&str>, Vec<&str>)> = match order {
                KeyOrder::Ascending => vec![
                    ("nothing changed", vec!["a", "b", "c", "d"], vec!["c"]),
                    ("the named entry is gone", vec!["a", "c", "d"], vec!["c"]),
                    ("an entry before it is gone", vec!["b", "c", "d"], vec!["c"]),
                    ("the entry after it is gone", vec!["a", "b", "d"], vec!["d"]),
                    (
                        "an entry joined before it",
                        vec!["a", "ab", "b", "c", "d"],
                        vec!["c"],
                    ),
                    (
                        "an entry joined after it",
                        vec!["a", "b", "bc", "c", "d"],
                        vec!["bc"],
                    ),
                    ("every later entry is gone", vec!["a", "b"], vec![]),
                ],
                KeyOrder::Descending => vec![
                    ("nothing changed", vec!["d", "c", "b", "a"], vec!["b"]),
                    ("the named entry is gone", vec!["d", "b", "a"], vec!["b"]),
                    ("an entry before it is gone", vec!["c", "b", "a"], vec!["b"]),
                    ("the entry after it is gone", vec!["d", "c", "a"], vec!["a"]),
                    (
                        "an entry joined before it",
                        vec!["e", "d", "c", "b", "a"],
                        vec!["b"],
                    ),
                    (
                        "an entry joined after it",
                        vec!["d", "c", "bc", "b", "a"],
                        vec!["bc"],
                    ),
                    ("every later entry is gone", vec!["d", "c"], vec![]),
                ],
            };
            for (case, listing, expected) in cases {
                let case = format!("{order:?} listing where {case}");
                let resume = token_key(&token);
                let (page, _) = page_after(&listing, &keys_of(&listing), Some(&resume), 1, order);
                assert_eq!(
                    page,
                    expected.as_slice(),
                    "case {case:?}: expected the page {expected:?}, got {page:?}"
                );
            }
        }
    }

    /// The key an issued token names, for a case that resumes a walk with it.
    fn token_key(token: &str) -> String {
        next_token_key(Some(token))
            .expect("a token this module issued carries a key")
            .expect("a token names a key")
    }

    /// The keys of a listing whose entries ARE their own keys, which is what the cases
    /// above page over.
    fn keys_of(listing: &[&str]) -> Vec<String> {
        listing.iter().map(|entry| entry.to_string()).collect()
    }

    /// A walk serves every entry of a list that does not change, exactly once and in the
    /// list's order, for every page size and for both key orders — the walk a caller runs
    /// when nothing else is writing.
    #[test]
    fn a_walk_over_an_unchanged_list_serves_every_entry_once() {
        let listing: Vec<String> = (0..7_u64).map(ordinal_key).collect();
        let descending: Vec<String> = listing.iter().rev().cloned().collect();
        for (order, entries) in [
            (KeyOrder::Ascending, &listing),
            (KeyOrder::Descending, &descending),
        ] {
            for size in 1..=8_usize {
                let case = format!("{order:?} listing paged {size} at a time");
                let mut seen: Vec<String> = Vec::new();
                let mut token: Option<String> = None;
                for _ in 0..=entries.len() {
                    let resume = token.as_deref().map(token_key);
                    let (page, next) =
                        page_after(entries, entries, resume.as_deref(), size, order);
                    assert!(
                        !page.is_empty() && page.len() <= size,
                        "case {case:?}: expected 1..={size} entries on a page, got {page:?}"
                    );
                    seen.extend(page.iter().cloned());
                    token = next;
                    if token.is_none() {
                        break;
                    }
                }
                assert!(
                    token.is_none(),
                    "case {case:?}: expected the walk to end, got a further token {token:?}"
                );
                assert_eq!(
                    &seen, entries,
                    "case {case:?}: expected the whole list in order, got {seen:?}"
                );
            }
        }
    }
}
