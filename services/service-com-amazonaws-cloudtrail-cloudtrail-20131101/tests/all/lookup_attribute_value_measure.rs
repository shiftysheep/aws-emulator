// SPDX-License-Identifier: CC0-1.0

//! `LookupEvents`: the limit one `AttributeValue` is held to, and the accounting that limit
//! is applied under.
//!
//! The rule under test: a lookup attribute's value is held to the length limit the member
//! publishes, measured with the characters that member documents as weighing two counted
//! twice — a value whose measure is PAST the limit is refused with
//! `InvalidLookupAttributesException` and the fixed sentence naming the limit, and a value
//! past it only because of that weighing carries the second fixed sentence stating the
//! weighing; a value whose measure is AT the limit or under it is a filter like any other
//! and is served.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness, so what is
//! asserted is what a client sees: the HTTP status, the error code and the exact sentence.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// The operation under test.
const OPERATION: &str = "LookupEvents";

/// The HTTP status every refusal of this operation carries (the `@httpError` of each error
/// shape `LookupEvents` declares).
const REFUSED_STATUS: u16 = 400;

/// The error class a lookup attribute this service will not accept is refused with.
const REFUSED_CODE: &str = "InvalidLookupAttributesException";

/// The limit the member publishes: `LookupAttributeValue` is `@length` 1..2000 and the
/// member's own doc repeats it ("the maximum length for the `AttributeValue` is 2000
/// characters", `smithy_query(query="doc", shape="LookupAttribute",
/// member="AttributeValue")`).
const LIMIT: usize = 2_000;

/// The characters that same doc states weigh TWO towards the limit ("The following
/// characters ('_', ' ', ',', '\n') count as two characters towards the 2000 character
/// limit"). Written out here rather than read from the service, so a later edit to the set
/// fails this suite instead of passing it.
const DOUBLED: [char; 4] = ['_', ' ', ',', '\n'];

/// CloudTrail's fixed sentence for a value whose measure is past the limit.
const TOO_LONG: &str = "The maximum attribute value length is 2000 characters.";

/// The sentence appended when the value is past the limit ONLY because of the weighing.
const WEIGHING: &str = " The following characters ('_', ' ', ',', '\\n') count as two \
                        characters towards this limit.";

/// One value a lookup filters on: how it is built, and what the service answers for it.
struct Case {
    case: &'static str,
    /// The key the value is carried under, so the rule is read over more than one key.
    key: &'static str,
    value: String,
    /// The sentence the refusal carries, or `None` for a value the service serves.
    refused: Option<String>,
}

/// `count` copies of `character`, as one value.
fn repeated(character: char, count: usize) -> String {
    std::iter::repeat_n(character, count).collect()
}

/// RULE: an `AttributeValue` is refused exactly when its measure — its characters, each of
/// the documented four counted twice — passes the published limit, and the refusal states
/// that limit, plus the weighing when the weighing alone carried the value past it.
///
/// The rows differ along what the rule generalises over: which side of the limit the value
/// falls on (at it, one past it, far past it), whether it is the plain count or the weighing
/// that carries it past, which of the four doubled characters does the doubling, a value
/// mixing plain and doubled characters, a value of multi-byte characters (the measure counts
/// CHARACTERS, not bytes), and which lookup key carries the value.
#[tokio::test]
async fn an_attribute_value_is_held_to_the_published_limit_under_the_documented_weighing() {
    let mut rows: Vec<Case> = vec![
        Case {
            case: "a value of exactly the limit in plain characters",
            key: "EventName",
            value: repeated('q', LIMIT),
            refused: None,
        },
        Case {
            case: "a value one plain character past the limit",
            key: "EventName",
            value: repeated('q', LIMIT + 1),
            refused: Some(TOO_LONG.to_string()),
        },
        Case {
            case: "a value far past the limit in plain characters",
            key: "EventName",
            value: repeated('q', LIMIT * 2),
            refused: Some(TOO_LONG.to_string()),
        },
        Case {
            case: "a value of doubled characters whose measure is exactly the limit",
            key: "EventName",
            value: repeated('_', LIMIT / 2),
            refused: None,
        },
        Case {
            case: "plain characters to the limit with one doubled character after them",
            key: "EventName",
            value: format!("{}{}", repeated('q', LIMIT - 1), ','),
            refused: Some(format!("{TOO_LONG}{WEIGHING}")),
        },
        Case {
            case: "a value mixing plain and doubled characters past the limit",
            key: "ResourceName",
            value: format!("{}{}", repeated('q', LIMIT - 2), " ,"),
            refused: Some(format!("{TOO_LONG}{WEIGHING}")),
        },
        Case {
            // One character, three bytes: the measure counts characters, so a value of
            // exactly the limit in them is served.
            case: "a value of exactly the limit in multi-byte characters",
            key: "Username",
            value: repeated('\u{4e2d}', LIMIT),
            refused: None,
        },
        Case {
            case: "a value one multi-byte character past the limit",
            key: "Username",
            value: repeated('\u{4e2d}', LIMIT + 1),
            refused: Some(TOO_LONG.to_string()),
        },
    ];
    // Each of the four documented characters doubles alike: half the limit plus one of them
    // measures two past it, with the plain count far inside the bound.
    for doubled in DOUBLED {
        rows.push(Case {
            case: "a value of one doubled character, one past half the limit",
            key: "EventSource",
            value: repeated(doubled, LIMIT / 2 + 1),
            refused: Some(format!("{TOO_LONG}{WEIGHING}")),
        });
    }

    let emulator = Emulator::new();
    for row in rows {
        let case = row.case;
        let measure: usize = row
            .value
            .chars()
            .map(|character| usize::from(DOUBLED.contains(&character)) + 1)
            .sum();
        let request = json!({"LookupAttributes": [
            {"AttributeKey": row.key, "AttributeValue": row.value},
        ]});
        let reply = emulator.call(OPERATION, &request).await;
        match row.refused {
            Some(sentence) => {
                assert_eq!(
                    (reply.status, reply.error_code()),
                    (REFUSED_STATUS, REFUSED_CODE),
                    "case {case:?} ({} characters, measure {measure}): expected \
                     {REFUSED_STATUS} {REFUSED_CODE}, got {reply:?}",
                    row.value.chars().count()
                );
                assert_eq!(
                    reply.message(),
                    sentence,
                    "case {case:?} (measure {measure}): expected this class's sentence, got \
                     {:?}",
                    reply.message()
                );
            }
            None => {
                let answered = reply.expect_ok(case);
                let events = answered.get("Events").and_then(Value::as_array);
                assert!(
                    events.is_some_and(Vec::is_empty),
                    "case {case:?} (measure {measure}): expected a served, empty page, got \
                     {answered:?}"
                );
            }
        }
    }
}
