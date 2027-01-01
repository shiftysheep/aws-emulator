// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for selecting the log groups a CloudWatch Logs Insights query reads BY TAG.
//!
//! The rule under test: a `SOURCE` command's log-group selector may filter by log group tags
//! ("In LogsQL, the SOURCE command also supports filtering by log group tags"), each filter
//! naming the tag key it selects on and the values to match under it — read the way every tag
//! filter of this service is read: `*` matches any run of characters (case-insensitively), a `!`
//! prefix selects the groups that do NOT match, a filter naming no value selects on the key
//! alone, and several filters all have to hold. The filter SELECTS AMONG the groups the
//! command's other selectors name, so a query reads the groups under its name prefix that carry
//! the tag.
//!
//! The table spans what the rule generalises over rather than one query: the exact value, a
//! wildcard, a negation, a key alone, two filters at once, and a filter standing beside a name
//! prefix and on its own.

use serde_json::{json, Value};

use crate::harness::{batch, completed_rows, group_with_stream, now_ms, Logs};

/// The prefix the tagged log groups share.
const PREFIX: &str = "/insights/tagged/";

/// The stream each group ingests into.
const STREAM: &str = "stream";

/// The log groups every case selects among: the name each carries after [`PREFIX`], the tags it
/// was created with, and the message its one event carries — so which groups a query read is
/// readable off the rows it answered.
const GROUPS: [(&str, &[(&str, &str)]); 3] = [
    ("prod", &[("env", "production"), ("team", "payments")]),
    ("staging", &[("env", "staging"), ("team", "payments")]),
    ("dev", &[("env", "dev")]),
];

/// The log groups holding one event each, and the query window in the epoch SECONDS
/// `StartQuery`'s range is specified in.
async fn groups_with_events(logs: &Logs) -> (i64, i64) {
    let base = now_ms() / 1_000 * 1_000 - 60 * 1_000;
    for (name, tags) in GROUPS {
        let group = format!("{PREFIX}{name}");
        group_with_stream(logs, &group, STREAM, None).await;
        logs.ok(
            "TagResource",
            &json!({
                "resourceArn": logs.group_arns(&group).await.1,
                "tags": tags
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
                    .collect::<serde_json::Map<String, Value>>(),
            }),
        )
        .await;
        let message = json!({"group": name}).to_string();
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": STREAM,
                "logEvents": batch(&[(base, message.as_str())]),
            }),
        )
        .await;
    }
    let now_secs = now_ms() / 1_000;
    (now_secs - 3_600, now_secs + 60)
}

/// RULE: a tag filter inside a `SOURCE` command selects the log groups carrying the tag, among
/// the groups the command's other selectors name.
#[tokio::test]
async fn a_source_tag_filter_selects_the_log_groups_carrying_the_tag() {
    let logs = Logs::new();
    let window = groups_with_events(&logs).await;

    // (case, the selector the SOURCE command writes, the groups the query must read)
    let cases: [(&str, String, &[&str]); 7] = [
        (
            "an exact value",
            format!(
                "logGroups(namePrefix: [\"{PREFIX}\"]) \
                 logGroupTags([{{\"key\": \"env\", \"values\": [\"production\"]}}])"
            ),
            &["prod"],
        ),
        (
            "a wildcard, matched without case",
            format!(
                "logGroups(namePrefix: [\"{PREFIX}\"]) \
                 logGroupTags([{{\"key\": \"env\", \"values\": [\"PROD*\"]}}])"
            ),
            &["prod"],
        ),
        (
            "a negation, which selects the tagged groups that do not match",
            format!(
                "logGroups(namePrefix: [\"{PREFIX}\"]) \
                 logGroupTags([{{\"key\": \"env\", \"values\": [\"!production\"]}}])"
            ),
            &["dev", "staging"],
        ),
        (
            "the key alone, which selects every group carrying it",
            format!(
                "logGroups(namePrefix: [\"{PREFIX}\"]) \
                 logGroupTags([{{\"key\": \"team\"}}])"
            ),
            &["prod", "staging"],
        ),
        (
            "two filters, which both have to hold",
            format!(
                "logGroups(namePrefix: [\"{PREFIX}\"]) \
                 logGroupTags([{{\"key\": \"team\", \"values\": [\"payments\"]}}, \
                 {{\"key\": \"env\", \"values\": [\"stag*\"]}}])"
            ),
            &["staging"],
        ),
        (
            "the one value written on its own rather than as a list",
            format!(
                "logGroups(namePrefix: [\"{PREFIX}\"]) \
                 logGroupTags([{{\"key\": \"env\", \"value\": \"dev\"}}])"
            ),
            &["dev"],
        ),
        (
            "a filter written inside the selector, with nothing else selecting",
            "logGroups(logGroupTags([{\"key\": \"env\", \"values\": [\"production\"]}]))"
                .to_string(),
            &["prod"],
        ),
    ];

    for (case, selector, expected) in cases {
        let query_string = format!("SOURCE {selector} | fields group | sort group asc");
        let produced = completed_rows(
            &logs,
            case,
            &json!({
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
        let read: Vec<String> = produced
            .iter()
            .map(|row| row.get("group").cloned().unwrap_or_default())
            .collect();
        let wanted: Vec<String> = expected.iter().map(ToString::to_string).collect();
        assert_eq!(
            read, wanted,
            "case {case:?}: expected the query to read {wanted:?}, got {read:?} from {query_string}"
        );
    }
}
