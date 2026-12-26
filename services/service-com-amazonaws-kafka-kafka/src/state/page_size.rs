// SPDX-License-Identifier: CC0-1.0

//! How this service reads the page size a LISTING was asked for.
//!
//! Every paginated operation of this service binds `MaxResults` to the `maxResults`
//! query parameter and targets a shape declaring the interval the page size is
//! admitted by (`smithy_query(query="operation",operation="<listing>")` ->
//! `MaxResults`). Amazon MSK reads that parameter ITSELF rather than off a shape, so
//! a value it will not serve is answered the modelled `BadRequestException` naming
//! that member in `InvalidParameter` — the machine-readable half of the refusal, by
//! which a caller learns WHICH parameter to correct — beside the sentence stating
//! why.
//!
//! Three readings, one per listing ([`PageSizeAdmission`]), because what MSK does
//! with a page size differs by listing: most state nothing about the interval, the
//! findings listing states the one its member declares, and the cluster listings
//! apply no interval at all.
//!
//! The framework's own walk range-checks a modelled member ahead of every handler —
//! in a refusal channel that carries a code and a sentence and no member at all — and
//! answers a value it cannot read as the member's type in the deserializer's own
//! words. So the reading lives here, in one function the seam in front of that walk
//! asks ([`crate::service::page_size_order`]), and every listing of this service is
//! read by it.
//!
//! The interval itself is never spelled here: it is read off the operation's own
//! input schema, which is the same trait map the framework's walk checks a value
//! against, so the bound a message states is the bound the model declares.

/// The page-size member of a listing, as the WIRE carries it (`MaxResults`'
/// `httpQuery` name) — which is what a refusal of its value reports as the
/// parameter at fault.
pub const MAX_RESULTS_MEMBER: &str = "maxResults";

/// What Amazon MSK answers a findings page size outside the interval its member
/// declares: fixed text (`maxResults must be between `, ` and ` and `.`) around the
/// two bounds of that interval.
///
/// `min` and `max` come from the MODEL — the `@range` the member's target declares
/// ([`submitted_page_size`]) — never from the request: nothing the caller submitted
/// reaches the text.
pub fn page_size_range_message(min: &str, max: &str) -> String {
    format!("{MAX_RESULTS_MEMBER} must be between {min} and {max}.")
}

/// Which page sizes ONE listing of this service admits, and what it says about one it
/// does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSizeAdmission {
    /// The listing serves a page size inside the interval its member declares and
    /// refuses every other value in the service's generic parameter sentence
    /// ([`crate::state::BAD_REQUEST_MESSAGE`]), which states neither the member nor
    /// the interval: what the recorded refusals of this service's listings carry.
    TheGenericSentence,
    /// The same interval, stated: the refusal names the bounds the member declares
    /// ([`page_size_range_message`]), so a caller learns the page size this listing
    /// admits rather than only that the one it asked for was refused.
    TheStatedInterval,
    /// The service applies NO interval to this listing: every page size that is a
    /// page size at all is served, bounded into the interval the member declares,
    /// which is the largest page the listing pages by and the smallest page that
    /// names anything. The modelled `@range` is a client-side hint the service does
    /// not apply here, so a caller asking for a larger page than the hint allows is
    /// answered with results rather than refused.
    BoundedIntoTheInterval,
}

/// What the page size a request asked for is to the listing it was asked of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmittedPageSize {
    /// A page size served as asked: a value inside the declared interval, or a
    /// request binding no page size at all. The modelled walk reads the request
    /// exactly as it arrived.
    AsAsked,
    /// Served, at this page size: what the caller asked for, bounded into the
    /// interval the member declares, for the listings the service applies no
    /// interval to ([`PageSizeAdmission::BoundedIntoTheInterval`]).
    BoundedTo(String),
    /// A page size the listing does not serve, with the sentence stating why:
    /// answered from the REQUEST alone, before anything the request names is
    /// resolved. Every value bound to the member that is not a page size the listing
    /// admits reads it — one past either bound, and text that is no page size at all.
    Refused(String),
}

/// Where the page size `query` binds sits against the interval the member of
/// `input_schema` declares, read as the listing's own `admission` admits one.
///
/// `input_schema` is the operation's own, so the member read and the interval
/// stated are the model's rather than this file's.
pub fn submitted_page_size(
    query: Option<&str>,
    input_schema: &::aws_smithy_schema::Schema,
    admission: PageSizeAdmission,
) -> SubmittedPageSize {
    let Some(asked) = query
        .and_then(|query| ::service_common::bound_query_parameter(query, MAX_RESULTS_MEMBER))
    else {
        return SubmittedPageSize::AsAsked;
    };
    let Some(range) =
        ::service_common::validation_message::declared_range(input_schema, MAX_RESULTS_MEMBER)
    else {
        return SubmittedPageSize::AsAsked;
    };
    let (Some(min), Some(max)) = (range.min.as_deref(), range.max.as_deref()) else {
        return SubmittedPageSize::AsAsked;
    };
    let (Ok(low), Ok(high)) = (min.parse::<i128>(), max.parse::<i128>()) else {
        return SubmittedPageSize::AsAsked;
    };
    let refused = || {
        SubmittedPageSize::Refused(match admission {
            PageSizeAdmission::TheStatedInterval => page_size_range_message(min, max),
            PageSizeAdmission::TheGenericSentence
            | PageSizeAdmission::BoundedIntoTheInterval => {
                crate::state::BAD_REQUEST_MESSAGE.to_string()
            }
        })
    };
    // Compared on the DECIMAL INTEGER the request wrote, whatever its magnitude,
    // rather than on the width of the member's own type: a value no integer type of
    // this emulator holds is still past the bound its digits run past. Text that is
    // no decimal integer at all is no page size either, and is refused by every
    // listing — a listing the service applies no interval to still pages by a
    // NUMBER of results.
    let Some(asked) = decimal_integer(&asked) else {
        return refused();
    };
    if (low..=high).contains(&asked) {
        return SubmittedPageSize::AsAsked;
    }
    match admission {
        PageSizeAdmission::BoundedIntoTheInterval => {
            SubmittedPageSize::BoundedTo(asked.clamp(low, high).to_string())
        }
        PageSizeAdmission::TheGenericSentence | PageSizeAdmission::TheStatedInterval => refused(),
    }
}

