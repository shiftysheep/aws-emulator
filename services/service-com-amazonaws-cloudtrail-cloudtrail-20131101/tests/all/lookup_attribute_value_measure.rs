// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: what an `AttributeValue`'s LENGTH decides about a lookup.
//!
//! The rule under test: a lookup attribute's value is read as the filter it names up to the
//! maximum the member publishes (`@length` 1..2000, which the member's doc repeats and
//! qualifies with four characters it says count two each), measured as that member COUNTS — so
//! a value whose measure passes that maximum is no filter the service reads and is refused with
//! `InvalidLookupAttributesException` (HTTP 400), while one at or under it is served the page
//! its filter selects, which is an empty page for a value no recorded event carries. The floor
//! keeps a refusal of its own words: a value of no characters names nothing to filter on.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness, so what is
//! asserted is what a client sees: the HTTP status, the error code and the body.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// The operation under test.
const OPERATION: &str = "LookupEvents";

/// The HTTP status every refusal of this operation carries (the `@httpError` of each error
/// shape `LookupEvents` declares).
const REFUSED_STATUS: u16 = 400;

/// The error class a lookup attribute this service will not accept is refused with.
const REFUSED_CODE: &str = "InvalidLookupAttributesException";

/// CloudTrail's fixed sentence for a lookup attribute whose VALUE it cannot read.
const UNREADABLE_VALUE: &str = "Lookup attribute value cannot be null or empty.";

/// CloudTrail's fixed sentence for a lookup attribute whose value measures past the maximum
/// the member publishes, as the recorded refusal of such a value words it.
const OVERSIZED_VALUE: &str = "The maximum attribute value length is 2000 characters.";

/// The same refusal for a value that carries any of the four characters the maximum weighs
/// double: the length sentence, and the sentence stating that weighing after it.
const OVERSIZED_WEIGHED_VALUE: &str = "The maximum attribute value length is 2000 characters. \
     The following characters ('_', ' ', ',', '\\n') count as two characters towards this limit.";

/// The maximum the member publishes:
/// `smithy_query(query="shape",shape="LookupAttribute")` -> `AttributeValue` `@length` 1..2000,
/// and the member's own doc repeats it ("the maximum length for the `AttributeValue` is 2000
/// characters"). Written out here so a value built from it measures what it does whatever the
/// service believes.
const PUBLISHED_MAXIMUM: usize = 2_000;

/// The characters the same doc qualifies that maximum with ("The following characters ('_',
/// ' ', ',', '\n') count as two characters towards the 2000 character limit"), written here as
/// the suite's own list.
const DOUBLE_WEIGHED: [char; 4] = ['_', ' ', ',', '\n'];

/// One value a lookup filters on: how it is built, under which key, and the sentence the
/// lookup is refused with (`None` for a value the service filters on).
struct Case {
    case: String,
    /// The key the value is carried under, so the rule is read over more than one key.
    key: &'static str,
    value: String,
    refused_with: Option<&'static str>,
}

/// `count` copies of `character`, as one value.
fn repeated(character: char, count: usize) -> String {
    std::iter::repeat_n(character, count).collect()
}

