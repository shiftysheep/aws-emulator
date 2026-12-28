// SPDX-License-Identifier: CC0-1.0

//! Which HALF a constraint clause of the CHANNEL control plane states, end to end over the wire.
//!
//! RULE: in a constraint refusal, whether the clause quotes the value the request carried follows
//! the MEMBER, not the constraint that was broken, the size of the value or the kind of shape —
//! and the members this front door withholds state the member path and the requirement ALONE,
//! with no value anywhere in the message. Three of them are walked here: the pagination token a
//! CHANNEL or QUEUE listing continues at; a channel's whole LOGGING
//! CONFIGURATION, at every depth it nests and in both the create and the update that carry one;
//! and a channel's tag map. So a megabyte-long channel cursor, a log destination and a caller's
//! tag map never come back inside error text, however long they are.
//!
//! The recorded cases this was derived from are a `ListChannels` cursor one character past its
//! `@length`, a `CreateChannel` log group name one character past its own, and a `CreateChannel`
//! tag map one entry past the map's maximum — one row each below. The rows differ along what the
//! rule generalises over: which member carries the value, which operation and which depth it sits
//! at, which bound it broke (the ceiling and the floor), and how far past that bound it is.
//!
//! The contrast rows stand beside them: the members of the CLASSIC data-stream surface that carry
//! the same kind of value quote it in full, so what these cases pin is the member and not the
//! requirement.
//!
//! Every case drives the real awsJson1_1 request path, so the statuses, codes and messages
//! asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::channel_lifecycle::{role_arn, stream_configuration};
use crate::stream_tags::{error_code, error_message, stream_arn, Emulator, REGION};

/// The error code every constraint refusal of this service answers with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` maximum of `NextToken`
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#NextToken")` -> len 1..1048576).
const NEXT_TOKEN_MAX: usize = 1_048_576;

/// The `@length` maximum of `LogGroupName`
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#LogGroupName")` -> len ..512).
const LOG_GROUP_NAME_MAX: usize = 512;

/// The `@length` maximum of `LogStreamName` (same shape family, read the same way).
const LOG_STREAM_NAME_MAX: usize = 512;

/// The `@length` maximum of `TagMap`
/// (`smithy_query(query="shape",shape="com.amazonaws.kinesis#TagMap")` -> len 1..200).
const TAG_MAP_MAX: usize = 200;

