// SPDX-License-Identifier: CC0-1.0

//! The opaque `QueryId` a Suggest query-term suggestion hands out, and everything
//! it carries.
//!
//! "QueryId can be used to complete a follow up query through the SearchText API.
//! The QueryId retains context from the original Suggest request such as filters,
//! political view and language" (`SuggestQueryResult$QueryId`), and "if passed in
//! the request, the SearchText API will preform a SearchText query with the
//! improved query terms for the original query made to the suggest API"
//! (`SearchTextRequest$QueryId`). So an id stands for a whole QUERY — the term to
//! match AND the shaping the minting request gave it: which places it admits,
//! whose attribution they carry, and which language they are rendered in. All of
//! it travels inside the id, so the SearchText call the id is handed to runs the
//! query as the Suggest request shaped it, and nothing is written into state by
//! the read that minted it.
//!
//! An id has to be USABLE: it is written into a member modeled `len 0..500`
//! (`SuggestQueryResult$QueryId`) and handed back on one modeled `len 1..500`
//! (`SearchTextRequest$QueryId`), so the whole retained query has to fit that
//! ceiling for every request the model admits — a filter naming the 100 countries
//! `CountryCodeList` allows included. That is what the layout below is for: each
//! retained value is written as the BYTES it is (a packed country code, a
//! coordinate, a radius) rather than as text, and the payload is rendered in
//! base64url rather than hex, which spends four characters on every three bytes
//! instead of six. See [`encode_query_id`] for the arithmetic.

use super::*;

/// The byte every `QueryId` payload opens with: what the id names and the version
/// of the layout behind it, so an id minted for one purpose is not read as another
/// kind of opaque token and a later layout is not read as this one.
const QUERY_ID_VERSION: u8 = 0x01;

/// The member each retained entry belongs to, as the TAG that names it inside the
/// payload. The mint writes the entries it has in ascending tag order, so an id
/// stands for exactly one spelling of its context: a repeated or out-of-order tag
/// is no id this service issued.
const TAG_INCLUDE_COUNTRIES: u8 = 0x01;
/// See [`TAG_INCLUDE_COUNTRIES`]. The member is `SuggestRequest$BiasPosition`.
const TAG_BIAS_POSITION: u8 = 0x02;
/// See [`TAG_INCLUDE_COUNTRIES`]. The member is `SuggestFilter$BoundingBox`.
const TAG_BOUNDING_BOX: u8 = 0x03;
/// See [`TAG_INCLUDE_COUNTRIES`]. The member is `SuggestFilter$Circle`.
const TAG_CIRCLE: u8 = 0x04;
/// See [`TAG_INCLUDE_COUNTRIES`]. The member is `SuggestRequest$PoliticalView`.
const TAG_POLITICAL_VIEW: u8 = 0x05;
/// See [`TAG_INCLUDE_COUNTRIES`]. The member is `SuggestRequest$Language`.
const TAG_LANGUAGE: u8 = 0x06;

/// The member a retained entry belongs to, as the model names it, which is how a
/// refusal about the value it carries names it
/// (`SuggestRequest$BiasPosition`, `SuggestFilter$BoundingBox`,
/// `SuggestFilter$Circle`).
const RETAINED_BIAS_POSITION: &str = "BiasPosition";
/// See [`RETAINED_BIAS_POSITION`].
const RETAINED_BOUNDING_BOX: &str = "BoundingBox";
/// See [`RETAINED_BIAS_POSITION`].
const RETAINED_CIRCLE: &str = "Circle";

/// The bytes a block's length prefix spends, and so the bytes it can spell: every
/// variable-length value inside a payload (the query type, the term, each retained
/// entry) is written length-first, so a reader can take exactly the value and
/// refuse a payload that stops inside one.
const BLOCK_LENGTH_BYTES: usize = 2;

/// The number of codes a country filter may name (`CountryCodeList`,
/// `len 1..100`): a decoded id carrying more than the model lets a request send is
/// not an id this service minted, and the bound caps the filtering work one id can
/// ask for.
const COUNTRY_CODE_LIST_MAX: usize = 100;

/// The characters a `QueryId` may carry (`SearchTextRequest$QueryId`,
/// `len 1..500`): an id longer than a request may send is not one this service
/// minted, and the ceiling bounds the decoding work one id can ask for before any
/// of it is done.
const QUERY_ID_MAX: usize = 500;

