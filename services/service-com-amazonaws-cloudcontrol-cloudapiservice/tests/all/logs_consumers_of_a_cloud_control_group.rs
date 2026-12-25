// SPDX-License-Identifier: CC0-1.0

//! What the CloudWatch Logs service's own readers and its data plane answer about a log
//! group a Cloud Control API mutation established.
//!
//! The rule every case here holds the emulator to: **an `AWS::Logs::LogGroup` a Cloud
//! Control mutation creates or configures is a log group of the CloudWatch Logs service
//! itself — one store, not two — so every reader of that service reports the state the
//! mutation left, WHICHEVER selector the reader is asked with, every consumer of a log
//! group serves it, and once Cloud Control removes it each of them answers as for a group
//! that service does not hold.**
//!
//! `native_log_group_projection` holds the neighbouring rule — WHICH members the prefix
//! lookup materialises for such a group — so what is asserted here is that the group is the
//! owning service's own whatever ASKS that service for it: the rows of the first suite
//! differ along the selector the reader is addressed with (none at all, the whole name, a
//! prefix shared with other groups, a substring pattern, an identifier list by name, one by
//! ARN, a log-group class), along the surface that established the state (a create's
//! desired state against an update's patch) and along the retention value, at each end of
//! the published catalogue and at an entry inside it; the second suite's rows differ along
//! which consumer of the group is asked.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use super::emulator::{code, Emulator, SIGNING_REGION};

/// The type whose resources live in the CloudWatch Logs service's own store.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The prefix the groups of the first suite share, so a prefix lookup selects more than the
/// group a row is about and the reader has to be reporting the right one.
const SHARED_PREFIX: &str = "cc-logs-view/";

/// Three retentions a log group may be set to: the two ends of the catalogue the owning
/// service publishes and one entry inside it.
///
/// Catalog source: that service's own published set, read from it rather than restated here,
/// so this suite cannot disagree with the API about what a retention may be.
fn published_retentions() -> (i64, i64, i64) {
    let published =
        ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::RETENTION_IN_DAYS_VALUES;
    (
        i64::from(published[0]),
        i64::from(published[published.len() / 2]),
        i64::from(published[published.len() - 1]),
    )
}

/// The group's ARN as the OWNING service builds it — with the trailing wildcard that scopes
/// its events (`arn`) or without it (`logGroupArn`) — so a case pins the group the reader
/// reported to the one CloudWatch Logs holds rather than to a string this suite spells.
fn log_group_arn(name: &str, wildcard: bool) -> String {
    ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::log_group_arn(
        SIGNING_REGION,
        name,
        wildcard,
    )
}

/// How a `DescribeLogGroups` request selects the groups it reports: the members that
/// listing takes, named rather than spelled at each use, so a row cannot name a selector the
/// request is not built for.
///
/// Source: `smithy_query(query="operation",operation="DescribeLogGroups")` — the input
/// members `logGroupNamePrefix`, `logGroupNamePattern`, `logGroupIdentifiers` and
/// `logGroupClass`, of which the identifier list admits a name or either ARN spelling.
#[derive(Debug, Clone, Copy)]
enum Selector {
    /// No filter at all: every log group the account holds.
    Unfiltered,
    /// `logGroupNamePrefix` carrying the group's whole name.
    WholeName,
    /// `logGroupNamePrefix` carrying a prefix the group shares with others.
    SharedPrefix,
    /// `logGroupNamePattern` carrying a substring of the group's name.
    Pattern,
    /// `logGroupIdentifiers` naming the group by name.
    IdentifierByName,
    /// `logGroupIdentifiers` naming it by the ARN spelling that member admits.
    IdentifierByArn,
    /// `logGroupClass` carrying the class the group is of.
    Class,
}

impl Selector {
    /// The `DescribeLogGroups` request this selector makes for the group `name`, of `class`.
    fn request(self, name: &str, class: &str) -> Value {
        let mut request = Map::new();
        match self {
            Self::Unfiltered => {}
            Self::WholeName => {
                request.insert("logGroupNamePrefix".to_string(), json!(name));
            }
            Self::SharedPrefix => {
                request.insert("logGroupNamePrefix".to_string(), json!(SHARED_PREFIX));
            }
            Self::Pattern => {
                // "the operation returns only log groups that have names that match the
                // string based on a case-sensitive substring search": the segment of the
                // name past the shared prefix is such a substring.
                let substring = name.strip_prefix(SHARED_PREFIX).unwrap_or(name);
                request.insert("logGroupNamePattern".to_string(), json!(substring));
            }
            Self::IdentifierByName => {
                request.insert("logGroupIdentifiers".to_string(), json!([name]));
            }
            Self::IdentifierByArn => {
                request.insert(
                    "logGroupIdentifiers".to_string(),
                    json!([log_group_arn(name, false)]),
                );
            }
            Self::Class => {
                request.insert("logGroupClass".to_string(), json!(class));
            }
        }
        Value::Object(request)
    }