/// AWS's envelope around the one clause these refusals carry.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a member whose value is stated NOWHERE earns.
fn valueless(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause a member whose value is ECHOED earns.
fn echoed(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement a value longer than its member's `@length` maximum failed.
fn above_the_ceiling(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// The requirement a collection shorter than its member's `@length` minimum failed.
fn below_the_floor(minimum: usize) -> String {
    format!("Member must have length greater than or equal to {minimum}")
}

/// A `CreateChannel` body that is valid APART from the members `logging` and `tags` carry.
fn create_channel(name: &str, logging: Option<Value>, tags: Option<Value>) -> Value {
    let mut body = json!({
        "ChannelName": name,
        "ServiceExecutionRoleARN": role_arn("channel-delivery"),
        "StreamConfigurationList": [stream_configuration(
            &stream_arn(REGION, "withholding-source"),
            "JSON",
            None,
        )],
    });
    if let Some(logging) = logging {
        body["LoggingConfiguration"] = logging;
    }
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    body
}

/// A `LoggingConfiguration` naming the CloudWatch Logs destination its members carry.
fn logging(log_group: Option<String>, log_stream: Option<String>) -> Value {
    let mut logs = json!({ "Enabled": true });
    if let Some(log_group) = log_group {
        logs["LogGroupName"] = json!(log_group);
    }
    if let Some(log_stream) = log_stream {
        logs["LogStreamName"] = json!(log_stream);
    }
    json!({ "CloudWatchLogs": logs })
}

/// A tag map of `count` entries, each key `fill-<index>`.
fn tags_of(count: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..count {
        map.insert(format!("fill-{index:03}"), json!(format!("v{index}")));
    }
    Value::Object(map)
}

/// The message `operation` refuses `body` with, once the status is the 400 a client error earns
/// and the code is the constraint envelope's.
async fn refusal(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> String {
    let (status, response) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected the constraint refusal, got {status} with body {response}"
    );
    assert_eq!(
        error_code(&response),
        VALIDATION_EXCEPTION,
        "case {case}: expected {VALIDATION_EXCEPTION}, got {response}"
    );
    error_message(&response)
}

/// A channel's LOGGING CONFIGURATION states no value at any member, at either operation that
/// carries one and whichever of its members broke a bound.
#[tokio::test]
async fn a_channels_logging_configuration_states_no_value() {
    let emulator = Emulator::new();
    let channel_arn = format!(
        "arn:aws:kinesis:{REGION}:{}:channel/0123456789abcdef",
        engine::EMULATOR_ACCOUNT_ID
    );

    // (case, operation, body, the member path the clause names, the requirement it names). The
    // rows differ along which member of the configuration carries the value, how far past its
    // bound it is, and whether the create or the update carried it.
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            // The recorded case: a log group name one character past its maximum.
            "a log group name one past its maximum",
            "CreateChannel",
            create_channel(
                "withholding-log-group",
                Some(logging(Some("g".repeat(LOG_GROUP_NAME_MAX + 1)), None)),
                None,
            ),
            "loggingConfiguration.cloudWatchLogs.logGroupName",
            above_the_ceiling(LOG_GROUP_NAME_MAX),
        ),
        (
            "a log group name far past it",
            "CreateChannel",
            create_channel(
                "withholding-log-group-far",
                Some(logging(Some("g".repeat(10 * LOG_GROUP_NAME_MAX)), None)),
                None,
            ),
            "loggingConfiguration.cloudWatchLogs.logGroupName",
            above_the_ceiling(LOG_GROUP_NAME_MAX),
        ),
        (
            // Another member of the same configuration, which the report did not cite.
            "a log stream name one past its maximum",
            "CreateChannel",
            create_channel(
                "withholding-log-stream",
                Some(logging(None, Some("s".repeat(LOG_STREAM_NAME_MAX + 1)))),
                None,
            ),
            "loggingConfiguration.cloudWatchLogs.logStreamName",
            above_the_ceiling(LOG_STREAM_NAME_MAX),
        ),
        (
            // The UPDATE that sets the same configuration: the member is withheld wherever it
            // appears, not at one operation.
            "a log group name on the update",
            "UpdateChannel",
            json!({
                "ChannelARN": channel_arn,
                "LoggingConfiguration": logging(
                    Some("g".repeat(LOG_GROUP_NAME_MAX + 1)),
                    None,
                ),
            }),
            "loggingConfiguration.cloudWatchLogs.logGroupName",
            above_the_ceiling(LOG_GROUP_NAME_MAX),
        ),
    ];

    for (case, operation, body, path, requirement) in rows {
        let message = refusal(&emulator, case, operation, &body).await;
        assert_eq!(
            message,
            envelope(&valueless(path, &requirement)),
            "case {case}: expected the member and the requirement alone, got {message:?}"
        );
    }
}

/// A CHANNEL's tag map states no value, while the tag map of the classic data-stream surface is
/// quoted whole — the same shape, the same bound, two members.
#[tokio::test]
async fn a_channels_tag_map_states_no_value_while_a_streams_is_quoted() {
    let emulator = Emulator::new();

    for count in [TAG_MAP_MAX + 1, TAG_MAP_MAX + 25] {
        let tags = tags_of(count);
        let case = format!("a channel's tag map of {count} entries");
        let message = refusal(
            &emulator,
            &case,
            "CreateChannel",
            &create_channel("withholding-tags", None, Some(tags.clone())),
        )
        .await;
        assert_eq!(
            message,
            envelope(&valueless("tags", &above_the_ceiling(TAG_MAP_MAX))),
            "case {case}: expected the member and the requirement alone, got {message:?}"
        );

        // The contrast, over the very same map: a stream create's own tag map is echoed.
        let case = format!("a stream's tag map of {count} entries");
        let message = refusal(
            &emulator,
            &case,
            "CreateStream",
            &json!({ "StreamName": "withholding-tags", "ShardCount": 1, "Tags": tags }),
        )
        .await;
        assert!(
            message.starts_with("1 validation error detected: Value '{fill-000=v0,")
                && message.ends_with(&above_the_ceiling(TAG_MAP_MAX)),
            "case {case}: expected the map quoted whole, got {message:?}"
        );
    }
}

/// The PAGINATION TOKEN follows the MEMBER as its own input shape declares it, exactly as every
/// other half of a clause does: the CHANNEL listing's token states no value, and neither does the
/// QUEUE listing's — every member of that input shape withholds — while the token the classic
/// data-stream listings declare is echoed in full, whichever bound it broke. The same target
/// shape and the same bounds, stated differently because they are different members.
#[tokio::test]
async fn a_pagination_token_states_no_value_on_the_channel_and_queue_listings() {
    let emulator = Emulator::new();

    // Every operation of this service that takes a `NextToken`, with a body valid apart from it,
    // and whether that input shape's clause withholds the value.
    let operations: [(&str, Value, bool); 5] = [
        ("ListChannels", json!({}), true),
        ("ListQueues", json!({}), true),
        ("ListShards", json!({}), false),
        ("ListStreams", json!({}), false),
        (
            "ListStreamConsumers",
            json!({ "StreamARN": stream_arn(REGION, "withholding-token") }),
            false,
        ),
    ];

    // (case, the token, the requirement its clause names). The empty token breaks the FLOOR the
    // shape declares, the others its ceiling.
    let tokens: Vec<(&str, String, String)> = vec![
        (
            "a token one character past the maximum",
            "A".repeat(NEXT_TOKEN_MAX + 1),
            above_the_ceiling(NEXT_TOKEN_MAX),
        ),
        (
            "a token far past the maximum",
            "A".repeat(NEXT_TOKEN_MAX + 10_000),
            above_the_ceiling(NEXT_TOKEN_MAX),
        ),
        ("an empty token", String::new(), below_the_floor(1)),
    ];

    for (token_case, token, requirement) in tokens {
        for (operation, body, withholds) in &operations {
            let case = format!("{token_case} on {operation}");
            let mut body = body.clone();
            body["NextToken"] = json!(token);
            let message = refusal(&emulator, &case, operation, &body).await;
            let expected = if *withholds {
                envelope(&valueless("nextToken", &requirement))
            } else {
                envelope(&echoed(&token, "nextToken", &requirement))
            };
            assert_eq!(
                message,
                expected,
                "case {case}: expected a message of {} characters, got one of {}",
                expected.len(),
                message.len()
            );
        }
    }

    // The contrast in ONE request, on the surface that ECHOES: the data-stream listing quotes
    // both the token and the stream name past its own bound, each in full.
    let name = "T".repeat(129);
    let token = "A".repeat(NEXT_TOKEN_MAX + 1);
    let message = refusal(
        &emulator,
        "a token beside a stream name, both past their bounds",
        "ListShards",
        &json!({ "StreamName": name, "NextToken": token.clone() }),
    )
    .await;
    assert!(
        message.contains(&echoed(&token, "nextToken", &above_the_ceiling(NEXT_TOKEN_MAX)))
            && message.contains(&echoed(&name, "streamName", &above_the_ceiling(128))),
        "case a token beside a stream name: expected both values quoted, got a message of {} \
         characters",
        message.len()
    );
}
