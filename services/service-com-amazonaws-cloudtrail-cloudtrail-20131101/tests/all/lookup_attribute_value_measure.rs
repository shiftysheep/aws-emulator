// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: what an `AttributeValue`'s LENGTH decides about a lookup.
//!
//! The rule under test: the maximum `LookupAttributeValue` publishes is not a condition on
//! the request — a lookup whose attribute value is longer than that maximum, by any number
//! of characters and whichever characters they are, is SERVED the page its filter selects
//! (an explicitly empty `Events` list when nothing satisfies it), and only the floor decides
//! a call: a value of no characters at all names nothing to filter on and is refused with
//! `InvalidLookupAttributesException` and the fixed sentence for that class.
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

/// The maximum the member PUBLISHES: `LookupAttributeValue` is `@length` 1..2000 and the
/// member's own doc repeats it ("the maximum length for the `AttributeValue` is 2000
/// characters", `smithy_query(query="doc", shape="LookupAttribute",
/// member="AttributeValue")`). It is the bound the rows below cross, not a bound the service
/// holds the request to.
const PUBLISHED_LIMIT: usize = 2_000;

/// The characters that same doc qualifies the maximum with ("The following characters ('_',
/// ' ', ',', '\n') count as two characters towards the 2000 character limit"). A value built
/// from them is past the published maximum under that accounting while its plain count is
/// inside it — and is served all the same, which is what makes the maximum no condition on
/// the call.
const DOUBLED: [char; 4] = ['_', ' ', ',', '\n'];

/// One value a lookup filters on: how it is built, and under which key.
struct Case {
    case: String,
    /// The key the value is carried under, so the rule is read over more than one key.
    key: &'static str,
    value: String,
}

/// `count` copies of `character`, as one value.
fn repeated(character: char, count: usize) -> String {
    std::iter::repeat_n(character, count).collect()
}

/// RULE: an `AttributeValue` past the maximum its member publishes is not refused for its
/// length — the lookup is served and answers the page its filter selects.
///
/// The rows differ along what the rule generalises over: how far past the published maximum
/// the value reaches (one character, far past it), whether it is the plain count or the
/// documented weighing that carries it past, which of the four weighed characters does the
/// carrying, a value mixing plain and weighed characters, a value of multi-byte characters,
/// and which lookup key carries the value.
#[tokio::test]
async fn an_attribute_value_past_the_published_maximum_is_served() {
    let mut rows: Vec<Case> = vec![
        Case {
            case: "a value of exactly the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_LIMIT),
        },
        Case {
            case: "a value one plain character past the published maximum".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_LIMIT + 1),
        },
        Case {
            case: "a value far past the published maximum in plain characters".to_string(),
            key: "EventName",
            value: repeated('q', PUBLISHED_LIMIT * 2),
        },
        Case {
            case: "plain characters to the maximum with one weighed character after them"
                .to_string(),
            key: "EventName",
            value: format!("{}{}", repeated('q', PUBLISHED_LIMIT - 1), ','),
        },
        Case {
            case: "a value mixing plain and weighed characters past the maximum".to_string(),
            key: "ResourceName",
            value: format!("{}{}", repeated('q', PUBLISHED_LIMIT - 2), " ,"),
        },
        Case {
            // One character, three bytes: a count of characters and a count of bytes differ
            // here, and neither refuses the lookup.
            case: "a value one multi-byte character past the published maximum".to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_LIMIT + 1),
        },
        Case {
            case: "a value far past the published maximum in multi-byte characters".to_string(),
            key: "Username",
            value: repeated('\u{4e2d}', PUBLISHED_LIMIT * 2),
        },
    ];
    // Each of the four weighed characters alike: half the published maximum plus one of them
    // is past it under the documented weighing, with the plain count far inside it.
    for weighed in DOUBLED {
        rows.push(Case {
            case: format!("a value of {weighed:?}, one past half the published maximum"),
            key: "EventSource",
            value: repeated(weighed, PUBLISHED_LIMIT / 2 + 1),
        });
        // And one past the published maximum in that character alone: past it both ways.
        rows.push(Case {
            case: format!("a value of {weighed:?}, one past the published maximum"),
            key: "EventSource",
            value: repeated(weighed, PUBLISHED_LIMIT + 1),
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
        let answered = reply.expect_ok(case).clone();
        let events = answered.get("Events").and_then(Value::as_array);
        assert!(
            events.is_some_and(Vec::is_empty),
            "case {case:?} ({characters} characters): expected a served, empty page, got \
             {answered:?}"
        );
        assert!(
            answered.get("NextToken").is_none(),
            "case {case:?} ({characters} characters): expected no NextToken on a page that \
             ends the walk, got {answered:?}"
        );
    }
}

/// RULE: the one length that DOES decide a lookup is the floor — a value of no characters
/// names nothing to filter on, whichever key carries it, and is refused with the sentence
/// CloudTrail words that class with.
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
