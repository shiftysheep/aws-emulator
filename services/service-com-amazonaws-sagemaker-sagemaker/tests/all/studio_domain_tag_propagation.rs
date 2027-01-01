// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the Studio domain setting a write path either supplies or
//! leaves unset: `TagPropagation`, as `CreateDomain` and `UpdateDomain` set it and
//! `DescribeDomain` reports it.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets. The harness (`Emulator`,
//! `str_field`) is the one `inference_deployment_lifecycle` already defines for this
//! target.
//!
//! The rule under test: a setting of a Studio domain that nothing the service provisions
//! depends on exists only once a write supplied it — `DescribeDomain` reports exactly the
//! value `CreateDomain` or the last `UpdateDomain` set, and omits the member entirely
//! while no write has named one.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator};

/// An execution role inside `RoleArn`'s modelled pattern, for the `DefaultUserSettings`
/// every create must carry.
const EXECUTION_ROLE: &str = "arn:aws:iam::123456789012:role/service-role/StudioRole";

/// How long a poll gives the clock to settle a domain's provisioning. GENEROUS: no case
/// here tests how long provisioning takes.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How often a poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `CreateDomain` request a case sends: the required members plus the VPC placement a
/// SageMaker AI domain's networking must name, and whatever the row says about the setting
/// under test.
fn create_request(domain_name: &str, tag_propagation: Option<&str>) -> Value {
    let mut request = json!({
        "DomainName": domain_name,
        "AuthMode": "IAM",
        "DefaultUserSettings": { "ExecutionRole": EXECUTION_ROLE },
        "VpcId": "vpc-0a1b2c3d",
        "SubnetIds": ["subnet-0a1b2c3d"],
        "Tags": [{ "Key": "team", "Value": "ml" }]
    });
    if let Some(value) = tag_propagation {
        request["TagPropagation"] = json!(value);
    }
    request
}

/// `DescribeDomain` for `domain_id`, which must answer.
async fn described(emulator: &Emulator, case: &str, domain_id: &str) -> Value {
    let (status, read) = emulator
        .call("DescribeDomain", &json!({ "DomainId": domain_id }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeDomain must answer the stored domain, got {status} with {read}"
    );
    read
}

/// `DescribeDomain` for `domain_id` until the clock has settled its provisioning, and
/// answer the reading that reported it in service.
///
/// Waits for the CONDITION, never for a fixed span.
async fn domain_in_service(emulator: &Emulator, case: &str, domain_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = described(emulator, case, domain_id).await;
        if str_field(&read, "Status") == "InService" {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the domain to reach InService, got {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What the reader must report for the member under test: a value, or nothing at all.
fn assert_tag_propagation(case: &str, read: &Value, expected: Option<&str>) {
    let actual = read.get("TagPropagation");
    match expected {
        Some(value) => assert_eq!(
            actual,
            Some(&json!(value)),
            "case {case:?}: expected TagPropagation to read {value:?}, got {read}"
        ),
        None => assert_eq!(
            actual, None,
            "case {case:?}: expected TagPropagation to be absent, got {actual:?} in {read}"
        ),
    }
}

/// RULE: `DescribeDomain` reports `TagPropagation` exactly as the domain's last write set
/// it, and omits the member while no write has set one — a domain created without it holds
/// no value for it, so the member is absent rather than reported as an explicit setting.
#[tokio::test]
async fn tag_propagation_is_reported_only_once_a_write_supplied_it() {
    let emulator = Emulator::new();

    // The rows differ along what the create said about the setting: nothing at all, and
    // each value `TagPropagation`'s catalog declares (`TAG_PROPAGATION_VALUES`, driven in
    // full by `tests/all/studio_domain_registry`).
    let rows: [(&str, Option<&str>); 3] = [
        ("created-without-the-setting", None),
        ("created-with-it-enabled", Some("ENABLED")),
        ("created-with-it-disabled", Some("DISABLED")),
    ];

    for (index, (case, created_with)) in rows.iter().enumerate() {
        let name = format!("tagprop{index}");
        let created = emulator
            .ok("CreateDomain", &create_request(&name, *created_with))
            .await;
        let domain_id = str_field(&created, "DomainId");

        // Straight after the create, while the clock still owes the domain its move into
        // service, and again once it has settled: the setting is the one the create sent
        // for the domain's whole life, and the create resolves none for a request that
        // named none.
        let pending = described(&emulator, case, &domain_id).await;
        assert_tag_propagation(case, &pending, *created_with);
        let settled = domain_in_service(&emulator, case, &domain_id).await;
        assert_tag_propagation(case, &settled, *created_with);

        // An update that carries no `TagPropagation` leaves the setting as it stands,
        // whichever way that is — so a domain that was created without one still has none.
        let touched = emulator
            .ok(
                "UpdateDomain",
                &json!({
                    "DomainId": domain_id,
                    "DefaultUserSettings": { "ExecutionRole": EXECUTION_ROLE }
                }),
            )
            .await;
        assert!(
            touched.get("DomainArn").is_some(),
            "case {case:?}: UpdateDomain must answer the domain's ARN, got {touched}"
        );
        let after_touch = described(&emulator, case, &domain_id).await;
        assert_tag_propagation(case, &after_touch, *created_with);

        // And each value the update names reads back on the next describe, in both
        // directions, whatever the create had said.
        for set_to in ["ENABLED", "DISABLED", "ENABLED"] {
            emulator
                .ok(
                    "UpdateDomain",
                    &json!({ "DomainId": domain_id, "TagPropagation": set_to }),
                )
                .await;
            let read = described(&emulator, case, &domain_id).await;
            assert_tag_propagation(&format!("{case}/set-to-{set_to}"), &read, Some(set_to));
        }
    }
}
