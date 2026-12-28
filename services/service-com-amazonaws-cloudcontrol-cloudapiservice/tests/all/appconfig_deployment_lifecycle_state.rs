// SPDX-License-Identifier: CC0-1.0

//! The lifecycle STATE an `AWS::AppConfig::Deployment` carries in the model Cloud Control API
//! reports for it, read against AWS AppConfig's OWN answer for the same rollout.
//!
//! RULE: a property a resource type's registry schema declares READ-ONLY is one the OWNING
//! service computes, so the model every read of this API reports carries the value THAT service's
//! own read answers with — never a value this service worked out for itself. For a rollout that
//! property is its `State`: "the state of the deployment"
//! (`smithy_query(query="shape",shape="Deployment")` on AWS AppConfig's own model, member
//! `State`), which only that service's progress through the rollout decides.
//!
//! `appconfig_deployment_rollout` holds the same rule to the states that service PUBLISHES; this
//! suite holds it to that service's own answer, rollout by rollout, so a model reporting a state
//! of this service's own invention fails here even where that state is a published one.
//!
//! The rows differ along what the rule generalises over: how far the rollout has got when the
//! read happens — one a strategy that paces no stage finished outright, one a strategy that
//! paces a stage is still carrying out, and one a stop unwound — and whether this API or AWS
//! AppConfig's own API started it.

use serde_json::{json, Value};

use super::emulator::{text, Emulator};

/// The type one rollout of a configuration version into an environment is declared as.
const DEPLOYMENT: &str = "AWS::AppConfig::Deployment";

/// The type the configuration CONTENT such a rollout deploys is declared as.
const HOSTED_VERSION: &str = "AWS::AppConfig::HostedConfigurationVersion";

/// The property the rollout's lifecycle state travels in, which the type's schema declares
/// read-only.
const STATE: &str = "State";

/// The `LocationUri` of a profile whose configuration AWS AppConfig itself hosts.
const HOSTED: &str = "hosted";

/// The media type the version below is written under.
const CONTENT_TYPE: &str = "application/json";

/// The delimiter the registry joins the segments of a compound primary identifier with.
const DELIMITER: char = '|';

/// The estate the rollouts of this suite go into, created through AWS AppConfig's OWN API —
/// the plane each answer of this API is read against.
struct Estate {
    application_id: String,
    profile_id: String,
    /// A strategy that paces NO stage, so a rollout it paces finishes outright.
    immediate_strategy_id: String,
    /// A strategy that paces a rollout window and a bake time, so a rollout it paces is still
    /// being carried out when it is read.
    paced_strategy_id: String,
}

impl Estate {
    async fn provisioned(emulator: &Emulator, name: &str) -> Self {
        let application = emulator
            .appconfig_ok("POST", "/applications", Some(&json!({ "Name": name })))
            .await;
        let application_id = text(&application, "Id");
        let profile = emulator
            .appconfig_ok(
                "POST",
                &format!("/applications/{application_id}/configurationprofiles"),
                Some(&json!({ "Name": format!("{name}-profile"), "LocationUri": HOSTED })),
            )
            .await;
        let immediate = emulator
            .appconfig_ok(
                "POST",
                "/deploymentstrategies",
                Some(&json!({
                    "Name": format!("{name}-immediate"),
                    "DeploymentDurationInMinutes": 0,
                    "GrowthFactor": 100,
                    "FinalBakeTimeInMinutes": 0,
                    "ReplicateTo": "NONE",
                })),
            )
            .await;
        let paced = emulator
            .appconfig_ok(
                "POST",
                "/deploymentstrategies",
                Some(&json!({
                    "Name": format!("{name}-paced"),
                    "DeploymentDurationInMinutes": 20,
                    "GrowthFactor": 25,
                    "FinalBakeTimeInMinutes": 10,
                    "ReplicateTo": "NONE",
                })),
            )
            .await;
        Self {
            application_id,
            profile_id: text(&profile, "Id"),
            immediate_strategy_id: text(&immediate, "Id"),
            paced_strategy_id: text(&paced, "Id"),
        }
    }

    /// One environment of that application.
    async fn environment(&self, emulator: &Emulator, name: &str) -> String {
        let environment = emulator
            .appconfig_ok(
                "POST",
                &format!("/applications/{}/environments", self.application_id),
                Some(&json!({ "Name": name })),
            )
            .await;
        text(&environment, "Id")
    }
}

/// The state AWS AppConfig's OWN read reports the rollout `identifier` names in.
async fn held_state(emulator: &Emulator, identifier: &str) -> String {
    let parts: Vec<&str> = identifier.split(DELIMITER).collect();
    assert_eq!(
        parts.len(),
        3,
        "expected the three parts of <ApplicationId>|<EnvironmentId>|<DeploymentNumber>, got \
         {identifier:?}"
    );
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
    text(&held, STATE)
}