    /// Whether the projection this selector's answer carries holds the members that describe
    /// how the group is CONFIGURED — its retention, its stored volume and its per-group
    /// switches.
    ///
    /// A pattern lookup answers the reduced projection of each group, its identity and
    /// classification members alone, so a retention is reported there by no group at all;
    /// every other selector carries the group's configuration.
    fn carries_configuration(self) -> bool {
        !matches!(self, Self::Pattern)
    }
}

/// One group of the first suite: what established its state and what the owning service's
/// readers must then report for it.
struct Established {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The group's name, which is the type's primary identifier.
    name: String,
    /// The class the group is of.
    class: &'static str,
    /// The retention the group is under.
    retention: i64,
}

/// The entry `selector`'s answer reports for the group `name`, with the whole answer named
/// when it reports none.
async fn reported(emulator: &Emulator, case: &str, selector: Selector, group: &Established) -> Value {
    let described = emulator
        .logs_ok(
            "DescribeLogGroups",
            selector.request(&group.name, group.class),
        )
        .await;
    let groups = described["logGroups"].as_array().cloned().unwrap_or_default();
    let found = groups
        .iter()
        .find(|entry| entry["logGroupName"] == json!(group.name))
        .cloned();
    assert!(
        found.is_some(),
        "case {case:?}: the owning service's reader must report the group under \
         {selector:?}, it reported {described:?}"
    );
    found.unwrap_or(Value::Null)
}

#[tokio::test]
async fn every_selector_the_owning_reader_takes_reports_a_group_cloud_control_established() {
    let emulator = Emulator::with_cloudwatch_logs();
    let (lowest, middle, highest) = published_retentions();

    // The three groups the rows are about, each established through Cloud Control API alone:
    // nothing of any of them is ever named to the owning service's own write API.
    let created = Established {
        case: "a retention the create's desired state carried",
        name: format!("{SHARED_PREFIX}created-retention"),
        class: "STANDARD",
        retention: lowest,
    };
    emulator
        .provision(
            LOG_GROUP,
            &json!({ "LogGroupName": &created.name, "RetentionInDays": created.retention }),
        )
        .await;

    let patched = Established {
        case: "a retention an update's patch added",
        name: format!("{SHARED_PREFIX}patched-retention"),
        class: "STANDARD",
        retention: highest,
    };
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": &patched.name }))
        .await;
    emulator
        .update_and_settle(
            LOG_GROUP,
            &patched.name,
            &json!([{ "op": "add", "path": "/RetentionInDays", "value": patched.retention }]),
        )
        .await;

    let classified = Established {
        case: "a class other than the default one, carried by the create",
        name: format!("{SHARED_PREFIX}infrequent-access"),
        class: "INFREQUENT_ACCESS",
        retention: middle,
    };
    emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": &classified.name,
                "LogGroupClass": classified.class,
                "RetentionInDays": classified.retention,
            }),
        )
        .await;

    for group in [&created, &patched, &classified] {
        for selector in [
            Selector::Unfiltered,
            Selector::WholeName,
            Selector::SharedPrefix,
            Selector::Pattern,
            Selector::IdentifierByName,
            Selector::IdentifierByArn,
            Selector::Class,
        ] {
            let case = format!("{} under {selector:?}", group.case);
            let case = case.as_str();
            let entry = reported(&emulator, case, selector, group).await;

            // The identity and classification members every selector's projection carries.
            assert_eq!(
                entry["logGroupName"],
                json!(group.name),
                "case {case:?}: expected the group's own name, got {entry:?}"
            );
            assert_eq!(
                entry["arn"],
                json!(log_group_arn(&group.name, true)),
                "case {case:?}: expected the owning service's own ARN, got {entry:?}"
            );
            assert_eq!(
                entry["logGroupArn"],
                json!(log_group_arn(&group.name, false)),
                "case {case:?}: expected the owning service's own ARN without the event \
                 wildcard, got {entry:?}"
            );
            assert_eq!(
                entry["logGroupClass"],
                json!(group.class),
                "case {case:?}: expected the class the group is of, got {entry:?}"
            );
            assert_eq!(
                entry["metricFilterCount"],
                json!(0),
                "case {case:?}: expected no metric filter on a group nothing filtered, got \
                 {entry:?}"
            );
            assert!(
                entry["creationTime"].as_i64().is_some_and(|instant| instant > 0),
                "case {case:?}: expected a generated creation instant, got {:?}",
                entry["creationTime"]
            );

            // And the configuration the mutation established, where the selector's
            // projection carries it at all.
            if selector.carries_configuration() {
                assert_eq!(
                    entry["retentionInDays"],
                    json!(group.retention),
                    "case {case:?}: expected the retention the mutation established, got \
                     {entry:?}"
                );
                assert_eq!(
                    entry["storedBytes"],
                    json!(0),
                    "case {case:?}: expected no stored volume on a group nothing wrote to, \
                     got {entry:?}"
                );
                assert_eq!(
                    entry["deletionProtectionEnabled"],
                    json!(false),
                    "case {case:?}: expected the switch nothing turned, got {entry:?}"
                );
                assert_eq!(
                    entry["bearerTokenAuthenticationEnabled"],
                    json!(false),
                    "case {case:?}: expected the switch nothing turned, got {entry:?}"
                );
            } else {
                assert_eq!(
                    entry["retentionInDays"],
                    Value::Null,
                    "case {case:?}: a pattern lookup's reduced projection carries no \
                     retention, got {entry:?}"
                );
                assert_eq!(
                    entry["storedBytes"],
                    Value::Null,
                    "case {case:?}: a pattern lookup's reduced projection carries no stored \
                     volume, got {entry:?}"
                );
            }
        }
    }
}

