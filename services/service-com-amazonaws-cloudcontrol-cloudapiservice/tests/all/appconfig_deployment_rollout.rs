// SPDX-License-Identifier: CC0-1.0

//! The AWS AppConfig ROLLOUT types, as Cloud Control API provisions them: the deployment of
//! one configuration version into one environment, and the hosted configuration version such
//! a deployment deploys.
//!
//! Two rules, each read against AWS AppConfig's own API rather than against this service's
//! answer alone.
//!
//! RULE 1: a resource of a type whose registry schema points `primaryIdentifier` at several
//! properties answers to those values joined by the registry's `|` delimiter — whichever side
//! minted them — so a `CreateResource` of `AWS::AppConfig::Deployment` reports the application,
//! the environment and the `DeploymentNumber` that service ALLOCATED, and that one value is
//! what `GetResource`, `DeleteResource` and AppConfig's own `GetDeployment` take back. The
//! rollout behind it is real: the deployment this service reports created is the one that
//! service's own read answers for.
//!
//! RULE 2: a create through Cloud Control API is held to the same create-time preconditions
//! the owning service's own create applies, and a precondition that service refuses with a 400
//! is relayed as THAT service's own message under the handler verdict for invalid input — so a
//! resource AWS AppConfig would not have made is never reported created, and the caller reads
//! which service refused and with what status.
//!
//! The rows differ along what each rule generalises over: for rule 1, which environment the
//! rollout went into and how many rollouts that environment already had; for rule 2, which
//! precondition is broken and which store the profile's `LocationUri` names.

use serde_json::{json, Value};

use super::emulator::{text, Emulator, STATUS_FAILED, STATUS_SUCCESS};

/// The type one rollout of a configuration version into an environment is declared as.
const DEPLOYMENT: &str = "AWS::AppConfig::Deployment";

/// The type the configuration CONTENT such a rollout deploys is declared as.
const HOSTED_VERSION: &str = "AWS::AppConfig::HostedConfigurationVersion";

/// The type a configuration profile is declared as.
const PROFILE: &str = "AWS::AppConfig::ConfigurationProfile";

/// The `LocationUri` of a profile whose configuration AWS AppConfig itself hosts, which is the
/// only store a hosted configuration version lives in.
const HOSTED: &str = "hosted";

/// The media type the versions below are written under.
const CONTENT_TYPE: &str = "application/json";

/// The delimiter the registry joins the segments of a compound primary identifier with.
const DELIMITER: char = '|';

/// The handler verdict a refusal of the caller's own input is reported under
/// (`HandlerErrorCode`'s `InvalidRequest`: "invalid input from the user has generated a generic
/// exception").
const INVALID_REQUEST: &str = "InvalidRequest";

/// A role ARN of the form `RetrievalRoleArn` takes, for the profiles whose `LocationUri` AWS
/// AppConfig cannot read without one.
const RETRIEVAL_ROLE: &str = "arn:aws:iam::000000000000:role/appconfig-retrieval";

/// A customer managed key identifier of the form `KmsKeyIdentifier` takes.
const CUSTOMER_MANAGED_KEY: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";

/// The name of the profile whose own validator decides what its configuration may say — the
/// name AWS AppConfig's refusal of a version it cannot resolve names the configuration by.
const PROFILE_NAME: &str = "cc-refused-profile";

/// The segments one reported identifier is made of.
fn segments(identifier: &str) -> Vec<&str> {
    identifier.split(DELIMITER).collect()
}

/// The estate one case rolls a configuration out in, created through AWS AppConfig's OWN API —
/// the plane this suite reads Cloud Control API's answers against.
struct Estate {
    application_id: String,
    profile_id: String,
    strategy_id: String,
}

