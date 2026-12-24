// SPDX-License-Identifier: CC0-1.0

//! The CONTINUATION TOKENS every paginated read of this service mints and reads back.
//!
//! A `NextToken` is an opaque cursor the SERVICE owns: "The token returned by a previous call to
//! indicate that there is more data available." (`DescribeAlarmsInput$NextToken`) — a previous
//! call of THIS operation, so a value no call of it issued names no position of its enumeration,
//! whatever bytes it happens to carry. A token therefore carries, beside the cursor, an
//! authentication tag over the cursor AND the listing it was issued for, keyed by a secret this
//! process alone holds ([`token_tag`]): a token rewritten in transit, truncated, extended or
//! kept from another operation's walk fails that check and carries no cursor at all. What each
//! read then does with such a value is its own model's business — the modelled `InvalidNextToken`
//! where the read refuses one ([`invalid_next_token_message`]), and the value read as NO
//! continuation at all, so the FIRST page of the selection is served, where the read serves a page
//! instead ([`ResumedAt`]).
//!
//! The tag is an INTEGRITY check over this process's own cursors, not a security boundary: what it
//! decides is whether a value is a position of an enumeration, and what a caller may then read is
//! decided by the authorization in front of the operation like every other request.

/// Encode a pagination cursor — the key the NEXT page starts at — as an opaque token of the
/// listing `listing` names.
///
/// Hex keeps the token opaque to the caller, and the [`token_tag`] it carries beside the cursor
/// is what makes a token this service did not mint for THIS listing detectable, which is what
/// lets a paginating operation refuse a forged, rewritten or foreign `NextToken` instead of
/// silently treating its bytes as a key.
pub fn encode_page_token(listing: &str, start_at: &str) -> String {
    ::hex::encode(format!("{}{start_at}", token_tag(listing, start_at)).as_bytes())
}

/// The cursor the token `token` carries for the listing `listing` names, or `None` for every
/// other value: one this service never minted, one minted for another listing, and one minted
/// for this listing and then altered.
pub fn decode_page_token(listing: &str, token: &str) -> Option<String> {
    let payload = String::from_utf8(::hex::decode(token).ok()?).ok()?;
    // The tag is a fixed-width PREFIX, so the split needs nothing of the cursor: a cursor may be
    // any text an item's key is.
    let (tag, cursor) = payload.split_at_checked(TOKEN_TAG_CHARS)?;
    (tag == token_tag(listing, cursor)).then(|| cursor.to_string())
}

/// The authentication tag a token of `listing` carries over `cursor`: the HMAC of the two under
/// this process's own token secret ([`token_secret`]), rendered as fixed-width hexadecimal text.
///
/// KEYED, so the tag cannot be recomputed by whoever holds the token, and over the LISTING as
/// well as the cursor, so a token one operation issued carries no cursor for another. The
/// construction is the maintained HMAC over this crate's own SHA-256 — the digest
/// `GetMetricData` already binds its cursor to a request with — and the tag is a PREFIX of it:
/// the question asked of it is whether this service minted this exact token, which that many bits
/// settle while keeping a token short enough to travel in a query string.
fn token_tag(listing: &str, cursor: &str) -> String {
    type Tag = ::hmac::Hmac<::sha2::Sha256>;
    // HMAC takes a key of any length, so the construction cannot fail for this secret; a tag
    // that could not be computed at all is no tag, which leaves every token of this process
    // unreadable rather than accepting one unauthenticated.
    let Ok(mut tag) = <Tag as ::hmac::Mac>::new_from_slice(token_secret()) else {
        return String::new();
    };
    // The separator keeps the pair unambiguous: two (listing, cursor) pairs whose concatenations
    // agree would otherwise share a tag.
    for part in [listing.as_bytes(), &[0_u8], cursor.as_bytes()] {
        ::hmac::Mac::update(&mut tag, part);
    }
    let tag = ::hmac::Mac::finalize(tag).into_bytes();
    ::hex::encode(tag.get(..TOKEN_TAG_BYTES).unwrap_or(&tag))
}

/// How many bytes of that digest a tag carries.
const TOKEN_TAG_BYTES: usize = 16;

/// How many characters they are written in, which is where a token's payload splits.
const TOKEN_TAG_CHARS: usize = TOKEN_TAG_BYTES * 2;

/// The secret the tags of this process's tokens are computed under: drawn once, at the first
/// token, and held for as long as the store the tokens address lives.
///
/// Drawn from the standard library's own randomly seeded hasher state, which is what this process
/// has to draw an unpredictable value from without reaching outside it. It is NOT persisted: a
/// restarted emulator holds no listing a token of the previous run could resume, so a token from
/// before it names nothing either way.
fn token_secret() -> &'static [u8; 16] {
    static SECRET: ::std::sync::OnceLock<[u8; 16]> = ::std::sync::OnceLock::new();
    SECRET.get_or_init(|| {
        let mut secret = [0_u8; 16];
        for (half, drawn) in secret.chunks_mut(8).zip([drawn_u64(), drawn_u64()]) {
            half.copy_from_slice(&drawn.to_le_bytes());
        }
        secret
    })
}