/// The bytes one retained coordinate spends: a `Position` coordinate is a double,
/// written as the double it is so it reads back as the same one.
const COORDINATE_BYTES: usize = std::mem::size_of::<f64>();

/// The bytes a retained position spends (`Position`, `len 2..2`).
const POSITION_BYTES: usize = 2 * COORDINATE_BYTES;

/// The bytes a retained bounding box spends (`BoundingBox`, `len 4..4`).
const BOUNDING_BOX_BYTES: usize = 4 * COORDINATE_BYTES;

/// The bytes one retained country code spends ([`pack_country_code`]).
const COUNTRY_CODE_BYTES: usize = 2;

/// The shaping a Suggest request gave the query one of its `QueryId`s stands for:
/// "the QueryId retains context from the original Suggest request such as filters,
/// political view and language" (`SuggestQueryResult$QueryId`).
///
/// Every member of that request which decides WHICH places the query admits
/// (`Filter.IncludeCountries` and the search area the request named), whose
/// attribution they are reported under (`PoliticalView`) and which language their
/// text is rendered in (`Language`) is retained; the members that shape only the
/// response the MINTING call returned (its page size, the extra features it asked
/// for) belong to that call, not to the query.
#[derive(Debug, Clone, Default)]
pub struct QueryContext {
    /// `Filter.IncludeCountries`: "a list of countries that all results must be
    /// in", as the minting request named them.
    pub include_countries: Option<Vec<String>>,
    /// The validated `BiasPosition` the minting request ranked and measured from.
    pub bias_position: Option<[f64; 2]>,
    /// `Filter.BoundingBox`: the box the minting request stayed inside.
    pub bounding_box: Option<Vec<f64>>,
    /// `Filter.Circle`: the circle the minting request stayed within.
    pub circle: Option<FilterCircle>,
    /// `PoliticalView`, as the alpha-3 code the results are attributed under.
    pub political_view: Option<String>,
    /// `Language`: the BCP 47 tag the results are rendered in.
    pub language: Option<String>,
}

impl QueryContext {
    /// The members of the search-area group the retained context names — the
    /// three alternative ways a request says WHERE ([`AREA_GROUP`]), in the
    /// group's own order, as a refusal about the group names them.
    pub fn named_areas(&self) -> Vec<&'static str> {
        members_present(
            &AREA_GROUP,
            &[
                self.bias_position.is_some(),
                self.bounding_box.is_some(),
                self.circle.is_some(),
            ],
        )
    }

    /// Does the retained context name a search area — one of the three
    /// alternative ways a request says WHERE ([`AREA_GROUP`])?
    pub fn names_area(&self) -> bool {
        !self.named_areas().is_empty()
    }

    /// Write the retained context into a `QueryId` payload: every entry it has,
    /// tagged, in the order this structure declares them — which is ascending tag
    /// order, the one order a decoder reads back.
    fn write(&self, payload: &mut Vec<u8>) {
        if let Some(countries) = non_empty(self.include_countries.as_deref()) {
            let codes: Vec<u8> = countries
                .iter()
                .flat_map(|code| pack_country_code(code).to_be_bytes())
                .collect();
            push_entry(payload, TAG_INCLUDE_COUNTRIES, &codes);
        }
        if let Some(position) = self.bias_position {
            push_entry(payload, TAG_BIAS_POSITION, &coordinate_bytes(&position));
        }
        if let Some(bounding_box) = self.bounding_box.as_deref() {
            push_entry(payload, TAG_BOUNDING_BOX, &coordinate_bytes(bounding_box));
        }
        if let Some(circle) = &self.circle {
            let mut value = coordinate_bytes(&circle.center);
            // The radius is a whole number of metres inside the modeled range, so
            // it is written as the unsigned integer it is; one outside that range
            // reaches no payload a request can have shaped, and spells an id the
            // decoder refuses.
            value.extend_from_slice(
                &u32::try_from(circle.radius)
                    .unwrap_or(u32::MAX)
                    .to_be_bytes(),
            );
            push_entry(payload, TAG_CIRCLE, &value);
        }
        if let Some(political_view) = &self.political_view {
            push_entry(
                payload,
                TAG_POLITICAL_VIEW,
                &pack_country_code(political_view).to_be_bytes(),
            );
        }
        if let Some(language) = &self.language {
            push_entry(payload, TAG_LANGUAGE, language.as_bytes());
        }
    }
}

