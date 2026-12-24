// SPDX-License-Identifier: CC0-1.0

//! `AWS::AppConfig::DeploymentStrategy`, as Cloud Control API provisions it.
//!
//! RULE: a resource of a type an AWS service OWNS is created in THAT service's own store, under
//! the identifier that service mints for it, so a resource created through this API is one the
//! owning service's own read resolves and one another resource of that service may name.
//!
//! A deployment strategy is the rollout schedule a deployment follows:
//! `appconfig:CreateDeploymentStrategy` makes one and assigns the `Id` every
//! `DeploymentStrategyId` member of that service takes, which is why the identifier Cloud
//! Control API reports is the one that service minted rather than the name the model stated.
//!
//! The rows differ along what the rule generalises over: which members the create states (the
//! two the schema requires alone, a description, a growth type, a bake time, tags, the bounds
//! the model admits), and which read answers for the strategy afterwards — this API's own and
//! the owning service's own.
//!
//! [`crate::appconfig_estate_through_cloud_control`] is the suite about the rollout such a
//! strategy paces, which is where the handle this one reports is NAMED by another resource.

use serde_json::{json, Value};

use super::emulator::{text, Emulator};

/// The type under test.
const STRATEGY: &str = "AWS::AppConfig::DeploymentStrategy";

/// The form an id AWS AppConfig mints takes: "4 to 7 lowercase alphanumeric characters", the
/// `Id` pattern that service's own model publishes (`^[a-z0-9]{4,7}$`).
fn is_minted_id(identifier: &str) -> bool {
    (4..=7).contains(&identifier.chars().count())
        && identifier
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

#[tokio::test]
async fn a_strategy_answers_to_the_id_the_owning_service_minted() {
    let emulator = Emulator::with_appconfig();
    // (case, the desired state, the members the read must report)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "the two members the schema requires alone",
            json!({
                "Name": "cc-strategy-plain",
                "DeploymentDurationInMinutes": 0,
                "GrowthFactor": 100,
            }),
            // The members the owning service fills in for a create that states neither: the
            // flat growth all but one of its predefined strategies carry, and no replication.
            json!({
                "FinalBakeTimeInMinutes": 0,
                "GrowthType": "LINEAR",
                "ReplicateTo": "NONE",
            }),
        ),
        (
            "a description and a bake time",
            json!({
                "Name": "cc-strategy-described",
                "Description": "a described schedule",
                "DeploymentDurationInMinutes": 30,
                "FinalBakeTimeInMinutes": 10,
                "GrowthFactor": 25,
            }),
            json!({
                "Description": "a described schedule",
                "DeploymentDurationInMinutes": 30,
                "FinalBakeTimeInMinutes": 10,
                "GrowthType": "LINEAR",
            }),
        ),
        (
            "the other growth type the owning service publishes",
            json!({
                "Name": "cc-strategy-exponential",
                "DeploymentDurationInMinutes": 20,
                "GrowthFactor": 10,
                "GrowthType": "EXPONENTIAL",
                "ReplicateTo": "NONE",
                "Tags": [{ "Key": "team", "Value": "release" }],
            }),
            json!({
                "GrowthType": "EXPONENTIAL",
                "Tags": [{ "Key": "team", "Value": "release" }],
            }),
        ),
        (
            "the largest span and the smallest growth the model admits",
            json!({
                "Name": "cc-strategy-bounds",
                "DeploymentDurationInMinutes": 1440,
                "FinalBakeTimeInMinutes": 1440,
                "GrowthFactor": 1,
            }),
            json!({
                "DeploymentDurationInMinutes": 1440,
                "FinalBakeTimeInMinutes": 1440,
            }),
        ),
    ];

    for (case, desired, reported) in rows {
        let identifier = emulator.provision(STRATEGY, &desired).await;
        assert!(
            is_minted_id(&identifier),
            "case {case:?}: expected the id the owning service mints, got {identifier:?}"
        );

        // This API's own read reports the strategy under that id...
        let model = emulator.properties(STRATEGY, &identifier).await;
        assert_eq!(
            model.get("Id").and_then(Value::as_str),
            Some(identifier.as_str()),
            "case {case:?}: expected the model to carry the minted id, got {model:?}"
        );
        for (property, expected) in reported.as_object().expect("a map of properties") {
            assert_eq!(
                model.get(property),
                Some(expected),
                "case {case:?}: expected the read to report {property} as {expected:?}, got \
                 {:?} in {model:?}",
                model.get(property)
            );
        }

        // ...and so does AWS AppConfig's OWN read, which is what makes the id a handle rather
        // than a label: the strategy this create reported is a record that service holds.
        let held = emulator
            .appconfig_ok("GET", &format!("/deploymentstrategies/{identifier}"), None)
            .await;
        assert_eq!(
            (
                text(&held, "Id"),
                text(&held, "Name"),
                held.get("GrowthFactor").and_then(Value::as_f64),
            ),
            (
                identifier.clone(),
                text(&desired, "Name"),
                desired.get("GrowthFactor").and_then(Value::as_f64),
            ),
            "case {case:?}: expected AWS AppConfig to hold the strategy this create made, got \
             {held:?}"
        );
    }

    // A predefined strategy of that service is one this API resolves too: it is deployable
    // without a create, so a read of it answers the published record. Catalog source: the
    // `AppConfig.*` table `appconfig:ListDeploymentStrategies` publishes, of which this is the
    // first entry.
    let predefined = emulator.properties(STRATEGY, "AppConfig.AllAtOnce").await;
    assert_eq!(
        (
            predefined.get("Id").and_then(Value::as_str),
            predefined.get("GrowthFactor").and_then(Value::as_f64),
            predefined
                .get("FinalBakeTimeInMinutes")
                .and_then(Value::as_i64),
        ),
        (Some("AppConfig.AllAtOnce"), Some(100.0), Some(10)),
        "expected the published record of the predefined strategy, got {predefined:?}"
    );

    // And a reference of the right form that names no strategy resolves to nothing, so the
    // reads above are a lookup's answer rather than a blanket acceptance.
    let (status, body) = emulator.get(STRATEGY, "zzzzzz").await;
    assert_eq!(
        status, 400,
        "a strategy nothing holds must not resolve, got {status} with body {body:?}"
    );
}
