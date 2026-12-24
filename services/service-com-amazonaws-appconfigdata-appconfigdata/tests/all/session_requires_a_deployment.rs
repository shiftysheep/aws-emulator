// SPDX-License-Identifier: CC0-1.0

//! What a configuration session may be opened over, driven end to end over HTTP.
//!
//! The rule under test, which is about the data plane's precondition and not about one
//! payload, one identifier spelling or one profile: `StartConfigurationSession` is a
//! session over a DEPLOYED configuration, so a triple whose configuration profile has no
//! configuration in service in the named environment is refused with the modelled
//! `ResourceNotFoundException` (404) reporting the `Deployment` as the missing resource,
//! and no token is minted. What makes a session possible is that some deployment of the
//! profile into that environment put a configuration in service and nothing undid it —
//! whatever stage that deployment is at — and the refusal lifts the moment one does.
//!
//! The second rule, about the same precondition one step further in: a session is over a
//! deployed configuration the service can READ, so a triple whose levels and whose
//! deployment all resolve while the configuration in force cannot be retrieved from the
//! store that holds it — an external source holding no version for the selector deployed —
//! is refused with the same modelled error
//! naming the `Configuration` and carrying the sentence that read answered with, rather than
//! being handed a token no poll of it could ever be served under. A session that IS minted
//! is minted bound to the configuration it was minted over.
//!
//! The third rule, which is what separates the two above from a store a caller PRUNES: a
//! deployment delivers the content of the version it names when its rollout starts, and the
//! environment serves what was delivered — so deleting the hosted configuration version a
//! standing deployment delivered takes that version out of the hosted store's own readers
//! and listings and withdraws nothing from the data plane. A session over the triple is
//! still started and still polls the deployed bytes.
//!
//! Every case drives real requests through the router harness the polling suite sets up
//! ([`super::configuration_session_poll::Emulator`]), which mounts AppConfigData and the
//! AppConfig control plane over one shared engine: the applications, environments,
//! configuration profiles, hosted configuration versions and deployments are created
//! through AppConfig's own operations, exactly as a client would create them, so the
//! precondition is established from the emulator's own state rather than written in by
//! hand.

use bytes::Bytes;
use service_com_amazonaws_appconfig_amazonappconfig::state::ENVIRONMENT_READY_FOR_DEPLOYMENT as READY_FOR_DEPLOYMENT;

use super::configuration_session_poll::{is_modelled_token, Emulator, Hierarchy};

/// The modelled `ResourceType` value for the resource that is missing when a profile has
/// never been deployed into an environment — one of the five the model's `ResourceType`
/// enum declares (`RESOURCE_TYPE_VALUES` in `src/ops/types/shared_types.rs`).
const RESOURCE_TYPE_DEPLOYMENT: &str = "Deployment";

/// The whole `Message` the refusal carries: fixed text with nothing interpolated into
/// it. Which parameters named the missing deployment travels in `ReferencedBy`.
const DEPLOYMENT_NOT_FOUND: &str = "Deployment not found";

/// The configuration profile every case starts a session over, and the sibling profile a
/// case may deploy instead.
const TARGET_PROFILE: &str = "TargetProfile";
/// See [`TARGET_PROFILE`].
const CONTROL_PROFILE: &str = "ControlProfile";

/// How a case spells the three identifiers of the triple it starts a session over: each
/// is documented as "the ID or the name" of its level, so the refusal must be the same
/// either way, and `ReferencedBy` must echo back whichever spelling the request used.
#[derive(Debug, Clone, Copy)]
enum Spelling {
    ByName,
    ById,
    /// The application by id, the environment by name, the profile by id.
    Mixed,
}

/// What exists around the triple under test, i.e. the reason it has no deployment.
#[derive(Debug, Clone, Copy)]
enum Setup {
    /// A sibling configuration profile in the same environment IS deployed; the profile
    /// under test is not. The deployed sibling is also the positive control.
    SiblingProfileDeployed,
    /// Nothing has been deployed into the environment at all.
    NothingDeployedInTheEnvironment,
    /// The very same configuration profile is deployed, but into ANOTHER environment of
    /// the application: a deployment is per environment, so this one is not one of the
    /// environment under test.
    DeployedIntoAnotherEnvironment,
}

/// One never-deployed triple. The rows differ along what the rule generalises over — why
/// the triple has no deployment, how the request spells its identifiers, and the form,
/// size and content type of the configuration eventually deployed to lift the refusal.
struct Case {
    name: &'static str,
    setup: Setup,
    spelling: Spelling,
    /// The `Type` the profile under test is created with; `None` declares none, which
    /// AppConfig stores as a freeform profile. Both serve their stored bytes unchanged.
    profile_type: Option<&'static str>,
    content: &'static [u8],
    content_type: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "a sibling profile is deployed, triple named by name, json document",
        setup: Setup::SiblingProfileDeployed,
        spelling: Spelling::ByName,
        profile_type: None,
        content: br#"{"restored":true}"#,
        content_type: "application/json",
    },
    Case {
        name: "a sibling profile is deployed, triple named by id, plain text",
        setup: Setup::SiblingProfileDeployed,
        spelling: Spelling::ById,
        profile_type: Some("AWS.Freeform"),
        content: b"on",
        content_type: "text/plain",
    },
    Case {
        name: "nothing deployed in the environment, ids and names mixed, yaml document",
        setup: Setup::NothingDeployedInTheEnvironment,
        spelling: Spelling::Mixed,
        profile_type: None,
        content: b"feature: on\nextra: 2\n",
        content_type: "application/x-yaml",
    },
    Case {
        name: "nothing deployed in the environment, triple named by name, non-utf8 blob",
        setup: Setup::NothingDeployedInTheEnvironment,
        spelling: Spelling::ByName,
        profile_type: None,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
    },
    Case {
        name: "the profile is deployed into another environment, triple named by id, json",
        setup: Setup::DeployedIntoAnotherEnvironment,
        spelling: Spelling::ById,
        profile_type: None,
        content: br#"{"tier":"one"}"#,
        content_type: "application/json",
    },
];

