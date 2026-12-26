// SPDX-License-Identifier: CC0-1.0

//! Which resource a path nested under an application is refused as when it resolves nothing.
//!
//! The rule under test, in one sentence: an operation whose request path ADDRESSES a
//! resource nested under an application resolves that whole path as ONE lookup and refuses a
//! path resolving nothing with `ResourceNotFoundException` (HTTP 404) naming the resource
//! the path addresses — its deepest level — in that kind's own template, with every
//! identifier the request scoped the lookup with and the account it was scoped to, whichever
//! level of the path is the unresolvable one; it is never refused as the first parent level
//! the lookup happened to miss on.
//!
//! An operation that MINTS a new resource under that path addresses nothing yet, so it is
//! the exception the tables state: it resolves the path top-down and names the FIRST
//! level that resolves nothing, which is why `CreateHostedConfigurationVersion` under an
//! application the account does not hold is refused as that APPLICATION while the listing
//! and the validation of the very same path are refused as the profile — and why
//! `StartDeployment`, which mints a deployment under an environment, is refused as that
//! APPLICATION too while reading, updating, deleting the environment and listing its
//! deployments are refused as the environment.
//!
//! Every row drives real HTTP requests through the router the emulator's front door uses, so
//! what is asserted is the refusal an AppConfig client reads on the wire.
//!
//! The tables span what the rule generalises over rather than the one recorded lookup: the
//! KIND of resource the path addresses (environment, deployment, configuration profile),
//! WHICH level of the path is unresolvable (the application, the child, or both at once),
//! the FORM that identifier takes (the minted id shape, a single character, the member's own
//! modelled `@length` maximum — `ApplicationId` and `EnvironmentId` target `Name` at 1..64
//! and `ConfigurationProfileId` targets `LongName` at 1..128,
//! `smithy_query(query="operation",operation="GetEnvironment,ListHostedConfigurationVersions")`
//! — a case variant of a real id, and an id that resolves a resource of another kind under
//! another parent), and WHICH operation does the lookup, since every operation addressing
//! one kind reports a miss the same way.
//!
//! Each table ends by asserting that none of the refusals disturbed the resources that do
//! exist: the environment, the deployment and the profile the account holds all still read
//! back.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_environment, create_profile, host_version,
    instant_deployment_strategy, json_call, router, send, Answer,
};

/// The `@length` maximum of `ApplicationId` and `EnvironmentId`, which the model targets at
/// `Name` (`smithy_query(query="operation",operation="GetEnvironment")`).
///
/// `pub(crate)` because the delete's own table states the same bound
/// (`crate::delete_environment_leaf_refusal`), and the two must not drift.
pub(crate) const NAME_MAX_LENGTH: usize = 64;

/// The `@length` maximum of `ConfigurationProfileId`, which the model targets at `LongName`
/// (`smithy_query(query="operation",operation="ListHostedConfigurationVersions")`).
const LONG_NAME_MAX_LENGTH: usize = 128;

/// One operation whose path addresses an ENVIRONMENT under an application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvironmentCall {
    /// `GET /applications/{ApplicationId}/environments/{EnvironmentId}`.
    Get,
    /// `PATCH` on the same URI.
    Update,
    /// `DELETE` on the same URI.
    Delete,
    /// `GET …/environments/{EnvironmentId}/deployments`, the listing of the deployments the
    /// environment holds.
    ListDeployments,
    /// `POST …/environments/{EnvironmentId}/deployments`, which deploys INTO it.
    StartDeployment,
}

