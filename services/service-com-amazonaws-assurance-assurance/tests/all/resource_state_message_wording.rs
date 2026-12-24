// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the existence of a resource, end to end over its own `rpcv2Cbor`
//! wire.
//!
//! RULE: every message this service words about whether a resource exists — the refusal of a
//! request naming one that does not, the refusal of a create whose identifier is taken, and
//! the confirmation a delete answers with — is the fixed text naming the KIND of resource and
//! the state it is in, then `": "`, then the identifier the request addressed that resource by
//! (for a framework, its name together with its version). Nothing else: no environment or other
//! surrounding context, no re-formatting of the identifier the request supplied, and no
//! trailing period. Where the request carried NO identifier of the resource — a lookup by the
//! portal domain nothing publishes under names no environment — the refusal is that fixed text
//! alone.
//!
//! The rows below span what that rule generalises over: the kind of resource (environment,
//! project, framework), the state it is worded in (not found, already exists, deleted), the
//! operation that words it (a read, a list, a create, a delete), and — where the model admits
//! several forms of one identifier — the form the request used (an environment's ARN, its bare
//! id, its portal domain). Each row asserts the WHOLE message, decoded from the body, so prose
//! appended around the template fails here rather than passing as a substring match.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateEnvironmentInput, CreateFrameworkInput, CreateProjectInput, DeleteProjectInput,
    DeleteProjectOutput, EnvironmentLookup, GetEnvironmentInput, GetFrameworkInput, GetProjectInput,
    ListProjectsInput, CREATE_ENVIRONMENT_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA,
    CREATE_PROJECT_INPUT_SCHEMA, DELETE_PROJECT_INPUT_SCHEMA, GET_ENVIRONMENT_INPUT_SCHEMA,
    GET_FRAMEWORK_INPUT_SCHEMA, GET_PROJECT_INPUT_SCHEMA, LIST_PROJECTS_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, Answer, Assurance};

/// An environment reference `EnvironmentArn` admits that no create ever minted.
const UNMINTED_ENVIRONMENT_ID: &str = "a9999999-0000-4000-8000-999999999999";

/// The error class and the WHOLE message an `rpcv2Cbor` error envelope carries, decoded as CBOR
/// rather than scanned as text, so a case asserts on the whole message rather than on a
/// substring of the body.
///
/// An envelope arrives written either with its member count or indefinitely, terminated by a
/// break, and a member this reader does not want is skipped whatever it carries — both are valid
/// CBOR and the encoder picks.
fn error_envelope(case: &str, body: &[u8]) -> (String, String) {
    let mut decoder = aws_smithy_cbor::Decoder::new(body);
    let declared = decoder
        .map()
        .unwrap_or_else(|error| panic!("case {case:?}: the error envelope is not a CBOR map: {error}"));
    let mut code = None;
    let mut message = None;
    let mut read = 0_u64;
    while !at_end(&mut decoder, declared, read, case) {
        let key = decoder
            .str()
            .unwrap_or_else(|error| panic!("case {case:?}: an envelope key is not text: {error}"))
            .into_owned();
        let datatype = decoder.datatype().unwrap_or_else(|error| {
            panic!("case {case:?}: the envelope ends at the value of {key:?}: {error}")
        });
        if matches!(
            datatype,
            aws_smithy_cbor::data::Type::String | aws_smithy_cbor::data::Type::StringIndef
        ) {
            let value = decoder
                .str()
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the value of {key:?} does not read: {error}")
                })
                .into_owned();
            match key.as_str() {
                "__type" => code = Some(value),
                "message" => message = Some(value),
                _ => {}
            }
        } else {
            decoder.skip().unwrap_or_else(|error| {
                panic!("case {case:?}: the value of {key:?} does not read: {error}")
            });
        }
        read += 1;
    }
    (
        code.unwrap_or_else(|| panic!("case {case:?}: the envelope names no error class")),
        message.unwrap_or_else(|| panic!("case {case:?}: the envelope carries no message")),
    )
}

/// Whether a map that declared `declared` members (or none, for an indefinite one) ends here,
/// `read` members in.
fn at_end(
    decoder: &mut aws_smithy_cbor::Decoder<'_>,
    declared: Option<u64>,
    read: u64,
    case: &str,
) -> bool {
    match declared {
        Some(members) => read >= members,
        None => matches!(
            decoder.datatype().unwrap_or_else(|error| panic!(
                "case {case:?}: the envelope ends mid-member: {error}"
            )),
            aws_smithy_cbor::data::Type::Break
        ),
    }
}

