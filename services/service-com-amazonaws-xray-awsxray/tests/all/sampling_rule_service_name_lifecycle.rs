// SPDX-License-Identifier: CC0-1.0

//! The WHOLE lifecycle of a sampling rule whose service-name matcher is longer
//! than the maximum the model declares for it.
//!
//! The rule: the `@length` maximum of a sampling rule's `ServiceName` matcher is a
//! documentation bound rather than a wire requirement, so a value past it is
//! served wherever that member travels — in the create document and in the update
//! document — and the rule it belongs to lives the same life as any other, being
//! created, listed, updated and deleted while the submitted name is stored and
//! echoed verbatim at every step. Every OTHER requirement of the same requests is
//! applied exactly as before.
//!
//! `sampling_rule_matcher_lengths.rs` pins which bounds are applied and which one
//! is not, on the create path. This suite pins what follows from the one that is
//! not: the rule exists, so the UPDATE and the DELETE of it answer their own
//! records rather than refusing a rule that was never stored.
//!
//! The rows differ along what the rule generalises over: how far past the declared
//! maximum the name reaches (one character, a few, a whole bound's worth, several
//! bounds' worth), whether the update document restates that member (omits it,
//! restates the same over-long name, replaces it with a longer one), and which
//! identifier the delete names the rule by (`RuleName`, `RuleARN`).

use serde_json::{json, Value};

use super::xray_wire::{recorded_sampling_rule, Xray};

/// The `@length` maximum the model declares for the service-name matcher
/// (`smithy_query(query="shape",shape="SamplingRule,SamplingRuleUpdate")` gives
/// `ServiceName` `@length` 0..64).
const SERVICE_NAME_MAX: usize = 64;

/// The `FixedRate` the rule is created with, and the one the update moves it to:
/// two values inside `FixedRate`'s declared `@range` 0..1, so what the update
/// changes is the rule's configuration and nothing else.
const CREATED_FIXED_RATE: f64 = 0.2;
const UPDATED_FIXED_RATE: f64 = 0.35;

/// What the update document says about the service-name matcher.
#[derive(Clone, Copy, Debug)]
enum Restated {
    /// The update omits the member, so the stored name is left alone.
    Omitted,
    /// The update carries a service name of this many characters, which becomes
    /// the stored name.
    AtLength(usize),
}

/// How the delete names the rule.
#[derive(Clone, Copy, Debug)]
enum DeletedBy {
    Name,
    Arn,
}

/// One lifecycle: a rule whose service name is `SERVICE_NAME_MAX + overshoot`
/// characters long, updated and then deleted.
struct Row {
    case: &'static str,
    /// The rule's name on the wire, inside `RuleName`'s declared maximum of 32.
    rule_name: &'static str,
    /// How far past the declared maximum the created rule's service name reaches.
    overshoot: usize,
    restated: Restated,
    deleted_by: DeletedBy,
}

const ROWS: &[Row] = &[
    Row {
        case: "one character past the maximum, the update leaving the name alone",
        rule_name: "svcname-lifecycle-1",
        overshoot: 1,
        restated: Restated::Omitted,
        deleted_by: DeletedBy::Name,
    },
    Row {
        case: "a few characters past the maximum, the update restating the same name",
        rule_name: "svcname-lifecycle-4",
        overshoot: 4,
        restated: Restated::AtLength(SERVICE_NAME_MAX + 4),
        deleted_by: DeletedBy::Name,
    },
    Row {
        case: "a whole bound past the maximum, the update replacing it with a longer name",
        rule_name: "svcname-lifecycle-64",
        overshoot: SERVICE_NAME_MAX,
        restated: Restated::AtLength(SERVICE_NAME_MAX * 3),
        deleted_by: DeletedBy::Arn,
    },
    Row {
        case: "several bounds past the maximum, deleted by the ARN the create minted",
        rule_name: "svcname-lifecycle-300",
        overshoot: 300,
        restated: Restated::Omitted,
        deleted_by: DeletedBy::Arn,
    },
];

/// A service name exactly `length` characters long: a readable opening padded out
/// with a character the member admits. The opening and the filler are both ASCII,
/// so a byte is a character here.
fn service_name(length: usize) -> String {
    let mut value = "svcname-bound-".to_string();
    value.truncate(length);
    while value.len() < length {
        value.push('n');
    }
    value
}