impl EnvironmentCall {
    /// The operation's name, for the assertion messages.
    fn operation(self) -> &'static str {
        match self {
            EnvironmentCall::Get => "GetEnvironment",
            EnvironmentCall::Update => "UpdateEnvironment",
            EnvironmentCall::Delete => "DeleteEnvironment",
            EnvironmentCall::ListDeployments => "ListDeployments",
            EnvironmentCall::StartDeployment => "StartDeployment",
        }
    }

    /// Address `(application, environment)` through this operation. `profile` and `strategy`
    /// are the resources the start's BODY names, which exist, so a refusal is about the path.
    async fn call(
        self,
        router: &MultiServiceRouter,
        application: &str,
        environment: &str,
        profile: &str,
        strategy: &str,
    ) -> Answer {
        let uri = format!("/applications/{application}/environments/{environment}");
        match self {
            EnvironmentCall::Get => json_call(router, "GET", &uri, &Value::Null).await,
            EnvironmentCall::Update => {
                json_call(router, "PATCH", &uri, &json!({ "Description": "patched" })).await
            }
            EnvironmentCall::Delete => {
                send(router, "DELETE", &uri, "application/json", Vec::new(), &[]).await
            }
            EnvironmentCall::ListDeployments => {
                json_call(router, "GET", &format!("{uri}/deployments"), &Value::Null).await
            }
            EnvironmentCall::StartDeployment => {
                json_call(
                    router,
                    "POST",
                    &format!("{uri}/deployments"),
                    &json!({
                        "DeploymentStrategyId": strategy,
                        "ConfigurationProfileId": profile,
                        "ConfigurationVersion": "1",
                    }),
                )
                .await
            }
        }
    }
}

/// Every operation whose path runs through an environment: the four addressed AT one, and
/// the start that MINTS a deployment under it.
const ENVIRONMENT_CALLS: [EnvironmentCall; 5] = [
    EnvironmentCall::Get,
    EnvironmentCall::Update,
    EnvironmentCall::Delete,
    EnvironmentCall::ListDeployments,
    EnvironmentCall::StartDeployment,
];

impl EnvironmentCall {
    /// Whether this call MINTS a resource under the path instead of addressing one that is
    /// already there, which is what decides which level of an unresolvable path it names.
    fn mints_a_resource(self) -> bool {
        match self {
            EnvironmentCall::Get
            | EnvironmentCall::Update
            | EnvironmentCall::Delete
            | EnvironmentCall::ListDeployments => false,
            EnvironmentCall::StartDeployment => true,
        }
    }
}

/// One operation whose path addresses a DEPLOYMENT under an environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeploymentCall {
    /// `GET …/environments/{EnvironmentId}/deployments/{DeploymentNumber}`.
    Get,
    /// `DELETE` on the same URI.
    Stop,
}

impl DeploymentCall {
    fn operation(self) -> &'static str {
        match self {
            DeploymentCall::Get => "GetDeployment",
            DeploymentCall::Stop => "StopDeployment",
        }
    }

    async fn call(
        self,
        router: &MultiServiceRouter,
        application: &str,
        environment: &str,
        number: i64,
    ) -> Answer {
        let uri =
            format!("/applications/{application}/environments/{environment}/deployments/{number}");
        match self {
            DeploymentCall::Get => json_call(router, "GET", &uri, &Value::Null).await,
            DeploymentCall::Stop => {
                send(router, "DELETE", &uri, "application/json", Vec::new(), &[]).await
            }
        }
    }
}

/// Every operation whose addressed resource is a deployment.
const DEPLOYMENT_CALLS: [DeploymentCall; 2] = [DeploymentCall::Get, DeploymentCall::Stop];

/// One operation whose path addresses a CONFIGURATION PROFILE and acts on what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProfileCall {
    /// `GET …/configurationprofiles/{ConfigurationProfileId}/hostedconfigurationversions`.
    ListHostedVersions,
    /// `POST` on that same collection, which writes a version into the profile.
    CreateHostedVersion,
    /// `POST …/configurationprofiles/{ConfigurationProfileId}/validators`.
    Validate,
}

