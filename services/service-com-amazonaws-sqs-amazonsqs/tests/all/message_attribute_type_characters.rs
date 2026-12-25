// SPDX-License-Identifier: CC0-1.0

//! Which characters a message attribute's declared `DataType` may be WRITTEN with, driven
//! over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared
//! harness in [`super::support`].
//!
//! The rule under test: a `DataType` is text that travels in the response document the way a
//! message body does, so it holds only the characters this API admits — `#x9 | #xA | #xD |
//! [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]`, the set `SendMessage` publishes for
//! a message body — and a type holding anything else is refused for THAT CHARACTER, naming
//! the attribute and the code point, rather than for the prefix it names. The
//! unsupported-prefix refusal is left for a type whose text is admissible and whose prefix is
//! still none of `Binary`, `Number`, `String`; nothing is enqueued either way.
//!
//! The rows span what the rule generalises over: the CODEPOINT (every published bound's
//! neighbour and the lowest point of all), WHERE in the type the character sits (inside the
//! custom label, at its end, and in the prefix itself), WHICH published prefix the type names,
//! and WHICH map the attribute arrives in — a sender's own `MessageAttributes` and the
//! `MessageSystemAttributes` whose values are held to the same rules. The controls are a type
//! whose text is admissible but whose prefix is unknown, and a well-formed labelled type,
//! so a rule that refused everything would fail the table too.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{attribute_count, call, create_ok, emulator, error_code, message_of, ok};

/// The code and status a refused attribute draws.
const CODE: &str = "InvalidParameterValue";
const STATUS: u16 = 400;

/// The published set, written out exactly as the refusal states it, so a sentence that drifts
/// from the one Amazon SQS answers fails this suite.
const SUPPORTED: &str = "#x9 | #xA | #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF]";

/// The one name `MessageSystemAttributeNameForSends` publishes — source:
/// `smithy_query(query="shape", shape="MessageSystemAttributeNameForSends")` on this crate's
/// model — which is the only key the system attribute map takes.
const SYSTEM_ATTRIBUTE: &str = "AWSTraceHeader";

/// The sentence a refusal carries for the attribute called `name`, in the map `leading`
/// names, whose declared type holds `character`.
fn invalid_type_character_message(leading: &str, name: &str, character: char) -> String {
    format!(
        "{leading} '{name}' type contains invalid binary character '#x{:X}'. You must use \
         only the following sets of supported characters: {SUPPORTED}.",
        character as u32
    )
}

/// The sentence a refusal carries for a type whose TEXT is admissible and whose prefix is
/// none of the three the service reads.
fn invalid_prefix_message(inner: &str, name: &str) -> String {
    format!(
        "The type of {inner} '{name}' is invalid. You must use only the following supported \
         type prefixes: Binary, Number, String."
    )
}

/// Which of the two maps a row supplies the attribute in: they declare the same members and
/// are held to the same type rules, and only the way a refusal NAMES the attribute differs.
#[derive(Debug, Clone, Copy)]
enum Map {
    User,
    System,
}

impl Map {
    /// What a refusal about this map calls the attribute where a sentence opens with it, and
    /// what it calls it inside a sentence.
    fn wording(self) -> (&'static str, &'static str) {
        match self {
            Map::User => ("Message (user) attribute", "message (user) attribute"),
            Map::System => ("Message system attribute", "message system attribute"),
        }
    }