impl Estate {
    /// One application, one `hosted` configuration profile under it, and a deployment strategy
    /// that paces no stage, so a rollout this suite starts reaches its terminal state without
    /// waiting out a window.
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
        let strategy = emulator
            .appconfig_ok(
                "POST",
                "/deploymentstrategies",
                Some(&json!({
                    "Name": format!("{name}-strategy"),
                    "DeploymentDurationInMinutes": 0,
                    "GrowthFactor": 100,
                    "FinalBakeTimeInMinutes": 0,
                    "ReplicateTo": "NONE",
                })),
            )
            .await;
        Self {
            application_id,
            profile_id: text(&profile, "Id"),
            strategy_id: text(&strategy, "Id"),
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

/// RULE 1: the identifier a deployment answers to is the triple AWS AppConfig addresses one
/// rollout by, and the rollout behind it is one that service holds.
#[tokio::test]
async fn a_deployment_answers_to_the_application_environment_and_allocated_number() {
    let emulator = Emulator::with_appconfig();
    let estate = Estate::provisioned(&emulator, "cc-rollout").await;
    let first_environment = estate.environment(&emulator, "cc-rollout-one").await;
    let second_environment = estate.environment(&emulator, "cc-rollout-two").await;

    // The version the rollouts deploy, created through this API: its own identifier carries the
    // number AppConfig allocated for the content, which is the `ConfigurationVersion` a
    // deployment of the same profile takes.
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
    let configuration_version = segments(&version)
        .last()
        .copied()
        .expect("the version answers to at least one segment")
        .to_string();

    // (case, the environment the rollout goes into, the number that environment allocates)
    let rows = [
        (
            "the first rollout of an environment",
            first_environment.clone(),
            "1",
        ),
        (
            "a second rollout of the same environment",
            first_environment.clone(),
            "2",
        ),
        (
            "the first rollout of another environment of the same application",
            second_environment.clone(),
            "1",
        ),
    ];
    for (case, environment_id, allocated) in rows {
        let desired = json!({
            "ApplicationId": estate.application_id,
            "EnvironmentId": environment_id,
            "ConfigurationProfileId": estate.profile_id,
            "ConfigurationVersion": configuration_version,
            "DeploymentStrategyId": estate.strategy_id,
            "Description": format!("rollout for {case}"),
        });
        let accepted = emulator.create_ok(DEPLOYMENT, &desired, None).await;
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        let identifier = text(&settled, "Identifier");
        let parts = segments(&identifier);
        assert_eq!(
            parts.len(),
            3,
            "case {case:?}: expected the three parts of \
             <ApplicationId>|<EnvironmentId>|<DeploymentNumber>, got {identifier:?}"
        );
        assert_eq!(
            (parts[0], parts[1], parts[2]),
            (
                estate.application_id.as_str(),
                environment_id.as_str(),
                allocated
            ),
            "case {case:?}: expected the application, the environment and the allocated number, \
             got {identifier:?}"
        );

        // The number addresses the rollout in AWS AppConfig's own API, which is what makes the
        // identifier a handle rather than a label: that service holds the deployment, of the
        // version this case deployed, and reports it complete.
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
                text(&held, "ConfigurationVersion"),
                text(&held, "ConfigurationProfileId"),
                text(&held, "State")
            ),
            (
                configuration_version.clone(),
                estate.profile_id.clone(),
                "COMPLETE".to_string()
            ),
            "case {case:?}: expected AWS AppConfig to hold the rollout this create started, got \
             {held:?}"
        );

        // ...and that one value is what a read of this API takes back, reporting the same
        // identifier and a model whose own properties are the segments it is made of.
        let model = emulator.properties(DEPLOYMENT, &identifier).await;
        for (property, expected) in [
            ("ApplicationId", parts[0].to_string()),
            ("EnvironmentId", parts[1].to_string()),
            ("DeploymentNumber", parts[2].to_string()),
            ("DeploymentStrategyId", estate.strategy_id.clone()),
            ("ConfigurationVersion", configuration_version.clone()),
        ] {
            let carried = match &model[property] {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                other => other.to_string(),
            };
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the model's {property:?} to be {expected:?}, got \
                 {model:?}"
            );
        }
        let listed = emulator.walk(DEPLOYMENT, None).await;
        assert!(
            listed.iter().any(|held| held == &identifier),
            "case {case:?}: expected the listing to report {identifier:?}, got {listed:?}"
        );
    }

    // A reference of the right shape that names no rollout resolves to nothing, so the reads
    // above are a lookup's answer rather than a blanket acceptance.
    let (status, body) = emulator
        .get(
            DEPLOYMENT,
            &format!(
                "{}{DELIMITER}{first_environment}{DELIMITER}999",
                estate.application_id
            ),
        )
        .await;
    assert_eq!(
        status, 400,
        "a deployment nothing holds must not resolve, got {status} with body {body:?}"
    );
}