/// A triple with no deployment of its configuration profile is refused the session, with
/// the modelled error, the `Deployment` resource type, the fixed message and every
/// request member that named the missing deployment — and nothing is minted. Deploying a
/// configuration into that environment lifts the refusal, and the token the session then
/// returns polls the deployed bytes.
#[tokio::test]
async fn a_session_over_a_triple_with_no_deployment_is_refused_until_one_exists() {
    for case in CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator
            .create_hierarchy("MyApp", "Prod", CONTROL_PROFILE)
            .await;
        let target_profile_id = emulator
            .create_typed_profile(&hierarchy.application_id, TARGET_PROFILE, case.profile_type)
            .await;

        match case.setup {
            Setup::SiblingProfileDeployed => {
                emulator
                    .deploy(
                        &hierarchy,
                        &hierarchy.profile_id,
                        b"the sibling's configuration",
                        "text/plain",
                        None,
                    )
                    .await;
                // Positive control: the sibling profile HAS been deployed into this
                // environment, so a session over it is minted.
                let control = emulator
                    .session_token(
                        &hierarchy.application_name,
                        &hierarchy.environment_name,
                        &hierarchy.profile_name,
                    )
                    .await;
                assert!(
                    is_modelled_token(&control),
                    "case {name}: a deployed profile must still be given a session, got {control:?}"
                );
            }
            Setup::NothingDeployedInTheEnvironment => {}
            Setup::DeployedIntoAnotherEnvironment => {
                let other_environment_id = emulator
                    .create_environment(&hierarchy.application_id, "Beta")
                    .await;
                let elsewhere = Hierarchy {
                    environment_id: other_environment_id,
                    environment_name: "Beta".to_string(),
                    ..hierarchy.clone()
                };
                emulator
                    .deploy(
                        &elsewhere,
                        &target_profile_id,
                        b"deployed somewhere else",
                        "text/plain",
                        None,
                    )
                    .await;
            }
        }

        let (application, environment, profile) =
            spell(case.spelling, &hierarchy, &target_profile_id);
        let sessions_before = emulator.state().lock().sessions.len();

        let refused = emulator
            .post_json(
                "/configurationsessions",
                &format!(
                    r#"{{"ApplicationIdentifier":"{application}",
                          "EnvironmentIdentifier":"{environment}",
                          "ConfigurationProfileIdentifier":"{profile}"}}"#
                ),
            )
            .await;
        assert_eq!(
            refused.status,
            404,
            "case {name}: expected 404, got {} body {}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {name}: expected ResourceNotFoundException, got {}",
            refused.text()
        );
        assert_eq!(
            refused.header("x-amzn-errortype"),
            Some("ResourceNotFoundException"),
            "case {name}: expected the error type header, got {:?}",
            refused.header("x-amzn-errortype")
        );
        let body = refused.json();
        assert_eq!(
            body["ResourceType"].as_str(),
            Some(RESOURCE_TYPE_DEPLOYMENT),
            "case {name}: expected the Deployment resource type, got {}",
            refused.text()
        );
        assert_eq!(
            body["Message"].as_str(),
            Some(DEPLOYMENT_NOT_FOUND),
            "case {name}: expected the whole fixed message, got {}",
            refused.text()
        );
        // A deployment has no identifier of its own in the request: the triple is what
        // named it, so every one of the three members is reported as having referenced
        // it, each with the spelling the request used.
        for (member, identifier) in [
            ("ApplicationIdentifier", application.as_str()),
            ("EnvironmentIdentifier", environment.as_str()),
            ("ConfigurationProfileIdentifier", profile.as_str()),
        ] {
            assert_eq!(
                body["ReferencedBy"][member].as_str(),
                Some(identifier),
                "case {name}: expected ReferencedBy[{member}] to echo the request, got {}",
                refused.text()
            );
        }
        assert!(
            body["InitialConfigurationToken"].is_null(),
            "case {name}: a refused session must mint no token, got {}",
            refused.text()
        );
        assert_eq!(
            emulator.state().lock().sessions.len(),
            sessions_before,
            "case {name}: a refused session must persist nothing"
        );

        // The refusal is the precondition, not a verdict on the triple: once a
        // configuration is deployed into THIS environment for THIS profile, the same
        // call is served and its token polls the deployed bytes.
        emulator
            .deploy(
                &hierarchy,
                &target_profile_id,
                case.content,
                case.content_type,
                None,
            )
            .await;
        let served = emulator
            .post_json(
                "/configurationsessions",
                &format!(
                    r#"{{"ApplicationIdentifier":"{application}",
                          "EnvironmentIdentifier":"{environment}",
                          "ConfigurationProfileIdentifier":"{profile}"}}"#
                ),
            )
            .await;
        assert_eq!(
            served.status,
            201,
            "case {name}: a deployed triple must be given a session, got {} body {}",
            served.status,
            served.text()
        );
        let token = served.string("InitialConfigurationToken");
        assert!(
            is_modelled_token(&token),
            "case {name}: expected a well-formed token, got {token:?}"
        );
        let poll = emulator.get_latest_configuration(&token).await;
        assert_eq!(
            poll.status,
            200,
            "case {name}: the poll expected 200, got {} body {}",
            poll.status,
            poll.text()
        );
        assert_eq!(
            poll.body.as_ref(),
            case.content,
            "case {name}: the poll must serve the deployed bytes, got {:?}",
            poll.body.as_ref()
        );
        assert_eq!(
            poll.header("content-type"),
            Some(case.content_type),
            "case {name}: the poll must serve the deployed content type, got {:?}",
            poll.header("content-type")
        );
    }
}

