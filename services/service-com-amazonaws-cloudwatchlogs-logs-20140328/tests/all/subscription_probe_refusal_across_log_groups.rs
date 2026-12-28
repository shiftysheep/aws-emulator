// SPDX-License-Identifier: CC0-1.0

//! WHICH LOG GROUP a subscription filter is configured on, and what that moves in the refusal
//! `PutSubscriptionFilter` answers when the test record it writes to the destination cannot be put
//! under the delivery role the configuration names — end to end on the router this target already
//! assembles ([`crate::subscription_fan_out::Emulator::with_iam`]: CloudWatch Logs beside Kinesis
//! and IAM on one engine), so the permissions read are the ones IAM holds and the destination is
//! the stream Kinesis holds.
//!
//! RULE: the put validates the wiring it configures by writing one test record to the destination
//! under the role the configuration names, and the LOG GROUP it configures the filter on is not
//! part of that decision — a group is the source of the events a filter forwards, not a party to
//! the write. So a configuration whose test record nothing in force allows is refused the same way
//! on EVERY log group: `InvalidParameterException` at HTTP 400, carrying this service's own fixed
//! sentence for the kind of stream the destination names, with no filter stored; and the identical
//! put on that same group is served, and reads back, once the role's own documents allow the write.
//! Nothing of the request is interpolated into the refusal, the log group's own name included.
//!
//! The rows differ along what the rule generalises over: how the log group is NAMED — a group a
//! function's logs are vended into, a group another service vends into under a deeper path, a group
//! of no path at all, one spelling the remaining characters the name constraint allows, and one at
//! the longest that constraint admits.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::statement;
use crate::delivery_role_trust_spellings::trust;
use crate::harness::{error_code, REGION};
use crate::subscription_fan_out::{stream_arn, Emulator, LOGS_TARGET_PREFIX};
use crate::subscription_filter_delivery_test_sentence::{
    role_arn, DELIVERY_ACTION, FIXED_SENTENCE, INVALID_PARAMETER, SERVICE_PRINCIPAL,
};

/// The destination every put here names: one data stream, ready throughout, so no answer below can
/// be explained by the state of the stream.
const STREAM: &str = "probe-group-sink";

/// The delivery role every put here names: one role, which holds no identity-based policy at all
/// until the grant below is written to it.
const ROLE: &str = "CWLtoKinesis-group-kinds";

/// The filter name every put configures on its own group.
const FILTER: &str = "group-kind-filter";

/// The longest log group name the service admits, built from the characters its name constraint
/// allows. Source: `PutSubscriptionFilter$logGroupName` — length 1-512, pattern
/// `^[\.\-_/#A-Za-z0-9]+$`.
const LONGEST_GROUP_NAME: usize = 512;

/// One row: what it varies, and the log group it configures the filter on.
struct Row {
    case: &'static str,
    group: String,
}

/// The table of log group names, spanning how a group comes to exist and how it is spelled.
fn rows() -> Vec<Row> {
    vec![
        // The recorded case: the group a Lambda function's own logs are vended into.
        Row {
            case: "a function's own vended log group",
            group: "/aws/lambda/orders-api".to_string(),
        },
        Row {
            case: "another service's vended log group, under a deeper path",
            group: "/aws/ecs/containerinsights/orders/performance".to_string(),
        },
        Row {
            case: "a group named with no path at all",
            group: "orders-api-logs".to_string(),
        },
        // The remaining characters the name constraint allows: a dot, an underscore and a hash.
        Row {
            case: "a group spelling the other characters the name constraint allows",
            group: "Orders.api_logs#2024-v1".to_string(),
        },
        Row {
            case: "a group named at the longest the name constraint admits",
            group: longest_group_name(),
        },
    ]
}

/// A group name of exactly [`LONGEST_GROUP_NAME`] characters, all of them ones the name constraint
/// allows.
fn longest_group_name() -> String {
    let prefix = "/aws/lambda/";
    format!(
        "{prefix}{}",
        "g".repeat(LONGEST_GROUP_NAME - prefix.chars().count())
    )
}

