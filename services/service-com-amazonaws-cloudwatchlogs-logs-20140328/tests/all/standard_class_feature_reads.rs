// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the READS of a feature only the Standard log class supports.
//!
//! The rule under test: metric extraction and data protection are features outside the subset
//! the log classes other than Standard support ("the `Standard` log class supports all
//! CloudWatch Logs features", `CreateLogGroup$logGroupClass`), and such a feature is
//! unavailable on a group of another class AS A WHOLE — so the operation that REPORTS it for
//! such a group is refused exactly as the operation that configures it is, with HTTP 400,
//! `ValidationException` and the one fixed sentence the service answers that class with, while
//! the same read over a Standard class group is served.
//!
//! What the rule does NOT reach: a read that names NO log group. `DescribeMetricFilters` also
//! enumerates across the account ("if you specify logGroupName, the prefix is used"), and such a
//! request names no group whose class could refuse it, so it reports the filters the account
//! holds whatever class the groups holding them are in.
//!
//! The rows span what the rule generalises over: which class the group was created in (every
//! value of the model's `LogGroupClass`, plus the default a create naming none gets), which
//! feature the read asks for, and — for the metric filter read — which of its request forms is
//! used (the group-scoped read, the group-scoped read narrowed by a filter name prefix, and the
//! account-wide enumeration that names no group).
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a refusal a
//! handler does not actually compute cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;
use crate::log_group_class_features::{
    CLASS_REFUSAL_CODE, CLASS_REFUSAL_MESSAGE, FULL_FEATURE_CLASS, LOG_GROUP_CLASSES,
};

/// The classes under test: the default a create naming none gets, beside every value of the
/// model's `LogGroupClass` enum ([`LOG_GROUP_CLASSES`]).
fn classes() -> Vec<Option<&'static str>> {
    std::iter::once(None)
        .chain(LOG_GROUP_CLASSES.iter().map(|class| Some(*class)))
        .collect()
}

/// Create one log group in `class` (the documented default where it names none) and answer the
/// class the store actually holds for it, read back the way a client reads it.
async fn group_in_class(logs: &Logs, group: &str, class: Option<&str>) -> String {
    let mut create = json!({"logGroupName": group});
    if let Some(class) = class {
        create["logGroupClass"] = json!(class);
    }
    logs.ok("CreateLogGroup", &create).await;
    logs.describe_group(group)
        .await
        .and_then(|reported| {
            reported
                .get("logGroupClass")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| panic!("case {group}: the group reports the class it holds"))
}

/// Assert `operation` over `body` is refused with the class's code and its one fixed sentence.
async fn assert_class_refusal(logs: &Logs, case: &str, operation: &str, body: &Value) {
    let (code, message) = logs.refusal(operation, body).await;
    assert_eq!(
        code, CLASS_REFUSAL_CODE,
        "case {case:?} ({operation}): expected {CLASS_REFUSAL_CODE}, got {code} ({message})"
    );
    assert_eq!(
        message, CLASS_REFUSAL_MESSAGE,
        "case {case:?} ({operation}): expected {CLASS_REFUSAL_MESSAGE:?}, got {message:?}"
    );
}

/// RULE: the read of a log group's metric filters is refused on a group whose class does not
/// support metric extraction — in every group-scoped form of the request — while the same read
/// over a Standard class group is served.
#[tokio::test]
async fn a_metric_filter_read_is_served_only_for_a_class_that_supports_it() {
    for class in classes() {
        let logs = Logs::new();
        let group = format!("/class-read/mf-{}", class.unwrap_or("default").to_lowercase());
        let held = group_in_class(&logs, &group, class).await;
        let case = format!("the metric filter read over a {held} class group");

        // The group-scoped read, and the same read narrowed by a filter name prefix: both name
        // the group, so both are decided by its class.
        let scoped: Vec<(&str, Value)> = vec![
            ("the group-scoped read", json!({"logGroupName": &group})),
            (
                "the group-scoped read with a prefix",
                json!({"logGroupName": &group, "filterNamePrefix": "any"}),
            ),
        ];
        for (form, body) in scoped {
            if held == FULL_FEATURE_CLASS {
                let page = logs.ok("DescribeMetricFilters", &body).await;
                assert_eq!(
                    page["metricFilters"].as_array().map(Vec::len),
                    Some(0),
                    "case {case:?} ({form}): the class that supports the feature is served an \
                     empty page, got {page}"
                );
                continue;
            }
            assert_class_refusal(
                &logs,
                &format!("{case} / {form}"),
                "DescribeMetricFilters",
                &body,
            )
            .await;
        }

        // The enumeration that names no log group names nothing whose class could refuse it, so
        // it is served for every class.
        let page = logs
            .ok("DescribeMetricFilters", &json!({"filterNamePrefix": "any"}))
            .await;
        assert_eq!(
            page["metricFilters"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: the account-wide enumeration names no group, so it is served, got \
             {page}"
        );
    }
}

/// RULE: the read of a log group's data protection policy is refused on a group whose class does
/// not support data protection, while the same read over a Standard class group is served — and
/// answers the group's policy once one is put.
#[tokio::test]
async fn a_data_protection_read_is_served_only_for_a_class_that_supports_it() {
    // One identifier ARN of the published managed set, so the document the Standard row puts is
    // one the service accepts. Source: the identifier ARNs "Types of data that you can mask"
    // lists, which `PutDataProtectionPolicy$policyDocument` links to.
    let identifiers = json!(["arn:aws:dataprotection::aws:data-identifier/EmailAddress"]);
    let document = json!({
        "Name": "class-read-policy",
        "Version": "2021-06-01",
        "Statement": [
            {
                "Sid": "audit",
                "DataIdentifier": identifiers,
                "Operation": {"Audit": {"FindingsDestination": {}}},
            },
            {
                "Sid": "mask",
                "DataIdentifier": identifiers,
                "Operation": {"Deidentify": {"MaskConfig": {}}},
            },
        ],
    })
    .to_string();

    for class in classes() {
        let logs = Logs::new();
        let group = format!(
            "/class-read/dpp-{}",
            class.unwrap_or("default").to_lowercase()
        );
        let held = group_in_class(&logs, &group, class).await;
        let case = format!("the data protection read over a {held} class group");
        let read = json!({"logGroupIdentifier": &group});

        if held == FULL_FEATURE_CLASS {
            // The class that supports the feature answers the read: with none of the output's
            // members while the group holds no policy, and with the document once it holds one.
            let before = logs.ok("GetDataProtectionPolicy", &read).await;
            assert_eq!(
                before.get("policyDocument"),
                None,
                "case {case:?}: a group holding no policy reports none, got {before}"
            );
            logs.ok(
                "PutDataProtectionPolicy",
                &json!({"logGroupIdentifier": &group, "policyDocument": &document}),
            )
            .await;
            let after = logs.ok("GetDataProtectionPolicy", &read).await;
            assert_eq!(
                after.get("policyDocument").and_then(Value::as_str),
                Some(document.as_str()),
                "case {case:?}: the stored policy reads back, got {after}"
            );
            continue;
        }

        assert_class_refusal(&logs, &case, "GetDataProtectionPolicy", &read).await;
        // The ARN form of the identifier names the same group, so it is refused the same way:
        // what decides the read is the group's class and not how the request spelled it.
        let (_name_arn, arn) = logs.group_arns(&group).await;
        assert_class_refusal(
            &logs,
            &format!("{case} (by ARN)"),
            "GetDataProtectionPolicy",
            &json!({"logGroupIdentifier": arn}),
        )
        .await;
    }
}
