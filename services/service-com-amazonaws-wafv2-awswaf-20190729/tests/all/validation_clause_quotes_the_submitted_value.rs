// SPDX-License-Identifier: CC0-1.0

//! What a `ValidationException` clause QUOTES: the value the request carried at the
//! member the clause names, whole.
//!
//! WAF's request validator states a member-constraint failure as
//! `Value '<value>' at '<memberPath>' failed to satisfy constraint: <requirement>`, and
//! `<value>` is the value the caller sent — however long it was. The framework's own
//! validating walk stores a value too long to interpolate as a byte-bounded prefix plus
//! `... [<n> bytes]` (`vendor/smithy-schema-server/src/constraints.rs`), which is text no
//! caller sent and no AWS service emits, so a clause that re-states that elision mangles
//! the very value a client logs or matches on.
//!
//! The rows span what the rule generalises over rather than the one request that exposed
//! it: four operations, six members, several of the model's `@length` ceilings (256 and
//! 2048), values a little and a long way past each, and a value whose CHARACTER count
//! breaks the ceiling while its BYTE count is twice that — the case a byte-cut echo
//! truncates mid-value. The one bound left is the ceiling this tree states for what a
//! single clause may quote (`service_common::validation::MAX_RESTORED_ECHO`), asserted on
//! its own below, so no request is answered with an arbitrarily long response.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! `web_acl_lifecycle`), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::SCOPE_REGIONAL;
use service_common::validation::MAX_RESTORED_ECHO;

use crate::parameter_validation::error_message;
use crate::rule_group_lifecycle::create_body;
use crate::web_acl_lifecycle::{create_web_acl, Waf};

/// The error code a member-constraint failure carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One row: the request to send, the member the clause must name, the ceiling it must
/// state, and the value it must quote.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The member path a clause names, in the lowerCamel spelling a clause uses.
    member: &'static str,
    /// The `@length` maximum the model declares for that member, which the requirement
    /// half states.
    max: usize,
    /// The value the request carries at that member.
    value: String,
    /// The whole request body, carrying `value` at the member above.
    body: Value,
}

/// A `GetTopPathStatisticsByTraffic` body whose required members are all legal, with
/// `extra` merged in: the row's over-long filter is then the only member at fault.
fn statistics_body(web_acl_arn: &str, extra: Value) -> Value {
    let mut body = json!({
        "WebAclArn": web_acl_arn,
        "Scope": SCOPE_REGIONAL,
        "TimeWindow": { "StartTime": 1_767_225_600_i64, "EndTime": 1_767_229_200_i64 },
        "Limit": 10,
        "NumberOfTopTrafficBotsPerPath": 5,
    });
    if let (Some(target), Some(source)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    body
}

/// The rows, over the web ACL `web_acl_arn` for the operations that address one.
///
/// The ceilings are the model's own
/// (`smithy_query(query="operation",operation="GetDecryptedAPIKey,GetTopPathStatisticsByTraffic")`
/// → `APIKey` `@length(1..2048)`, `BotCategory` and `BotName` → `FilterString`
/// `@length(1..256)`, `NextMarker` `@length(1..256)`;
/// `smithy_query(query="shape",shape="EntityDescription")` → `@length(1..256)`).
fn rows(web_acl_arn: &str) -> Vec<Row> {
    let api_key_body = |key: &str| json!({ "Scope": SCOPE_REGIONAL, "APIKey": key });
    vec![
        Row {
            case: "an API key one character past its ceiling",
            operation: "GetDecryptedAPIKey",
            member: "aPIKey",
            max: 2048,
            value: "k".repeat(2049),
            body: api_key_body(&"k".repeat(2049)),
        },
        Row {
            case: "an API key four times its ceiling",
            operation: "GetDecryptedAPIKey",
            member: "aPIKey",
            max: 2048,
            value: "k".repeat(8192),
            body: api_key_body(&"k".repeat(8192)),
        },
        Row {
            case: "a rule group description one character past its ceiling",
            operation: "CreateRuleGroup",
            member: "description",
            max: 256,
            value: "d".repeat(257),
            body: create_body(
                "clause-group",
                SCOPE_REGIONAL,
                1,
                Some(&"d".repeat(257)),
                &json!([]),
                None,
            ),
        },
        Row {
            case: "a bot category one character past its ceiling",
            operation: "GetTopPathStatisticsByTraffic",
            member: "botCategory",
            max: 256,
            value: "c".repeat(257),
            body: statistics_body(web_acl_arn, json!({ "BotCategory": "c".repeat(257) })),
        },
        Row {
            case: "a bot category whose characters are multi-byte",
            operation: "GetTopPathStatisticsByTraffic",
            member: "botCategory",
            max: 256,
            value: "é".repeat(257),
            body: statistics_body(web_acl_arn, json!({ "BotCategory": "é".repeat(257) })),
        },
        Row {
            case: "a bot name past the same ceiling, on the sibling filter",
            operation: "GetTopPathStatisticsByTraffic",
            member: "botName",
            max: 256,
            value: "n".repeat(300),
            body: statistics_body(web_acl_arn, json!({ "BotName": "n".repeat(300) })),
        },
        Row {
            case: "a pagination marker past its ceiling",
            operation: "ListWebACLs",
            member: "nextMarker",
            max: 256,
            value: "m".repeat(257),
            body: json!({ "Scope": SCOPE_REGIONAL, "NextMarker": "m".repeat(257) }),
        },
    ]
}

/// RULE: a clause quotes the value the request carried at the member it names, whole —
/// never a prefix of it with a byte count in place of the tail.
#[tokio::test]
async fn a_constraint_clause_quotes_the_whole_submitted_value() {
    let waf = Waf::new();
    let (_id, web_acl_arn, _lock) = create_web_acl(&waf, SCOPE_REGIONAL, "clause-acl", json!([])).await;

    for row in rows(&web_acl_arn) {
        let body = waf
            .refused(row.operation, row.body, VALIDATION_EXCEPTION, row.case)
            .await;
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must have length less than or equal to {}",
            row.value, row.member, row.max
        );
        let actual = error_message(&body);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
    }
}