/// The state a deployment of the profile is in when the session is started, the
/// `DeploymentState` AppConfig reports for it, and whether that leaves a configuration in
/// service for a session to be over.
struct DeploymentStateCase {
    name: &'static str,
    /// Whether the deployment's rollout window and bake time are moved into the past,
    /// which is what finishes it.
    settled: bool,
    /// Whether a caller stops the deployment, which undoes the configuration it put in
    /// force while leaving the deployment itself in the environment.
    stopped: bool,
    /// The `DeploymentState` values this leaves the deployment in, any of which the
    /// control plane may legitimately report by the time it is read (a stop starts a
    /// rollback the clock then finishes). The enum's members carry no `@enumValue` trait,
    /// so each goes on the wire as its own name; `DeploymentState` is listed for
    /// GetDeployment in the control plane's own `OPERATIONS.md`.
    states: &'static [&'static str],
    /// Whether a session is minted: it is exactly when the rollout of some deployment of
    /// the profile STANDS in that environment, which a rollback undoes.
    session_minted: bool,
}

const DEPLOYMENT_STATE_CASES: &[DeploymentStateCase] = &[
    DeploymentStateCase {
        name: "still monitoring its final bake time",
        settled: false,
        stopped: false,
        states: &["BAKING", "DEPLOYING"],
        session_minted: true,
    },
    DeploymentStateCase {
        name: "finished",
        settled: true,
        stopped: false,
        states: &["COMPLETE"],
        session_minted: true,
    },
    DeploymentStateCase {
        name: "undone by a caller's stop",
        settled: false,
        stopped: true,
        states: &["ROLLING_BACK", "ROLLED_BACK", "REVERTED"],
        // A rollback returns the environment to the configuration that preceded this
        // deployment, and there was none: nothing of this profile is in service here, so
        // there is no deployed configuration for a session to be over.
        session_minted: false,
    },
];

/// What opens a session is that the configuration profile has a configuration IN SERVICE in
/// the environment: a deployment still rolling out and one that finished both put one there,
/// whatever stage they are at, while one a caller undid left none — and the currency of the
/// configuration a session IS opened over is a question for the poll, not for the session.
#[tokio::test]
async fn a_session_is_minted_for_a_deployment_that_put_a_configuration_in_service() {
    for case in DEPLOYMENT_STATE_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator
            .create_hierarchy("MyApp", "Prod", TARGET_PROFILE)
            .await;
        let number = if case.settled {
            emulator
                .deploy_numbered(
                    &hierarchy,
                    &hierarchy.profile_id,
                    b"deployed once",
                    "text/plain",
                    None,
                )
                .await
        } else {
            // The row needs the deployment still in flight, which is what it is until the
            // stages the clock owes it fall due.
            emulator
                .deploy_in_flight(
                    &hierarchy,
                    &hierarchy.profile_id,
                    b"deployed once",
                    "text/plain",
                    None,
                )
                .await
        };
        if case.stopped {
            emulator.stop_deployment(&hierarchy, number).await;
        }

        // The state is read back from the control plane, so the row asserts against
        // what AppConfig itself reports rather than against an assumption.
        let reported = deployment_state(&emulator, &hierarchy, number).await;
        assert!(
            case.states.contains(&reported.as_str()),
            "case {name}: expected one of {:?}, control plane reports {reported}",
            case.states
        );

        if case.session_minted {
            let token = emulator
                .session_token(
                    &hierarchy.application_name,
                    &hierarchy.environment_name,
                    &hierarchy.profile_name,
                )
                .await;
            assert!(
                is_modelled_token(&token),
                "case {name}: a deployment in state {reported} put a configuration in service, \
                 so it must open a session, got {token:?}"
            );
            continue;
        }

        let application = &hierarchy.application_name;
        let environment = &hierarchy.environment_name;
        let profile = &hierarchy.profile_name;
        let refused = emulator
            .post_json(
                "/configurationsessions",
                &format!(
                    r#"{{"ApplicationIdentifier":"{application}",
                          "EnvironmentIdentifier":"{environment}",
                          "ConfigurationProfileIdentifier":"{profile}"}}"#
                ),
            )
            .await;
        assert_eq!(
            refused.status,
            404,
            "case {name}: a deployment in state {reported} left no configuration in service, so \
             the session must be refused 404, got {} body {}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {name}: expected ResourceNotFoundException, got {}",
            refused.text()
        );
        let body = refused.json();
        assert_eq!(
            body["ResourceType"].as_str(),
            Some(RESOURCE_TYPE_DEPLOYMENT),
            "case {name}: expected the Deployment resource type, got {}",
            refused.text()
        );
        assert_eq!(
            body["Message"].as_str(),
            Some(DEPLOYMENT_NOT_FOUND),
            "case {name}: expected the whole fixed message, got {}",
            refused.text()
        );
        assert!(
            body["InitialConfigurationToken"].is_null(),
            "case {name}: a refused session must mint no token, got {}",
            refused.text()
        );
    }
}