/// One unpredictable number, drawn from a freshly seeded hasher state.
fn drawn_u64() -> u64 {
    ::std::hash::BuildHasher::hash_one(
        &::std::collections::hash_map::RandomState::new(),
        TOKEN_TAG_BYTES,
    )
}

/// The opaque form a pagination token is carried in: a base64 blob, padded or not, in either of
/// the two alphabets a service encodes one with — the URL-safe one, which lets a token travel in
/// a query string unescaped, and the standard one.
///
/// Read as loosely as the FORM allows: either alphabet, the padding there or not, and the bits
/// the last symbol leaves over not held against the value, because what is asked of a token here
/// is only whether it is a blob at all — not what its bytes say, which is the cursor's question
/// ([`decode_page_token`]). What no blob can have is a symbol outside both alphabets, or a symbol
/// count that encodes no whole number of bytes.
///
/// This is the form ASSUMED of a token, measured from how the refusals differ rather than stated
/// by the model: a service carries its tokens in one of these alphabets, and what separates the
/// two refusals below is exactly whether the value could be read in one at all. The cursor this
/// service mints is hex-encoded, which is inside both ([`encode_page_token`]), so a token of its
/// own is always a readable blob and is judged only on the cursor it carries.
const PAGE_TOKEN_BLOBS: [::base64::engine::general_purpose::GeneralPurpose; 2] = [
    page_token_blob(&::base64::alphabet::URL_SAFE),
    page_token_blob(&::base64::alphabet::STANDARD),
];