/// RULE 2 over the rollout: a deployment AWS AppConfig would not start is never reported
/// started, and what the caller reads is THAT service's own refusal — its sentence, under the
/// handler verdict its error code maps to, inside the account of the call this handler relayed.
///
/// The rows differ along what the rule generalises over: which refusal class the call came back
/// with — a configuration the profile's own validator rejected (400, invalid input) and a
/// configuration version that profile holds nothing under (404) — and so along the verdict and
/// the status the account states.
#[tokio::test]
async fn a_deployment_the_owning_service_refuses_reports_that_services_own_refusal() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .appconfig_ok(
            "POST",
            "/applications",
            Some(&json!({ "Name": "cc-refused-rollout" })),
        )
        .await;
    let application_id = text(&application, "Id");
    let environment = emulator
        .appconfig_ok(
            "POST",
            &format!("/applications/{application_id}/environments"),
            Some(&json!({ "Name": "cc-refused-env" })),
        )
        .await;
    let environment_id = text(&environment, "Id");
    let strategy = emulator
        .appconfig_ok(
            "POST",
            "/deploymentstrategies",
            Some(&json!({
                "Name": "cc-refused-strategy",
                "DeploymentDurationInMinutes": 0,
                "GrowthFactor": 100,
                "FinalBakeTimeInMinutes": 0,
                "ReplicateTo": "NONE",
            })),
        )
        .await;
    let strategy_id = text(&strategy, "Id");
    // A profile whose own JSON_SCHEMA validator decides what its configuration may say: the
    // document below demands a boolean `flag`, and the version written under it states a
    // string, so AppConfig refuses the deployment of that version.
    let schema = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "type": "object",
        "properties": { "flag": { "type": "boolean" } },
        "required": ["flag"],
    });
    let profile = emulator
        .appconfig_ok(
            "POST",
            &format!("/applications/{application_id}/configurationprofiles"),
            Some(&json!({
                "Name": PROFILE_NAME,
                "LocationUri": HOSTED,
                "Validators": [{ "Type": "JSON_SCHEMA", "Content": schema.to_string() }],
            })),
        )
        .await;
    let profile_id = text(&profile, "Id");
    let version = emulator
        .provision(
            HOSTED_VERSION,
            &json!({
                "ApplicationId": application_id,
                "ConfigurationProfileId": profile_id,
                "Content": json!({ "flag": "yes" }).to_string(),
                "ContentType": CONTENT_TYPE,
            }),
        )
        .await;
    let configuration_version = segments(&version)
        .last()
        .copied()
        .expect("the version answers to at least one segment")
        .to_string();

    // (case, the version the rollout deploys, the verdict, the status the account states, the
    // fixed text AppConfig's own refusal opens with)
    let rows = [
        (
            "a configuration the profile's validator rejects",
            configuration_version.clone(),
            INVALID_REQUEST,
            400,
            // AppConfig's own fixed preamble for a candidate configuration its JSON_SCHEMA
            // validator reported non-compliant, with the schema the profile carries echoed
            // after it (`appconfig::state::validators`).
            "Could not build JSON schema from invalid input:".to_string(),
        ),
        (
            "a configuration version the profile holds nothing under",
            "99".to_string(),
            "NotFound",
            404,
            // That service's own sentence for a configuration version it cannot resolve, which
            // names the configuration and the number the model asked for.
            format!("Could not find configuration {PROFILE_NAME} with version number 99"),
        ),
    ];
    for (case, configuration_version, verdict, status, reason) in rows {
        let accepted = emulator
            .create_ok(
                DEPLOYMENT,
                &json!({
                    "ApplicationId": application_id,
                    "EnvironmentId": environment_id,
                    "ConfigurationProfileId": profile_id,
                    "ConfigurationVersion": configuration_version,
                    "DeploymentStrategyId": strategy_id,
                }),
                None,
            )
            .await;
        let event = emulator.terminal(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            (
                text(&event, "OperationStatus"),
                text(&event, "ErrorCode")
            ),
            (STATUS_FAILED.to_string(), verdict.to_string()),
            "case {case:?}: expected the refusal AppConfig answered, got {event:?}"
        );
        let status_message = text(&event, "StatusMessage");
        assert!(
            status_message.starts_with(&reason),
            "case {case:?}: expected the refusal to state {reason:?}, got {status_message:?}"
        );
        assert!(
            status_message.contains(&format!(
                " (Service: AppConfig, Status Code: {status}, Request ID: "
            )),
            "case {case:?}: expected the refusal to name the call it was relayed from with \
             status {status}, got {status_message:?}"
        );
        assert!(
            event.get("Identifier").is_none(),
            "case {case:?}: a rollout AppConfig never started names no resource, got {event:?}"
        );
        // ...and nothing was deployed: the environment holds no deployment at all.
        let listed = emulator
            .appconfig_ok(
                "GET",
                &format!(
                    "/applications/{application_id}/environments/{environment_id}/deployments"
                ),
                None,
            )
            .await;
        assert_eq!(
            listed["Items"].as_array().map_or(0, Vec::len),
            0,
            "case {case:?}: expected AWS AppConfig to hold no rollout for a deployment it \
             refused, got {listed:?}"
        );
    }
}