/// One retained entry: the tag of the member it belongs to, then the value it
/// carries as a length-prefixed block.
fn push_entry(payload: &mut Vec<u8>, tag: u8, value: &[u8]) {
    payload.push(tag);
    push_block(payload, value);
}

/// One length-prefixed block: the bytes the value spends, then the value.
///
/// Every value the model admits is far shorter than [`BLOCK_LENGTH_BYTES`] can
/// spell. A longer one is written back as a length no reader can satisfy, so it
/// spells an id the decoder refuses rather than one that reads back as a value
/// nobody wrote.
fn push_block(payload: &mut Vec<u8>, value: &[u8]) {
    payload.extend_from_slice(&u16::try_from(value.len()).unwrap_or(u16::MAX).to_be_bytes());
    payload.extend_from_slice(value);
}

/// Coordinates as the bytes of the doubles they are, each written so it reads back
/// as the same double.
fn coordinate_bytes(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_be_bytes()).collect()
}

/// The letters a `CountryCode` is written in (`pattern ^([A-Z]{2}|[A-Z]{3})$`).
const COUNTRY_CODE_ALPHABET: u16 = 26;

/// The three-letter codes that pattern spells, which the two-letter ones are
/// numbered after.
const THREE_LETTER_CODES: u16 =
    COUNTRY_CODE_ALPHABET * COUNTRY_CODE_ALPHABET * COUNTRY_CODE_ALPHABET;

/// The codes that pattern spells at all: every three-letter one, then every
/// two-letter one.
const COUNTRY_CODE_SPACE: u16 =
    THREE_LETTER_CODES + COUNTRY_CODE_ALPHABET * COUNTRY_CODE_ALPHABET;

/// A `CountryCode` as the number its letters spell, which is what a retained
/// country code and a retained political view are written as.
///
/// The modeled pattern admits only the two- and three-letter upper-case codes, and
/// there are fewer of those than a pair of bytes numbers, so each code IS a number
/// in that range: the one the letters spell in base 26, counting the three-letter
/// codes first. A value the boundary's own pattern check already refused cannot
/// reach this, and is numbered past the code space so it spells an id the decoder
/// refuses.
fn pack_country_code(code: &str) -> u16 {
    let letters: Option<Vec<u16>> = code
        .bytes()
        .map(|letter| {
            letter
                .is_ascii_uppercase()
                .then(|| u16::from(letter - b'A'))
        })
        .collect();
    match letters.as_deref() {
        Some(&[first, second, third]) => {
            first * COUNTRY_CODE_ALPHABET * COUNTRY_CODE_ALPHABET
                + second * COUNTRY_CODE_ALPHABET
                + third
        }
        Some(&[first, second]) => THREE_LETTER_CODES + first * COUNTRY_CODE_ALPHABET + second,
        _ => COUNTRY_CODE_SPACE,
    }
}

/// The `CountryCode` one retained value spells, or `None` when its bytes are no
/// packed code at all ([`unpack_country_code`]).
fn decode_country_code(value: &[u8]) -> Option<String> {
    unpack_country_code(u16::from_be_bytes(value.try_into().ok()?))
}

/// The `CountryCode` a packed code spells, or `None` when the number names no code
/// the modeled pattern admits — which makes it an id this service never minted.
fn unpack_country_code(packed: u16) -> Option<String> {
    let letter = |index: u16| char::from(b'A' + index as u8);
    if packed < THREE_LETTER_CODES {
        Some(
            [
                letter(packed / (COUNTRY_CODE_ALPHABET * COUNTRY_CODE_ALPHABET)),
                letter((packed / COUNTRY_CODE_ALPHABET) % COUNTRY_CODE_ALPHABET),
                letter(packed % COUNTRY_CODE_ALPHABET),
            ]
            .into_iter()
            .collect(),
        )
    } else if packed < COUNTRY_CODE_SPACE {
        let two_letter = packed - THREE_LETTER_CODES;
        Some(
            [
                letter(two_letter / COUNTRY_CODE_ALPHABET),
                letter(two_letter % COUNTRY_CODE_ALPHABET),
            ]
            .into_iter()
            .collect(),
        )
    } else {
        None
    }
}