impl ProfileCall {
    fn operation(self) -> &'static str {
        match self {
            ProfileCall::ListHostedVersions => "ListHostedConfigurationVersions",
            ProfileCall::CreateHostedVersion => "CreateHostedConfigurationVersion",
            ProfileCall::Validate => "ValidateConfiguration",
        }
    }

    async fn call(
        self,
        router: &MultiServiceRouter,
        application: &str,
        profile: &str,
        version: &str,
    ) -> Answer {
        let uri = format!("/applications/{application}/configurationprofiles/{profile}");
        match self {
            ProfileCall::ListHostedVersions => {
                json_call(
                    router,
                    "GET",
                    &format!("{uri}/hostedconfigurationversions"),
                    &Value::Null,
                )
                .await
            }
            ProfileCall::CreateHostedVersion => {
                send(
                    router,
                    "POST",
                    &format!("{uri}/hostedconfigurationversions"),
                    "application/json",
                    br#"{"written":true}"#.to_vec(),
                    &[],
                )
                .await
            }
            ProfileCall::Validate => {
                json_call(
                    router,
                    "POST",
                    &format!("{uri}/validators?configuration_version={version}"),
                    &Value::Null,
                )
                .await
            }
        }
    }
}

/// Every operation whose addressed resource is a configuration profile it acts on the
/// contents of.
const PROFILE_CALLS: [ProfileCall; 3] = [
    ProfileCall::ListHostedVersions,
    ProfileCall::CreateHostedVersion,
    ProfileCall::Validate,
];

impl ProfileCall {
    /// Whether this call MINTS a resource under the path instead of addressing one that is
    /// already there, which is what decides which level of an unresolvable path it names.
    fn mints_a_resource(self) -> bool {
        match self {
            ProfileCall::ListHostedVersions | ProfileCall::Validate => false,
            ProfileCall::CreateHostedVersion => true,
        }
    }
}

/// Assert `answer` is the modelled 404 whose `Message` STARTS WITH `sentence`.
///
/// The sentence is the whole message for every operation here but `StopDeployment`, which —
/// once the path resolved the application the control plane scopes it by — relays the refusal
/// of the component it settles a deployment through, stating the same sentence followed by
/// the clause naming that relayed call (`crate::stop_deployment_relayed_not_found`). What
/// every row shares, and what this asserts, is the sentence.
///
/// `pub(crate)` because the delete's own dimensions are tabled beside this one
/// (`crate::delete_environment_leaf_refusal`) and report a miss the same way.
pub(crate) fn assert_refused_as(case: &str, operation: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        answer.status,
        404,
        "case {case:?}: {operation} must answer 404, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains("ResourceNotFoundException"),
        "case {case:?}: {operation} must answer ResourceNotFoundException, got {:?}",
        answer.error_code()
    );
    let message = answer.string("Message").unwrap_or_default();
    assert!(
        message.starts_with(sentence),
        "case {case:?}: {operation} must state {sentence:?}, got {message:?}"
    );
}

