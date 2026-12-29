// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: what an `AttributeValue`'s LENGTH decides about a lookup.
//!
//! The rule under test: a lookup attribute's value is read as the filter it names only while it
//! measures inside the length its member publishes (`@length` 1..2000, which the member's doc
//! repeats and qualifies with four characters it says count two each), and the measure is that
//! weighing — every character counts one, except `'_'`, `' '`, `','` and `'\n'`, which count two.
//! A value outside that bound names no filter and is refused with
//! `InvalidLookupAttributesException` (HTTP 400): at the floor, a value of no characters, in the
//! absent-value words; past the ceiling, in the published-limit words, extended by the weighing
//! rule when the weighing is what carried the value past it.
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

/// CloudTrail's fixed sentence for a value whose plain characters already pass the published
/// maximum, written out here as the suite's own text.
const VALUE_TOO_LONG: &str = "The maximum attribute value length is 2000 characters.";

/// CloudTrail's fixed sentence for a value that passes the published maximum only once the four
/// characters are weighed twice: the sentence above, extended by the rule the member's doc
/// states. Written out here as the suite's own text, as the one above is.
const VALUE_TOO_LONG_WEIGHED: &str = concat!(
    "The maximum attribute value length is 2000 characters. ",
    "The following characters ('_', ' ', ',', '\\n') count as two characters ",
    "towards this limit.",
);

/// The maximum the member publishes:
/// `smithy_query(query="shape",shape="LookupAttribute")` -> `AttributeValue` `@length` 1..2000,
/// and the member's own doc repeats it ("the maximum length for the `AttributeValue` is 2000
/// characters"). Written out here so a value built from it is as long as it is whatever the
/// service believes.
const PUBLISHED_MAXIMUM: usize = 2_000;

/// The characters the same doc qualifies that maximum with ("The following characters ('_',
/// ' ', ',', '\n') count as two characters towards the 2000 character limit"), written here as
/// the suite's own list: each of them is weighed twice, so the rows carry every one.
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

/// RULE: a lookup is served for an attribute value that measures inside the published maximum —
/// and a value no event carries selects nothing, so the page it answers is empty — while a value
/// that measures past it is refused with the published-limit sentence, which states the weighing
/// rule as well when the weighing is what carried it past.
///
/// The rows differ along what the rule generalises over: whether the value's length is under the
/// published maximum, at it, one past it or far past it, whether a plain count or the documented
/// weighing is what carries it past, which of the four weighed characters does that and where it
/// stands in the value, how wide the characters are in bytes, and which lookup key carries the
/// value.
#[tokio::test]
async fn an_attribute_value_is_read_as_a_filter_only_inside_the_published_measure() {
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
            refused_with: Some(VALUE_TOO_LONG),
        },
        Case {
            case: "a value far past the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_MAXIMUM * 2),
            refused_with: Some(VALUE_TOO_LONG),
        },
        Case {
            // Plain characters AT the published count, plus two of the characters the doc says
            // count twice: past the maximum by the raw count already, so the weighing is not
            // what carried it past.
            case: "a value mixing plain and weighed characters past the maximum".to_string(),
            key: "ResourceName",
            value: format!("{} ,", repeated('q', PUBLISHED_MAXIMUM)),
            refused_with: Some(VALUE_TOO_LONG),
        },
        Case {
            // 1996 plain characters and two weighed ones: exactly the published measure.
            case: "a value mixing plain and weighed characters at the measured maximum"
                .to_string(),
            key: "ResourceName",
            value: format!("{} ,", repeated('q', PUBLISHED_MAXIMUM - 4)),
            refused_with: None,
        },
        Case {
            // One character, three bytes: a value is no longer for the encoding it reached the
            // service in.
            case: "a value one multi-byte character past the published maximum".to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_MAXIMUM + 1),
            refused_with: Some(VALUE_TOO_LONG),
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
    // Each of the four characters the doc qualifies the maximum with alike: at half the published
    // maximum such a value measures exactly the maximum, and one character more carries it past —
    // through the weighing alone, which is what the refusal then states.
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
            refused_with: Some(VALUE_TOO_LONG_WEIGHED),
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
            refused_with: Some(VALUE_TOO_LONG),
        });
        rows.push(Case {
            case: format!("one short of the published count, ending in {weighed:?}"),
            key: "EventId",
            value: format!("{}{weighed}", repeated('q', PUBLISHED_MAXIMUM - 1)),
            refused_with: Some(VALUE_TOO_LONG_WEIGHED),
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

/// RULE: the ceiling is refused whichever key carries the value — how long a value measures is a
/// property of the value alone, so it is judged before the domain of its key, and a value past
/// the ceiling under a key whose domain it is also outside carries the length sentence.
#[tokio::test]
async fn the_ceiling_is_refused_before_the_domain_of_the_key() {
    let emulator = Emulator::new();
    // "ReadOnly" filters on a boolean, so a long value is outside its domain as well; every other
    // key reads free text.
    for key in ["ReadOnly", "EventName", "ResourceType", "EventId"] {
        let case = format!("one character past the published maximum under {key:?}");
        let value = repeated('q', PUBLISHED_MAXIMUM + 1);
        let reply = emulator
            .call(
                OPERATION,
                &json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": value}]}),
            )
            .await;
        reply.expect_error(&case, REFUSED_STATUS, REFUSED_CODE);
        assert_eq!(
            reply.message(),
            VALUE_TOO_LONG,
            "case {case:?}: expected the published-limit sentence, got {:?}",
            reply.message()
        );
    }
}