/// The `DeploymentState` the AppConfig control plane reports for one deployment.
async fn deployment_state(emulator: &Emulator, hierarchy: &Hierarchy, number: i64) -> String {
    let application_id = &hierarchy.application_id;
    let environment_id = &hierarchy.environment_id;
    let reply = emulator
        .send(
            "GET",
            &format!(
                "/applications/{application_id}/environments/{environment_id}\
                 /deployments/{number}"
            ),
            "application/json",
            &[],
            Bytes::new(),
        )
        .await;
    assert_eq!(
        reply.status,
        200,
        "GetDeployment({number}): expected 200, got {} body {}",
        reply.status,
        reply.text()
    );
    reply.string("State")
}

/// The three identifiers as a case spells them: ids, names, or a mixture.
fn spell(
    spelling: Spelling,
    hierarchy: &Hierarchy,
    target_profile_id: &str,
) -> (String, String, String) {
    match spelling {
        Spelling::ByName => (
            hierarchy.application_name.clone(),
            hierarchy.environment_name.clone(),
            TARGET_PROFILE.to_string(),
        ),
        Spelling::ById => (
            hierarchy.application_id.clone(),
            hierarchy.environment_id.clone(),
            target_profile_id.to_string(),
        ),
        Spelling::Mixed => (
            hierarchy.application_id.clone(),
            hierarchy.environment_name.clone(),
            target_profile_id.to_string(),
        ),
    }
}

// =============================================================================
// A deployed configuration a reader cannot READ is no configuration to be over
// =============================================================================

/// The modelled `ResourceType` for the configuration itself, which is the resource that is
/// missing when the triple's three levels and its deployment all resolve but the
/// configuration in force cannot be retrieved — one of the five the model's `ResourceType`
/// enum declares (`RESOURCE_TYPE_VALUES` in `src/ops/types/shared_types.rs`).
const RESOURCE_TYPE_CONFIGURATION: &str = "Configuration";

/// The predefined deployment strategy that reaches every target at once, so the deployments
/// below are in force for every session once their stages have fallen due
/// (`…appconfig…::state::PREDEFINED_DEPLOYMENT_STRATEGIES`).
const ALL_AT_ONCE: &str = "AppConfig.AllAtOnce";

/// A documented external configuration source: "For an Amazon Web Services CodePipeline
/// pipeline, specify the URI in the following format: `codepipeline`://<pipeline name>"
/// (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",
/// member="LocationUri")`, the AppConfig control plane's own model). The store holds no
/// version for any selector here, which is an external source that cannot answer the read a
/// reader of the deployed configuration makes.
const PIPELINE_SOURCE: &str = "codepipeline://fleet-release-pipeline";
/// See [`PIPELINE_SOURCE`].
const OTHER_PIPELINE_SOURCE: &str = "codepipeline://canary-release-pipeline";

/// WHERE the configuration a standing deployment put in force lives, and what leaves it
/// unreadable.
///
/// Pruning AppConfig's OWN hosted store is not one of them: a deployment delivers the
/// content of the version it names, so deleting that version leaves the configuration in
/// force readable (`a_pruned_hosted_version_is_still_served_from_what_was_deployed`).
#[derive(Debug, Clone, Copy)]
enum Unreadable {
    /// An external source the profile's `LocationUri` points at, which holds no version for
    /// the selector the deployment recorded.
    SourceHoldsNoVersion {
        location_uri: &'static str,
        configuration_version: &'static str,
    },
}

/// One triple whose deployed configuration cannot be read. The rows differ along what the
/// rule generalises over: WHICH store the configuration lives in, how it came to be
/// unreadable, which version the standing deployment names, and how the request spells the
/// triple.
struct UnreadableCase {
    name: &'static str,
    unreadable: Unreadable,
    /// Whether the request names the triple by id rather than by name — each identifier is
    /// "the ID or the name" of its level, and the refusal is the same either way.
    by_id: bool,
}

