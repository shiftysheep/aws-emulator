// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSION a constraint report quotes for a member whose `@pattern` opens with a
//! negative look-ahead, over the `awsJson1_1` wire.
//!
//! The rule under test: a clause about a NAMED member quotes the `@pattern` the model
//! spells for it, look-around and anchors included — a look-around is positioned by the
//! anchor it stands behind, so an expression without it describes another language than the
//! constraint enforces. The constraint SET of a list's ELEMENT is the one clause that
//! quotes it one step short: a set states the characters the element shape admits, so the
//! look-ahead holding the reserved `aws:` namespace back from a caller is left out of it.
//!
//! `TagKey` (`smithy_query(query="shape", shape="TagKey")`:
//! `^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$`) is the one shape of this service whose
//! expression opens with such a look-ahead, and it is reached through every member that
//! takes a tag key — as a named member (`TagDeliveryStream`'s `Tags[].Key`,
//! `ListTagsForDeliveryStream`'s `ExclusiveStartTagKey`) and as the element of a list
//! (`UntagDeliveryStream`'s `TagKeys[]`) — so the rows below span those members and the
//! ways a key can break the constraint: a character the class leaves out, a length past the
//! bound, and the reserved prefix itself. `HttpEndpointName`'s `^(?!\s*$).+$` is the
//! contrast for the normalisation that DOES apply to a look-around expression: its end
//! anchor stands behind a run of any character, which reaches a value's last character on
//! its own.
//!
//! The harness (`Emulator`, `error_code`, `error_message`) is the lifecycle suite's, and
//! the tag helpers are the listing suite's, so every request goes through the same real
//! router.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{error_code, error_message, s3_configuration, Emulator};
use crate::delivery_stream_tags::{create_tagged, owned};
// The clause one `@pattern` constraint states is the `refusal_messages` suite's wording, so
// both suites state one constraint in one sentence.
use crate::refusal_messages::must_match;

/// `TagKey`'s expression as a clause about a NAMED member quotes it: the model's own text.
const SPELLED: &str = r"^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";

/// The same expression as the constraint SET of a list's element quotes it: the characters
/// alone, without the look-ahead the model spells in front of them.
const IN_AN_ELEMENT_SET: &str = r"^[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$";

/// A tag key the constraint does not admit, one way per row.
struct KeyCase {
    reason: &'static str,
    key: String,
    /// Whether the way the key breaks the constraint is the `@pattern` — its character
    /// class or the prefix its look-ahead excludes — rather than the `@length` bound. A
    /// NAMED member quotes the expression only for a value that broke it; a list ELEMENT
    /// has no member name of its own, so its clause states the element's whole constraint
    /// set either way.
    breaks_the_pattern: bool,
    /// Whether the way it breaks it is the reserved PREFIX, which a paging cursor is not
    /// judged by at all, because a cursor writes no key.
    reserved_prefix: bool,
}

fn keys_outside_the_constraint() -> Vec<KeyCase> {
    vec![
        KeyCase {
            reason: "a character the class leaves out",
            key: "ke!y".to_string(),
            breaks_the_pattern: true,
            reserved_prefix: false,
        },
        KeyCase {
            reason: "a bracket the class leaves out",
            key: "ke[y".to_string(),
            breaks_the_pattern: true,
            reserved_prefix: false,
        },
        // `TagKey` is `@length(1..128)`: one past the ceiling breaks the bound and not the
        // expression, which the element clause states alongside the bound regardless.
        KeyCase {
            reason: "one character past the length ceiling",
            key: "k".repeat(129),
            breaks_the_pattern: false,
            reserved_prefix: false,
        },
        KeyCase {
            reason: "the reserved prefix the look-ahead excludes",
            key: "aws:owner".to_string(),
            breaks_the_pattern: true,
            reserved_prefix: true,
        },
    ]
}

/// One request a row sends: the operation, its body, whether its clause quotes the
/// expression at all, and the text it quotes it as.
struct Request {
    operation: &'static str,
    body: Value,
    quotes_the_expression: bool,
    quoted_as: &'static str,
}

#[tokio::test]
async fn a_named_member_quotes_the_expression_the_model_spells_and_an_element_set_drops_its_look_ahead(
) {
    let emulator = Emulator::new();
    create_tagged(&emulator, "quoted-pattern", &owned(&[("env", "prod")])).await;

    for case_row in keys_outside_the_constraint() {
        let key = case_row.key.as_str();
        // Every member that takes a tag key, as a list ELEMENT and as a NAMED member: the
        // quoted expression is the SHAPE's, so the member may not change which expression
        // is quoted — only an element SET states it without the look-ahead.
        let mut requests: Vec<Request> = vec![
            Request {
                operation: "UntagDeliveryStream",
                body: json!({ "DeliveryStreamName": "quoted-pattern", "TagKeys": [key] }),
                quotes_the_expression: true,
                quoted_as: IN_AN_ELEMENT_SET,
            },
            Request {
                operation: "TagDeliveryStream",
                body: json!({
                    "DeliveryStreamName": "quoted-pattern",
                    "Tags": [{ "Key": key, "Value": "v" }],
                }),
                quotes_the_expression: case_row.breaks_the_pattern,
                quoted_as: SPELLED,
            },
        ];
        if !case_row.reserved_prefix {
            // The paging cursor writes no key, so only the CHARACTER clause of the
            // expression is applied to it and a cursor inside the reserved namespace is
            // answered with the tags behind it.
            requests.push(Request {
                operation: "ListTagsForDeliveryStream",
                body: json!({
                    "DeliveryStreamName": "quoted-pattern",
                    "ExclusiveStartTagKey": key,
                }),
                quotes_the_expression: case_row.breaks_the_pattern,
                quoted_as: SPELLED,
            });
        }
        for request in requests {
            let case = format!("{} with {} ({key:?})", request.operation, case_row.reason);
            let (status, refused) = emulator.call(request.operation, request.body).await;
            assert_eq!(status, 400, "case {case:?}: got {status} {refused:?}");
            let message = error_message(&refused);
            let expected = must_match(request.quoted_as);
            assert_eq!(
                message.contains(&expected),
                request.quotes_the_expression,
                "case {case:?}: expected the clause {expected:?} to be {}, got {message:?}",
                request.quotes_the_expression
            );
        }
    }
}

#[tokio::test]
async fn a_look_ahead_about_the_value_itself_is_quoted_as_the_model_spells_it() {
    let emulator = Emulator::new();

    // `HttpEndpointName` admits any value except a blank one
    // (`smithy_query(query="shape", shape="HttpEndpointName")`: `^(?!\s*$).+$`): the
    // look-ahead is a clause about the value, so the quoted expression keeps it — less the
    // end anchor the trailing run of any character already reaches.
    let (status, refused) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": "blank-endpoint-name",
                "HttpEndpointDestinationConfiguration": {
                    "EndpointConfiguration": {
                        "Url": "https://example.com/firehose",
                        "Name": "   ",
                    },
                    "S3Configuration": s3_configuration(),
                },
            }),
        )
        .await;
    assert_eq!(status, 400, "got {status} {refused:?}");
    let code = error_code(&refused);
    assert_eq!(
        code, "ValidationException",
        "expected the request-shape code, got {code:?} in {refused:?}"
    );
    let message = error_message(&refused);
    let expected = must_match(r"^(?!\s*$).+");
    assert!(
        message.contains(&expected),
        "expected the clause {expected:?}, got {message:?}"
    );
}
