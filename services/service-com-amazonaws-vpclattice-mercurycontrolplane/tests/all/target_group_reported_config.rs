// SPDX-License-Identifier: CC0-1.0

//! The target-group configuration a response REPORTS: the values the service applies when the
//! create does not state them.
//!
//! RULE: a target group's configuration is reported with every value the service applied to it,
//! not just the ones the request stated — and which of them a target group has follows its
//! TYPE:
//!
//! * `healthCheck` — a type that health-checks its targets is created with a health check,
//!   whatever the request said, so the whole block is reported with the default of every
//!   member the service applies one for; a type health checks are not used for
//!   (`HealthCheckConfig`'s own documentation: "aren't used for target groups of type
//!   `LAMBDA` or `ALB`") reports none.
//! * `ipAddressType` — the address family the targets are reached over, which
//!   `TargetGroupSummary`'s own `ipAddressType` documents for a target group generally
//!   ("This is an optional parameter. If not specified, the default is `IPV4`"), so every type
//!   whose targets are reached at an address reports it; a `LAMBDA` target group's targets are
//!   functions this service invokes rather than addresses it dials, so it reports none.
//! * `dynamicSni` — the flag the live wire carries beside the modelled members, reported for
//!   the same types, and off: nothing in this model's creates or updates can ask for it.
//!
//! Every value is read back out of the stored record, so the create's answer and every later
//! read report the same configuration.
//!
//! The rows differ along what the rule generalises over: the target group's TYPE (the whole
//! modelled catalog — `smithy_query(query="shape",shape="TargetGroupType")`), and whether the
//! create states a health check, states part of one, or states none at all.

use crate::resource_not_found_messages::{absent_id, assert_not_found};
use crate::target_groups::{create_target_group, default_health_check, get_target_group, A_VPC};
use crate::vpclattice_service_slice::{as_label, message_of, Answer, Lattice};

/// One row: the create to send, and which of the three applied values its type must report.
struct Row {
    case: &'static str,
    request: serde_json::Value,
    /// The health check the answer must report, or `None` for a type that uses none.
    health_check: Option<serde_json::Value>,
    /// The address family the answer must report, or `None` for a type reached at no address.
    ip_address_type: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "IP, no health check stated",
            request: serde_json::json!({
                "name": "reported-ip",
                "type": "IP",
                "config": { "protocol": "HTTP", "vpcIdentifier": A_VPC },
            }),
            health_check: Some(default_health_check()),
            ip_address_type: Some("IPV4"),
        },
        Row {
            case: "IP, the other address family stated",
            request: serde_json::json!({
                "name": "reported-ip-v6",
                "type": "IP",
                "config": {
                    "protocol": "HTTP",
                    "vpcIdentifier": A_VPC,
                    "ipAddressType": "IPV6",
                },
            }),
            health_check: Some(default_health_check()),
            ip_address_type: Some("IPV6"),
        },
        Row {
            case: "INSTANCE, no health check stated",
            request: serde_json::json!({
                "name": "reported-instance",
                "type": "INSTANCE",
                "config": { "protocol": "HTTPS", "port": 8443, "vpcIdentifier": A_VPC },
            }),
            health_check: Some(default_health_check()),
            ip_address_type: Some("IPV4"),
        },
        Row {
            case: "INSTANCE, a health check stating only that it is off",
            request: serde_json::json!({
                "name": "reported-instance-off",
                "type": "INSTANCE",
                "config": {
                    "protocol": "HTTP",
                    "vpcIdentifier": A_VPC,
                    "healthCheck": { "enabled": false },
                },
            }),
            // What the request stated is kept; every other member takes the applied default.
            health_check: Some({
                let mut check = default_health_check();
                check["enabled"] = serde_json::json!(false);
                check
            }),
            ip_address_type: Some("IPV4"),
        },
        Row {
            case: "ALB, which health checks are not used for",
            request: serde_json::json!({
                "name": "reported-alb",
                "type": "ALB",
                "config": { "protocol": "HTTP", "port": 80, "vpcIdentifier": A_VPC },
            }),
            health_check: None,
            ip_address_type: Some("IPV4"),
        },
        Row {
            case: "LAMBDA, whose targets are reached at no address",
            request: serde_json::json!({ "name": "reported-lambda", "type": "LAMBDA" }),
            health_check: None,
            ip_address_type: None,
        },
    ]
}

/// What one answer reports for the three applied values, as (healthCheck, ipAddressType,
/// dynamicSni).
fn reported(answer: &Answer) -> (Option<serde_json::Value>, Option<String>, Option<bool>) {
    let config = &answer.body["config"];
    (
        config.get("healthCheck").cloned(),
        config
            .get("ipAddressType")
            .and_then(|value| value.as_str())
            .map(ToString::to_string),
        config.get("dynamicSni").and_then(|value| value.as_bool()),
    )
}

#[tokio::test]
async fn a_target_group_reports_the_configuration_the_service_applied_to_it() {
    for row in rows() {
        let lattice = Lattice::new();
        let case = row.case;
        let created = create_target_group(&lattice, row.request.clone()).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201, got {} / {}",
            created.status, created.body
        );

        // The flag is reported for exactly the types that are reached at an address.
        let expected = (
            row.health_check.clone(),
            row.ip_address_type.map(ToString::to_string),
            row.ip_address_type.map(|_| false),
        );
        assert_eq!(
            reported(&created),
            expected,
            "case {case:?}: expected the applied configuration on the create's answer, got {}",
            created.body
        );

        // And every later read reports the same thing, by either identifier form, because it
        // is read back out of the stored record rather than rebuilt from the request.
        for identifier in [
            created.str_field("id"),
            as_label(&created.str_field("arn")),
        ] {
            let read = get_target_group(&lattice, &identifier).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected the read by {identifier:?} to answer 200, got {} / {}",
                read.status, read.body
            );
            assert_eq!(
                reported(&read),
                expected,
                "case {case:?}: expected the read by {identifier:?} to report the applied \
                 configuration, got {}",
                read.body
            );
        }
    }
}

