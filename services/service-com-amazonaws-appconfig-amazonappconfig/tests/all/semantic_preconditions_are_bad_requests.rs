// SPDX-License-Identifier: CC0-1.0

//! How AppConfig CLASSIFIES and WORDS a refusal that nothing in the service has to finish
//! for — the kind only a different request, or a change the caller has yet to make, can get
//! past.
//!
//! RULE: such a refusal is the operation's modelled `BadRequestException` with HTTP 400 —
//! not the `ConflictException`/409 that reports work in flight, which a retry of the very
//! same request can clear — and its `Message` is the fixed sentence AppConfig words for that
//! rule, filled in only where that sentence's own template has a slot. The generic
//! `1 validation error detected: Value … at '<member>' failed to satisfy constraint: …`
//! rendering belongs to violations of a constraint the INPUT SHAPE declares, so a
//! cross-member or state-dependent rule never borrows it.
//!
//! Three refusals carry the rule here, each asserted beside a refusal of the SAME operation
//! that IS work in flight, so the two classes are told apart rather than merely spelled:
//!
//! 1. `CreateHostedConfigurationVersion` under a version label another version of that
//!    profile already holds (400) — beside the stale `LatestVersionNumber` lock of the same
//!    operation (409).
//! 2. `CreateConfigurationProfile`/`UpdateConfigurationProfile` naming a `KmsKeyIdentifier`
//!    for a profile whose configuration is not in AppConfig's hosted store (400), whose
//!    sentence carries nothing of the request at all.
//! 3. `StartExperimentRun` over a definition whose configuration profile has no deployment
//!    in the definition's environment (400) — beside a start aimed at a definition that is
//!    already running an experiment (409).
//!
//! The rows span what the rules generalise over rather than any one call: the FORM of a
//! version label (a word, punctuation and digits, one non-digit character, digits led by a
//! letter, and the 64-character `@length` bound of `VersionLabel`) and WHICH version of the
//! profile holds it; the location kinds the model's `LocationUri` documentation lists crossed
//! with each form `KmsKeyIdentifier` admits; and WHAT has been deployed where — nothing, the
//! definition's own profile into a sibling environment, and another profile into the
//! definition's own environment.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state::configuration_key::NON_HOSTED_KEY_MESSAGE;

use crate::appconfig_workflow::{
    create_application, create_environment, create_flags_profile, create_profile,
    create_profile_from, host_version, json_call, router, send, with_required_retrieval_role,
    Answer,
};
use crate::experiment_definitions::{create_definition, deliver_flag_configuration, flag, treatment};
use crate::start_experiment_run::{assert_refused, get_run, id_of, start_run};

/// The rendering reserved for a violation of a constraint the input shape declares, which a
/// semantic refusal must never borrow.
const VALIDATION_TEMPLATE_OPENING: &str = "1 validation error detected";

/// Assert a refusal's class and its whole message, and that it is not the input-constraint
/// rendering.
fn assert_sentence(case: &str, answer: &Answer, status: u16, code: &str, expected: &str) {
    assert_refused(case, answer, status, code);
    let message = answer.string("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: expected the sentence {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(VALIDATION_TEMPLATE_OPENING),
        "case {case:?}: a semantic refusal must not render as the input-constraint template, \
         got {message:?}"
    );
}

/// `POST …/hostedconfigurationversions`, with the optional members travelling as the headers
/// the model binds them to.
async fn host(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
    content: &[u8],
    label: Option<&str>,
    lock: Option<i64>,
) -> Answer {
    let mut headers: Vec<(&str, String)> = Vec::new();
    if let Some(label) = label {
        headers.push(("VersionLabel", label.to_string()));
    }
    if let Some(lock) = lock {
        headers.push(("Latest-Version-Number", lock.to_string()));
    }
    send(
        router,
        "POST",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}/hostedconfigurationversions"
        ),
        "application/json",
        content.to_vec(),
        &headers,
    )
    .await
}

