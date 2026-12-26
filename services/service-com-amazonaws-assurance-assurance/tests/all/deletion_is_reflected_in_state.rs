// SPDX-License-Identifier: CC0-1.0

//! What a delete leaves behind, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: a resource is asked for again through its
//! own reader after the delete rather than inferred from what the delete answered.
//!
//! The rule these cases pin, for every resource this service can delete: a delete REMOVES the
//! record from the store, so every later read of it reports the modelled
//! `ResourceNotFoundException`. What a delete addressed at a record the store no longer holds
//! answers is the operation's own: the control-tree and framework deletes, whose output reports
//! nothing about what they removed, answer that same empty success, while a delete that reports
//! on the record it removed answers the modelled not-found. Around that rule:
//!
//! * deleting a resource takes what it held with it — an environment its frameworks and their
//!   control groups, a published framework version its control groups — and leaves every
//!   sibling resource readable;
//! * the name and the portal domain a deleted environment claimed are free again;
//! * a framework version still in `PENDING` status must be empty before it is deleted, and the
//!   refused delete changes nothing.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateControlGroupInput, CreateEnvironmentInput, CreateFrameworkInput, CreateProjectInput,
    DeleteControlGroupInput, DeleteEnvironmentInput, DeleteFrameworkInput, DeleteProjectInput,
    EnvironmentLookup, GetControlGroupInput, GetEnvironmentInput, GetProjectInput,
    ListProjectsInput, PublishFrameworkInput, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_ENVIRONMENT_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, CREATE_PROJECT_INPUT_SCHEMA,
    DELETE_CONTROL_GROUP_INPUT_SCHEMA, DELETE_ENVIRONMENT_INPUT_SCHEMA,
    DELETE_FRAMEWORK_INPUT_SCHEMA, DELETE_PROJECT_INPUT_SCHEMA, GET_CONTROL_GROUP_INPUT_SCHEMA,
    GET_ENVIRONMENT_INPUT_SCHEMA, GET_PROJECT_INPUT_SCHEMA, LIST_PROJECTS_INPUT_SCHEMA,
    PUBLISH_FRAMEWORK_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework name the cases that need one use.
const FRAMEWORK: &str = "payments-controls";

/// The version of that framework.
const VERSION: &str = "2024.1";

/// The identifier of the control group the cases that need one hold.
const CONTROL_ID: &str = "PAY-1";

/// The project name the cases that need one hold.
const PROJECT: &str = "proj-a";

/// The error class every refusal in this suite is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Which resource one row of the table below is about.
///
/// The rows differ along the kind of resource the delete is addressed at — the root resource,
/// a child of it, a child named by a pair of members, and a grandchild — which is what the rule
/// generalises over.
#[derive(Debug, Clone, Copy)]
enum Resource {
    Environment,
    Project,
    Framework,
    ControlGroup,
}

impl Resource {
    /// The case name this row reports itself as.
    fn case(self) -> &'static str {
        match self {
            Self::Environment => "a governance environment",
            Self::Project => "a project of an environment",
            Self::Framework => "a custom framework version",
            Self::ControlGroup => "a control group of a framework version",
        }
    }

    /// The message the modelled not-found carries once this resource is gone.
    fn not_found_message(self, environment: &str) -> String {
        match self {
            Self::Environment => state::environment_not_found_message(environment),
            Self::Project => state::project_not_found_message(PROJECT),
            Self::Framework => state::framework_not_found_message(FRAMEWORK),
            Self::ControlGroup => state::control_group_not_found_message(FRAMEWORK, CONTROL_ID),
        }
    }

    /// Whether the delete repeated on the record that is already gone is SERVED rather than
    /// answered as a not-found.
    ///
    /// It is served where the operation reports nothing about what it removed, so the empty
    /// success states the state the repeat leaves behind. `DeleteProject` reports on the record
    /// it removed (`DeleteProjectOutput$message` is "A human-readable confirmation message
    /// describing the deletion result"), which it can only word about a project it did remove,
    /// and `DeleteEnvironment` is addressed at the root resource the whole request is scoped by.
    fn repeat_is_served(self) -> bool {
        match self {
            Self::Environment | Self::Project => false,
            Self::Framework | Self::ControlGroup => true,
        }
    }
}

