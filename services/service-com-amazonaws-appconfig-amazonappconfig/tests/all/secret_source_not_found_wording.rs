// SPDX-License-Identifier: CC0-1.0

//! How AppConfig WORDS a configuration it could not resolve at a `secretsmanager://` source.
//!
//! RULE: a configuration AppConfig cannot resolve at a secret source is refused as that SOURCE
//! not being resolvable — `ResourceNotFoundException` (HTTP 404), whose `Message` is the fixed
//! text `Secret `, then the `LocationUri` exactly as the profile spelled it, then the fixed text
//! ` not found` — and not in the terms of the lookup AppConfig made inside that source, so a
//! `VersionId` the secret never minted and a secret that resolves to nothing are reported the one
//! way. `StartDeployment` models that class for this refusal
//! (`smithy_query(query="operation",operation="StartDeployment")`:
//! `ResourceNotFoundException` 404) and words no message, so the sentence is the service's own
//! (`state::source_retrieval::secret::secret_not_found_message`).
//!
//! The rows differ along the one variable part of that sentence — the location the profile points
//! at: a plain secret name, a hierarchical one, and the secret's own ARN, which Secrets Manager
//! resolves the same secret by — and, within each row, along the shape of the
//! `ConfigurationVersion` the secret holds nothing under.
//!
//! The secret is a record of Secrets Manager's own store, so it is written through that service's
//! own wire, with AppConfig and Secrets Manager mounted beside one another on ONE engine the way
//! the assembled emulator mounts them.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile_from, instant_deployment_strategy,
    json_call, Answer, RETRIEVAL_ROLE,
};
use crate::secret_sourced_configuration::secrets;

/// How a row's `LocationUri` names the secret.
#[derive(Debug, Clone, Copy)]
enum NamedBy {
    /// The name Secrets Manager holds the secret under.
    Name,
    /// The secret's full ARN, as `CreateSecret` answered it.
    Arn,
}

/// One row of the rule: the secret a profile points at, how its location names it, and the
/// identifiers the deployment names that the secret holds no version under.
struct Row {
    /// The row's name, which every assertion of it reports.
    case: &'static str,
    /// The name Secrets Manager holds the secret under.
    secret_name: &'static str,
    /// Which spelling the profile's `LocationUri` carries.
    named_by: NamedBy,
    /// The `ConfigurationVersion` values the secret never minted, each refused the same way.
    never_minted: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a plain secret name",
        secret_name: "wording-fleet-config",
        named_by: NamedBy::Name,
        never_minted: &[
            // A `VersionId` of the shape Secrets Manager mints itself, which no write of this
            // secret used.
            "11111111-2222-3333-4444-555555555555",
            // A `ClientRequestToken` — "if you generate a raw HTTP request you must generate a
            // ClientRequestToken yourself", and that token IS the new version's id — that no
            // write of this secret used either.
            "wording-never-written-token-aaaaaaa",
        ],
    },
    Row {
        case: "a hierarchical secret name",
        secret_name: "wording/eu/limits",
        named_by: NamedBy::Name,
        never_minted: &["99999999-8888-7777-6666-555555555555"],
    },
    Row {
        case: "the secret's own ARN",
        secret_name: "wording-arn-named-config",
        named_by: NamedBy::Arn,
        never_minted: &["abcdefab-1234-5678-9abc-abcdefabcdef"],
    },
];

/// AppConfig and Secrets Manager on ONE engine, reached through the router the way the assembled
/// emulator reaches them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(engine),
    );
    router
}

/// Create `row`'s secret with one version, answering the `VersionId` Secrets Manager minted and
/// the secret's ARN as it reported them.
async fn create_secret(router: &MultiServiceRouter, row: &Row, token: &str) -> (String, String) {
    let created = secrets(
        router,
        "CreateSecret",
        &json!({
            "Name": row.secret_name,
            "SecretString": r#"{"retries":3}"#,
            "ClientRequestToken": token,
        }),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "case {:?}: CreateSecret({:?}) must succeed, got {} / {}",
        row.case,
        row.secret_name,
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let version_id = created.string("VersionId").unwrap_or_else(|| {
        panic!(
            "case {:?}: CreateSecret answered no VersionId: {}",
            row.case,
            String::from_utf8_lossy(&created.body)
        )
    });
    let arn = created.string("ARN").unwrap_or_else(|| {
        panic!(
            "case {:?}: CreateSecret answered no ARN: {}",
            row.case,
            String::from_utf8_lossy(&created.body)
        )
    });
    (version_id, arn)
}

/// Start a deployment of `configuration_version` into the triple, answering what
/// `StartDeployment` said.
async fn start_deployment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
    strategy: &str,
    configuration_version: &str,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &json!({
            "DeploymentStrategyId": strategy,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": configuration_version,
        }),
    )
    .await
}

/// The profile of `row`, pointing at the secret through the spelling the row names.
async fn secret_backed_profile(
    router: &MultiServiceRouter,
    application: &str,
    row: &Row,
    location_uri: &str,
) -> String {
    create_profile_from(
        router,
        application,
        row.case,
        &json!({
            "Name": "secret-source-wording-profile",
            "LocationUri": location_uri,
            "RetrievalRoleArn": RETRIEVAL_ROLE,
            "Type": "AWS.Freeform",
        }),
    )
    .await
    .string("Id")
    .unwrap_or_else(|| panic!("case {:?}: CreateConfigurationProfile answered no Id", row.case))
}