    /// The attribute name a row supplies in this map: the system map publishes exactly one.
    fn attribute(self, name: &'static str) -> &'static str {
        match self {
            Map::User => name,
            Map::System => SYSTEM_ATTRIBUTE,
        }
    }

    /// The request body that sends one message carrying `name` of type `data_type` in this
    /// map, with a value every type rule admits.
    fn send(self, url: &str, name: &str, data_type: &str) -> Value {
        let value = json!({"DataType": data_type, "StringValue": "a well formed value"});
        match self {
            Map::User => json!({
                "QueueUrl": url,
                "MessageBody": "payload",
                "MessageAttributes": {name: value},
            }),
            Map::System => json!({
                "QueueUrl": url,
                "MessageBody": "payload",
                "MessageSystemAttributes": {name: value},
            }),
        }
    }
}

/// The codepoints outside the published set, each with the published bound it sits beside.
///
/// The catalog walks the set's own bounds: the controls it admits are `#x9`, `#xA` and `#xD`
/// and its first range starts at `#x20`, so the lowest point of all, the neighbours of each
/// admitted control and the point one below the range's floor are all outside it.
fn codepoints_outside_the_set() -> Vec<(&'static str, char)> {
    vec![
        ("#x1, the point the label of a custom type may not hold", '\u{1}'),
        ("#x0, the lowest codepoint of all", '\u{0}'),
        ("#x8, one below the admitted #x9", '\u{8}'),
        ("#xB, one above the admitted #xA", '\u{B}'),
        ("#x1F, one below the floor of [#x20-#xD7FF]", '\u{1F}'),
    ]
}

/// A declared type holding a character outside the published set is refused for that
/// character, wherever in the type it sits, whichever published prefix the type names and
/// whichever map the attribute arrives in.
#[tokio::test]
async fn a_data_type_holding_an_unsupported_character_is_refused_for_that_character() {
    let router = emulator();
    let url = create_ok(&router, "type-characters", &json!({})).await;

    for (case, character) in codepoints_outside_the_set() {
        // Where the character sits: inside a custom label, at its end, and in the PREFIX
        // itself — the rule is about the type HOLDING it, not about where.
        let placements: Vec<(String, String)> = vec![
            ("inside the label".to_string(), format!("String.ki{character}nd")),
            ("at the end of the label".to_string(), format!("Number.unit{character}")),
            ("in the prefix".to_string(), format!("Bin{character}ary.blob")),
            ("the label is the character".to_string(), format!("Binary.{character}")),
        ];
        for (position, data_type) in placements {
            for map in [Map::User, Map::System] {
                let (leading, _) = map.wording();
                let name = map.attribute("kind");
                let (status, answer) =
                    call(&router, "SendMessage", &map.send(&url, name, &data_type)).await;
                let expected = invalid_type_character_message(leading, name, character);
                assert_eq!(
                    (status, error_code(&answer), message_of(&answer)),
                    (STATUS, CODE.to_string(), expected.clone()),
                    "case {case} {position} in {map:?}: expected a {STATUS} {CODE} reading \
                     {expected:?}, got {status} with {answer}"
                );
            }
        }
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every refusal: no refused message may be enqueued, got {held}"
    );
}

/// A type whose text is admissible is judged on the PREFIX it names: an unknown prefix draws
/// the unsupported-prefix refusal, and one of the published prefixes with a custom label is
/// taken and comes back as sent.
#[tokio::test]
async fn an_admissible_type_is_judged_on_the_prefix_it_names() {
    let router = emulator();
    let url = create_ok(&router, "type-prefixes", &json!({})).await;

    // (case, the declared type, whether the send is served)
    let rows: &[(&str, &str, bool)] = &[
        ("a prefix the service does not read", "Text", false),
        ("a published prefix in the wrong case", "string", false),
        ("a published prefix with an empty label", "String.", false),
        // A space is inside [#x20-#xD7FF], so a label holding one is a label the sender
        // chose: the characters this API admits are the only rule a label is held to.
        ("a label holding a space", "String.two words", true),
        ("a label holding punctuation", "String.price(eur)", true),
        ("a published prefix with a custom label", "String.kind", true),
        ("a published prefix alone", "String", true),
    ];

    for (index, (case, data_type, served)) in rows.iter().enumerate() {
        let name = format!("kind{index}");
        let (status, answer) = call(
            &router,
            "SendMessage",
            &Map::User.send(&url, &name, data_type),
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case}: expected the send to be served, got {status} with {answer}"
            );
            continue;
        }
        let (_, inner) = Map::User.wording();
        let expected = invalid_prefix_message(inner, &name);
        assert_eq!(
            (status, error_code(&answer), message_of(&answer)),
            (STATUS, CODE.to_string(), expected.clone()),
            "case {case}: expected a {STATUS} {CODE} reading {expected:?}, got {status} with \
             {answer}"
        );
    }

    // The served rows are the messages the queue holds, each carrying the type it was sent
    // with: the refusals above swallowed nothing.
    let mut expected: Vec<String> = rows
        .iter()
        .filter(|(_, _, served)| *served)
        .map(|(_, data_type, _)| (*data_type).to_string())
        .collect();
    expected.sort();
    let delivered = delivered_types(&router, &url, expected.len()).await;
    assert_eq!(
        delivered, expected,
        "case the served rows: expected each message to carry the type it was sent with, got \
         {delivered:?}"
    );
}

/// The `DataType` of every message the queue at `url` hands over, sorted, once `wanted` of
/// them have come across or a generous deadline passes — a standard queue samples its
/// backlog, so a reader waits for the messages rather than for one receive.
async fn delivered_types(router: &MultiServiceRouter, url: &str, wanted: usize) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut collected: Vec<String> = Vec::with_capacity(wanted);
    while collected.len() < wanted && Instant::now() < deadline {
        let reply = ok(
            router,
            "ReceiveMessage",
            json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 10,
                "WaitTimeSeconds": 1,
                "MessageAttributeNames": ["All"],
            }),
        )
        .await;
        for message in super::support::messages(&reply) {
            if let Some(value) = message["MessageAttributes"]
                .as_object()
                .and_then(|attributes| attributes.values().next().cloned())
            {
                collected.push(value["DataType"].as_str().unwrap_or_default().to_string());
            }
            ok(
                router,
                "DeleteMessage",
                json!({
                    "QueueUrl": url,
                    "ReceiptHandle": message["ReceiptHandle"].as_str().unwrap_or_default(),
                }),
            )
            .await;
        }
    }
    collected.sort();
    collected
}