/// `PATCH /targetgroups/{targetGroupIdentifier}`.
async fn update_target_group(
    lattice: &Lattice,
    identifier: &str,
    health_check: serde_json::Value,
) -> Answer {
    lattice
        .call(
            "PATCH",
            &format!("/targetgroups/{}", as_label(identifier)),
            Some(serde_json::json!({ "healthCheck": health_check })),
        )
        .await
}

/// A target group of `group_type` that must be created, answering its id.
async fn a_target_group(lattice: &Lattice, name: &str, group_type: &str) -> String {
    let config = match group_type {
        "LAMBDA" => serde_json::json!({}),
        _ => serde_json::json!({ "protocol": "HTTP", "vpcIdentifier": A_VPC }),
    };
    let mut request = serde_json::json!({ "name": name, "type": group_type });
    if group_type != "LAMBDA" {
        request["config"] = config;
    }
    let created = create_target_group(lattice, request).await;
    assert_eq!(
        created.status, 201,
        "the fixture {group_type} target group must be created, got {} / {}",
        created.status, created.body
    );
    created.str_field("id")
}

/// RULE: `UpdateTargetGroup` REPLACES the health check of a target group that uses one with
/// the one the request states, filling in every value the service applies for a member the
/// request leaves out, and the answer and every later read report that same configuration.
/// The rows differ along how much of the health check the update states.
#[tokio::test]
async fn updating_the_health_check_persists_it_and_every_read_reports_it() {
    // (case, the target group's type, the health check the update states, what must be
    // reported afterwards)
    let rows: Vec<(&str, &str, serde_json::Value, serde_json::Value)> = vec![
        (
            "only the path, on an IP target group",
            "IP",
            serde_json::json!({ "path": "/healthz" }),
            {
                let mut expected = default_health_check();
                expected["path"] = serde_json::json!("/healthz");
                expected
            },
        ),
        (
            "the empty path its @length admits, which names no URI to probe",
            "INSTANCE",
            serde_json::json!({ "path": "" }),
            default_health_check(),
        ),
        (
            "every member, each at a value the documented ranges admit",
            "IP",
            serde_json::json!({
                "enabled": false,
                "protocol": "HTTPS",
                "protocolVersion": "HTTP2",
                "port": 8443,
                "path": "/deep/probe?query=1",
                "healthCheckIntervalSeconds": 300,
                "healthCheckTimeoutSeconds": 120,
                "healthyThresholdCount": 10,
                "unhealthyThresholdCount": 10,
                "matcher": { "httpCode": "200-299" },
            }),
            serde_json::json!({
                "enabled": false,
                "protocol": "HTTPS",
                "protocolVersion": "HTTP2",
                "port": 8443,
                "path": "/deep/probe?query=1",
                "healthCheckIntervalSeconds": 300,
                "healthCheckTimeoutSeconds": 120,
                "healthyThresholdCount": 10,
                "unhealthyThresholdCount": 10,
                "matcher": { "httpCode": "200-299" },
            }),
        ),
        (
            "nothing at all, which leaves the applied defaults",
            "INSTANCE",
            serde_json::json!({}),
            default_health_check(),
        ),
    ];

    for (index, (case, group_type, stated, expected)) in rows.into_iter().enumerate() {
        let lattice = Lattice::new();
        let id = a_target_group(&lattice, &format!("updated-tg-{index}"), group_type).await;
        let updated = update_target_group(&lattice, &id, stated).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected the update to answer 200, got {} / {}",
            updated.status, updated.body
        );
        assert_eq!(
            (
                updated.body["id"].as_str(),
                updated.body["type"].as_str(),
                updated.body["config"]["healthCheck"].clone(),
            ),
            (Some(id.as_str()), Some(group_type), expected.clone()),
            "case {case:?}: expected the updated target group's own record, got {}",
            updated.body
        );

        let read = get_target_group(&lattice, &id).await;
        assert_eq!(
            (read.status, read.body["config"]["healthCheck"].clone()),
            (200, expected),
            "case {case:?}: expected the read to report the persisted health check, got {} / {}",
            read.status,
            read.body
        );
    }
}

/// The update's refusals: a target group whose type uses no health check at all, and an
/// identifier naming no target group.
#[tokio::test]
async fn updating_a_health_check_is_refused_where_the_target_group_uses_none() {
    let lattice = Lattice::new();
    for group_type in ["ALB", "LAMBDA"] {
        let id = a_target_group(
            &lattice,
            &format!("unhealth-checked-{}", group_type.to_lowercase()),
            group_type,
        )
        .await;
        let refused = update_target_group(&lattice, &id, serde_json::json!({ "path": "/" })).await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {group_type}: expected the 400 for a type that uses no health check, got {} / {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            message_of(group_type, &refused),
            format!("healthCheck is not supported for target group type {group_type}."),
            "case {group_type}: expected the unsupported-member sentence, got {}",
            refused.body
        );
    }

    let absent = absent_id("tg-", "a1b2c3d4e5");
    let answered = update_target_group(&lattice, &absent, serde_json::json!({ "path": "/" })).await;
    assert_not_found(&answered, "an absent target group", "TargetGroup", &absent);
}