const UNREADABLE_CASES: &[UnreadableCase] = &[
    UnreadableCase {
        name: "the external source holds no version for the selector deployed, named by id",
        unreadable: Unreadable::SourceHoldsNoVersion {
            location_uri: PIPELINE_SOURCE,
            configuration_version: "1",
        },
        by_id: true,
    },
    UnreadableCase {
        name: "the external source holds no version for a labelled selector, named by name",
        unreadable: Unreadable::SourceHoldsNoVersion {
            location_uri: OTHER_PIPELINE_SOURCE,
            configuration_version: "release-42",
        },
        by_id: false,
    },
];

/// RULE: a session is over a deployed configuration the service can actually READ, so a
/// triple whose levels and whose deployment all resolve while the configuration in force
/// cannot be retrieved from the store that holds it is refused the session with the modelled
/// `ResourceNotFoundException` (404) naming the `Configuration` and carrying the sentence
/// that read answered with — the same refusal a poll of that triple is given — and mints no
/// token and persists nothing. Whichever store the configuration lives in, and whichever
/// version the standing deployment names.
#[tokio::test]
async fn a_session_whose_deployed_configuration_cannot_be_read_is_refused_the_configuration() {
    for case in UNREADABLE_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator
            .create_hierarchy("MyApp", "Prod", CONTROL_PROFILE)
            .await;

        // The positive control: a sibling profile whose hosted configuration IS readable,
        // deployed into the same environment, so the refusal below is about the triple under
        // test and not about the endpoint.
        emulator
            .deploy(
                &hierarchy,
                &hierarchy.profile_id,
                b"the sibling's configuration",
                "text/plain",
                None,
            )
            .await;

        let (profile_id, profile_name, expected_version, location_uri) = match case.unreadable {
            Unreadable::SourceHoldsNoVersion {
                location_uri,
                configuration_version,
            } => {
                let profile_id =
                    create_sourced_profile(&emulator, &hierarchy.application_id, location_uri).await;
                deploy_sourced(&emulator, &hierarchy, &profile_id, configuration_version).await;
                (
                    profile_id,
                    SOURCED_PROFILE.to_string(),
                    configuration_version.to_string(),
                    location_uri,
                )
            }
        };

        let (application, environment, profile) = if case.by_id {
            (
                hierarchy.application_id.clone(),
                hierarchy.environment_id.clone(),
                profile_id.clone(),
            )
        } else {
            (
                hierarchy.application_name.clone(),
                hierarchy.environment_name.clone(),
                profile_name,
            )
        };
        // The sentence the reader of the configuration answers with, as the service words
        // it: the read of the external source the profile points at could not be answered
        // (`…appconfig…::state::configuration_sources::SourceUnavailable::refusal_message`),
        // derived from the request's own spelling of the profile and from the version the
        // standing deployment recorded.
        let expected_message = format!(
            "Configuration version '{expected_version}' of configuration profile \
             '{profile}' could not be retrieved from {location_uri}."
        );

        let sessions_before = emulator.state().lock().sessions.len();
        let refused = emulator
            .post_json(
                "/configurationsessions",
                &format!(
                    r#"{{"ApplicationIdentifier":"{application}",
                          "EnvironmentIdentifier":"{environment}",
                          "ConfigurationProfileIdentifier":"{profile}"}}"#
                ),
            )
            .await;
        assert_eq!(
            refused.status,
            404,
            "case {name}: a session over a configuration no store holds expected 404, got {} \
             body {}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            refused.error_code(),
            "ResourceNotFoundException",
            "case {name}: expected ResourceNotFoundException, got {}",
            refused.text()
        );
        let body = refused.json();
        assert_eq!(
            body["ResourceType"].as_str(),
            Some(RESOURCE_TYPE_CONFIGURATION),
            "case {name}: expected the Configuration resource type, got {}",
            refused.text()
        );
        assert_eq!(
            body["Message"].as_str(),
            Some(expected_message.as_str()),
            "case {name}: expected the read's own sentence {expected_message:?}, got {}",
            refused.text()
        );
        // The configuration is named by no identifier of the request, so the refusal
        // references no parameter at all rather than an empty map.
        assert!(
            body["ReferencedBy"].is_null(),
            "case {name}: the configuration is named by no request member, so ReferencedBy \
             must be absent, got {}",
            refused.text()
        );
        assert!(
            body["InitialConfigurationToken"].is_null(),
            "case {name}: a refused session must mint no token, got {}",
            refused.text()
        );
        assert_eq!(
            emulator.state().lock().sessions.len(),
            sessions_before,
            "case {name}: a refused session must persist nothing"
        );

        // And the refusal is about this triple alone: the sibling profile whose hosted
        // configuration is readable still opens a session.
        let control = emulator
            .session_token(
                &hierarchy.application_name,
                &hierarchy.environment_name,
                &hierarchy.profile_name,
            )
            .await;
        assert!(
            is_modelled_token(&control),
            "case {name}: a profile whose configuration is readable must still be given a \
             session, got {control:?}"
        );
    }
}