/// A path that resolves no environment is refused as that ENVIRONMENT by every operation
/// addressed AT one, whichever identifier of the path is unresolvable — while the start that
/// mints a deployment into it resolves the path top-down and is refused as the APPLICATION
/// when that first level is the unresolvable one.
#[tokio::test]
async fn an_environment_path_that_misses_names_the_environment() {
    let router = router();
    let account = account();
    let application = create_application(&router, "environment-lookup-subject").await;
    let environment = create_environment(&router, &application, "addressed").await;
    let profile = create_profile(&router, &application, "addressed-profile").await;
    host_version(
        &router,
        &application,
        &profile,
        "the version a resolvable start would deploy",
        br#"{"enabled":true}"#,
        None,
    )
    .await;
    let strategy = instant_deployment_strategy(&router, "environment-lookup-strategy").await;
    // A second application with an environment of its own, so a row can name an identifier
    // that resolves — just not under the parent the request scoped the lookup to.
    let other_application = create_application(&router, "environment-lookup-elsewhere").await;
    let other_environment =
        create_environment(&router, &other_application, "elsewhere-environment").await;

    // (case, the ApplicationId the request carries, the EnvironmentId it carries, whether
    // that ApplicationId resolves an application of this account).
    let rows: Vec<(&str, String, String, bool)> = vec![
        (
            "an environment id of the minted shape that was never minted",
            application.clone(),
            "nosuche".to_string(),
            true,
        ),
        (
            "an environment id of one character",
            application.clone(),
            "e".to_string(),
            true,
        ),
        (
            "an environment id at the member's length maximum",
            application.clone(),
            "e".repeat(NAME_MAX_LENGTH),
            true,
        ),
        (
            "an environment id differing from the real one only in case",
            application.clone(),
            environment.to_uppercase(),
            true,
        ),
        (
            "an environment id that belongs to another application",
            application.clone(),
            other_environment.clone(),
            true,
        ),
        (
            "an application id that was never minted",
            "zzzzzzz".to_string(),
            environment.clone(),
            false,
        ),
        (
            "an application id of one character",
            "a".to_string(),
            environment.clone(),
            false,
        ),
        (
            "an application id at the member's length maximum",
            "a".repeat(NAME_MAX_LENGTH),
            environment.clone(),
            false,
        ),
        (
            "an application id differing from the real one only in case",
            application.to_uppercase(),
            environment.clone(),
            false,
        ),
        (
            "a real environment addressed through another application",
            other_application.clone(),
            environment.clone(),
            true,
        ),
        (
            "neither identifier resolves",
            "zzzzzzz".to_string(),
            "nosuche".to_string(),
            false,
        ),
    ];

    for (case, application_id, environment_id, application_resolves) in &rows {
        let environment_refusal = format!(
            "Environment with Application Id {application_id} and Environment Id \
             {environment_id} could not be found for account {account}."
        );
        let application_refusal = format!(
            "Application with Id {application_id} could not be found for account {account}."
        );
        for call in ENVIRONMENT_CALLS {
            let expected = if call.mints_a_resource() && !application_resolves {
                application_refusal.clone()
            } else {
                environment_refusal.clone()
            };
            let answer = call
                .call(&router, application_id, environment_id, &profile, &strategy)
                .await;
            assert_refused_as(case, call.operation(), &answer, &expected);
        }

        // None of those refusals removed anything: the environment the application holds
        // still reads back, so a row pins a miss rather than a delete that landed.
        let held = EnvironmentCall::Get
            .call(&router, &application, &environment, &profile, &strategy)
            .await;
        assert_eq!(
            held.status,
            200,
            "case {case:?}: the environment the application holds must still be reported, got {} \
             / {}",
            held.status,
            String::from_utf8_lossy(&held.body)
        );
    }
}