/// RULE 2: a hosted configuration version is only ever written to a profile on AppConfig's own
/// hosted store, and a write against a profile pointing anywhere else is refused with that
/// service's own 400 — no version stored, and no identifier reported.
#[tokio::test]
async fn a_hosted_version_is_refused_on_a_profile_that_names_another_store() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .appconfig_ok("POST", "/applications", Some(&json!({ "Name": "cc-stores" })))
        .await;
    let application_id = text(&application, "Id");

    // The stores a `LocationUri` can name, as that member's own documentation lists them
    // (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`):
    // the hosted store, a CodePipeline pipeline, a Systems Manager parameter, a Secrets Manager
    // secret and an Amazon S3 object. Only the first holds a hosted configuration version.
    //
    // (case, the LocationUri, whether AppConfig needs a retrieval role to read it)
    let locations = [
        ("the hosted store", HOSTED.to_string(), false),
        (
            "a CodePipeline pipeline",
            "codepipeline://cc-pipeline".to_string(),
            false,
        ),
        (
            "a Systems Manager parameter",
            "ssm-parameter://cc-parameter".to_string(),
            true,
        ),
        (
            "a Secrets Manager secret",
            "secretsmanager://cc-secret".to_string(),
            true,
        ),
        (
            "an Amazon S3 object",
            "s3://amzn-s3-demo-bucket/cc/config.json".to_string(),
            true,
        ),
    ];

    // Every write is accepted and judged by the owning handler, so the creates are started
    // together and the request tokens polled afterwards.
    let mut started = Vec::new();
    for (case, location_uri, needs_role) in &locations {
        let mut body = json!({
            "Name": format!("cc-{}", location_uri.replace([':', '/', '.'], "-")),
            "LocationUri": location_uri,
        });
        if *needs_role {
            body["RetrievalRoleArn"] = json!(RETRIEVAL_ROLE);
        }
        let profile = emulator
            .appconfig_ok(
                "POST",
                &format!("/applications/{application_id}/configurationprofiles"),
                Some(&body),
            )
            .await;
        let profile_id = text(&profile, "Id");
        let accepted = emulator
            .create_ok(
                HOSTED_VERSION,
                &json!({
                    "ApplicationId": application_id,
                    "ConfigurationProfileId": profile_id,
                    "Content": "level=info",
                    "ContentType": "text/plain",
                }),
                None,
            )
            .await;
        started.push((
            *case,
            location_uri.clone(),
            profile_id,
            text(&accepted, "RequestToken"),
        ));
    }

    for (case, location_uri, profile_id, request_token) in started {
        let event = emulator.terminal(&request_token).await;
        let hosted = location_uri == HOSTED;
        let (status, listed) = emulator
            .appconfig(
                "GET",
                &format!(
                    "/applications/{application_id}/configurationprofiles/{profile_id}\
                     /hostedconfigurationversions"
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS AppConfig to answer the version listing, got {status} \
             with body {listed:?}"
        );
        let held = listed["Items"].as_array().map_or(0, Vec::len);
        if hosted {
            assert_eq!(
                (text(&event, "OperationStatus"), held),
                (STATUS_SUCCESS.to_string(), 1),
                "case {case:?}: expected the write to the hosted store to succeed and leave one \
                 version, got {event:?} against {listed:?}"
            );
            continue;
        }
        assert_eq!(
            (
                text(&event, "OperationStatus"),
                text(&event, "ErrorCode")
            ),
            (STATUS_FAILED.to_string(), INVALID_REQUEST.to_string()),
            "case {case:?}: expected the write to be refused as invalid input, got {event:?}"
        );
        // AWS AppConfig's own fixed text, with the URI the profile holds taken from state —
        // inside the clause its client states around the refused call, which names the service
        // that answered and the status it answered with.
        let reason = format!("Invalid location URI (must be '{HOSTED}'): {location_uri}");
        let status_message = text(&event, "StatusMessage");
        assert!(
            status_message.starts_with(&reason),
            "case {case:?}: expected the refusal to state {reason:?}, got {status_message:?}"
        );
        assert!(
            status_message.contains(" (Service: AppConfig, Status Code: 400, Request ID: "),
            "case {case:?}: expected the refusal to name the call it was relayed from, got \
             {status_message:?}"
        );
        assert!(
            event.get("Identifier").is_none(),
            "case {case:?}: a refused write names no resource, got {event:?}"
        );
        assert_eq!(
            held, 0,
            "case {case:?}: expected AWS AppConfig to hold no version on a profile pointing at \
             another store, got {listed:?}"
        );
    }
}