/// The bytes of one `QueryId` payload, read front to back: every value is taken by
/// the length that precedes it, so a payload that stops inside a value, or carries
/// a byte behind its last one, is refused rather than half-read.
struct Payload<'a>(&'a [u8]);

impl<'a> Payload<'a> {
    /// The next byte, or `None` when the payload is spent.
    fn byte(&mut self) -> Option<u8> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*first)
    }

    /// The next `length` bytes, or `None` when the payload holds fewer.
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    /// The next length-prefixed block's value.
    fn block(&mut self) -> Option<&'a [u8]> {
        let length = u16::from_be_bytes(self.take(BLOCK_LENGTH_BYTES)?.try_into().ok()?);
        self.take(usize::from(length))
    }

    /// Is every byte read?
    fn is_spent(&self) -> bool {
        self.0.is_empty()
    }
}

/// The coordinates one retained value spells, or `None` when its bytes are no
/// whole number of doubles, or spell a count no coordinate member of this model
/// declares.
fn decode_coordinates(value: &[u8], bytes: usize) -> Option<Vec<f64>> {
    if value.len() != bytes {
        return None;
    }
    value
        .chunks(COORDINATE_BYTES)
        .map(|coordinate| {
            let coordinate = f64::from_be_bytes(coordinate.try_into().ok()?);
            coordinate.is_finite().then_some(coordinate)
        })
        .collect()
}

/// The shaping one `QueryId` retained, or `None` when the id carries entries no
/// Suggest request could have shaped a query with — which makes it an id this
/// service never minted.
fn decode_context(payload: &mut Payload<'_>) -> Option<QueryContext> {
    let mut context = QueryContext::default();
    let mut written: Option<u8> = None;
    while !payload.is_spent() {
        let tag = payload.byte()?;
        // The mint writes one entry per member, in ascending tag order, so a
        // repeated or out-of-order tag is no spelling this service ever issued.
        if written.is_some_and(|earlier| earlier >= tag) {
            return None;
        }
        written = Some(tag);
        let value = payload.block()?;
        match tag {
            TAG_INCLUDE_COUNTRIES => {
                if value.is_empty() || value.len() % COUNTRY_CODE_BYTES != 0 {
                    return None;
                }
                let codes: Vec<String> = value
                    .chunks(COUNTRY_CODE_BYTES)
                    .map(decode_country_code)
                    .collect::<Option<Vec<String>>>()?;
                // A retained list is the list a request could have sent: no longer
                // than `CountryCodeList` allows, with no repeated code (the list
                // is `uniqueItems`).
                if codes.len() > COUNTRY_CODE_LIST_MAX
                    || (1..codes.len()).any(|index| codes[index..].contains(&codes[index - 1]))
                {
                    return None;
                }
                context.include_countries = Some(codes);
            }
            TAG_BIAS_POSITION => {
                // A retained coordinate was held to the coordinate contract when
                // the minting request sent it, so one outside it is no area this
                // service ever shaped a query with.
                let position = decode_coordinates(value, POSITION_BYTES)?;
                context.bias_position =
                    Some(check_position(RETAINED_BIAS_POSITION, &position).ok()?);
            }
            TAG_BOUNDING_BOX => {
                let corners = decode_coordinates(value, BOUNDING_BOX_BYTES)?;
                check_bounding_box(RETAINED_BOUNDING_BOX, &corners).ok()?;
                context.bounding_box = Some(corners);
            }
            TAG_CIRCLE => {
                let (center, radius) = value.split_at_checked(POSITION_BYTES)?;
                let center = decode_coordinates(center, POSITION_BYTES)?;
                check_position(RETAINED_CIRCLE, &center).ok()?;
                let radius = i64::from(u32::from_be_bytes(radius.try_into().ok()?));
                // A retained radius was held to the metres `FilterCircle$Radius`
                // models when the minting request sent it (`CIRCLE_RADIUS`), so
                // one outside them is no circle this service ever shaped a query
                // with.
                CIRCLE_RADIUS.check(Some(radius)).ok()?;
                context.circle = Some(FilterCircle { center, radius });
            }
            TAG_POLITICAL_VIEW => {
                // A view is retained as the alpha-3 code the results are
                // attributed under, so one that names no country is no view this
                // service resolved.
                let code = decode_country_code(value)?;
                context.political_view = Some(country_alpha3(&code)?.to_string());
            }
            TAG_LANGUAGE => {
                // A tag outside the modeled `LanguageTag` length is one no
                // request could have asked for.
                let language = std::str::from_utf8(value).ok()?;
                check_language(Some(language)).ok()?;
                context.language = Some(language.to_string());
            }
            _ => return None,
        }
    }
    // "The fields BiasPosition, FilterBoundingBox, and FilterCircle are mutually
    // exclusive" (`SuggestRequest$BiasPosition`), so a request that named two of
    // them was refused before it shaped anything: a payload retaining more than
    // one member of that group ([`AREA_GROUP`]) spells a query no Suggest request
    // could have asked for, which makes it an id this service never minted.
    if context.named_areas().len() > 1 {
        return None;
    }
    Some(context)
}