/// RULE, the other half: a session IS minted over a configuration the service can read, and
/// it is minted BOUND to that configuration — the one its polls are served from while the
/// control plane still has it in force — so the refusal above is a precondition and not a
/// verdict on the triple: deploying a readable version lifts it, and the token the
/// session then returns polls those bytes.
#[tokio::test]
async fn a_minted_session_is_bound_to_the_configuration_it_was_minted_over() {
    const RESTORED: &[u8] = b"release: second\n";

    let emulator = Emulator::new();
    let hierarchy = emulator.create_hierarchy("MyApp", "Prod", TARGET_PROFILE).await;

    // Nothing has been deployed into the environment yet, so the triple has no configuration
    // for a session to be over.
    let refused = emulator
        .post_json(
            "/configurationsessions",
            &format!(
                r#"{{"ApplicationIdentifier":"{}",
                      "EnvironmentIdentifier":"{}",
                      "ConfigurationProfileIdentifier":"{}"}}"#,
                hierarchy.application_name, hierarchy.environment_name, hierarchy.profile_name
            ),
        )
        .await;
    assert_eq!(
        refused.status,
        404,
        "a session over a triple nothing was deployed into expected 404, got {} body {}",
        refused.status,
        refused.text()
    );

    // A readable version is deployed, so the triple has a configuration a session can
    // be over.
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            RESTORED,
            "application/x-yaml",
            Some("release-two"),
        )
        .await;
    let token = emulator
        .session_token(
            &hierarchy.application_name,
            &hierarchy.environment_name,
            &hierarchy.profile_name,
        )
        .await;

    // The mint RESOLVED that configuration, so the stored session carries it: what every
    // token of the session's poll chain is served from while the triple cannot be
    // re-resolved (`state::Session::bound_configuration`).
    let bound = emulator
        .state()
        .lock()
        .session(&token)
        .unwrap_or_else(|| panic!("no session is stored under the minted token"))
        .bound_configuration
        .clone()
        .unwrap_or_else(|| {
            panic!(
                "a session minted over a readable configuration must be bound to it, got no \
                 binding"
            )
        });
    assert_eq!(
        bound.content.as_slice(),
        RESTORED,
        "the session must be bound to the configuration in force, got {:?}",
        String::from_utf8_lossy(&bound.content)
    );
    assert_eq!(
        bound.content_type, "application/x-yaml",
        "the binding must carry the deployed version's content type, got {:?}",
        bound.content_type
    );
    assert_eq!(
        bound.version_label.as_deref(),
        Some("release-two"),
        "the binding must carry the deployed version's label, got {:?}",
        bound.version_label
    );

    // And the token polls those same bytes, which is the round trip the mint promised.
    let poll = emulator.get_latest_configuration(&token).await;
    assert_eq!(
        poll.status,
        200,
        "the first poll of the minted session expected 200, got {} body {}",
        poll.status,
        poll.text()
    );
    assert_eq!(
        poll.body.as_ref(),
        RESTORED,
        "the poll must serve the configuration the session was minted over, got {:?}",
        String::from_utf8_lossy(&poll.body)
    );
    assert_eq!(
        poll.header("content-type"),
        Some("application/x-yaml"),
        "the poll must serve the deployed version's content type, got {:?}",
        poll.header("content-type")
    );
}

// =============================================================================
// Pruning the hosted store withdraws nothing a deployment already delivered
// =============================================================================

/// One hosted configuration version pruned AFTER the deployment that delivered it, through
/// `DeleteHostedConfigurationVersion`.
///
/// The rows differ along what the rule generalises over: the form and the media type of the
/// configuration in service, whether the version it came from carried a label, how many
/// versions the profile held when the one in force was pruned — so the prune either empties
/// the hosted store or leaves earlier versions in it — and how the request spells the triple.
struct PrunedCase {
    name: &'static str,
    /// How many hosted versions the profile is given, each deployed in turn: the LAST is the
    /// one in force, and the one the prune takes away.
    versions_before: usize,
    content: &'static [u8],
    content_type: &'static str,
    version_label: Option<&'static str>,
    /// Whether the request names the triple by id rather than by name — each identifier is
    /// "the ID or the name" of its level, and the answer is the same either way.
    by_id: bool,
}

const PRUNED_CASES: &[PrunedCase] = &[
    PrunedCase {
        name: "the only hosted version the deployment delivered is pruned, named by name",
        versions_before: 1,
        content: br#"{"feature":"on"}"#,
        content_type: "application/json",
        version_label: None,
        by_id: false,
    },
    PrunedCase {
        name: "the labelled version in force is pruned while an earlier one remains, named by id",
        versions_before: 2,
        content: b"feature: on\n",
        content_type: "application/x-yaml",
        version_label: Some("release-two"),
        by_id: true,
    },
    PrunedCase {
        name: "a pruned version of bytes that are not text at all, named by id",
        versions_before: 1,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        version_label: None,
        by_id: true,
    },
    PrunedCase {
        name: "the newest of three hosted versions is pruned, named by name",
        versions_before: 3,
        content: b"on",
        content_type: "text/plain",
        version_label: Some("release-three"),
        by_id: false,
    },
];