/// RULE (above): a deployment naming a `ConfigurationVersion` the secret holds nothing under is
/// refused `ResourceNotFoundException`, worded as the SOURCE not being resolvable — `Secret `,
/// the location the profile spelled, ` not found` — whichever spelling that location carries and
/// whatever shape the unheld identifier has; and the version the secret DOES hold still deploys,
/// so nothing about the refusal is blanket.
#[tokio::test]
async fn an_unresolved_secret_source_is_refused_in_the_sources_own_terms() {
    let router = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // "ClientRequestToken … Member must have length greater than or equal to 32" (Secrets
        // Manager's own `CreateSecret` constraint), and that token IS the new version's id.
        let token = format!("wording-held-token-{index}-aaaaaaaaaaaaaaaaaa");
        let (held_version, arn) = create_secret(&router, row, &token).await;
        let location_uri = match row.named_by {
            NamedBy::Name => format!("secretsmanager://{}", row.secret_name),
            NamedBy::Arn => format!("secretsmanager://{arn}"),
        };
        let application = create_application(&router, &format!("secret-wording-app-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let strategy =
            instant_deployment_strategy(&router, &format!("instant-secret-wording-{index}")).await;
        let profile = secret_backed_profile(&router, &application, row, &location_uri).await;

        for configuration_version in row.never_minted {
            let refused = start_deployment(
                &router,
                &application,
                &environment,
                &profile,
                &strategy,
                configuration_version,
            )
            .await;
            assert_eq!(
                refused.status,
                404,
                "case {case:?}: StartDeployment({configuration_version:?}) must be refused 404, \
                 got {} / {}",
                refused.status,
                String::from_utf8_lossy(&refused.body)
            );
            assert!(
                refused.error_code().ends_with("ResourceNotFoundException"),
                "case {case:?}: StartDeployment({configuration_version:?}) must be refused \
                 ResourceNotFoundException, got {:?}",
                refused.error_code()
            );
            let message = refused.string("Message").unwrap_or_default();
            let expected = format!("Secret {location_uri} not found");
            assert_eq!(
                message, expected,
                "case {case:?}: StartDeployment({configuration_version:?}) must be worded as the \
                 source not being resolvable, expected {expected:?}, got {message:?}"
            );
            // The sentence says nothing of the lookup AppConfig made INSIDE the source: it names
            // neither the version the request asked for nor the profile.
            assert!(
                !message.contains(configuration_version) && !message.contains(&profile),
                "case {case:?}: the refusal must state the source alone, got {message:?}"
            );
        }

        // Nothing was deployed, so the version the secret DOES hold deploys as this
        // environment's first deployment.
        let accepted = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &held_version,
        )
        .await;
        assert_eq!(
            accepted.status,
            201,
            "case {case:?}: StartDeployment({held_version:?}) must be accepted, got {} / {}",
            accepted.status,
            String::from_utf8_lossy(&accepted.body)
        );
        assert_eq!(
            accepted.json()["DeploymentNumber"].as_i64(),
            Some(1),
            "case {case:?}: the refusals must consume no deployment number, got {}",
            accepted.json()
        );
    }
}

/// RULE (above), at the other call that resolves a secret source: `CreateConfigurationProfile`
/// reads the secret the `LocationUri` names through the profile's retrieval role, and a location
/// naming a secret this Region holds none of is refused with the SAME sentence — so one wording
/// answers an unresolved secret source whichever call resolved it. (A location naming a secret the
/// store DOES hold is admitted; the suite above creates such a profile for every one of its rows.)
///
/// The rows differ along the spelling of the location that names no secret: a plain name, a
/// hierarchical one, and a secret ARN of the published shape.
#[tokio::test]
async fn a_profile_naming_no_secret_is_refused_in_the_same_terms() {
    let router = emulator();
    let application = create_application(&router, "secret-wording-create-app").await;
    // The ARN form Secrets Manager mints,
    // `arn:aws:secretsmanager:<region>:<account>:secret:<name>-<six characters>`, for a secret
    // this emulator holds none of.
    let unheld_arn = format!(
        "arn:aws:secretsmanager:us-east-1:{}:secret:wording-absent-AbCdEf",
        crate::appconfig_workflow::account()
    );
    let rows: &[(&str, String)] = &[
        (
            "a plain secret name",
            "secretsmanager://wording-absent-secret".to_string(),
        ),
        (
            "a hierarchical secret name",
            "secretsmanager://wording/absent/secret".to_string(),
        ),
        ("a secret ARN", format!("secretsmanager://{unheld_arn}")),
    ];
    for (index, (case, location_uri)) in rows.iter().enumerate() {
        let refused = json_call(
            &router,
            "POST",
            &format!("/applications/{application}/configurationprofiles"),
            &json!({
                "Name": format!("absent-secret-profile-{index}"),
                "LocationUri": location_uri,
                "RetrievalRoleArn": RETRIEVAL_ROLE,
            }),
        )
        .await;
        assert_eq!(
            refused.status,
            404,
            "case {case:?}: CreateConfigurationProfile({location_uri:?}) must be refused 404, got \
             {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        assert!(
            refused.error_code().ends_with("ResourceNotFoundException"),
            "case {case:?}: CreateConfigurationProfile({location_uri:?}) must be refused \
             ResourceNotFoundException, got {:?}",
            refused.error_code()
        );
        let message = refused.string("Message").unwrap_or_default();
        let expected = format!("Secret {location_uri} not found");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