/// Assert `answer` is a failure at `status` whose whole message is `expected`.
fn assert_worded(case: &str, answer: &Answer, status: u16, class: &str, expected: &str) {
    assert_eq!(
        answer.status,
        status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_envelope(case, answer);
    let (named, worded) = error_envelope(case, answer.body());
    assert!(
        named.ends_with(class),
        "case {case:?}: expected the error class {class}, got {named:?}"
    );
    assert_eq!(
        worded, expected,
        "case {case:?}: expected the message {expected:?}, got {worded:?}"
    );
}

/// Ask this service to resolve an environment through one arm of the modelled lookup.
async fn get_environment(emulator: &Assurance, lookup: EnvironmentLookup) -> Answer {
    emulator
        .call(
            "GetEnvironment",
            GET_ENVIRONMENT_INPUT_SCHEMA,
            &GetEnvironmentInput { lookup },
        )
        .await
}

/// Ask this service for one project of one environment.
async fn get_project(emulator: &Assurance, environment: &str, project: &str) -> Answer {
    emulator
        .call(
            "GetProject",
            GET_PROJECT_INPUT_SCHEMA,
            &GetProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
            },
        )
        .await
}

/// Create one project under one environment.
async fn create_project(emulator: &Assurance, environment: &str, project: &str) -> Answer {
    emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
                resource_filters: None,
            },
        )
        .await
}

/// Delete one project of one environment.
async fn delete_project(emulator: &Assurance, environment: &str, project: &str) -> Answer {
    emulator
        .call(
            "DeleteProject",
            DELETE_PROJECT_INPUT_SCHEMA,
            &DeleteProjectInput {
                environment_arn: environment.to_string(),
                project: project.to_string(),
            },
        )
        .await
}

/// Create one framework version under one environment.
async fn create_framework(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
) -> Answer {
    emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                title: None,
                description: None,
            },
        )
        .await
}

/// Read one framework version back.
async fn get_framework(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
) -> Answer {
    emulator
        .call(
            "GetFramework",
            GET_FRAMEWORK_INPUT_SCHEMA,
            &GetFrameworkInput {
                framework: framework.to_string(),
                environment_arn: environment.to_string(),
                framework_version: version.to_string(),
            },
        )
        .await
}

/// RULE: a request naming a resource this store does not hold is refused with the fixed text
/// naming the kind of resource, `" not found: "` and the identifier the request addressed it by
/// — the environment's own id whichever form named it, the project's name, the framework's name.
#[tokio::test]
async fn a_resource_this_store_does_not_hold_is_worded_by_its_kind_and_the_requested_identifier() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("message-wording").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();
    let unminted_arn = state::environment_arn("eu-west-1", UNMINTED_ENVIRONMENT_ID);
    // One framework the store DOES hold, so a row can ask for another version of a held name.
    let held = create_framework(&emulator, &environment_arn, "iso.27001", "2024.1").await;
    assert_eq!(
        held.status,
        200,
        "creating the framework to read other versions of expected 200, got {} with body {}",
        held.status,
        held.render()
    );

    // (case, the answer, the whole message expected)
    let rows: Vec<(&str, Answer, String)> = vec![
        (
            "an environment addressed by the ARN composed from an id no create minted",
            get_environment(
                &emulator,
                EnvironmentLookup::environmentArn(unminted_arn.clone()),
            )
            .await,
            format!("Environment not found: {UNMINTED_ENVIRONMENT_ID}"),
        ),
        (
            "the same environment addressed by that bare id",
            get_environment(
                &emulator,
                EnvironmentLookup::environmentArn(UNMINTED_ENVIRONMENT_ID.to_string()),
            )
            .await,
            format!("Environment not found: {UNMINTED_ENVIRONMENT_ID}"),
        ),
        (
            "an environment addressed by a portal domain nothing publishes under",
            get_environment(&emulator, EnvironmentLookup::Domain("no-such-portal".to_string()))
                .await,
            // A portal domain is the key an environment is sought by, not the identity of one,
            // so there is no identifier to name when nothing publishes under it.
            "Environment not found".to_string(),
        ),
        (
            "a list of the projects of an environment no create minted",
            emulator
                .call(
                    "ListProjects",
                    LIST_PROJECTS_INPUT_SCHEMA,
                    &ListProjectsInput {
                        environment_arn: unminted_arn.clone(),
                        max_results: None,
                        next_token: None,
                    },
                )
                .await,
            format!("Environment not found: {UNMINTED_ENVIRONMENT_ID}"),
        ),
        (
            "a project its environment does not hold",
            get_project(&emulator, &environment_arn, "proj-a").await,
            "Project not found: proj-a".to_string(),
        ),
        (
            "a project whose name carries the separators the model admits",
            get_project(&emulator, &environment_arn, "payments.team-2").await,
            "Project not found: payments.team-2".to_string(),
        ),
        (
            "a project of an environment addressed by its bare id",
            get_project(&emulator, &environment_id, "proj-a").await,
            "Project not found: proj-a".to_string(),
        ),
        (
            "a framework name no create minted",
            get_framework(&emulator, &environment_arn, "nist.800-53", "5").await,
            "Framework not found: nist.800-53".to_string(),
        ),
        (
            "another version of a framework name the environment holds",
            get_framework(&emulator, &environment_arn, "iso.27001", "2025.1").await,
            "Framework not found: iso.27001".to_string(),
        ),
    ];

    for (case, answer, expected) in rows {
        assert_worded(case, &answer, 404, "ResourceNotFoundException", &expected);
    }
}