/// A path that resolves no deployment is refused as that DEPLOYMENT — naming both parent ids
/// and the number — whichever level of the path is the unresolvable one.
#[tokio::test]
async fn a_deployment_path_that_misses_names_the_deployment() {
    let router = router();
    let account = account();
    let application = create_application(&router, "deployment-lookup-subject").await;
    let environment = create_environment(&router, &application, "deployed").await;

    // (case, the ApplicationId the request carries, the EnvironmentId it carries, the number).
    let rows: Vec<(&str, String, String, i64)> = vec![
        (
            "a number the environment never issued",
            application.clone(),
            environment.clone(),
            1,
        ),
        (
            "a number far past anything the environment issued",
            application.clone(),
            environment.clone(),
            4096,
        ),
        (
            "an environment that was never created",
            application.clone(),
            "nosuche".to_string(),
            1,
        ),
        (
            "an environment id at the member's length maximum",
            application.clone(),
            "e".repeat(NAME_MAX_LENGTH),
            2,
        ),
        (
            "an application id that was never minted",
            "zzzzzzz".to_string(),
            environment.clone(),
            1,
        ),
        (
            "an application id at the member's length maximum",
            "a".repeat(NAME_MAX_LENGTH),
            environment.clone(),
            7,
        ),
        (
            "an application id differing from the real one only in case",
            application.to_uppercase(),
            environment.clone(),
            1,
        ),
        (
            "neither identifier resolves",
            "zzzzzzz".to_string(),
            "nosuche".to_string(),
            99,
        ),
    ];

    for (case, application_id, environment_id, number) in &rows {
        let expected = format!(
            "Deployment with Application Id {application_id}, Environment Id {environment_id}, \
             and deploymentNumber {number} could not be found for account {account}."
        );
        for call in DEPLOYMENT_CALLS {
            let answer = call
                .call(&router, application_id, environment_id, *number)
                .await;
            assert_refused_as(case, call.operation(), &answer, &expected);
        }
    }

    // The environment the application holds was untouched by all of them.
    let held = json_call(
        &router,
        "GET",
        &format!("/applications/{application}/environments/{environment}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        held.status,
        200,
        "the environment the application holds must still be reported, got {} / {}",
        held.status,
        String::from_utf8_lossy(&held.body)
    );
}

/// A path that resolves no configuration profile is refused as that PROFILE by every
/// operation addressed at one, listing or validating what it holds — while the write that
/// mints a version into it resolves the path top-down and is refused as the APPLICATION when
/// that first level is the unresolvable one.
#[tokio::test]
async fn a_profile_path_that_misses_names_the_profile_for_its_contents() {
    let router = router();
    let account = account();
    let application = create_application(&router, "profile-contents-subject").await;
    let profile = create_profile(&router, &application, "addressed").await;
    let version = host_version(
        &router,
        &application,
        &profile,
        "the version a resolvable validation checks",
        br#"{"enabled":true}"#,
        None,
    )
    .await;
    let other_application = create_application(&router, "profile-contents-elsewhere").await;
    let other_profile = create_profile(&router, &other_application, "elsewhere").await;

    // (case, the ApplicationId the request carries, the ConfigurationProfileId it carries,
    // whether that ApplicationId resolves an application of this account).
    let rows: Vec<(&str, String, String, bool)> = vec![
        (
            "a profile id of the minted shape that was never minted",
            application.clone(),
            "nope123".to_string(),
            true,
        ),
        (
            "a profile id of one character",
            application.clone(),
            "p".to_string(),
            true,
        ),
        (
            "a profile id at the member's length maximum",
            application.clone(),
            "p".repeat(LONG_NAME_MAX_LENGTH),
            true,
        ),
        (
            "a profile id differing from the real one only in case",
            application.clone(),
            profile.to_uppercase(),
            true,
        ),
        (
            "a profile id that belongs to another application",
            application.clone(),
            other_profile.clone(),
            true,
        ),
        (
            "an application id that was never minted",
            "zzzzzzz".to_string(),
            profile.clone(),
            false,
        ),
        (
            "an application id of one character",
            "a".to_string(),
            profile.clone(),
            false,
        ),
        (
            "an application id at the member's length maximum",
            "a".repeat(NAME_MAX_LENGTH),
            profile.clone(),
            false,
        ),
        (
            "an application id differing from the real one only in case",
            application.to_uppercase(),
            profile.clone(),
            false,
        ),
        (
            "a real profile addressed through another application",
            other_application.clone(),
            profile.clone(),
            true,
        ),
        (
            "neither identifier resolves",
            "zzzzzzz".to_string(),
            "nope123".to_string(),
            false,
        ),
    ];

    let version = version.to_string();
    for (case, application_id, configuration_profile_id, application_resolves) in &rows {
        let profile_refusal = format!(
            "Configuration Profile with Application Id {application_id} and Configuration \
             Profile Id {configuration_profile_id} could not be found for account {account}."
        );
        let application_refusal = format!(
            "Application with Id {application_id} could not be found for account {account}."
        );
        for call in PROFILE_CALLS {
            let expected = if call.mints_a_resource() && !application_resolves {
                application_refusal.clone()
            } else {
                profile_refusal.clone()
            };
            let answer = call
                .call(&router, application_id, configuration_profile_id, &version)
                .await;
            assert_refused_as(case, call.operation(), &answer, &expected);
        }

        // Nothing was written into the profile that does exist: it still holds exactly the
        // one version it was given, and that version still validates.
        let listed = ProfileCall::ListHostedVersions
            .call(&router, &application, &profile, &version)
            .await;
        let numbers: Vec<i64> = listed
            .json()
            .get("Items")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("VersionNumber").and_then(Value::as_i64))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            numbers,
            vec![1],
            "case {case:?}: the refusals must leave the profile's versions alone, got {}",
            listed.json()
        );
        let validated = ProfileCall::Validate
            .call(&router, &application, &profile, &version)
            .await;
        assert_eq!(
            validated.status,
            204,
            "case {case:?}: the addressed validation must still answer the modelled 204, got {} \
             / {}",
            validated.status,
            String::from_utf8_lossy(&validated.body)
        );
    }
}