/// The state the model this API reports carries, or why it carries none.
fn stated_state(model: &Value, case: &str) -> String {
    model[STATE]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the model to carry the rollout's {STATE}, got {model:?}")
        })
        .to_string()
}

#[tokio::test]
async fn a_deployment_reports_the_lifecycle_state_the_owning_service_holds_it_in() {
    let emulator = Emulator::with_appconfig();
    let estate = Estate::provisioned(&emulator, "cc-held-state").await;
    let finished_environment = estate.environment(&emulator, "cc-held-finished").await;
    let paced_environment = estate.environment(&emulator, "cc-held-paced").await;

    // The configuration content every rollout of this suite deploys, created through this API:
    // its identifier carries the number AWS AppConfig allocated for the content, which is the
    // `ConfigurationVersion` a deployment of the same profile takes.
    let version = emulator
        .provision(
            HOSTED_VERSION,
            &json!({
                "ApplicationId": estate.application_id,
                "ConfigurationProfileId": estate.profile_id,
                "Content": json!({ "flag": true }).to_string(),
                "ContentType": CONTENT_TYPE,
            }),
        )
        .await;
    let configuration_version = version
        .split(DELIMITER)
        .next_back()
        .expect("the version answers to at least one segment")
        .to_string();

    // A rollout this API started, paced by a strategy that paces no stage: the create settles
    // only once that service reports the rollout finished, so the read that follows is of a
    // rollout in its terminal state.
    let finished = emulator
        .provision(
            DEPLOYMENT,
            &json!({
                "ApplicationId": estate.application_id,
                "EnvironmentId": finished_environment,
                "ConfigurationProfileId": estate.profile_id,
                "ConfigurationVersion": configuration_version,
                "DeploymentStrategyId": estate.immediate_strategy_id,
                "Description": "rollout one",
            }),
        )
        .await;

    // ...and one AWS AppConfig's OWN API started, paced by a strategy with a rollout window
    // and a bake time, so that service is still carrying it out while this suite reads it.
    let started = emulator
        .appconfig_ok(
            "POST",
            &format!(
                "/applications/{}/environments/{paced_environment}/deployments",
                estate.application_id
            ),
            Some(&json!({
                "ConfigurationProfileId": estate.profile_id,
                "ConfigurationVersion": configuration_version,
                "DeploymentStrategyId": estate.paced_strategy_id,
                "Description": "rollout two",
            })),
        )
        .await;
    let paced = format!(
        "{}{DELIMITER}{paced_environment}{DELIMITER}{}",
        estate.application_id,
        started["DeploymentNumber"]
    );
    // A third rollout, stopped through that service's own API, so a row reads a rollout whose
    // state nothing but the stop decided.
    let stopped_environment = estate.environment(&emulator, "cc-held-stopped").await;
    let stopped_answer = emulator
        .appconfig_ok(
            "POST",
            &format!(
                "/applications/{}/environments/{stopped_environment}/deployments",
                estate.application_id
            ),
            Some(&json!({
                "ConfigurationProfileId": estate.profile_id,
                "ConfigurationVersion": configuration_version,
                "DeploymentStrategyId": estate.paced_strategy_id,
            })),
        )
        .await;
    let stopped_number = stopped_answer["DeploymentNumber"].to_string();
    emulator
        .appconfig_ok(
            "DELETE",
            &format!(
                "/applications/{}/environments/{stopped_environment}/deployments/{stopped_number}",
                estate.application_id
            ),
            None,
        )
        .await;
    let stopped = format!(
        "{}{DELIMITER}{stopped_environment}{DELIMITER}{stopped_number}",
        estate.application_id
    );

    // (case, the rollout this API reports on)
    let rows = [
        (
            "a rollout a strategy that paces no stage finished",
            finished,
        ),
        (
            "a rollout a strategy that paces a stage is still carrying out",
            paced,
        ),
        ("a rollout a stop unwound", stopped),
    ];
    let mut reported = Vec::new();
    for (case, identifier) in &rows {
        let held = held_state(&emulator, identifier).await;
        let stated = stated_state(&emulator.properties(DEPLOYMENT, identifier).await, case);
        assert_eq!(
            stated, held,
            "case {case:?}: expected the model to report the state AWS AppConfig's own read \
             answers with ({held:?}), got {stated:?}"
        );
        reported.push(stated);
    }

    // The rows really do differ in what they report, so the agreement above is the model
    // following the rollout rather than one value answering for every case.
    reported.sort();
    reported.dedup();
    assert!(
        reported.len() > 1,
        "expected the rows to report different states, got {reported:?}"
    );
}