/// The group the second suite drives through the owning service's own consumers.
const CONSUMED_GROUP: &str = "cc-logs-consumers/group";

/// The stream created in it, and the line written to that stream.
const CONSUMED_STREAM: &str = "cc-logs-consumers-stream";

/// This instant in milliseconds since the epoch, which is what a log event's `timestamp`
/// member carries ("The time the event occurred, expressed as the number of milliseconds
/// after Jan 1, 1970 00:00:00 UTC").
fn now_ms() -> i64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock set after the epoch");
    i64::try_from(since_epoch.as_millis()).expect("an instant inside the modelled timestamp")
}

#[tokio::test]
async fn the_owning_services_consumers_serve_a_group_cloud_control_provisioned() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": CONSUMED_GROUP,
                "Tags": [{ "Key": "team", "Value": "platform" }],
            }),
        )
        .await;
    assert_eq!(
        identifier, CONSUMED_GROUP,
        "expected the group's own identifier, got {identifier:?}"
    );

    // The owning service's TAG reader reports the tag set the desired state carried: one
    // resource, one tag set, whichever API wrote it.
    let tags = emulator
        .logs_ok(
            "ListTagsForResource",
            json!({ "resourceArn": log_group_arn(CONSUMED_GROUP, false) }),
        )
        .await;
    assert_eq!(
        tags["tags"],
        json!({ "team": "platform" }),
        "expected the tag set the desired state carried, got {tags:?}"
    );

    // Its DATA PLANE serves the group: a stream is created in it, reported by the stream
    // reader, and an event written to that stream reads back.
    emulator
        .logs_ok(
            "CreateLogStream",
            json!({ "logGroupName": CONSUMED_GROUP, "logStreamName": CONSUMED_STREAM }),
        )
        .await;
    let streams = emulator
        .logs_ok("DescribeLogStreams", json!({ "logGroupName": CONSUMED_GROUP }))
        .await;
    let names: Vec<String> = streams["logStreams"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|stream| stream["logStreamName"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        names,
        vec![CONSUMED_STREAM.to_string()],
        "expected the stream the owning service holds in the group, got {streams:?}"
    );

    let line = "a line written to a group Cloud Control API created";
    emulator
        .logs_ok(
            "PutLogEvents",
            json!({
                "logGroupName": CONSUMED_GROUP,
                "logStreamName": CONSUMED_STREAM,
                "logEvents": [{ "timestamp": now_ms(), "message": line }],
            }),
        )
        .await;
    let read = emulator
        .logs_ok(
            "GetLogEvents",
            json!({ "logGroupName": CONSUMED_GROUP, "logStreamName": CONSUMED_STREAM }),
        )
        .await;
    let messages: Vec<String> = read["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| event["message"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        messages,
        vec![line.to_string()],
        "expected the event the data plane ingested into the group, got {read:?}"
    );

    // And once Cloud Control API removes the group, each of those consumers answers as for a
    // group the owning service does not hold.
    emulator.delete_and_settle(LOG_GROUP, CONSUMED_GROUP).await;
    let described = emulator
        .logs_ok(
            "DescribeLogGroups",
            json!({ "logGroupNamePrefix": CONSUMED_GROUP }),
        )
        .await;
    assert_eq!(
        described["logGroups"].as_array().map(Vec::len),
        Some(0),
        "a removed group must be reported by nothing, got {described:?}"
    );

    for (case, operation, request) in [
        (
            "the tag reader",
            "ListTagsForResource",
            json!({ "resourceArn": log_group_arn(CONSUMED_GROUP, false) }),
        ),
        (
            "the stream creator",
            "CreateLogStream",
            json!({ "logGroupName": CONSUMED_GROUP, "logStreamName": CONSUMED_STREAM }),
        ),
        (
            "the ingest",
            "PutLogEvents",
            json!({
                "logGroupName": CONSUMED_GROUP,
                "logStreamName": CONSUMED_STREAM,
                "logEvents": [{ "timestamp": now_ms(), "message": line }],
            }),
        ),
        (
            "the event reader",
            "GetLogEvents",
            json!({ "logGroupName": CONSUMED_GROUP, "logStreamName": CONSUMED_STREAM }),
        ),
    ] {
        let (status, body) = emulator.logs(operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a group the service no longer holds, got \
             {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            code(&body)
        );
    }
}