/// RULE: a deployment DELIVERS the content of the version it names when its rollout starts,
/// and the environment serves what was delivered — so deleting that hosted configuration
/// version afterwards takes it out of the hosted store's own readers and listings and
/// withdraws nothing from the data plane: a session over the triple is still started (201,
/// with a token), its poll is still served the deployed bytes and their content type, the
/// environment is still `ReadyForDeployment`, and a session started before the prune keeps
/// polling with no refusal owed.
#[tokio::test]
async fn a_pruned_hosted_version_is_still_served_from_what_was_deployed() {
    for case in PRUNED_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator.create_hierarchy("MyApp", "Prod", TARGET_PROFILE).await;

        // The versions that precede the one in force, each deployed in turn so the prune
        // below takes away the version the STANDING deployment delivered.
        for earlier in 1..case.versions_before {
            let filler = format!("earlier release {earlier}");
            emulator
                .deploy(
                    &hierarchy,
                    &hierarchy.profile_id,
                    filler.as_bytes(),
                    "text/plain",
                    None,
                )
                .await;
        }
        emulator
            .deploy(
                &hierarchy,
                &hierarchy.profile_id,
                case.content,
                case.content_type,
                case.version_label,
            )
            .await;

        let (application, environment, profile) = if case.by_id {
            (
                hierarchy.application_id.as_str(),
                hierarchy.environment_id.as_str(),
                hierarchy.profile_id.as_str(),
            )
        } else {
            (
                hierarchy.application_name.as_str(),
                hierarchy.environment_name.as_str(),
                hierarchy.profile_name.as_str(),
            )
        };

        // A client already polling when the prune happens, so the rule covers the session
        // that exists as well as the one started afterwards.
        let polling = emulator
            .session_token(application, environment, profile)
            .await;
        let served = emulator.get_latest_configuration(&polling).await;
        assert_eq!(
            served.status,
            200,
            "case {name}: the poll before the prune expected 200, got {} body {}",
            served.status,
            served.text()
        );
        assert_eq!(
            served.body.as_ref(),
            case.content,
            "case {name}: the poll before the prune must serve the deployed bytes, got {:?}",
            served.body.as_ref()
        );
        let polling = served.next_token();

        // WHICH hosted version the standing deployment delivered, read off the control plane
        // rather than assumed — and it is that version the prune takes away.
        let held = hosted_versions(&emulator, &hierarchy.application_id, &hierarchy.profile_id).await;
        let deployed_version = held
            .iter()
            .copied()
            .max()
            .unwrap_or_else(|| panic!("case {name}: the profile must hold the versions deployed"));
        delete_hosted_version(
            &emulator,
            &hierarchy.application_id,
            &hierarchy.profile_id,
            deployed_version,
        )
        .await;

        // The hosted STORE no longer holds it: its reader misses and its listing drops it,
        // while every earlier version the profile holds is untouched.
        let read_back = emulator
            .send(
                "GET",
                &format!(
                    "/applications/{}/configurationprofiles/{}\
                     /hostedconfigurationversions/{deployed_version}",
                    hierarchy.application_id, hierarchy.profile_id
                ),
                "application/json",
                &[],
                Bytes::new(),
            )
            .await;
        assert_eq!(
            read_back.status,
            404,
            "case {name}: GetHostedConfigurationVersion({deployed_version}) after its delete \
             expected 404, got {} body {}",
            read_back.status,
            read_back.text()
        );
        let still_held =
            hosted_versions(&emulator, &hierarchy.application_id, &hierarchy.profile_id).await;
        assert!(
            !still_held.contains(&deployed_version),
            "case {name}: the pruned version must no longer be listed, got {still_held:?}"
        );
        assert_eq!(
            still_held.len(),
            case.versions_before - 1,
            "case {name}: only the pruned version may be gone, got {still_held:?}"
        );

        // THE RULE, first half: a NEW session over the same triple is still started.
        let started = emulator
            .post_json(
                "/configurationsessions",
                &format!(
                    r#"{{"ApplicationIdentifier":"{application}",
                          "EnvironmentIdentifier":"{environment}",
                          "ConfigurationProfileIdentifier":"{profile}"}}"#
                ),
            )
            .await;
        assert_eq!(
            started.status,
            201,
            "case {name}: a session over a pruned but still deployed configuration expected \
             201, got {} body {}",
            started.status,
            started.text()
        );
        let token = started.string("InitialConfigurationToken");
        assert!(
            is_modelled_token(&token),
            "case {name}: expected a modelled configuration token, got {token:?}"
        );

        // ...and its poll is served what the deployment DELIVERED: the bytes, the media type
        // the delivered version declared them by, and the label it carried.
        let poll = emulator.get_latest_configuration(&token).await;
        assert_eq!(
            poll.status,
            200,
            "case {name}: the poll of the new session expected 200, got {} body {}",
            poll.status,
            poll.text()
        );
        assert_eq!(
            poll.body.as_ref(),
            case.content,
            "case {name}: the poll must serve the deployed bytes, got {:?}",
            poll.body.as_ref()
        );
        assert_eq!(
            poll.header("content-type"),
            Some(case.content_type),
            "case {name}: expected the delivered content type {}, got {:?}",
            case.content_type,
            poll.header("content-type")
        );
        assert_eq!(
            poll.header("version-label"),
            case.version_label,
            "case {name}: expected the delivered version label {:?}, got {:?}",
            case.version_label,
            poll.header("version-label")
        );

        // The environment is untouched by the prune: nothing is deploying or rolling back,
        // so it is ready for the next deployment.
        let read = emulator
            .send(
                "GET",
                &format!(
                    "/applications/{}/environments/{}",
                    hierarchy.application_id, hierarchy.environment_id
                ),
                "application/json",
                &[],
                Bytes::new(),
            )
            .await;
        assert_eq!(
            read.status,
            200,
            "case {name}: GetEnvironment expected 200, got {} body {}",
            read.status,
            read.text()
        );
        assert_eq!(
            read.json()["State"].as_str(),
            Some(READY_FOR_DEPLOYMENT),
            "case {name}: expected the environment to be {READY_FOR_DEPLOYMENT}, got {}",
            read.text()
        );

        // THE RULE, second half: the session that was already polling is undisturbed — it
        // holds the version in force, so its poll is the no-change answer, and nothing about
        // the prune makes a refusal due for its chain.
        let after = emulator.get_latest_configuration(&polling).await;
        assert_eq!(
            after.status,
            200,
            "case {name}: the poll after the prune expected 200, got {} body {}",
            after.status,
            after.text()
        );
        assert!(
            after.body.is_empty(),
            "case {name}: the polling client already holds the version in force, so its poll \
             must serve no content, got {:?}",
            after.body.as_ref()
        );
        let deadline = emulator.withdrawal_deadline(&after.next_token());
        assert_eq!(
            deadline, None,
            "case {name}: pruning the hosted store withdraws nothing, so no refusal may fall \
             due for the chain, got {deadline:?}"
        );
    }
}