/// RULE: a create whose identifier the store already holds is refused with the fixed text naming
/// the kind of resource, `" already exists: "` and the identifier from the request — for a
/// framework its name and version, which together name one.
#[tokio::test]
async fn an_identifier_the_store_already_holds_is_worded_by_its_kind_and_that_identifier() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("taken-identifiers").await;

    let created = create_project(&emulator, &environment_arn, "proj-a").await;
    assert_eq!(
        created.status,
        200,
        "the first create of the project expected 200, got {} with body {}",
        created.status,
        created.render()
    );
    for (framework, version) in [("iso.27001", "2024.1"), ("iso.27001", "2024.2")] {
        let created = create_framework(&emulator, &environment_arn, framework, version).await;
        assert_eq!(
            created.status,
            200,
            "the first create of {framework} version {version} expected 200, got {} with body {}",
            created.status,
            created.render()
        );
    }
    // An environment whose portal domain is a prefix the create chose, so a later create can
    // collide on the name and on the domain independently.
    let claimed = emulator
        .call(
            "CreateEnvironment",
            CREATE_ENVIRONMENT_INPUT_SCHEMA,
            &CreateEnvironmentInput {
                environment_name: "claimed-env".to_string(),
                domain_prefix: Some("claimed-portal".to_string()),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        claimed.status,
        200,
        "the first create of the environment expected 200, got {} with body {}",
        claimed.status,
        claimed.render()
    );

    // (case, the answer, the whole message expected)
    let rows: Vec<(&str, Answer, &str)> = vec![
        (
            "a project name the environment already holds",
            create_project(&emulator, &environment_arn, "proj-a").await,
            "Project already exists: proj-a",
        ),
        (
            "a framework name and version the environment already holds",
            create_framework(&emulator, &environment_arn, "iso.27001", "2024.1").await,
            "Framework already exists: iso.27001 version 2024.1",
        ),
        (
            "another held version of that same framework name",
            create_framework(&emulator, &environment_arn, "iso.27001", "2024.2").await,
            "Framework already exists: iso.27001 version 2024.2",
        ),
        (
            "an environment name another environment already carries",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: "claimed-env".to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "Environment already exists: claimed-env",
        ),
        (
            "a portal domain prefix another environment already publishes under",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: "another-env".to_string(),
                        domain_prefix: Some("claimed-portal".to_string()),
                        ..Default::default()
                    },
                )
                .await,
            "Environment already exists: claimed-portal",
        ),
    ];

    for (case, answer, expected) in rows {
        assert_worded(case, &answer, 409, "ConflictException", expected);
    }
}