/// RULE 2 over the configuration profile itself: a profile this API creates is one AWS
/// AppConfig's own create would have made, so every cross-field precondition that create
/// applies refuses the same model here — in that service's own words.
#[tokio::test]
async fn a_configuration_profile_is_held_to_the_owning_services_own_preconditions() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .appconfig_ok(
            "POST",
            "/applications",
            Some(&json!({ "Name": "cc-profile-rules" })),
        )
        .await;
    let application_id = text(&application, "Id");

    // (case, the properties beside the name, the fixed text AppConfig's own refusal states, or
    // `None` for a model that service would take)
    let rows: [(&str, Value, Option<&str>); 5] = [
        (
            "a freeform profile on the hosted store",
            json!({ "LocationUri": HOSTED }),
            None,
        ),
        (
            "a profile whose configuration AppConfig needs a role to read",
            json!({ "LocationUri": "ssm-parameter://cc-rules-parameter", "RetrievalRoleArn": RETRIEVAL_ROLE }),
            None,
        ),
        (
            "a feature-flags profile pointing at a pipeline",
            json!({ "LocationUri": "codepipeline://cc-rules-pipeline", "Type": "AWS.AppConfig.FeatureFlags" }),
            Some(
                "ConfigurationProfiles of type 'AWS.AppConfig.FeatureFlags' can only have a \
                 locationUri of 'hosted'",
            ),
        ),
        (
            "a profile that names no role for a store that needs one",
            json!({ "LocationUri": "s3://amzn-s3-demo-bucket/cc-rules/config.json" }),
            Some(
                "Value null at 'retrievalRoleArn' failed to satisfy constraint: Member must not \
                 be null if the request has the following uri: \
                 s3://amzn-s3-demo-bucket/cc-rules/config.json",
            ),
        ),
        (
            "a customer managed key on a profile pointing at another store",
            json!({
                "LocationUri": "ssm-parameter://cc-rules-keyed",
                "RetrievalRoleArn": RETRIEVAL_ROLE,
                "KmsKeyIdentifier": CUSTOMER_MANAGED_KEY,
            }),
            Some(
                "KmsKeyIdentifier applies only to AppConfig hosted configuration data. For \
                 non-hosted configuration sources, configure encryption in the corresponding \
                 service.",
            ),
        ),
    ];

    let mut started = Vec::new();
    for (case, properties, refused) in &rows {
        let mut desired = json!({
            "ApplicationId": application_id,
            "Name": format!("cc-rules-{}", case.replace(' ', "-")),
        });
        let members = properties
            .as_object()
            .expect("each row states an object of properties")
            .clone();
        for (property, value) in members {
            desired[property] = value;
        }
        let accepted = emulator.create_ok(PROFILE, &desired, None).await;
        started.push((*case, *refused, text(&accepted, "RequestToken")));
    }

    for (case, refused, request_token) in started {
        let event = emulator.terminal(&request_token).await;
        let Some(reason) = refused else {
            assert_eq!(
                text(&event, "OperationStatus"),
                STATUS_SUCCESS,
                "case {case:?}: expected a model AWS AppConfig would take to be created, got \
                 {event:?}"
            );
            // And the profile is really there: the owning service's own read answers for the
            // resource this API reported created.
            let identifier = text(&event, "Identifier");
            let parts = segments(&identifier);
            assert_eq!(
                parts.len(),
                2,
                "case {case:?}: expected the application and the profile id, got {identifier:?}"
            );
            emulator
                .appconfig_ok(
                    "GET",
                    &format!(
                        "/applications/{}/configurationprofiles/{}",
                        parts[0], parts[1]
                    ),
                    None,
                )
                .await;
            continue;
        };
        assert_eq!(
            (
                text(&event, "OperationStatus"),
                text(&event, "ErrorCode")
            ),
            (STATUS_FAILED.to_string(), INVALID_REQUEST.to_string()),
            "case {case:?}: expected the create to be refused as invalid input, got {event:?}"
        );
        let status_message = text(&event, "StatusMessage");
        assert!(
            status_message.contains(reason),
            "case {case:?}: expected the refusal to state {reason:?}, got {status_message:?}"
        );
        assert!(
            status_message.contains(" (Service: AppConfig, Status Code: 400, Request ID: "),
            "case {case:?}: expected the refusal to name the call it was relayed from, got \
             {status_message:?}"
        );
    }
}