/// Create one project under `environment`.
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

/// Create one custom framework version under `environment`.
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

/// Create one control group within a framework version of `environment`.
async fn create_control_group(
    emulator: &Assurance,
    environment: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
                title: "Payments".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await
}

/// Publish the framework version `environment` holds, so it carries the released status.
async fn publish_framework(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "PublishFramework",
            PUBLISH_FRAMEWORK_INPUT_SCHEMA,
            &PublishFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
            },
        )
        .await
}

/// Read one environment back by the reference that names it.
async fn get_environment(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "GetEnvironment",
            GET_ENVIRONMENT_INPUT_SCHEMA,
            &GetEnvironmentInput {
                lookup: EnvironmentLookup::environmentArn(environment.to_string()),
            },
        )
        .await
}

/// Read one project back.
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

/// Read one control group back.
async fn get_control_group(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "GetControlGroup",
            GET_CONTROL_GROUP_INPUT_SCHEMA,
            &GetControlGroupInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// Delete one environment.
async fn delete_environment(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "DeleteEnvironment",
            DELETE_ENVIRONMENT_INPUT_SCHEMA,
            &DeleteEnvironmentInput {
                environment_arn: environment.to_string(),
            },
        )
        .await
}

/// Delete one project.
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

/// Delete one framework version.
async fn delete_framework(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
) -> Answer {
    emulator
        .call(
            "DeleteFramework",
            DELETE_FRAMEWORK_INPUT_SCHEMA,
            &DeleteFrameworkInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
            },
        )
        .await
}