/// RULE: the confirmation a delete answers with follows the same template — the kind of resource,
/// `" deleted: "` and the name the request asked for — and a repeat of the call, which finds
/// nothing of that name, is worded as the resource that is not found.
#[tokio::test]
async fn a_delete_confirms_with_the_kind_of_resource_and_the_requested_identifier() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("delete-wording").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();

    // The rows differ along the project name and along the form the request addressed the
    // environment by: the confirmation names the project and nothing else either way.
    for (case, project, environment) in [
        ("a project deleted through its environment's ARN", "proj-a", environment_arn.clone()),
        (
            "a project whose name carries the separators the model admits",
            "payments.team-2",
            environment_arn.clone(),
        ),
        (
            "a project deleted through its environment's bare id",
            "proj-b",
            environment_id.clone(),
        ),
    ] {
        let created = create_project(&emulator, &environment, project).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: the create expected 200, got {} with body {}",
            created.status,
            created.render()
        );

        let deleted = delete_project(&emulator, &environment, project).await;
        assert_eq!(
            deleted.status,
            200,
            "case {case:?}: the delete expected 200, got {} with body {}",
            deleted.status,
            deleted.render()
        );
        assert_envelope(case, &deleted);
        let confirmation = deleted.decode::<DeleteProjectOutput>(case).message;
        let expected = format!("Project deleted: {project}");
        assert_eq!(
            confirmation.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the confirmation {expected:?}, got {confirmation:?}"
        );

        // The project is gone, so the repeat is the not-found wording for the same name.
        let again = delete_project(&emulator, &environment, project).await;
        assert_worded(
            case,
            &again,
            404,
            "ResourceNotFoundException",
            &format!("Project not found: {project}"),
        );
    }
}

/// RULE, stated over the message builders themselves: every wording about a resource's existence
/// ends with the identifier the request supplied, so none of them appends a trailing period or
/// any surrounding context.
///
/// This is the invariant the rows above assert one operation at a time, checked here over every
/// builder the handlers word these messages with.
#[test]
fn no_wording_about_a_resources_existence_carries_prose_around_the_identifier() {
    let environment_id = "a0000001-0000-4000-8000-000000000001";
    let arn = state::environment_arn("eu-west-1", environment_id);

    // (case, the message, the identifier it must end with)
    for (case, worded, identifier) in [
        (
            "an environment addressed by its ARN",
            state::environment_not_found_message(&arn),
            environment_id.to_string(),
        ),
        (
            "a project that is not found",
            state::project_not_found_message("proj-a"),
            "proj-a".to_string(),
        ),
        (
            "a framework that is not found",
            state::framework_not_found_message("iso.27001"),
            "iso.27001".to_string(),
        ),
        (
            "a framework version that is not found",
            state::framework_version_not_found_message("iso.27001", "2024.1"),
            "2024.1".to_string(),
        ),
        (
            "an environment name that is taken",
            state::environment_name_conflict_message("demo-env"),
            "demo-env".to_string(),
        ),
        (
            "a portal domain prefix that is taken",
            state::domain_prefix_conflict_message("demo-portal"),
            "demo-portal".to_string(),
        ),
        (
            "a project name that is taken",
            state::project_conflict_message("proj-a"),
            "proj-a".to_string(),
        ),
        (
            "a framework name and version that are taken",
            state::framework_conflict_message("iso.27001", "2024.1"),
            "2024.1".to_string(),
        ),
        (
            "a control group that is not found",
            state::control_group_not_found_message("A.1"),
            "A.1".to_string(),
        ),
        (
            "a control group identifier that is taken",
            state::control_group_conflict_message("A.1"),
            "A.1".to_string(),
        ),
        (
            "the confirmation a delete answers with",
            state::project_deleted_message("proj-a"),
            "proj-a".to_string(),
        ),
    ] {
        assert!(
            worded.ends_with(&identifier),
            "case {case:?}: expected the message to end with the identifier {identifier:?}, got \
             {worded:?}"
        );
        assert!(
            worded.contains(": "),
            "case {case:?}: expected the fixed text to be followed by \": \", got {worded:?}"
        );
        assert!(
            !worded.contains(" in environment "),
            "case {case:?}: the surrounding context must not be worded, got {worded:?}"
        );
    }

    // The one wording with no identifier to name: a portal domain nothing publishes under names
    // no environment, so the refusal is the fixed text alone — and still no sentence.
    let by_domain = state::environment_not_found_by_domain_message();
    assert_eq!(
        by_domain, "Environment not found",
        "case \"an environment sought by its portal domain\": expected the fixed text alone, got \
         {by_domain:?}"
    );
}