/// One reader of that form, over `alphabet`.
const fn page_token_blob(
    alphabet: &'static ::base64::alphabet::Alphabet,
) -> ::base64::engine::general_purpose::GeneralPurpose {
    ::base64::engine::general_purpose::GeneralPurpose::new(
        alphabet,
        ::base64::engine::general_purpose::GeneralPurposeConfig::new()
            .with_decode_padding_mode(::base64::engine::DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    )
}

/// Whether `token` reads as a pagination token AT ALL: an opaque blob of the form one is carried
/// in ([`PAGE_TOKEN_BLOBS`]), whatever its bytes turn out to say.
///
/// The FIRST of the two questions a paginated read asks about a `NextToken`, and the coarser one:
/// a value whose characters or whose length no blob has is not a token of any service, where one
/// that is a blob may still be a token this service did not mint — which is the second question,
/// the cursor it carries ([`decode_page_token`]). The two are different faults to the caller that
/// sent it, so an operation whose refusal says WHICH reads them apart here, through the
/// maintained codec rather than a second alphabet table. Every cursor this service mints is such
/// a blob ([`encode_page_token`]), so a token of its own only ever fails the second question.
#[must_use]
pub fn reads_as_a_page_token(token: &str) -> bool {
    PAGE_TOKEN_BLOBS
        .iter()
        .any(|blob| ::base64::Engine::decode(blob, token).is_ok())
}

/// The token a paginated request asks its page to resume from, or `None` when it asks for the
/// FIRST page.
///
/// An EMPTY `NextToken` is not a token: the member is a plain string (`NextToken` declares no
/// constraint at all), so an empty one satisfies the schema, and the only page it can name is
/// the first — a caller that passed the absent token of a finished enumeration straight back in
/// is asking for the first page, not offering a cursor to refuse. Shared by every paginated
/// read of this service, so one rule decides what counts as a token for all of them.
pub fn requested_page(token: Option<&str>) -> Option<&str> {
    token.filter(|token| !token.is_empty())
}

/// Where one page of a listing of this service starts, as the request's `NextToken` names it.
///
/// A token names a POSITION an enumeration already REACHED — "The token returned by a previous
/// call to indicate that there is more data available." (`DescribeAlarmsInput$NextToken`), "The
/// token returned from a previous call to indicate where to continue retrieving results."
/// (`ListAlarmMuteRulesInput$NextToken`), "The token that marks the start of the next batch of
/// returned results." (`DescribeAlarmsOutput$NextToken`) — so a continuation carrying a cursor is
/// served the REMAINDER of the listing from that position on, and never an item that page already
/// delivered. A cursor whose key sorts past every item of the selection therefore names the end of
/// it: the empty final page, which is what TERMINATES a walk, and which is what a walk resumed
/// with the token of its last page is answered.
///
/// Shared by every listing of this service that SERVES such a token instead of refusing one, so
/// one rule decides what each kind of value does. A value this listing can PLACE no cursor of its
/// OWN out of — one minted elsewhere, kept from another operation's walk, kept from a previous run
/// of this process, or rewritten in transit — names NO position of this enumeration at all, so
/// such a read IGNORES it: the member is read exactly as an absent one and the FIRST page of the
/// selection the request's other members describe is served. A listing that REFUSES such a value
/// instead reads the cursor itself ([`decode_page_token`]) and words the refusal its own model
/// declares ([`invalid_next_token_message`]).
pub enum ResumedAt {
    /// The beginning: what a request carrying NO continuation at all asks for, what one
    /// carrying an empty `NextToken` asks for too, since an empty value is no token at all
    /// ([`requested_page`]), and what a value carrying no cursor of this listing asks for, since
    /// it names no position of this enumeration either ([`ResumedAt::of`]).
    TheFirstItem,
    /// The item the token's cursor names — the one the page that minted it stopped before, so
    /// the continuation delivers that item and what follows it. A cursor naming a key past every
    /// item of the selection names its end, which holds no item and owes no token
    /// ([`ResumedAt::page_of`]).
    TheItemNamed(String),
}

impl ResumedAt {
    /// Which of the three positions `token` names.
    ///
    /// An EMPTY `NextToken` is no token at all and asks for the first page, the one rule every
    /// paginated read of this service shares ([`requested_page`]). Any other value is read for the
    /// cursor this listing mints ([`decode_page_token`]): one that carries a cursor names the item
    /// its page resumes at — including a cursor whose key lies past every item the selection
    /// currently holds, which names the end of it. One that carries NO cursor of this listing —
    /// a token minted for another listing, kept from another walk or from a previous run, or
    /// rewritten in transit — names no position of this enumeration at all, neither one inside it
    /// nor its end, so a read that serves a page for it IGNORES the member: the value is read
    /// exactly as an absent one and the FIRST page of the selection is served. The end of the
    /// enumeration is not an answer available to it, because the empty page is what a walk this
    /// listing really carried to its end is served, and telling a caller holding a stale or
    /// foreign token that its selectors match nothing is an answer about the STORE rather than
    /// about the token.
    #[must_use]
    pub fn of(listing: &str, token: Option<&str>) -> Self {
        match requested_page(token) {
            None => Self::TheFirstItem,
            Some(token) => {
                decode_page_token(listing, token).map_or(Self::TheFirstItem, Self::TheItemNamed)
            }
        }
    }

    /// The page this position asks for, cut out of `selected` — the whole selection in the
    /// listing's own order — at the size the request asked for, paired with the token the walk
    /// owes after it. `key` is an item's cursor key, the value `selected` is ordered by.
    ///
    /// The cursor is the key of the item the NEXT page starts at, so a token is owed only while
    /// an item is left over beyond the page just cut: the last page carrying items carries no
    /// token, and the page asked for at or past the end of the selection carries neither items
    /// nor a token. Every page a walk is served therefore holds only items it has not delivered
    /// yet.
    #[must_use]
    pub fn page_of<'a, T>(
        &self,
        listing: &str,
        selected: &'a [T],
        page_size: usize,
        key: impl Fn(&T) -> &str,
    ) -> ListingPage<'a, T> {
        // The listing's own order is the caller's — a key is both the paging order and the
        // cursor — so the position is located in that order: the page starts at the first item
        // whose key does not sort before the cursor.
        let from = match self {
            Self::TheFirstItem => 0,
            Self::TheItemNamed(cursor) => {
                selected.partition_point(|item| key(item) < cursor.as_str())
            }
        };
        let remainder = selected.get(from..).unwrap_or_default();
        let items = remainder.get(..page_size).unwrap_or(remainder);
        let next_token = remainder
            .get(page_size)
            .map(|item| encode_page_token(listing, key(item)));
        ListingPage { items, next_token }
    }
}

/// One page of a listing of this service: the items it delivers and the token the walk owes
/// after it ([`ResumedAt::page_of`]).
pub struct ListingPage<'a, T> {
    /// The items this page delivers, at most as many as the request asked for.
    pub items: &'a [T],
    /// The cursor the page after this one resumes from: "If this field is absent, there are no
    /// more results to retrieve." (`ListAlarmMuteRulesOutput$NextToken`).
    pub next_token: Option<String>,
}