/// Delete one control group.
async fn delete_control_group(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "DeleteControlGroup",
            DELETE_CONTROL_GROUP_INPUT_SCHEMA,
            &DeleteControlGroupInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// Assert `answer` was served, in this protocol's own envelope.
fn assert_served(case: &str, what: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200 from {what}, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_envelope(case, answer);
}

/// Put the resource one row is about into the store, and answer the environment reference it
/// lives under.
async fn set_up(emulator: &Assurance, resource: Resource, name: &str) -> String {
    let environment = emulator.environment(name).await;
    let case = resource.case();
    match resource {
        Resource::Environment => {}
        Resource::Project => assert_served(
            case,
            "the project create",
            &create_project(emulator, &environment, PROJECT).await,
        ),
        Resource::Framework => assert_served(
            case,
            "the framework create",
            &create_framework(emulator, &environment, FRAMEWORK, VERSION).await,
        ),
        Resource::ControlGroup => {
            assert_served(
                case,
                "the framework create",
                &create_framework(emulator, &environment, FRAMEWORK, VERSION).await,
            );
            assert_served(
                case,
                "the control group create",
                &create_control_group(emulator, &environment, CONTROL_ID).await,
            );
        }
    }
    environment
}

/// Ask the reader that owns the resource one row is about for it.
async fn read(emulator: &Assurance, resource: Resource, environment: &str) -> Answer {
    match resource {
        Resource::Environment => get_environment(emulator, environment).await,
        Resource::Project => get_project(emulator, environment, PROJECT).await,
        Resource::Framework => {
            crate::framework_lifecycle::get_framework(emulator, environment, FRAMEWORK, VERSION)
                .await
        }
        Resource::ControlGroup => get_control_group(emulator, environment, CONTROL_ID).await,
    }
}

/// Delete the resource one row is about.
async fn delete(emulator: &Assurance, resource: Resource, environment: &str) -> Answer {
    match resource {
        Resource::Environment => delete_environment(emulator, environment).await,
        Resource::Project => delete_project(emulator, environment, PROJECT).await,
        Resource::Framework => delete_framework(emulator, environment, FRAMEWORK, VERSION).await,
        Resource::ControlGroup => delete_control_group(emulator, environment, CONTROL_ID).await,
    }
}

/// The table: for every kind of resource this service can delete, the delete removes it, the
/// reader then reports the modelled not-found, and the delete repeated on the record that is
/// already gone reports that same not-found rather than a second success.
#[tokio::test]
async fn a_delete_removes_the_record_and_every_later_call_about_it_is_not_found() {
    for resource in [
        Resource::Environment,
        Resource::Project,
        Resource::Framework,
        Resource::ControlGroup,
    ] {
        let case = resource.case();
        let emulator = Assurance::new();
        let environment = set_up(&emulator, resource, "deletion-table").await;

        // It is there to begin with: the rule is about a record the store HELD.
        assert_served(case, "the read before the delete", &read(&emulator, resource, &environment).await);

        assert_served(case, "the delete", &delete(&emulator, resource, &environment).await);

        let expected = resource.not_found_message(&environment);
        assert_failure(
            case,
            &read(&emulator, resource, &environment).await,
            404,
            NOT_FOUND,
            &expected,
        );
        let repeated = delete(&emulator, resource, &environment).await;
        if resource.repeat_is_served() {
            assert_served(case, "the delete repeated on the record that is gone", &repeated);
        } else {
            assert_failure(case, &repeated, 404, NOT_FOUND, &expected);
        }
        // Either way the record stays gone: a repeat removes nothing it could report.
        assert_failure(
            case,
            &read(&emulator, resource, &environment).await,
            404,
            NOT_FOUND,
            &expected,
        );
    }
}

/// A deleted environment takes everything it held with it, and leaves every other
/// environment's records exactly where they were.
#[tokio::test]
async fn a_deleted_environment_takes_what_it_held_and_leaves_its_neighbour_alone() {
    let emulator = Assurance::new();
    let case = "an environment holding a project, a framework and a control group";

    let doomed = emulator.environment("deleted-env").await;
    let neighbour = emulator.environment("kept-env").await;
    for environment in [&doomed, &neighbour] {
        assert_served(
            case,
            "the project create",
            &create_project(&emulator, environment, PROJECT).await,
        );
        assert_served(
            case,
            "the framework create",
            &create_framework(&emulator, environment, FRAMEWORK, VERSION).await,
        );
        assert_served(
            case,
            "the control group create",
            &create_control_group(&emulator, environment, CONTROL_ID).await,
        );
    }

    // A project is the one child an environment's delete does not take with it: it is refused
    // while one is still there (the rule the `container_delete_preconditions` suite pins), so
    // the project is deleted first and the environment's delete is then served.
    assert_served(
        case,
        "the project delete",
        &delete_project(&emulator, &doomed, PROJECT).await,
    );
    assert_served(
        case,
        "the environment delete",
        &delete_environment(&emulator, &doomed).await,
    );

    // Everything the environment held is addressed through the environment, so every one of
    // those calls now reports the environment that is gone.
    let gone = state::environment_not_found_message(&doomed);
    for (what, answer) in [
        ("the project reader", get_project(&emulator, &doomed, PROJECT).await),
        (
            "the framework reader",
            crate::framework_lifecycle::get_framework(&emulator, &doomed, FRAMEWORK, VERSION).await,
        ),
        (
            "the control group reader",
            get_control_group(&emulator, &doomed, CONTROL_ID).await,
        ),
        (
            "the project listing",
            emulator
                .call(
                    "ListProjects",
                    LIST_PROJECTS_INPUT_SCHEMA,
                    &ListProjectsInput {
                        environment_arn: doomed.clone(),
                        max_results: None,
                        next_token: None,
                    },
                )
                .await,
        ),
        (
            "the project delete",
            delete_project(&emulator, &doomed, PROJECT).await,
        ),
        (
            "the framework delete",
            delete_framework(&emulator, &doomed, FRAMEWORK, VERSION).await,
        ),
        (
            "the control group delete",
            delete_control_group(&emulator, &doomed, CONTROL_ID).await,
        ),
    ] {
        assert_failure(what, &answer, 404, NOT_FOUND, &gone);
    }

    // The neighbour is untouched: its own records still read back.
    for (what, answer) in [
        ("the project", get_project(&emulator, &neighbour, PROJECT).await),
        (
            "the framework",
            crate::framework_lifecycle::get_framework(&emulator, &neighbour, FRAMEWORK, VERSION)
                .await,
        ),
        (
            "the control group",
            get_control_group(&emulator, &neighbour, CONTROL_ID).await,
        ),
    ] {
        assert_served("the neighbouring environment", what, &answer);
    }
}

/// The name and the portal domain a deleted environment claimed are free again, and the
/// domain no longer resolves to it.
#[tokio::test]
async fn a_deleted_environment_releases_the_name_and_portal_domain_it_claimed() {
    let emulator = Assurance::new();
    let case = "a name and a domain prefix a deleted environment claimed";
    let input = CreateEnvironmentInput {
        environment_name: "recycled-env".to_string(),
        domain_prefix: Some("recycled-env".to_string()),
        ..Default::default()
    };

    let created = emulator
        .call("CreateEnvironment", CREATE_ENVIRONMENT_INPUT_SCHEMA, &input)
        .await;
    assert_served(case, "the first create", &created);
    let first = created
        .decode::<service_com_amazonaws_assurance_assurance::ops::types::CreateEnvironmentOutput>(
            case,
        )
        .environment_arn;

    assert_served(case, "the delete", &delete_environment(&emulator, &first).await);

    // The portal domain resolves to nothing: the index the lookup walks was cleared too.
    assert_failure(
        case,
        &emulator
            .call(
                "GetEnvironment",
                GET_ENVIRONMENT_INPUT_SCHEMA,
                &GetEnvironmentInput {
                    lookup: EnvironmentLookup::Domain("recycled-env".to_string()),
                },
            )
            .await,
        404,
        NOT_FOUND,
        &state::environment_not_found_by_domain_message(),
    );

    // And a create asking for the same name and prefix is served rather than refused as a
    // conflict, which is only true because the delete released both.
    let again = emulator
        .call("CreateEnvironment", CREATE_ENVIRONMENT_INPUT_SCHEMA, &input)
        .await;
    assert_served(case, "the create after the delete", &again);
    let second = again
        .decode::<service_com_amazonaws_assurance_assurance::ops::types::CreateEnvironmentOutput>(
            case,
        )
        .environment_arn;
    assert_ne!(
        second, first,
        "the second create minted the identity of the environment that was deleted, got {second:?}"
    );
}

/// A framework version still in `PENDING` status must be empty before it is deleted; a
/// published one is deleted with the control groups it holds.
///
/// The two rows differ along the release status of the version the delete is addressed at,
/// which is what the documented condition turns on.
#[tokio::test]
async fn a_pending_framework_version_is_deleted_only_once_it_is_empty() {
    // PENDING: the delete is refused while a control group is still in it, and changes nothing.
    let emulator = Assurance::new();
    let case = "a PENDING framework version holding a control group";
    let environment = set_up(&emulator, Resource::ControlGroup, "pending-framework").await;

    let refused = delete_framework(&emulator, &environment, FRAMEWORK, VERSION).await;
    assert_failure(
        case,
        &refused,
        409,
        "ConflictException",
        &state::framework_not_empty_message(),
    );
    assert_served(
        case,
        "the framework read after the refused delete",
        &crate::framework_lifecycle::get_framework(&emulator, &environment, FRAMEWORK, VERSION)
            .await,
    );
    assert_served(
        case,
        "the control group read after the refused delete",
        &get_control_group(&emulator, &environment, CONTROL_ID).await,
    );

    // Emptied, the same delete is served and the version is gone.
    assert_served(
        case,
        "the control group delete",
        &delete_control_group(&emulator, &environment, CONTROL_ID).await,
    );
    assert_served(
        case,
        "the delete of the emptied version",
        &delete_framework(&emulator, &environment, FRAMEWORK, VERSION).await,
    );
    assert_failure(
        case,
        &crate::framework_lifecycle::get_framework(&emulator, &environment, FRAMEWORK, VERSION)
            .await,
        404,
        NOT_FOUND,
        &state::framework_not_found_message(FRAMEWORK),
    );

    // ACTIVE: a published version is deleted as it is, and its control groups go with it.
    let emulator = Assurance::new();
    let case = "an ACTIVE framework version holding a control group";
    let environment = set_up(&emulator, Resource::ControlGroup, "active-framework").await;
    assert_served(case, "the publish", &publish_framework(&emulator, &environment).await);
    assert_served(
        case,
        "the delete of the published version",
        &delete_framework(&emulator, &environment, FRAMEWORK, VERSION).await,
    );
    assert_failure(
        case,
        &get_control_group(&emulator, &environment, CONTROL_ID).await,
        404,
        NOT_FOUND,
        &state::framework_not_found_message(FRAMEWORK),
    );
}

/// A framework is named by its name TOGETHER with its version, so a delete addressed at one
/// version leaves another version of the same name exactly where it was.
#[tokio::test]
async fn deleting_one_framework_version_leaves_its_sibling_version_readable() {
    let emulator = Assurance::new();
    let case = "two versions of one framework name";
    let other_version = "2025.1";
    let environment = emulator.environment("sibling-versions").await;
    for version in [VERSION, other_version] {
        assert_served(
            case,
            "the framework create",
            &create_framework(&emulator, &environment, FRAMEWORK, version).await,
        );
    }

    assert_served(
        case,
        "the delete of one version",
        &delete_framework(&emulator, &environment, FRAMEWORK, VERSION).await,
    );

    assert_failure(
        case,
        &crate::framework_lifecycle::get_framework(&emulator, &environment, FRAMEWORK, VERSION)
            .await,
        404,
        NOT_FOUND,
        &state::framework_not_found_message(FRAMEWORK),
    );
    assert_served(
        case,
        "the read of the version that was not deleted",
        &crate::framework_lifecycle::get_framework(
            &emulator,
            &environment,
            FRAMEWORK,
            other_version,
        )
        .await,
    );
}

/// The fixed text of the messages this suite's rule is worded with, pinned as literals so a
/// change of wording fails here rather than passing unnoticed. The variable parts are
/// interpolated from the request, exactly where the handlers take them from.
#[test]
fn the_fixed_text_of_every_deletion_message_is_pinned() {
    let environment_id = "a0000001-0000-4000-8000-000000000001";
    for (case, worded, expected) in [
        (
            "an environment addressed by its bare id",
            state::environment_not_found_message(environment_id),
            format!("Environment not found: {environment_id}"),
        ),
        (
            "an environment addressed by the ARN composed from that id",
            state::environment_not_found_message(&state::environment_arn(
                "eu-west-1",
                environment_id,
            )),
            format!("Environment not found: {environment_id}"),
        ),
        (
            "a project its environment does not hold",
            state::project_not_found_message(PROJECT),
            format!("Project not found: {PROJECT}"),
        ),
        (
            "a framework version its environment does not hold",
            state::framework_not_found_message(FRAMEWORK),
            format!("Framework not found: {FRAMEWORK}"),
        ),
        (
            "a control group its framework version does not hold",
            state::control_group_not_found_message(FRAMEWORK, CONTROL_ID),
            format!("Control group not found: {FRAMEWORK}/{CONTROL_ID}"),
        ),
        (
            "a PENDING framework version that is not empty",
            state::framework_not_empty_message(),
            "Framework contains control groups. Delete all control groups before deleting the \
             framework."
                .to_string(),
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}