/// `text` read as a decimal integer, or `None` when it is not one — which includes a
/// value whose digits run past the widest integer this emulator holds, since such a
/// value is past the bound on that side and reads the same answer as any other value
/// of that magnitude.
///
/// A Smithy integer is written in decimal on the wire, so an optional sign and at
/// least one ASCII digit is the whole grammar a page size can arrive in.
fn decimal_integer(text: &str) -> Option<i128> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<i128>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The findings listing's own input schema: the shape whose `MaxResults`
    /// declares the widest interval of this service's listings.
    const FINDINGS: &::aws_smithy_schema::Schema =
        crate::ops::types::LIST_ASSESSMENT_FINDINGS_INPUT_SCHEMA;

    /// A cluster listing's input schema, whose `MaxResults` declares the interval
    /// every other listing of this service declares.
    const CLUSTERS: &::aws_smithy_schema::Schema = crate::ops::types::LIST_CLUSTERS_INPUT_SCHEMA;

    /// RULE: a page size inside the interval its member declares, either published
    /// bound, or no page size at all is served as asked; every other value bound to
    /// the member is refused — in the service's generic sentence, or in the one
    /// stating that interval where the listing states it — except on a listing the
    /// service applies no interval to, where a value that IS a page size is served,
    /// bounded into that interval.
    ///
    /// The rows differ along where the value sits relative to each bound, the form
    /// the value takes, the other pairs the request line carries, and the admission
    /// the listing reads it by.
    #[test]
    fn a_page_size_is_read_by_the_admission_of_the_listing_it_was_asked_of() {
        let generic = SubmittedPageSize::Refused(crate::state::BAD_REQUEST_MESSAGE.to_string());
        let stated = SubmittedPageSize::Refused(page_size_range_message("1", "500"));
        let as_asked = SubmittedPageSize::AsAsked;
        // (case, the query string, the schema, the admission, how it is read)
        let rows: Vec<(
            &str,
            Option<&str>,
            &::aws_smithy_schema::Schema,
            PageSizeAdmission,
            SubmittedPageSize,
        )> = vec![
            (
                "one above the declared maximum, refused in the generic sentence",
                Some("maxResults=101"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "far above it",
                Some("maxResults=100000"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "zero",
                Some("maxResults=0"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "negative",
                Some("maxResults=-1"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "text that is no decimal integer",
                Some("maxResults=abc"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "a bound with no value at all",
                Some("maxResults="),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                generic.clone(),
            ),
            (
                "at the declared maximum",
                Some("maxResults=100"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                as_asked.clone(),
            ),
            (
                "at the declared minimum",
                Some("maxResults=1"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                as_asked.clone(),
            ),
            (
                "no page size bound at all",
                Some("nextToken=a"),
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                as_asked.clone(),
            ),
            (
                "no query at all",
                None,
                CLUSTERS,
                PageSizeAdmission::TheGenericSentence,
                as_asked.clone(),
            ),
            (
                "one above the declared maximum, with the interval stated",
                Some("maxResults=501"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "zero, with the interval stated",
                Some("maxResults=0"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "wider than the member's own type, and still past the maximum",
                Some("maxResults=2147483648"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "wider than any integer this emulator holds, past the maximum",
                Some("maxResults=99999999999999999999999999999999999999999999"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "wider than any integer this emulator holds, under the minimum",
                Some("maxResults=-99999999999999999999999999999999999999999999"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "written with a sign, above the maximum",
                Some("maxResults=%2B501"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "a number that is no decimal integer",
                Some("maxResults=5e2"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "outside it, beside the other pairs the listing binds",
                Some("category=CAPACITY&maxResults=501&nextToken=a"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                stated.clone(),
            ),
            (
                "at the declared maximum of the widest interval",
                Some("maxResults=500"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                as_asked.clone(),
            ),
            (
                "inside it",
                Some("maxResults=250"),
                FINDINGS,
                PageSizeAdmission::TheStatedInterval,
                as_asked.clone(),
            ),
            (
                "above the interval the service does not apply",
                Some("maxResults=101"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                SubmittedPageSize::BoundedTo("100".to_string()),
            ),
            (
                "far above it",
                Some("maxResults=100000"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                SubmittedPageSize::BoundedTo("100".to_string()),
            ),
            (
                "zero, which bounds to the smallest page that names anything",
                Some("maxResults=0"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                SubmittedPageSize::BoundedTo("1".to_string()),
            ),
            (
                "negative",
                Some("maxResults=-7"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                SubmittedPageSize::BoundedTo("1".to_string()),
            ),
            (
                "wider than the member's own type",
                Some("maxResults=2147483648"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                SubmittedPageSize::BoundedTo("100".to_string()),
            ),
            (
                "no page size at all, which no listing pages by",
                Some("maxResults=abc"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                generic.clone(),
            ),
            (
                "inside the interval, which needs no bounding",
                Some("maxResults=10"),
                CLUSTERS,
                PageSizeAdmission::BoundedIntoTheInterval,
                as_asked.clone(),
            ),
        ];

        for (case, query, schema, admission, expected) in rows {
            let answered = submitted_page_size(query, schema, admission);
            assert_eq!(
                answered, expected,
                "case {case:?} read as {admission:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