/// Rule 1: a label another version of the profile holds is a BAD REQUEST stating AppConfig's
/// own sentence, while the stale lock of the same operation stays a conflict.
#[tokio::test]
async fn a_held_version_label_is_a_bad_request_and_a_stale_lock_stays_a_conflict() {
    let router = router();
    let application = create_application(&router, "held-labels").await;

    // `VersionLabel` is `@length 1..64` with `@pattern [^0-9]`
    // (`smithy_query(query="operation", operation="CreateHostedConfigurationVersion")`), so
    // the longest label a request may carry is 64 characters and the shortest is one
    // non-digit.
    let longest = "l".repeat(64);
    // (case, the label, how many versions the profile holds before the labelled one)
    let rows: [(&str, &str, usize); 5] = [
        ("a one-word label on the first version", "release-north", 0),
        ("a label carrying punctuation and digits", "release-2026.04", 0),
        ("a label of one non-digit character", "x", 0),
        ("a label led by a letter and followed by digits", "v2026", 2),
        ("a label at the 64-character bound", longest.as_str(), 1),
    ];

    for (index, (case, label, earlier)) in rows.into_iter().enumerate() {
        let profile = create_profile(&router, &application, &format!("profile-{index}")).await;
        for number in 0..earlier {
            host_version(
                &router,
                &application,
                &profile,
                case,
                format!(r#"{{"earlier":{number}}}"#).as_bytes(),
                None,
            )
            .await;
        }
        let holder = host_version(
            &router,
            &application,
            &profile,
            case,
            format!(r#"{{"holder":{index}}}"#).as_bytes(),
            Some(label),
        )
        .await;

        // The label is already a handle on `holder`, so the write that would duplicate it is
        // invalid until the caller sends a different label — which is what the sentence says.
        let refused = host(
            &router,
            &application,
            &profile,
            format!(r#"{{"duplicate":{index}}}"#).as_bytes(),
            Some(label),
            None,
        )
        .await;
        assert_sentence(
            case,
            &refused,
            400,
            "BadRequestException",
            &format!(
                "The version label '{label}' has already been assigned to hosted configuration \
                 version {holder}. Please provide a different version label to create your \
                 hosted configuration version."
            ),
        );

        // The other refusal of the same operation: a `LatestVersionNumber` that is not the
        // version the profile holds is contention over the next version, so it stays the
        // conflict pair.
        let stale = host(
            &router,
            &application,
            &profile,
            format!(r#"{{"stale":{index}}}"#).as_bytes(),
            None,
            Some(holder + 7),
        )
        .await;
        assert_refused(
            &format!("{case}, a stale optimistic lock"),
            &stale,
            409,
            "ConflictException",
        );
    }
}

/// Rule 2: a key named for a profile outside AppConfig's own store is refused with a sentence
/// that is entirely fixed text — on the create and on a later update alike.
#[tokio::test]
async fn a_key_outside_the_hosted_store_states_a_sentence_carrying_nothing_of_the_request() {
    let router = router();
    let application = create_application(&router, "fixed-key-sentence").await;

    // The stores the model's `LocationUri` documentation lists other than the hosted one
    // (`smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="LocationUri")`).
    let locations = [
        ("an s3 object", "s3://amzn-s3-demo-bucket/flags.json"),
        ("a parameter store parameter", "ssm-parameter://flags"),
        (
            "a parameter store arn",
            "arn:aws:ssm:us-east-1:000000000000:parameter/flags",
        ),
        ("a secrets manager secret", "secretsmanager://flags-secret"),
        ("a systems manager document", "ssm-document://flags-document"),
        ("a codepipeline pipeline", "codepipeline://release-pipeline"),
    ];
    // Each form `KmsKeyIdentifier` admits: "an KMS key ID, alias, or the Amazon Resource Name
    // (ARN) of the key ID or alias".
    let identifiers = [
        ("a bare key id", "3f2b8c1d-1111-2222-3333-444455556666"),
        ("an alias name", "alias/configuration"),
        (
            "a key arn",
            "arn:aws:kms:eu-west-2:000000000000:key/3f2b8c1d-1111-2222-3333-444455556666",
        ),
        (
            "an alias arn",
            "arn:aws:kms:eu-west-2:000000000000:alias/configuration",
        ),
    ];

    for (location_index, (location_case, location_uri)) in locations.into_iter().enumerate() {
        for (identifier_index, (identifier_case, identifier)) in identifiers.into_iter().enumerate()
        {
            let case = format!("{location_case}, {identifier_case}");

            // The create that names the key.
            let created = json_call(
                &router,
                "POST",
                &format!("/applications/{application}/configurationprofiles"),
                &with_required_retrieval_role(json!({
                    "Name": format!("created-{location_index}-{identifier_index}"),
                    "LocationUri": location_uri,
                    "KmsKeyIdentifier": identifier,
                })),
            )
            .await;
            assert_sentence(
                &case,
                &created,
                400,
                "BadRequestException",
                NON_HOSTED_KEY_MESSAGE,
            );
            let message = created.string("Message").unwrap_or_default();
            for withheld in [identifier, location_uri] {
                assert!(
                    !message.contains(withheld),
                    "case {case:?}: the sentence withholds {withheld:?}, got {message:?}"
                );
            }

            // And the update that would leave such a profile naming one: the same rule, so
            // the same sentence.
            let profile = create_profile_from(
                &router,
                &application,
                &case,
                &with_required_retrieval_role(json!({
                    "Name": format!("patched-{location_index}-{identifier_index}"),
                    "LocationUri": location_uri,
                })),
            )
            .await
            .string("Id")
            .unwrap_or_else(|| panic!("case {case:?}: the profile under test answered no Id"));
            let patched = json_call(
                &router,
                "PATCH",
                &format!("/applications/{application}/configurationprofiles/{profile}"),
                &json!({ "KmsKeyIdentifier": identifier }),
            )
            .await;
            assert_sentence(
                &format!("{case}, on an update"),
                &patched,
                400,
                "BadRequestException",
                NON_HOSTED_KEY_MESSAGE,
            );
        }
    }
}

/// Rule 3: a start whose configuration is not deployed in the definition's environment is a
/// BAD REQUEST naming that environment, while a start on a definition already running an
/// experiment stays a conflict.
#[tokio::test]
async fn an_undeployed_configuration_is_a_bad_request_and_a_busy_definition_stays_a_conflict() {
    // Where the row's deployment goes, relative to the definition's own pair.
    let rows = [
        ("nothing deployed anywhere", "nothing"),
        ("the profile deployed to a sibling environment", "sibling"),
        ("another profile deployed to the environment", "other"),
    ];

    for (case, deployed) in rows {
        let router = router();
        let application = create_application(&router, &format!("undeployed-{deployed}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let sibling = create_environment(&router, &application, "staging").await;
        let profile = create_flags_profile(&router, &application, "experiment-flags").await;
        let other = create_flags_profile(&router, &application, "other-flags").await;

        let name = "checkout-experiment";
        let created = create_definition(
            &router,
            &application,
            &json!({
                "Name": name,
                "ConfigurationProfileIdentifier": profile,
                "EnvironmentIdentifier": environment,
                "FlagKey": "checkout-flow",
                "AudienceRule": "true",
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
        let definition = id_of(name, &created.json());

        let elsewhere = format!("{deployed}-elsewhere");
        match deployed {
            "sibling" => {
                deliver_flag_configuration(&router, &application, &sibling, &profile, &elsewhere)
                    .await;
            }
            "other" => {
                deliver_flag_configuration(&router, &application, &environment, &other, &elsewhere)
                    .await;
            }
            _ => {}
        }

        // The sentence's one slot is the environment the definition targets; the
        // configuration-profile slot is the fixed token AppConfig words it with, so the
        // profile the definition experiments on is named nowhere in it.
        let refused = start_run(&router, &application, &definition, &json!({})).await;
        assert_sentence(
            case,
            &refused,
            400,
            "BadRequestException",
            &format!(
                "There must be an existing deployment for configuration profile null in \
                 environment {environment} in order to create an experiment run."
            ),
        );
        // Nothing was written: no run number was issued.
        let absent = get_run(&router, &application, &definition, 1).await;
        assert_refused(case, &absent, 404, "ResourceNotFoundException");

        // Once the definition's own configuration is deployed there, the same start is
        // served — and the NEXT one meets the refusal that really is work in flight.
        deliver_flag_configuration(
            &router,
            &application,
            &environment,
            &profile,
            &format!("{deployed}-own"),
        )
        .await;
        let started = start_run(&router, &application, &definition, &json!({})).await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: the start must be served once the configuration is deployed, got {} \
             / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let busy = start_run(&router, &application, &definition, &json!({})).await;
        assert_refused(
            &format!("{case}, a start while a run is in flight"),
            &busy,
            409,
            "ConflictException",
        );
    }
}