/// The `SamplingRule` document of a create, every matcher but the service name
/// wildcarded.
fn create_body(rule_name: &str, service_name: &str) -> Value {
    json!({
        "SamplingRule": {
            "RuleName": rule_name,
            "ResourceARN": "*",
            "Priority": 9627,
            "FixedRate": CREATED_FIXED_RATE,
            "ReservoirSize": 0,
            "ServiceName": service_name,
            "ServiceType": "*",
            "Host": "*",
            "HTTPMethod": "GET",
            "URLPath": "/limits/*",
            // The model documents the sampling rule format as `1`.
            "Version": 1,
        }
    })
}

/// A member of a rule document, as a string.
fn member(rule: &Value, name: &str) -> Option<String> {
    rule.get(name).and_then(Value::as_str).map(str::to_string)
}

#[tokio::test]
async fn a_rule_named_past_the_service_name_maximum_is_created_updated_and_deleted() {
    let xray = Xray::new();

    for row in ROWS {
        let case = row.case;
        let submitted = service_name(SERVICE_NAME_MAX + row.overshoot);
        assert!(
            submitted.chars().count() > SERVICE_NAME_MAX,
            "case {case:?}: the submitted name has to be past the declared maximum, \
             got {} characters",
            submitted.chars().count()
        );

        // CREATE: served, with the submitted name echoed verbatim.
        let created = xray
            .call("/CreateSamplingRule", &create_body(row.rule_name, &submitted))
            .await;
        assert_eq!(
            (created.status, created.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the create to be served, got {created:?}"
        );
        let rule = recorded_sampling_rule(&created);
        assert_eq!(
            member(&rule, "ServiceName"),
            Some(submitted.clone()),
            "case {case:?}: expected the create to echo {submitted:?}, got {rule:?}"
        );
        let rule_arn = member(&rule, "RuleARN").unwrap_or_else(|| {
            panic!("case {case:?}: expected the created record to carry a RuleARN, got {rule:?}")
        });
        let created_at = created
            .get("SamplingRuleRecord")
            .get("CreatedAt")
            .and_then(Value::as_f64);
        assert!(
            created_at.is_some(),
            "case {case:?}: expected the created record to carry a CreatedAt, got {created:?}"
        );

        // The created rule is really stored: the reader every X-Ray SDK polls
        // reports it with the same name.
        let listed = xray.listed_sampling_rule(row.rule_name).await;
        assert_eq!(
            member(&listed, "ServiceName"),
            Some(submitted.clone()),
            "case {case:?}: expected the listed rule to carry {submitted:?}, got {listed:?}"
        );

        // UPDATE: served, the changed member applied and the service name either
        // left alone or taken from this document — past the bound either way.
        let mut update = json!({
            "RuleName": row.rule_name,
            "FixedRate": UPDATED_FIXED_RATE,
        });
        let expected_name = match row.restated {
            Restated::Omitted => submitted.clone(),
            Restated::AtLength(length) => {
                let restated = service_name(length);
                update["ServiceName"] = json!(restated);
                restated
            }
        };
        let updated = xray
            .call(
                "/UpdateSamplingRule",
                &json!({ "SamplingRuleUpdate": update }),
            )
            .await;
        assert_eq!(
            (updated.status, updated.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the update to be served, got {updated:?}"
        );
        let rule = recorded_sampling_rule(&updated);
        assert_eq!(
            member(&rule, "ServiceName"),
            Some(expected_name.clone()),
            "case {case:?}: expected the updated rule to carry {expected_name:?}, got {rule:?}"
        );
        assert_eq!(
            rule.get("FixedRate").and_then(Value::as_f64),
            Some(UPDATED_FIXED_RATE),
            "case {case:?}: expected the update to apply FixedRate {UPDATED_FIXED_RATE}, \
             got {rule:?}"
        );
        assert_eq!(
            updated
                .get("SamplingRuleRecord")
                .get("CreatedAt")
                .and_then(Value::as_f64),
            created_at,
            "case {case:?}: expected the update to leave CreatedAt as it was, got {updated:?}"
        );

        // The update is a write the store really took.
        let listed = xray.listed_sampling_rule(row.rule_name).await;
        assert_eq!(
            (
                member(&listed, "ServiceName"),
                listed.get("FixedRate").and_then(Value::as_f64)
            ),
            (Some(expected_name.clone()), Some(UPDATED_FIXED_RATE)),
            "case {case:?}: expected the listed rule to carry the update, got {listed:?}"
        );

        // DELETE: served, answering the removed rule's own record.
        let addressed = match row.deleted_by {
            DeletedBy::Name => json!({ "RuleName": row.rule_name }),
            DeletedBy::Arn => json!({ "RuleARN": rule_arn }),
        };
        let deleted = xray.call("/DeleteSamplingRule", &addressed).await;
        assert_eq!(
            (deleted.status, deleted.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the delete to be served, got {deleted:?}"
        );
        let rule = recorded_sampling_rule(&deleted);
        assert_eq!(
            (
                member(&rule, "ServiceName"),
                rule.get("FixedRate").and_then(Value::as_f64)
            ),
            (Some(expected_name.clone()), Some(UPDATED_FIXED_RATE)),
            "case {case:?}: expected the deleted record to carry the updated rule, got {rule:?}"
        );

        // And the rule is gone: the listing no longer reports it and a second
        // delete of it is refused as a rule the store does not hold.
        assert_eq!(
            xray.listed_sampling_rule(row.rule_name).await,
            Value::Null,
            "case {case:?}: expected the deleted rule to be gone from the listing"
        );
        let again = xray.call("/DeleteSamplingRule", &addressed).await;
        assert_eq!(
            (again.status, again.error_type.as_deref()),
            (400, Some("InvalidRequestException")),
            "case {case:?}: expected a second delete to be refused, got {again:?}"
        );
    }
}

#[tokio::test]
async fn an_over_long_service_name_does_not_excuse_the_other_bounds_of_the_same_update() {
    // The exception is the one member's maximum: an update carrying an over-long
    // service name BESIDE a member outside its own requirement is refused, and the
    // stored rule keeps the values it had.
    let xray = Xray::new();

    let rule_name = "svcname-other-bounds";
    let submitted = service_name(SERVICE_NAME_MAX + 8);
    let created = xray
        .call("/CreateSamplingRule", &create_body(rule_name, &submitted))
        .await;
    assert_eq!(
        (created.status, created.error_type.as_deref()),
        (200, None),
        "expected the create to be served, got {created:?}"
    );

    // (what the update breaks beside the over-long service name, and the status
    // and error the broken requirement is answered with)
    let rows: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a fixed rate outside its declared range",
            json!({ "FixedRate": 1.5 }),
            400,
            "InvalidRequestException",
        ),
        (
            "a priority outside its declared range",
            json!({ "Priority": 10_000 }),
            400,
            "InvalidRequestException",
        ),
        (
            "a reservoir size under its declared minimum",
            json!({ "ReservoirSize": -1 }),
            400,
            "InvalidRequestException",
        ),
        (
            "a host past its own declared maximum",
            json!({ "Host": "h".repeat(65) }),
            400,
            "ValidationException",
        ),
        (
            "an attribute value past its own declared maximum",
            json!({ "Attributes": { "channel": "a".repeat(33) } }),
            400,
            "ValidationException",
        ),
    ];

    for (case, broken, status, error) in rows {
        let mut update = json!({
            "RuleName": rule_name,
            "ServiceName": submitted,
            "FixedRate": UPDATED_FIXED_RATE,
        });
        for (name, value) in broken.as_object().expect("each row states an object") {
            update[name] = value.clone();
        }
        let refused = xray
            .call(
                "/UpdateSamplingRule",
                &json!({ "SamplingRuleUpdate": update }),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (status, Some(error)),
            "case {case:?}: expected {status} {error}, got {refused:?}"
        );
    }

    // Nothing above was written: the rule still carries what the create stored.
    let listed = xray.listed_sampling_rule(rule_name).await;
    assert_eq!(
        (
            member(&listed, "ServiceName"),
            listed.get("FixedRate").and_then(Value::as_f64),
            member(&listed, "Host")
        ),
        (Some(submitted), Some(CREATED_FIXED_RATE), Some("*".to_string())),
        "expected the refused updates to leave the stored rule alone, got {listed:?}"
    );
}