/// What a `QueryId` resolves back to: the query a SearchText call handed the id
/// runs.
#[derive(Debug, Clone, Default)]
pub struct SuggestedQuery {
    /// The kind of term the id was minted for
    /// (`SuggestQueryResult$QueryType`).
    pub query_type: String,
    /// The term to match: the "improved query terms for the original query made to
    /// the suggest API" (`SearchTextRequest$QueryId`).
    pub term: String,
    /// The shaping the Suggest request that minted the id gave the query.
    pub context: QueryContext,
}

/// Encode the opaque `QueryId` of a query-term suggestion: the kind of term
/// (`SuggestQueryResult$QueryType`), the term itself, and the context the Suggest
/// request that minted it shaped the query with.
///
/// Every id this mints fits the ceiling the model declares for the member it is
/// written into (`SuggestQueryResult$QueryId`, `len 0..500`) and the one it is
/// handed back on (`SearchTextRequest$QueryId`, `len 1..500`), for every request
/// the model admits. The payload spends, at most: the version byte; the query type
/// ([`BLOCK_LENGTH_BYTES`] plus the longest value the model's `QueryType` enum
/// declares, 13); the term (2 plus its bytes); the country filter (1 tag + 2 +
/// 2 bytes for each of the 100 codes `CountryCodeList` allows); one search area
/// (1 + 2 + 32 for the widest of the three, a bounding box — the three are
/// mutually exclusive, see [`AREA_GROUP`]); the political view (1 + 2 + 2); and
/// the language (1 + 2 plus the 35 characters `LanguageTag` allows) — 295 bytes
/// plus the term. base64url renders 375 bytes as 500 characters, so every term up
/// to 80 bytes fits, and a query term is a category or business-chain name, far
/// shorter than that.
pub fn encode_query_id(query_type: &str, term: &str, context: &QueryContext) -> String {
    let mut payload = vec![QUERY_ID_VERSION];
    push_block(&mut payload, query_type.as_bytes());
    push_block(&mut payload, term.as_bytes());
    context.write(&mut payload);
    opaque_token(&payload)
}

/// Decode a `QueryId` back to the query it names — the term and the context it
/// retained — refusing one this service never minted.
///
/// A minted id carries a query TERM — a category or a business chain the catalog
/// holds — so one carrying more text than a free-form query may itself hold
/// ([`QUERY_TEXT_MAX`]) is not an id this service issued, and the work of running
/// the query it names is bounded by the same ceiling as a `QueryText`.
pub fn decode_query_id(query_id: &str) -> Option<SuggestedQuery> {
    if query_id.len() > QUERY_ID_MAX {
        return None;
    }
    let decoded = decode_opaque_bytes(query_id)?;
    let mut payload = Payload(&decoded);
    if payload.byte()? != QUERY_ID_VERSION {
        return None;
    }
    let query_type = std::str::from_utf8(payload.block()?).ok()?;
    // A minted id stands for one of the kinds of term the model's `QueryType` enum
    // declares; an id naming any other kind is not one this service issued.
    if !crate::ops::types::QUERY_TYPE_VALUES.contains(&query_type) {
        return None;
    }
    let term = std::str::from_utf8(payload.block()?).ok()?;
    if term.is_empty() || term.chars().count() > QUERY_TEXT_MAX {
        return None;
    }
    Some(SuggestedQuery {
        query_type: query_type.to_string(),
        term: term.to_string(),
        context: decode_context(&mut payload)?,
    })
}
