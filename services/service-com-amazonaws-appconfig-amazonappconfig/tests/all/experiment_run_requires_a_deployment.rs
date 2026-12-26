// SPDX-License-Identifier: CC0-1.0

//! `StartExperimentRun` only starts a run the environment can actually receive.
//!
//! RULE: a run of an experiment definition splits the traffic of the environment the
//! definition is scoped to between the treatments of one flag of the definition's
//! configuration profile, so that profile has to be deployed INTO that environment before a
//! run is admitted: a start over a definition whose configuration profile has no deployment
//! in its environment is refused with the modelled `BadRequestException` (HTTP 400 — nothing
//! in flight has to settle, so there is nothing for a retry to wait for) and writes
//! nothing — no run number is issued and the definition stays as it was — while the same
//! start goes through once that configuration has been deployed there.
//!
//! The rows span what the rule generalises over rather than one recorded call: WHAT has been
//! deployed where — nothing at all, the definition's own profile into a SIBLING environment
//! of the same application, another profile into the definition's own environment, and the
//! definition's profile into its own environment — and, for the admitted row, that the run it
//! creates is readable afterwards.

use serde_json::{json, Value};

use crate::appconfig_workflow::{
    create_application, create_environment, create_flags_profile, json_call, router,
};
use crate::experiment_definitions::{
    create_definition, deliver_flag_configuration, flag, treatment, Scope,
};
use crate::start_experiment_run::{get_run, id_of, start_run};

/// Where the row's deployment goes, relative to the definition's own (profile, environment)
/// pair.
#[derive(Clone, Copy, Debug)]
enum Deployed {
    /// Nothing has been deployed anywhere in the application.
    Nothing,
    /// The definition's configuration profile, into a SIBLING environment of the same
    /// application rather than the definition's own.
    SiblingEnvironment,
    /// Another configuration profile, into the definition's own environment.
    AnotherProfile,
    /// The definition's configuration profile, into the definition's own environment.
    ItsOwnConfiguration,
}

/// RULE: a start is admitted only where the definition's configuration is deployed in the
/// definition's environment.
#[tokio::test]
async fn a_run_starts_only_where_its_configuration_is_deployed() {
    let rows = [
        ("no deployment at all", Deployed::Nothing, false),
        (
            "deployed only to a sibling environment",
            Deployed::SiblingEnvironment,
            false,
        ),
        (
            "another profile deployed to the environment",
            Deployed::AnotherProfile,
            false,
        ),
        (
            "its own configuration deployed to the environment",
            Deployed::ItsOwnConfiguration,
            true,
        ),
    ];

    for (case, deployed, admitted) in rows {
        // One hierarchy per row: an application with the definition's environment, a sibling
        // environment beside it, the definition's feature-flag profile and a second profile.
        let router = router();
        let application = create_application(&router, &format!("app-{case}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let sibling = create_environment(&router, &application, "staging").await;
        let profile = create_flags_profile(&router, &application, "experiment-flags").await;
        let other_profile = create_flags_profile(&router, &application, "other-flags").await;

        let scope = Scope {
            application: application.clone(),
            environment: environment.clone(),
            profile: profile.clone(),
        };
        let definition_name = "checkout-experiment";
        let created = create_definition(
            &router,
            &application,
            &json!({
                "Name": definition_name,
                "ConfigurationProfileIdentifier": scope.profile,
                "EnvironmentIdentifier": scope.environment,
                "FlagKey": "checkout-flow",
                "AudienceRule": "attribute(\"tier\") == \"beta\"",
                "Treatments": [treatment(50.0, Some("the new flow"), flag(true))],
                "Control": treatment(50.0, Some("today's experience"), flag(false)),
            }),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: CreateExperimentDefinition expected 201, got {} / {}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let definition = id_of(definition_name, &created.json());

        // Each delivery hosts the configuration and deploys it with a strategy that paces
        // nothing, so the environment it went into is free to take the start that follows.
        match deployed {
            Deployed::Nothing => {}
            Deployed::SiblingEnvironment => {
                deliver_flag_configuration(&router, &application, &sibling, &profile, case).await;
            }
            Deployed::AnotherProfile => {
                deliver_flag_configuration(&router, &application, &environment, &other_profile, case)
                    .await;
            }
            Deployed::ItsOwnConfiguration => {
                deliver_flag_configuration(&router, &application, &environment, &profile, case)
                    .await;
            }
        }

        let started = start_run(&router, &application, &definition, &json!({})).await;
        if admitted {
            assert_eq!(
                started.status,
                201,
                "case {case:?}: StartExperimentRun expected 201, got {} / {}",
                started.status,
                String::from_utf8_lossy(&started.body)
            );
            assert_eq!(
                started.json().get("Run").and_then(Value::as_i64),
                Some(1),
                "case {case:?}: the first run a definition issues is numbered 1, got {}",
                started.json()
            );
            let read_back = get_run(&router, &application, &definition, 1).await;
            assert_eq!(
                read_back.status,
                200,
                "case {case:?}: the run the start created must read back, got {} / {}",
                read_back.status,
                String::from_utf8_lossy(&read_back.body)
            );
            continue;
        }

        assert_eq!(
            started.status,
            400,
            "case {case:?}: a start with nothing deployed expected 400, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        assert!(
            started.error_code().contains("BadRequestException"),
            "case {case:?}: expected the modelled BadRequestException, got {:?}",
            started.error_code()
        );
        let message = started.string("Message").unwrap_or_default();
        let expected = format!(
            "There must be an existing deployment for configuration profile null in environment \
             {environment} in order to create an experiment run."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}"
        );
        // A refused start issues no run number and leaves the definition idle.
        let missing = get_run(&router, &application, &definition, 1).await;
        assert_eq!(
            missing.status,
            404,
            "case {case:?}: a refused start must create no run, got {} / {}",
            missing.status,
            String::from_utf8_lossy(&missing.body)
        );
        let definition_document = json_call(
            &router,
            "GET",
            &format!("/applications/{application}/experimentdefinitions/{definition}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            definition_document.string("Status").as_deref(),
            Some("IDLE"),
            "case {case:?}: a refused start must leave the definition idle, got {}",
            definition_document.json()
        );
    }
}