/// RULE: a lookup is served for an attribute value whose measure is at the published maximum
/// or under it — and a value no event carries selects nothing, so the page it answers is empty
/// — while a value whose measure passes that maximum is refused, as the empty value is refused
/// in its own words.
///
/// The rows differ along what the rule generalises over: whether the value's measure is at the
/// published maximum, one past it or far past it, whether the plain count or the documented
/// weighing carries it past, which of the four weighed characters does the carrying and where
/// it stands in the value, how wide the characters are in bytes, and which lookup key carries
/// the value.
#[tokio::test]
async fn an_attribute_value_is_read_up_to_the_published_measure_and_refused_past_it() {
    let mut rows: Vec<Case> = vec![
        Case {
            case: "a value of exactly the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_MAXIMUM),
            refused_with: None,
        },
        Case {
            case: "a value one plain character past the published maximum".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_MAXIMUM + 1),
            refused_with: Some(OVERSIZED_VALUE),
        },
        Case {
            case: "a value far past the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_MAXIMUM * 2),
            refused_with: Some(OVERSIZED_VALUE),
        },
        Case {
            // Plain characters AT the published count, plus two the member weighs double: the
            // raw count is past the maximum and the measure is further past it.
            case: "a value mixing plain and weighed characters past the maximum".to_string(),
            key: "ResourceName",
            value: format!("{} ,", repeated('q', PUBLISHED_MAXIMUM)),
            refused_with: Some(OVERSIZED_WEIGHED_VALUE),
        },
        Case {
            // Four characters short of the published count, two of which weigh two: the
            // measure is two short of the maximum, so the weighing alone does not carry it
            // past.
            case: "a value mixing plain and weighed characters inside the maximum".to_string(),
            key: "ResourceName",
            value: format!("{} ,", repeated('q', PUBLISHED_MAXIMUM - 4)),
            refused_with: None,
        },
        Case {
            // One character, three bytes: the measure counts characters, so this value is one
            // character past the maximum and not past it by the bytes it spells.
            case: "a value one multi-byte character past the published maximum".to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_MAXIMUM + 1),
            refused_with: Some(OVERSIZED_VALUE),
        },
        Case {
            case: "a value of the published maximum in multi-byte characters".to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_MAXIMUM),
            refused_with: None,
        },
        Case {
            case: "a value of no characters at all".to_string(),
            key: "EventName",
            value: String::new(),
            refused_with: Some(UNREADABLE_VALUE),
        },
    ];
    // Each of the four characters the doc qualifies the maximum with alike: a value of HALF
    // the published maximum in them measures exactly the maximum, one more measures past it,
    // and a value at the published count carrying one of them anywhere measures past it too.
    for weighed in DOUBLE_WEIGHED {
        rows.push(Case {
            case: format!("a value of {weighed:?}, at half the published maximum"),
            key: "EventSource",
            value: repeated(weighed, PUBLISHED_MAXIMUM / 2),
            refused_with: None,
        });
        rows.push(Case {
            case: format!("a value of {weighed:?}, one past half the published maximum"),
            key: "EventSource",
            value: repeated(weighed, PUBLISHED_MAXIMUM / 2 + 1),
            refused_with: Some(OVERSIZED_WEIGHED_VALUE),
        });
        rows.push(Case {
            case: format!("two short of the published count, ending in {weighed:?}"),
            key: "AccessKeyId",
            value: format!("{}{weighed}", repeated('q', PUBLISHED_MAXIMUM - 2)),
            refused_with: None,
        });
        rows.push(Case {
            case: format!("the published count in plain characters led by {weighed:?}"),
            key: "AccessKeyId",
            value: format!("{weighed}{}", repeated('q', PUBLISHED_MAXIMUM)),
            refused_with: Some(OVERSIZED_WEIGHED_VALUE),
        });
        rows.push(Case {
            case: format!("one short of the published count, ending in {weighed:?}"),
            key: "EventId",
            value: format!("{}{weighed}", repeated('q', PUBLISHED_MAXIMUM - 1)),
            refused_with: Some(OVERSIZED_WEIGHED_VALUE),
        });
    }

    let emulator = Emulator::new();
    for row in &rows {
        let case = &row.case;
        let characters = row.value.chars().count();
        let request = json!({"LookupAttributes": [
            {"AttributeKey": row.key, "AttributeValue": row.value},
        ]});
        let reply = emulator.call(OPERATION, &request).await;
        match row.refused_with {
            Some(sentence) => {
                reply.expect_error(case, REFUSED_STATUS, REFUSED_CODE);
                assert_eq!(
                    reply.message(),
                    sentence,
                    "case {case:?} ({characters} characters): expected this class's sentence, \
                     got {:?}",
                    reply.message()
                );
            }
            None => {
                let answered = reply.expect_ok(case).clone();
                let events = answered.get("Events").and_then(Value::as_array);
                assert!(
                    events.is_some_and(Vec::is_empty),
                    "case {case:?} ({characters} characters): expected a served, empty page, \
                     got {answered:?}"
                );
                assert!(
                    answered.get("NextToken").is_none(),
                    "case {case:?} ({characters} characters): expected no NextToken on a page \
                     that ends the walk, got {answered:?}"
                );
            }
        }
    }
}

/// RULE: the floor is refused in its own words — a value of no characters names nothing to
/// filter on, whichever key carries it, and is refused with the sentence CloudTrail words
/// that class with.
#[tokio::test]
async fn an_empty_attribute_value_is_refused_whatever_key_carries_it() {
    let emulator = Emulator::new();
    for key in ["EventName", "EventSource", "Username", "ResourceName"] {
        let case = format!("the empty value under {key:?}");
        let reply = emulator
            .call(
                OPERATION,
                &json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": ""}]}),
            )
            .await;
        reply.expect_error(&case, REFUSED_STATUS, REFUSED_CODE);
        assert_eq!(
            reply.message(),
            UNREADABLE_VALUE,
            "case {case:?}: expected this class's sentence, got {:?}",
            reply.message()
        );
    }
}