/// The request every row makes, differing only in the group it is made for.
fn put(group: &str) -> Value {
    json!({
        "logGroupName": group,
        "filterName": FILTER,
        "filterPattern": "",
        "destinationArn": stream_arn(STREAM),
        "roleArn": role_arn(ROLE),
    })
}

/// RULE: the log group a filter is configured on is no part of the delivery probe's decision — the
/// refusal a test record nothing in force allows earns is the same fixed sentence on every log
/// group, with no filter stored and nothing of the request (the group's own name included)
/// interpolated into the message, and the identical put on that same group is served and reads back
/// once the delivery role's documents allow the write.
#[tokio::test]
async fn the_log_group_moves_neither_the_probe_refusal_nor_its_wording() {
    let aws = Emulator::with_iam();
    let table = rows();
    let setup = "the delivery role and stream every row's put names";

    aws.usable_stream(setup, STREAM).await;
    aws.iam(
        setup,
        "CreateRole",
        &[
            ("RoleName", ROLE.to_string()),
            (
                "AssumeRolePolicyDocument",
                trust(
                    "Allow",
                    "sts:AssumeRole",
                    &format!("\"{SERVICE_PRINCIPAL}\""),
                    "",
                ),
            ),
        ],
    )
    .await;
    for row in &table {
        aws.logs(
            row.case,
            "CreateLogGroup",
            &json!({"logGroupName": &row.group}),
        )
        .await;
    }

    // One: the role holds no identity-based policy, so nothing in force allows the test record's
    // write — whichever group the filter is configured on.
    for row in &table {
        let case = row.case;
        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &put(&row.group),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                answered["message"].as_str().unwrap_or_default()
            ),
            (400, INVALID_PARAMETER, FIXED_SENTENCE),
            "case {case:?}: expected (400, {INVALID_PARAMETER}, {FIXED_SENTENCE:?}), got {status} \
             {answered}"
        );
        let message = answered["message"].as_str().unwrap_or_default().to_string();
        let destination = stream_arn(STREAM);
        let withheld = [
            row.group.as_str(),
            ROLE,
            engine::emulator_account_id(),
            DELIVERY_ACTION,
            destination.as_str(),
            STREAM,
            REGION,
            "assumed-role",
            "is not authorized to perform",
        ];
        for value in withheld {
            assert!(
                !message.contains(value),
                "case {case:?}: the refusal names nothing of the request or of state, but carries \
                 {value:?}: {message:?}"
            );
        }
        let reported = reported_filters(&aws, case, &row.group).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: the refused put stores no filter, got {reported:?}"
        );
    }

    // Two: the role's own document now allows that write, so the identical put on each of those
    // same groups is served and the filter reads back — which is what makes the readings above
    // readings that CAN move.
    aws.iam(
        setup,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE.to_string()),
            ("PolicyName", "writes-the-stream".to_string()),
            (
                "PolicyDocument",
                statement("Allow", DELIVERY_ACTION, &stream_arn(STREAM)),
            ),
        ],
    )
    .await;
    for row in &table {
        let case = row.case;
        let (status, answered) = aws
            .call(
                "logs",
                LOGS_TARGET_PREFIX,
                "PutSubscriptionFilter",
                &put(&row.group),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the granted put is served on this group too, got {status} {answered}"
        );
        let reported = reported_filters(&aws, case, &row.group).await;
        let stored = reported.first().cloned().unwrap_or(Value::Null);
        let destination = stream_arn(STREAM);
        let role = role_arn(ROLE);
        assert_eq!(
            (
                stored["filterName"].as_str(),
                stored["logGroupName"].as_str(),
                stored["destinationArn"].as_str(),
                stored["roleArn"].as_str(),
            ),
            (
                Some(FILTER),
                Some(row.group.as_str()),
                Some(destination.as_str()),
                Some(role.as_str()),
            ),
            "case {case:?}: the served put stores the filter on its own group, got {reported:?}"
        );
    }
}

/// The filters the service reports for `group`.
async fn reported_filters(aws: &Emulator, case: &str, group: &str) -> Vec<Value> {
    let page = aws
        .logs(
            case,
            "DescribeSubscriptionFilters",
            &json!({"logGroupName": group}),
        )
        .await;
    page["subscriptionFilters"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeSubscriptionFilters reports a list, got {page}")
        })
}
