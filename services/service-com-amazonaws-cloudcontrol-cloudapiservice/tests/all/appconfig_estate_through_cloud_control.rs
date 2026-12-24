// SPDX-License-Identifier: CC0-1.0

//! The WHOLE AWS AppConfig estate a rollout needs, built through this API alone.
//!
//! RULE: a resource of a type an AWS service OWNS is created in THAT service's own store, under
//! the identifier that service mints for it, so every handle this API reports is one the owning
//! service's own API takes back — and one another resource of that service may name. A handle
//! reported for a resource no owning service holds is a handle nothing takes back: the next
//! call that names it is refused, so an estate a client builds through this API cannot be built
//! at all.
//!
//! A rollout is where that shows, because it names four resources at once: the application, the
//! environment it goes into, the configuration profile and version it deploys, and the
//! deployment strategy that paces it. Each is created here through `CreateResource`, and the
//! rollout at the end is read back through AWS AppConfig's own API, so the deployment this
//! service reports created is the one that service holds.
//!
//! [`crate::appconfig_deployment_strategy`] is the suite about the strategy itself; this one is
//! about the estate it is part of.

use serde_json::json;

use super::emulator::{text, Emulator};

/// The types the estate is built from.
const APPLICATION: &str = "AWS::AppConfig::Application";
const ENVIRONMENT: &str = "AWS::AppConfig::Environment";
const PROFILE: &str = "AWS::AppConfig::ConfigurationProfile";
const HOSTED_VERSION: &str = "AWS::AppConfig::HostedConfigurationVersion";
const STRATEGY: &str = "AWS::AppConfig::DeploymentStrategy";
const DEPLOYMENT: &str = "AWS::AppConfig::Deployment";

/// The `LocationUri` of a profile whose configuration AWS AppConfig itself hosts.
const HOSTED: &str = "hosted";

/// The media type the configuration below is written under.
const CONTENT_TYPE: &str = "application/json";

/// The delimiter the registry joins the values of a compound primary identifier with.
const DELIMITER: char = '|';

/// The last segment of a compound identifier, which is the part the resource itself answers to
/// under the parent the leading segments name.
fn last_segment(identifier: &str) -> String {
    identifier
        .rsplit(DELIMITER)
        .next()
        .unwrap_or(identifier)
        .to_string()
}

#[tokio::test]
async fn a_deployment_rolls_out_with_the_estate_this_api_created() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(APPLICATION, &json!({ "Name": "cc-estate-app" }))
        .await;
    let environment = emulator
        .provision(
            ENVIRONMENT,
            &json!({ "ApplicationId": application, "Name": "cc-estate-env" }),
        )
        .await;
    let profile = emulator
        .provision(
            PROFILE,
            &json!({
                "ApplicationId": application,
                "Name": "cc-estate-profile",
                "LocationUri": HOSTED,
            }),
        )
        .await;
    let version = emulator
        .provision(
            HOSTED_VERSION,
            &json!({
                "ApplicationId": application,
                "ConfigurationProfileId": last_segment(&profile),
                "Content": json!({ "flag": true }).to_string(),
                "ContentType": CONTENT_TYPE,
            }),
        )
        .await;
    // A schedule that paces no stage, so the rollout this case starts reaches its terminal
    // state without waiting out a growth interval.
    let strategy = emulator
        .provision(
            STRATEGY,
            &json!({
                "Name": "cc-estate-strategy",
                "DeploymentDurationInMinutes": 0,
                "FinalBakeTimeInMinutes": 0,
                "GrowthFactor": 100,
                "ReplicateTo": "NONE",
            }),
        )
        .await;

    let deployment = emulator
        .provision(
            DEPLOYMENT,
            &json!({
                "ApplicationId": application,
                "EnvironmentId": last_segment(&environment),
                "ConfigurationProfileId": last_segment(&profile),
                "ConfigurationVersion": last_segment(&version),
                "DeploymentStrategyId": strategy,
            }),
        )
        .await;

    // The rollout answers to the triple AWS AppConfig addresses one by: the application, the
    // environment and the number that service allocated.
    let parts: Vec<&str> = deployment.split(DELIMITER).collect();
    assert_eq!(
        (parts.len(), parts.first().copied(), parts.get(1).copied()),
        (
            3,
            Some(application.as_str()),
            Some(last_segment(&environment).as_str()),
        ),
        "expected <ApplicationId>|<EnvironmentId>|<DeploymentNumber>, got {deployment:?}"
    );

    // The rollout behind it is real: that service holds the deployment, paced by the strategy
    // this API created, and reports it complete.
    let held = emulator
        .appconfig_ok(
            "GET",
            &format!(
                "/applications/{}/environments/{}/deployments/{}",
                parts[0], parts[1], parts[2]
            ),
            None,
        )
        .await;
    assert_eq!(
        (
            text(&held, "DeploymentStrategyId"),
            text(&held, "ConfigurationVersion"),
            text(&held, "State"),
        ),
        (
            strategy.clone(),
            last_segment(&version),
            "COMPLETE".to_string(),
        ),
        "expected AWS AppConfig to hold the rollout this create started, got {held:?}"
    );

    // ...and this API's own read of the deployment reports the same strategy.
    let model = emulator.properties(DEPLOYMENT, &deployment).await;
    assert_eq!(
        model.get("DeploymentStrategyId").and_then(serde_json::Value::as_str),
        Some(strategy.as_str()),
        "expected the deployment's model to name the strategy it was paced by, got {model:?}"
    );
}