/// The states AWS AppConfig reports a rollout it is still carrying out in. Catalog source: the
/// `DeploymentState` enum of that service's own model
/// (`smithy_query(query="shape",shape="DeploymentState")`), whose values are BAKING, VALIDATING,
/// DEPLOYING, COMPLETE, ROLLING_BACK, ROLLED_BACK and REVERTED.
const IN_FLIGHT_STATES: &[&str] = &["VALIDATING", "DEPLOYING", "BAKING"];

/// The state of that catalogue a rollout that carried its configuration all the way out settles
/// in.
const COMPLETE: &str = "COMPLETE";

/// And the one a rollout a stop unwound settles in.
const ROLLED_BACK: &str = "ROLLED_BACK";

/// The `Identifier` this service names the rollout one of AWS AppConfig's own answers describes
/// by: the triple its schema points `primaryIdentifier` at.
fn rollout_identifier(deployment: &Value) -> String {
    format!(
        "{}{DELIMITER}{}{DELIMITER}{}",
        text(deployment, "ApplicationId"),
        text(deployment, "EnvironmentId"),
        deployment["DeploymentNumber"]
    )
}

/// RULE 3: a property a resource type's registry schema declares READ-ONLY is one the OWNING
/// service computes, so it is part of the resource model every read of this API reports and no
/// desired state may ask for it. A rollout has two of them: the number AWS AppConfig allocated
/// for it, and the state that service reports the rollout in.
///
/// The rows differ along what the rule generalises over: where the owning record has got the
/// rollout to — one it settled, one it is still carrying out, and one a stop unwound — and so
/// along the state a read reports.
#[tokio::test]
async fn a_rollout_reports_the_properties_the_owning_service_computes() {
    let emulator = Emulator::with_appconfig();
    let estate = Estate::provisioned(&emulator, "cc-rollout-state").await;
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
    let configuration_version = segments(&version)
        .last()
        .copied()
        .expect("the version answers to at least one segment")
        .to_string();

    // A schedule that paces the rollout over a window of its own, so a rollout it paces is one
    // that service is still carrying out while this case reads it: the window the caller asked
    // for keeps the value they asked for.
    let paced = emulator
        .appconfig_ok(
            "POST",
            "/deploymentstrategies",
            Some(&json!({
                "Name": "cc-rollout-state-paced",
                "DeploymentDurationInMinutes": 30,
                "GrowthFactor": 10,
                "FinalBakeTimeInMinutes": 10,
                "ReplicateTo": "NONE",
            })),
        )
        .await;
    let paced_strategy = text(&paced, "Id");

    // One rollout per environment, each left where the owning record holds it. A rollout that
    // service is still carrying out holds its environment, so each row has an environment of its
    // own.
    let settled_environment = estate.environment(&emulator, "cc-state-settled").await;
    let settled = emulator
        .provision(
            DEPLOYMENT,
            &json!({
                "ApplicationId": estate.application_id,
                "EnvironmentId": settled_environment,
                "ConfigurationProfileId": estate.profile_id,
                "ConfigurationVersion": configuration_version,
                "DeploymentStrategyId": estate.strategy_id,
            }),
        )
        .await;

    // The two rollouts of the paced schedule are started through AWS AppConfig's OWN API, so
    // this case reads a record no call of this service wrote.
    let started = json!({
        "ConfigurationProfileId": estate.profile_id,
        "ConfigurationVersion": configuration_version,
        "DeploymentStrategyId": paced_strategy,
    });
    let in_flight_environment = estate.environment(&emulator, "cc-state-inflight").await;
    let in_flight = rollout_identifier(
        &emulator
            .appconfig_ok(
                "POST",
                &format!(
                    "/applications/{}/environments/{in_flight_environment}/deployments",
                    estate.application_id
                ),
                Some(&started),
            )
            .await,
    );
    let stopped_environment = estate.environment(&emulator, "cc-state-stopped").await;
    let stopped = rollout_identifier(
        &emulator
            .appconfig_ok(
                "POST",
                &format!(
                    "/applications/{}/environments/{stopped_environment}/deployments",
                    estate.application_id
                ),
                Some(&started),
            )
            .await,
    );
    let unwound = emulator
        .appconfig_ok(
            "DELETE",
            &format!(
                "/applications/{}/environments/{stopped_environment}/deployments/{}",
                estate.application_id,
                segments(&stopped).last().copied().unwrap_or_default()
            ),
            None,
        )
        .await;
    assert_eq!(
        text(&unwound, "State"),
        ROLLED_BACK,
        "expected the stop to leave the rollout unwound, got {unwound:?}"
    );

    // (case, the rollout, the states the owning record may hold it in)
    let rows: [(&str, &str, &[&str]); 3] = [
        (
            "a rollout the owning service settled",
            settled.as_str(),
            &[COMPLETE],
        ),
        (
            "a rollout the owning service is still carrying out",
            in_flight.as_str(),
            IN_FLIGHT_STATES,
        ),
        (
            "a rollout a stop unwound",
            stopped.as_str(),
            &[ROLLED_BACK],
        ),
    ];

    let listed = emulator.walk(DEPLOYMENT, None).await;
    for (case, identifier, expected) in rows {
        let number = segments(identifier).last().copied().unwrap_or_default();
        let model = emulator.properties(DEPLOYMENT, identifier).await;
        let state = model.get("State").and_then(Value::as_str);
        assert!(
            state.is_some_and(|state| expected.contains(&state)),
            "case {case:?}: expected the model to report one of {expected:?} as its State, got \
             {state:?} in {model:?}"
        );
        assert_eq!(
            model.get("DeploymentNumber").map(ToString::to_string),
            Some(number.to_string()),
            "case {case:?}: expected the model to carry the number AWS AppConfig allocated, got \
             {model:?}"
        );

        // The listing resolves the same rollout, so the model above is the record of a resource
        // this API enumerates rather than one only a direct read knows of.
        assert!(
            listed.iter().any(|held| held == identifier),
            "case {case:?}: expected the listing to report {identifier:?}, got {listed:?}"
        );
    }

    // And neither computed property may be ASKED for: a desired state naming one is refused as
    // the read-only property it is, naming it.
    for property in ["State", "DeploymentNumber"] {
        let case = format!("a desired state naming {property}");
        let mut desired = json!({
            "ApplicationId": estate.application_id,
            "EnvironmentId": settled_environment,
            "ConfigurationProfileId": estate.profile_id,
            "ConfigurationVersion": configuration_version,
            "DeploymentStrategyId": estate.strategy_id,
        });
        desired[property] = match property {
            "DeploymentNumber" => json!(1),
            _ => json!(COMPLETE),
        };
        let accepted = emulator.create_ok(DEPLOYMENT, &desired, None).await;
        let failed = emulator.terminal(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            (
                text(&failed, "OperationStatus"),
                text(&failed, "ErrorCode")
            ),
            (STATUS_FAILED.to_string(), INVALID_REQUEST.to_string()),
            "case {case:?}: expected the create to be refused as invalid input, got {failed:?}"
        );
        let detail = format!("{property} is a read-only property of {DEPLOYMENT}");
        assert!(
            text(&failed, "StatusMessage").contains(&detail),
            "case {case:?}: expected the refusal to state {detail:?}, got {failed:?}"
        );
    }
}
