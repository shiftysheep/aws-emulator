// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: what an `AttributeValue`'s LENGTH decides about a lookup.
//!
//! The rule under test: a lookup attribute's value is read as the filter it names WHATEVER its
//! length, and only the FLOOR of the length its member publishes (`@length` 1..2000) refuses a
//! lookup — a value of no characters names nothing to filter on and is refused with
//! `InvalidLookupAttributesException` (HTTP 400) in the absent-value words. A value at, past or
//! far past the published maximum — including one the member's own doc would weigh past it, the
//! four characters it says count two each (`'_'`, `' '`, `','`, `'\n'`) — is a filter like any
//! other: the lookup is SERVED and answers the events that carry the value, which for a value no
//! recorded event carries is the empty page.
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

/// The maximum the member publishes:
/// `smithy_query(query="shape",shape="LookupAttribute")` -> `AttributeValue` `@length` 1..2000,
/// and the member's own doc repeats it ("the maximum length for the `AttributeValue` is 2000
/// characters"). Written out here so a value built from it is as long as it is whatever the
/// service believes.
const PUBLISHED_MAXIMUM: usize = 2_000;

/// The characters the same doc qualifies that maximum with ("The following characters ('_',
/// ' ', ',', '\n') count as two characters towards the 2000 character limit"), written here as
/// the suite's own list: a value built from them is the one a weighing of that maximum would
/// have refused first, so the rows carry every one.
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

/// RULE: a lookup is SERVED for an attribute value of any length the member's own floor admits —
/// and a value no event carries selects nothing, so the page it answers is empty — while a value
/// of no characters is refused in the absent-value words.
///
/// The rows differ along what the rule generalises over: whether the value's length is under the
/// published maximum, at it, one past it or far past it, whether a plain count or the documented
/// weighing is what carries it past, which of the four weighed characters does that and where it
/// stands in the value, how wide the characters are in bytes, and which lookup key carries the
/// value.
#[tokio::test]
async fn an_attribute_value_of_any_length_above_the_floor_is_read_as_a_filter() {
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
            refused_with: None,
        },
        Case {
            case: "a value far past the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_MAXIMUM * 2),
            refused_with: None,
        },
        Case {
            // Plain characters AT the published count, plus two of the characters the doc says
            // count twice: past the maximum by the raw count already.
            case: "a value mixing plain and weighed characters past the maximum".to_string(),
            key: "ResourceName",
            value: format!("{} ,", repeated('q', PUBLISHED_MAXIMUM)),
            refused_with: None,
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
            refused_with: None,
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
    // maximum such a value would measure exactly the maximum under that weighing, and one
    // character more would carry it past — and a lookup is served for every one of them.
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
            refused_with: None,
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
            refused_with: None,
        });
        rows.push(Case {
            case: format!("one short of the published count, ending in {weighed:?}"),
            key: "EventId",
            value: format!("{}{weighed}", repeated('q', PUBLISHED_MAXIMUM - 1)),
            refused_with: None,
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

/// RULE: a value past the published maximum is judged only by the DOMAIN of its key — the one
/// thing a value's characters decide — so a long value under a key that reads free text serves a
/// lookup, while the same value under the boolean key is refused as an attribute that is not
/// valid.
#[tokio::test]
async fn a_long_value_is_judged_only_by_the_domain_of_its_key() {
    /// CloudTrail's fixed sentence for a value outside the domain its key filters on.
    const NOT_VALID: &str = "Lookup attribute key is invalid.";

    let emulator = Emulator::new();
    // "ReadOnly" filters on a boolean, so a long value is outside its domain; every other key
    // reads free text and the lookup is served.
    for (key, refused_with) in [
        ("ReadOnly", Some(NOT_VALID)),
        ("EventName", None),
        ("ResourceType", None),
        ("EventId", None),
    ] {
        let case = format!("one character past the published maximum under {key:?}");
        let value = repeated('q', PUBLISHED_MAXIMUM + 1);
        let reply = emulator
            .call(
                OPERATION,
                &json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": value}]}),
            )
            .await;
        match refused_with {
            Some(sentence) => {
                reply.expect_error(&case, REFUSED_STATUS, REFUSED_CODE);
                assert_eq!(
                    reply.message(),
                    sentence,
                    "case {case:?}: expected the not-valid sentence, got {:?}",
                    reply.message()
                );
            }
            None => {
                let answered = reply.expect_ok(&case).clone();
                let events = answered.get("Events").and_then(Value::as_array);
                assert!(
                    events.is_some_and(Vec::is_empty),
                    "case {case:?}: expected a served, empty page, got {answered:?}"
                );
            }
        }
    }
}