/// How a listing of this service that quotes an unusable `NextToken` refuses one it cannot
/// resume from: the fixed text of the class, then the value the request carried.
///
/// The token is the one VARIABLE part of the sentence — it is the value at fault, and quoting it
/// is what tells a caller which of the tokens it is holding was not accepted — so the sentence is
/// built from the request rather than written out per operation.
///
/// WHICH listings state it this way is a property of the operation, and the other listings of this
/// service state the same class differently: the metric-stream listing carries the bare
/// sentence its own recordings show (`crate::ops::list_metric_streams`), the Contributor Insights
/// listings their coded one ([`insight_rule_records::invalid_page_token_message`]), the metric data
/// query definition listing the sentence naming its own member and nothing else
/// (`crate::ops::list_metric_data_query_definitions`), and the reads
/// that serve a page instead refuse such a token not at all: the alarm listing and the alarm mute
/// rule listing IGNORE a value they can place no
/// cursor of their own out of and serve the FIRST page of their selection, which is what their
/// own recordings carry ([`ResumedAt`]). So
/// this is the sentence of the reads recorded quoting
/// the token — the alarm HISTORY listing and the alarm CONTRIBUTOR read
/// (`crate::ops::describe_alarm_contributors`) — not a fourth wording of one class.
#[must_use]
pub fn invalid_next_token_message(token: &str) -> String {
    format!("{INVALID_NEXT_TOKEN}{token}")
}

/// The fixed half of that sentence, up to and including the separator the value follows.
const INVALID_NEXT_TOKEN: &str = "Invalid NextToken : ";

#[cfg(test)]
mod tests {
    use super::{encode_page_token, ListingPage, ResumedAt};

    /// The listing the cursors of these rows belong to, and one it is not.
    const LISTING: &str = "DescribeAlarms";
    const ANOTHER_LISTING: &str = "ListAlarmMuteRules";

    /// Which position a value resolved to, as a row states it.
    fn position(resumed: &ResumedAt) -> String {
        match resumed {
            ResumedAt::TheFirstItem => "the first item".to_string(),
            ResumedAt::TheItemNamed(cursor) => format!("the item named {cursor:?}"),
        }
    }

    #[test]
    fn a_next_token_carrying_no_cursor_of_the_listing_resolves_to_the_first_item() {
        let minted = encode_page_token(LISTING, "bravo");
        let foreign = encode_page_token(ANOTHER_LISTING, "bravo");
        // The rows span the forms a value carrying no cursor of this listing takes: absent, empty,
        // a word, hexadecimal text whose bytes are no text at all, a blob of the form another
        // service carries a cursor in, a value written by hand in this service's own hexadecimal
        // cursor encoding, a cursor minted for ANOTHER listing, and this listing's own cursor
        // truncated and extended.
        let rows: Vec<(&str, Option<String>)> = vec![
            ("no member at all", None),
            ("an empty member", Some(String::new())),
            ("a word", Some("not-a-cursor".to_string())),
            ("hexadecimal whose bytes are no text", Some("fffe".to_string())),
            (
                "a blob of another service's form",
                Some("eyJuZXh0IjoiYSJ9".to_string()),
            ),
            (
                "a hand-written value in this service's cursor encoding",
                Some(::hex::encode(b"bravo")),
            ),
            ("a cursor minted for another listing", Some(foreign)),
            (
                "this listing's cursor truncated",
                Some(minted.get(..minted.len() - 1).unwrap_or_default().to_string()),
            ),
            (
                "this listing's cursor extended",
                Some(format!("{minted}zz")),
            ),
        ];
        for (case, token) in rows {
            let resumed = ResumedAt::of(LISTING, token.as_deref());
            assert!(
                matches!(resumed, ResumedAt::TheFirstItem),
                "case {case:?}: expected the first item, got {}",
                position(&resumed)
            );
        }
        // The other half of the rule: a cursor this listing really minted names the item it
        // carries, so the two answers are told apart by the cursor and not by the request.
        let resumed = ResumedAt::of(LISTING, Some(&minted));
        assert!(
            matches!(&resumed, ResumedAt::TheItemNamed(cursor) if cursor == "bravo"),
            "case \"a cursor this listing minted\": expected the item named \"bravo\", got {}",
            position(&resumed)
        );
    }

    #[test]
    fn the_page_a_value_carrying_no_cursor_asks_for_is_the_first_one() {
        let selected = ["alpha", "bravo", "charlie"];
        // The page sizes span one item, a size that cuts the selection and one wider than it.
        for page_size in [1_usize, 2, 50] {
            let ListingPage { items, next_token } =
                ResumedAt::of(LISTING, Some("not-a-cursor")).page_of(
                    LISTING,
                    &selected,
                    page_size,
                    |item| item,
                );
            let expected = selected.get(..page_size.min(selected.len())).unwrap_or_default();
            assert_eq!(
                items, expected,
                "case \"pages of {page_size}\": expected the first page {expected:?}, got {items:?}"
            );
            let owed = selected
                .get(page_size)
                .map(|item| encode_page_token(LISTING, item));
            assert_eq!(
                next_token, owed,
                "case \"pages of {page_size}\": expected the token the first page owes {owed:?}, \
                 got {next_token:?}"
            );
        }
    }
}