/// The same members ON their published ceiling are not refused for their length: the rows
/// above are refused for the constraint each names and not for carrying the member at all.
#[tokio::test]
async fn a_value_on_the_published_ceiling_draws_no_length_clause() {
    let waf = Waf::new();
    let (_id, web_acl_arn, _lock) = create_web_acl(&waf, SCOPE_REGIONAL, "bound-acl", json!([])).await;
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "an API key exactly at its ceiling",
            "GetDecryptedAPIKey",
            json!({ "Scope": SCOPE_REGIONAL, "APIKey": "k".repeat(2048) }),
        ),
        (
            "a description exactly at its ceiling",
            "CreateRuleGroup",
            create_body(
                "bound-group",
                SCOPE_REGIONAL,
                1,
                Some(&"d".repeat(256)),
                &json!([]),
                None,
            ),
        ),
        (
            "a bot category exactly at its ceiling",
            "GetTopPathStatisticsByTraffic",
            statistics_body(&web_acl_arn, json!({ "BotCategory": "c".repeat(256) })),
        ),
        (
            "a pagination marker exactly at its ceiling",
            "ListWebACLs",
            json!({ "Scope": SCOPE_REGIONAL, "NextMarker": "m".repeat(256) }),
        ),
    ];
    for (case, operation, request) in cases {
        let (status, body) = waf.call(operation, request).await;
        let message = error_message(&body);
        assert!(
            !message.contains("Member must have length less than or equal to"),
            "case {case:?}: a value on the ceiling must draw no length clause, got status \
             {status} and body {body}"
        );
    }
}

/// The one bound left on what a clause quotes: a value longer than the ceiling this tree
/// states for a single clause's echo is quoted as a prefix of itself followed by the marker
/// naming the whole value's byte count, so one request cannot be turned into an arbitrarily
/// long response.
#[tokio::test]
async fn a_value_past_the_echo_ceiling_is_quoted_as_a_prefix_naming_its_size() {
    let waf = Waf::new();
    let huge = "k".repeat(4 * MAX_RESTORED_ECHO);
    let body = waf
        .refused(
            "GetDecryptedAPIKey",
            json!({ "Scope": SCOPE_REGIONAL, "APIKey": &huge }),
            VALIDATION_EXCEPTION,
            "an API key far past the echo ceiling",
        )
        .await;
    let message = error_message(&body);
    let marker = format!("... [{} bytes]", huge.len());
    let quoted = message
        .split_once("Value '")
        .and_then(|(_, rest)| rest.split_once("' at 'aPIKey'"))
        .map(|(value, _)| value.to_string())
        .unwrap_or_default();
    let prefix = quoted.strip_suffix(&marker).unwrap_or_default();
    assert!(
        !prefix.is_empty() && huge.starts_with(prefix) && prefix.len() <= MAX_RESTORED_ECHO,
        "the clause must quote a prefix of the submitted value and name its size, got \
         {} bytes: {message:?}",
        message.len()
    );
    assert!(
        message.ends_with(
            "at 'aPIKey' failed to satisfy constraint: Member must have length less than \
             or equal to 2048"
        ),
        "the member and the requirement are unchanged, got {message:?}"
    );
    assert!(
        message.len() <= MAX_RESTORED_ECHO + 1_000,
        "one request must not be answered with an arbitrarily long message, got {} bytes",
        message.len()
    );
}