/// The name the external-source profile is created under.
const SOURCED_PROFILE: &str = "SourcedProfile";

/// Create a configuration profile whose `LocationUri` points at an external source, through
/// AppConfig's own `CreateConfigurationProfile`.
///
/// A `codepipeline://` location needs no `RetrievalRoleArn`: "A retrieval role ARN is not
/// required for configurations stored in CodePipeline or the AppConfig hosted configuration
/// store" (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",
/// member="RetrievalRoleArn")`).
async fn create_sourced_profile(
    emulator: &Emulator,
    application_id: &str,
    location_uri: &str,
) -> String {
    let created = emulator
        .post_json(
            &format!("/applications/{application_id}/configurationprofiles"),
            &format!(r#"{{"Name":"{SOURCED_PROFILE}","LocationUri":"{location_uri}"}}"#),
        )
        .await;
    assert_eq!(
        created.status,
        201,
        "CreateConfigurationProfile({location_uri}): expected 201, got {} body {}",
        created.status,
        created.text()
    );
    created.string("Id")
}

/// Deploy the version `configuration_version` of an external-source profile and let the
/// stages the clock owes that deployment fall due, so its rollout is in force for every
/// session.
async fn deploy_sourced(
    emulator: &Emulator,
    hierarchy: &Hierarchy,
    profile_id: &str,
    configuration_version: &str,
) {
    let application_id = &hierarchy.application_id;
    let environment_id = &hierarchy.environment_id;
    let started = emulator
        .post_json(
            &format!("/applications/{application_id}/environments/{environment_id}/deployments"),
            &format!(
                r#"{{"DeploymentStrategyId":"{ALL_AT_ONCE}",
                      "ConfigurationProfileId":"{profile_id}",
                      "ConfigurationVersion":"{configuration_version}"}}"#
            ),
        )
        .await;
    assert_eq!(
        started.status,
        201,
        "StartDeployment({configuration_version}): expected 201, got {} body {}",
        started.status,
        started.text()
    );
    emulator.settle_deployments(hierarchy);
}

/// The hosted configuration version numbers AppConfig reports for a configuration profile.
async fn hosted_versions(emulator: &Emulator, application_id: &str, profile_id: &str) -> Vec<i64> {
    let listed = emulator
        .send(
            "GET",
            &format!(
                "/applications/{application_id}/configurationprofiles/{profile_id}\
                 /hostedconfigurationversions"
            ),
            "application/json",
            &[],
            Bytes::new(),
        )
        .await;
    assert_eq!(
        listed.status,
        200,
        "ListHostedConfigurationVersions: expected 200, got {} body {}",
        listed.status,
        listed.text()
    );
    listed.json()["Items"]
        .as_array()
        .unwrap_or_else(|| panic!("no Items in {}", listed.text()))
        .iter()
        .map(|item| {
            item["VersionNumber"]
                .as_i64()
                .unwrap_or_else(|| panic!("no VersionNumber in {item}"))
        })
        .collect()
}

/// Delete one hosted configuration version through AppConfig's own operation, which leaves
/// a deployment that names it standing and naming a version the store no longer holds.
async fn delete_hosted_version(
    emulator: &Emulator,
    application_id: &str,
    profile_id: &str,
    version: i64,
) {
    let deleted = emulator
        .send(
            "DELETE",
            &format!(
                "/applications/{application_id}/configurationprofiles/{profile_id}\
                 /hostedconfigurationversions/{version}"
            ),
            "application/json",
            &[],
            Bytes::new(),
        )
        .await;
    assert_eq!(
        deleted.status,
        204,
        "DeleteHostedConfigurationVersion({version}): expected 204, got {} body {}",
        deleted.status,
        deleted.text()
    );
}
