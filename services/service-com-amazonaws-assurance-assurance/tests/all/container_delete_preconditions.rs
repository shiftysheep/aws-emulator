// SPDX-License-Identifier: CC0-1.0

//! What a container's delete does while something still depends on it, end to end over this
//! service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: a container the delete was refused for is
//! asked for again through its own reader rather than inferred from what the delete answered.
//!
//! The rule these cases pin, for every container this service can delete: a delete whose
//! documented precondition is unmet is refused with the modelled `ConflictException` at HTTP
//! 409 and REMOVES NOTHING — neither the container nor what still depends on it — and once
//! that dependency is taken away the same delete is served and the container is gone. Around
//! that rule:
//!
//! * a leaf control is held inside the control group its create named, under the framework
//!   version that holds the group, and is read back whole through `GetControl`;
//! * an enablement belongs to one project and one framework VERSION, so a framework is
//!   deletable only once EVERY project that enabled it has disabled it, and a sibling version
//!   nobody enabled is deletable throughout.

use service_com_amazonaws_assurance_assurance::ops::types::{
    Control, CreateControlGroupInput, CreateControlInput, CreateFrameworkInput, CreateProjectInput,
    DeleteControlGroupInput, DeleteControlInput, DeleteEnvironmentInput, DeleteFrameworkInput,
    DeleteProjectInput, DisableFrameworkInput, EnableFrameworkInput, EnableFrameworkOutput,
    EnvironmentLookup, GetControlGroupInput, GetControlInput, GetControlOutput, GetEnvironmentInput,
    GetProjectInput, PublishFrameworkInput, Requirement, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, CREATE_PROJECT_INPUT_SCHEMA,
    DELETE_CONTROL_GROUP_INPUT_SCHEMA, DELETE_CONTROL_INPUT_SCHEMA,
    DELETE_ENVIRONMENT_INPUT_SCHEMA, DELETE_FRAMEWORK_INPUT_SCHEMA, DELETE_PROJECT_INPUT_SCHEMA,
    DISABLE_FRAMEWORK_INPUT_SCHEMA, ENABLE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_GROUP_INPUT_SCHEMA,
    GET_CONTROL_INPUT_SCHEMA, GET_ENVIRONMENT_INPUT_SCHEMA, GET_PROJECT_INPUT_SCHEMA,
    PUBLISH_FRAMEWORK_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework name every case in this suite works under.
const FRAMEWORK: &str = "payments-controls";

/// The version of that framework.
const VERSION: &str = "2024.1";

/// The identifier of the control group the cases that need one hold.
const GROUP_ID: &str = "PAY-1";

/// The identifier of the leaf control created inside that group.
const CONTROL_ID: &str = "PAY-1.1";

/// The project name the cases that need one hold.
const PROJECT: &str = "proj-a";

/// The error class every refused precondition in this suite is answered with.
const CONFLICT: &str = "ConflictException";

/// The error class every read of a record that is gone is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Create one custom framework version under `environment`.
async fn create_framework(emulator: &Assurance, environment: &str, version: &str) -> Answer {
    emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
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
    version: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
                title: "Payments".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await
}

/// Create one leaf control inside a control group of a framework version.
async fn create_control(emulator: &Assurance, input: &CreateControlInput) -> Answer {
    emulator
        .call("CreateControl", CREATE_CONTROL_INPUT_SCHEMA, input)
        .await
}

/// Read one leaf control back.
async fn get_control(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "GetControl",
            GET_CONTROL_INPUT_SCHEMA,
            &GetControlInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// Delete one leaf control.
async fn delete_control(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "DeleteControl",
            DELETE_CONTROL_INPUT_SCHEMA,
            &DeleteControlInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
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

/// Publish one framework version, which is what makes it enablable.
async fn publish_framework(emulator: &Assurance, environment: &str, version: &str) -> Answer {
    emulator
        .call(
            "PublishFramework",
            PUBLISH_FRAMEWORK_INPUT_SCHEMA,
            &PublishFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: version.to_string(),
            },
        )
        .await
}

/// Delete one framework version.
async fn delete_framework(emulator: &Assurance, environment: &str, version: &str) -> Answer {
    emulator
        .call(
            "DeleteFramework",
            DELETE_FRAMEWORK_INPUT_SCHEMA,
            &DeleteFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: version.to_string(),
            },
        )
        .await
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

/// Enable one framework version for one project.
async fn enable_framework(
    emulator: &Assurance,
    environment: &str,
    version: Option<&str>,
    project: &str,
) -> Answer {
    emulator
        .call(
            "EnableFramework",
            ENABLE_FRAMEWORK_INPUT_SCHEMA,
            &EnableFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                project: project.to_string(),
                framework_version: version.map(str::to_string),
                assessment_mode: None,
            },
        )
        .await
}

/// Disable one framework version for one project.
async fn disable_framework(
    emulator: &Assurance,
    environment: &str,
    version: &str,
    project: &str,
) -> Answer {
    emulator
        .call(
            "DisableFramework",
            DISABLE_FRAMEWORK_INPUT_SCHEMA,
            &DisableFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: version.to_string(),
                project: project.to_string(),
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

/// Which container one row of the table below is about.
///
/// The rows differ along the kind of container the delete is addressed at and along what the
/// documented precondition counts — a control group and its child controls, a framework version
/// and the projects that enabled it, an environment and its projects — which is what the rule
/// generalises over.
#[derive(Debug, Clone, Copy)]
enum Container {
    ControlGroup,
    Framework,
    Environment,
}

impl Container {
    /// The case name this row reports itself as.
    fn case(self) -> &'static str {
        match self {
            Self::ControlGroup => "a control group that still holds a child control",
            Self::Framework => "a framework version a project still enables",
            Self::Environment => "an environment that still holds a project",
        }
    }

    /// The message the modelled conflict carries while the precondition is unmet.
    fn conflict_message(self) -> String {
        match self {
            Self::ControlGroup => state::control_group_not_empty_message(),
            Self::Framework => state::framework_enabled_message(FRAMEWORK, VERSION),
            Self::Environment => state::environment_has_projects_message(),
        }
    }

    /// The message the modelled not-found carries once the container is gone.
    fn not_found_message(self, environment: &str) -> String {
        match self {
            Self::ControlGroup => state::control_group_not_found_message(FRAMEWORK, GROUP_ID),
            Self::Framework => state::framework_not_found_message(FRAMEWORK),
            Self::Environment => state::environment_not_found_message(environment),
        }
    }
}

/// Put the container one row is about, and the dependency that blocks its delete, into the
/// store; answer the environment reference they live under.
async fn set_up(emulator: &Assurance, container: Container, name: &str) -> String {
    let environment = emulator.environment(name).await;
    let case = container.case();
    match container {
        Container::ControlGroup => {
            assert_served(
                case,
                "the framework create",
                &create_framework(emulator, &environment, VERSION).await,
            );
            assert_served(
                case,
                "the control group create",
                &create_control_group(emulator, &environment, VERSION, GROUP_ID).await,
            );
            assert_served(
                case,
                "the control create",
                &create_control(emulator, &leaf_control(&environment, GROUP_ID, CONTROL_ID)).await,
            );
        }
        Container::Framework => {
            assert_served(
                case,
                "the framework create",
                &create_framework(emulator, &environment, VERSION).await,
            );
            assert_served(
                case,
                "the control group create",
                &create_control_group(emulator, &environment, VERSION, GROUP_ID).await,
            );
            assert_served(
                case,
                "the publish",
                &publish_framework(emulator, &environment, VERSION).await,
            );
            assert_served(
                case,
                "the project create",
                &create_project(emulator, &environment, PROJECT).await,
            );
            assert_served(
                case,
                "the enable",
                &enable_framework(emulator, &environment, Some(VERSION), PROJECT).await,
            );
        }
        Container::Environment => assert_served(
            case,
            "the project create",
            &create_project(emulator, &environment, PROJECT).await,
        ),
    }
    environment
}

/// Ask the reader that owns the container one row is about for it.
async fn read(emulator: &Assurance, container: Container, environment: &str) -> Answer {
    match container {
        Container::ControlGroup => get_control_group(emulator, environment, GROUP_ID).await,
        Container::Framework => {
            crate::framework_lifecycle::get_framework(emulator, environment, FRAMEWORK, VERSION)
                .await
        }
        Container::Environment => get_environment(emulator, environment).await,
    }
}

/// Delete the container one row is about.
async fn delete(emulator: &Assurance, container: Container, environment: &str) -> Answer {
    match container {
        Container::ControlGroup => delete_control_group(emulator, environment, GROUP_ID).await,
        Container::Framework => delete_framework(emulator, environment, VERSION).await,
        Container::Environment => delete_environment(emulator, environment).await,
    }
}

/// Read the dependency that blocks the delete, where a reader reports it directly — the
/// enablement of a framework has none implemented yet, so that row evidences it through the
/// refusal being repeatable instead.
async fn read_dependency(
    emulator: &Assurance,
    container: Container,
    environment: &str,
) -> Option<Answer> {
    match container {
        Container::ControlGroup => Some(get_control(emulator, environment, CONTROL_ID).await),
        Container::Framework => None,
        Container::Environment => Some(get_project(emulator, environment, PROJECT).await),
    }
}

/// Take the dependency away, which is the remediation each refusal states.
async fn remove_dependency(emulator: &Assurance, container: Container, environment: &str) {
    let case = container.case();
    let answer = match container {
        Container::ControlGroup => delete_control(emulator, environment, CONTROL_ID).await,
        Container::Framework => disable_framework(emulator, environment, VERSION, PROJECT).await,
        Container::Environment => delete_project(emulator, environment, PROJECT).await,
    };
    assert_served(case, "the delete of the dependency", &answer);
}

/// One `CreateControl` request: a leaf control of `group` inside the framework version every
/// case in this suite works under.
fn leaf_control(environment: &str, group: &str, control_id: &str) -> CreateControlInput {
    CreateControlInput {
        environment_arn: environment.to_string(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: control_id.to_string(),
        parent_control_id: group.to_string(),
        title: "Card data at rest is encrypted".to_string(),
        description: None,
        requirements: None,
        display_order: None,
        control_intents: None,
        workflow_type: None,
    }
}

/// The table: for every container this service can delete, a delete whose documented
/// precondition is unmet is refused as a conflict and removes nothing, and the same delete is
/// served once the dependency is gone.
#[tokio::test]
async fn a_container_delete_is_refused_while_something_still_depends_on_it() {
    for container in [
        Container::ControlGroup,
        Container::Framework,
        Container::Environment,
    ] {
        let case = container.case();
        let emulator = Assurance::new();
        let environment = set_up(&emulator, container, "delete-preconditions").await;

        // It is there to begin with: the rule is about a container the store HELD.
        assert_served(
            case,
            "the read before the delete",
            &read(&emulator, container, &environment).await,
        );

        let refused = delete(&emulator, container, &environment).await;
        assert_failure(
            case,
            &refused,
            409,
            CONFLICT,
            &container.conflict_message(),
        );

        // The refused delete removed NOTHING: the container still reads back, so does what
        // depends on it, and the same delete is refused the same way a second time.
        assert_served(
            case,
            "the read after the refused delete",
            &read(&emulator, container, &environment).await,
        );
        if let Some(dependency) = read_dependency(&emulator, container, &environment).await {
            assert_served(case, "the read of the dependency", &dependency);
        }
        assert_failure(
            case,
            &delete(&emulator, container, &environment).await,
            409,
            CONFLICT,
            &container.conflict_message(),
        );

        // With the dependency gone the same delete is served, and the container is gone with it.
        remove_dependency(&emulator, container, &environment).await;
        assert_served(
            case,
            "the delete once the dependency is gone",
            &delete(&emulator, container, &environment).await,
        );
        assert_failure(
            case,
            &read(&emulator, container, &environment).await,
            404,
            NOT_FOUND,
            &container.not_found_message(&environment),
        );
    }
}

/// One create of a leaf control to drive through the round trip.
struct ControlCase {
    case: &'static str,
    input: CreateControlInput,
    /// How an assessment evaluates the control once the create settled it.
    workflow_type: Option<&'static str>,
}

/// The creates the round trip spans, differing along which of the optional members that decide
/// how the control is evaluated the request carries — which is what the documented default for
/// `workflowType` turns on — and along the size of what it carries.
///
/// The values are the ones the model admits
/// (`smithy_query(query="operation",operation="CreateControl")`: `WorkflowType` one of
/// `automated-scan`, `document`, `hybrid`; `ControlTitle` len ..512; `ControlDescription` len
/// ..4096; `RequirementList` len ..100), with a row at a published maximum.
fn control_cases(environment: &str) -> Vec<ControlCase> {
    let requirement = |id: &str, description: &str| Requirement {
        id: id.to_string(),
        description: description.to_string(),
    };
    vec![
        ControlCase {
            case: "neither control intents nor a workflow type",
            input: CreateControlInput {
                control_id: "PAY-1.1".to_string(),
                ..leaf_control(environment, GROUP_ID, "PAY-1.1")
            },
            // A control classified by no intent has no resource configuration to scan, so it is
            // evaluated from the evidence documents a caller provides.
            workflow_type: Some(state::WORKFLOW_TYPE_FROM_DOCUMENTS),
        },
        ControlCase {
            case: "control intents without a workflow type",
            input: CreateControlInput {
                control_intents: Some(vec!["encryption-at-rest".to_string()]),
                description: Some("Every card data store is encrypted.".to_string()),
                ..leaf_control(environment, GROUP_ID, "PAY-1.2")
            },
            // "When omitted and controlIntents are present, the service defaults this to
            // automated-scan."
            workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE),
        },
        ControlCase {
            case: "control intents with a workflow type the create chose",
            input: CreateControlInput {
                control_intents: Some(vec![
                    "encryption-at-rest".to_string(),
                    "key-rotation".to_string(),
                ]),
                workflow_type: Some("document".to_string()),
                requirements: Some(vec![
                    requirement("R1", "Keys are rotated every year."),
                    requirement("R2", "Rotation is evidenced by an export."),
                ]),
                ..leaf_control(environment, GROUP_ID, "PAY-1.3")
            },
            workflow_type: Some("document"),
        },
        ControlCase {
            case: "a workflow type without any control intent",
            input: CreateControlInput {
                workflow_type: Some("hybrid".to_string()),
                display_order: Some(-2),
                ..leaf_control(environment, GROUP_ID, "PAY-1.4")
            },
            workflow_type: Some("hybrid"),
        },
        ControlCase {
            case: "every value at its published maximum",
            input: CreateControlInput {
                title: "t".repeat(512),
                description: Some("d".repeat(4096)),
                requirements: Some(
                    (1..=100)
                        .map(|number| requirement(&format!("R{number}"), "Checked."))
                        .collect(),
                ),
                ..leaf_control(environment, GROUP_ID, &"C".repeat(256))
            },
            workflow_type: Some(state::WORKFLOW_TYPE_FROM_DOCUMENTS),
        },
    ]
}

/// The requirements of a control as comparable pairs (`Requirement` carries no equality of its
/// own).
fn requirement_pairs(requirements: Option<&Vec<Requirement>>) -> Vec<(String, String)> {
    requirements
        .map(|requirements| {
            requirements
                .iter()
                .map(|requirement| (requirement.id.clone(), requirement.description.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `control` is the record `input` asked for, inside the group it named.
fn assert_matches_create(
    case: &str,
    control: &Control,
    input: &CreateControlInput,
    workflow_type: Option<&str>,
) {
    assert_eq!(
        control.r#type, state::CONTROL_TYPE_CUSTOM,
        "case {case:?}: expected the type {:?}, got {:?}",
        state::CONTROL_TYPE_CUSTOM, control.r#type
    );
    assert_eq!(
        control.control_id.as_deref(),
        Some(input.control_id.as_str()),
        "case {case:?}: expected the identifier {:?}, got {:?}",
        input.control_id,
        control.control_id
    );
    assert_eq!(
        control.group_id.as_deref(),
        Some(input.parent_control_id.as_str()),
        "case {case:?}: expected the parent group {:?}, got {:?}",
        input.parent_control_id,
        control.group_id
    );
    assert_eq!(
        control.framework.as_deref(),
        Some(input.framework.as_str()),
        "case {case:?}: expected the framework {:?}, got {:?}",
        input.framework,
        control.framework
    );
    assert_eq!(
        control.framework_version.as_deref(),
        Some(input.framework_version.as_str()),
        "case {case:?}: expected the version {:?}, got {:?}",
        input.framework_version,
        control.framework_version
    );
    assert_eq!(
        control.title.as_deref(),
        Some(input.title.as_str()),
        "case {case:?}: expected the title of length {}, got {:?}",
        input.title.len(),
        control.title.as_ref().map(String::len)
    );
    assert_eq!(
        control.description, input.description,
        "case {case:?}: expected the description {:?}, got {:?}",
        input.description, control.description
    );
    assert_eq!(
        requirement_pairs(control.requirements.as_ref()),
        requirement_pairs(
            state::issued_requirements(&input.control_id, input.requirements.as_ref()).as_ref()
        ),
        "case {case:?}: expected the requirements the create supplied, under the identifiers this \
         service issues for them, got {:?}",
        control.requirements
    );
    // Every leaf control is classified by its control intents, by none or by several, so the
    // member is always present: a create that named none reads back the empty classification.
    let classified = input.control_intents.clone().unwrap_or_default();
    assert_eq!(
        control.control_intents.as_ref(),
        Some(&classified),
        "case {case:?}: expected the control intents {classified:?}, got {:?}",
        control.control_intents
    );
    assert_eq!(
        control.workflow_type.as_deref(),
        workflow_type,
        "case {case:?}: expected the workflow type {workflow_type:?}, got {:?}",
        control.workflow_type
    );
    // A leaf control has no publish of its own: the framework version holding it is the unit
    // `PublishFramework` moves, so a control of a version nobody published is reported in that
    // version's status.
    assert_eq!(
        control.status.as_deref(),
        Some(state::STATUS_PENDING),
        "case {case:?}: expected the status of the framework version holding it, {:?}, got {:?}",
        state::STATUS_PENDING,
        control.status
    );
}

/// A leaf control created inside a control group is held under that group's framework version
/// and read back whole, for every form of the evaluation members the model admits.
#[tokio::test]
async fn a_created_leaf_control_is_held_in_its_group_and_read_back() {
    let emulator = Assurance::new();
    let case = "the control round trip";
    let environment = emulator.environment("control-round-trip").await;
    assert_served(
        case,
        "the framework create",
        &create_framework(&emulator, &environment, VERSION).await,
    );
    assert_served(
        case,
        "the control group create",
        &create_control_group(&emulator, &environment, VERSION, GROUP_ID).await,
    );

    for ControlCase {
        case,
        input,
        workflow_type,
    } in control_cases(&environment)
    {
        assert_served(case, "the control create", &create_control(&emulator, &input).await);

        let read = get_control(&emulator, &environment, &input.control_id).await;
        assert_served(case, "the control read", &read);
        let control = read.decode::<GetControlOutput>(case).control;
        assert_matches_create(case, &control, &input, workflow_type);
    }

    // A control is created INSIDE a group, so a parent the framework version holds no group
    // under stores nothing and is reported as that group's not-found.
    let orphan = create_control(
        &emulator,
        &leaf_control(&environment, "PAY-9", "PAY-9.1"),
    )
    .await;
    assert_failure(
        "a parent control group nobody created",
        &orphan,
        404,
        NOT_FOUND,
        &state::named_control_group_not_found_message("PAY-9"),
    );
    assert_failure(
        "a parent control group nobody created",
        &get_control(&emulator, &environment, "PAY-9.1").await,
        404,
        NOT_FOUND,
        &state::control_not_found_message(FRAMEWORK, "PAY-9.1"),
    );
}

/// The precondition is counted per GROUP: a control of one group is not what blocks another
/// group's delete, and the group a control was removed from is deletable while its sibling
/// still holds one.
#[tokio::test]
async fn a_control_blocks_only_the_delete_of_the_group_that_holds_it() {
    let emulator = Assurance::new();
    let case = "two control groups of one framework version";
    let environment = emulator.environment("control-group-scoping").await;
    assert_served(
        case,
        "the framework create",
        &create_framework(&emulator, &environment, VERSION).await,
    );
    for group in [GROUP_ID, "PAY-2"] {
        assert_served(
            case,
            "the control group create",
            &create_control_group(&emulator, &environment, VERSION, group).await,
        );
    }
    assert_served(
        case,
        "the control create",
        &create_control(&emulator, &leaf_control(&environment, GROUP_ID, CONTROL_ID)).await,
    );

    // The group holding no control is deleted while the other one is refused.
    assert_served(
        case,
        "the delete of the empty sibling group",
        &delete_control_group(&emulator, &environment, "PAY-2").await,
    );
    assert_failure(
        case,
        &delete_control_group(&emulator, &environment, GROUP_ID).await,
        409,
        CONFLICT,
        &state::control_group_not_empty_message(),
    );
}

/// Every delete of a record in a framework version's control tree, and of the framework
/// version itself, is served again once the record is gone: the operations report nothing about
/// what they removed, so the empty success states the state the repeat leaves behind.
///
/// The rows differ along the kind of record the delete is addressed at — a leaf control, the
/// group that held it, and the framework version that held both.
#[tokio::test]
async fn a_repeated_delete_of_a_control_tree_record_is_served() {
    let emulator = Assurance::new();
    let case = "a record that is already gone";
    let environment = emulator.environment("repeated-deletes").await;
    assert_served(
        case,
        "the framework create",
        &create_framework(&emulator, &environment, VERSION).await,
    );
    assert_served(
        case,
        "the control group create",
        &create_control_group(&emulator, &environment, VERSION, GROUP_ID).await,
    );
    assert_served(
        case,
        "the control create",
        &create_control(&emulator, &leaf_control(&environment, GROUP_ID, CONTROL_ID)).await,
    );

    // Innermost first, because each delete is refused while the record below it is still there.
    // Each record's own reader confirms it is gone before the next delete reaches its owner.
    for attempt in ["the delete", "the delete repeated"] {
        assert_served(
            "the control",
            attempt,
            &delete_control(&emulator, &environment, CONTROL_ID).await,
        );
    }
    assert_failure(
        case,
        &get_control(&emulator, &environment, CONTROL_ID).await,
        404,
        NOT_FOUND,
        &state::control_not_found_message(FRAMEWORK, CONTROL_ID),
    );

    for attempt in ["the delete", "the delete repeated"] {
        assert_served(
            "the control group",
            attempt,
            &delete_control_group(&emulator, &environment, GROUP_ID).await,
        );
    }
    assert_failure(
        case,
        &get_control_group(&emulator, &environment, GROUP_ID).await,
        404,
        NOT_FOUND,
        &state::control_group_not_found_message(FRAMEWORK, GROUP_ID),
    );

    for attempt in ["the delete", "the delete repeated"] {
        assert_served(
            "the framework version",
            attempt,
            &delete_framework(&emulator, &environment, VERSION).await,
        );
    }
    assert_failure(
        case,
        &crate::framework_lifecycle::get_framework(&emulator, &environment, FRAMEWORK, VERSION)
            .await,
        404,
        NOT_FOUND,
        &state::framework_not_found_message(FRAMEWORK),
    );
}

/// An enablement belongs to one project and one framework VERSION: a framework is deletable
/// only once EVERY project that enabled it has disabled it, a version nobody enabled is
/// deletable throughout, and a version nobody published cannot be enabled at all.
#[tokio::test]
async fn a_framework_is_deletable_only_once_every_project_has_disabled_it() {
    let emulator = Assurance::new();
    let case = "one framework version enabled in two projects";
    let other_version = "2025.1";
    let draft_version = "2026.1";
    let other_project = "proj-b";
    let environment = emulator.environment("framework-enablement").await;

    for version in [VERSION, other_version, draft_version] {
        assert_served(
            case,
            "the framework create",
            &create_framework(&emulator, &environment, version).await,
        );
        assert_served(
            case,
            "the control group create",
            &create_control_group(&emulator, &environment, version, GROUP_ID).await,
        );
    }
    // Two of the three versions are published; the third is left in draft on purpose.
    for version in [VERSION, other_version] {
        assert_served(
            case,
            "the publish",
            &publish_framework(&emulator, &environment, version).await,
        );
    }
    for project in [PROJECT, other_project] {
        assert_served(
            case,
            "the project create",
            &create_project(&emulator, &environment, project).await,
        );
    }

    // "You can enable only ACTIVE frameworks on an environment", so the draft version is a
    // conflict with the state it is in and no enablement is recorded for it.
    assert_failure(
        "a framework version nobody published",
        &enable_framework(&emulator, &environment, Some(draft_version), PROJECT).await,
        400,
        "ValidationException",
        &state::framework_not_published_message(FRAMEWORK, draft_version),
    );

    // Both projects enable the same version; the sibling version is enabled nowhere.
    for project in [PROJECT, other_project] {
        let enabled = enable_framework(&emulator, &environment, Some(VERSION), project).await;
        assert_served(case, "the enable", &enabled);
        let reported = enabled.decode::<EnableFrameworkOutput>(case);
        assert_eq!(
            (
                reported.framework.as_str(),
                reported.framework_version.as_deref(),
                reported.project.as_str(),
                reported.r#type.as_str(),
                reported.assessment_mode.as_deref(),
            ),
            (
                FRAMEWORK,
                Some(VERSION),
                project,
                state::FRAMEWORK_TYPE_CUSTOM,
                Some(state::DEFAULT_ASSESSMENT_MODE),
            ),
            "case {case:?}: expected the enablement the request asked for, got {reported:?}"
        );
        assert_eq!(
            reported.environment,
            state::environment_id_of(&environment),
            "case {case:?}: expected the environment id {:?}, got {:?}",
            state::environment_id_of(&environment),
            reported.environment
        );
    }

    // The version nobody enabled is deletable throughout, which is what makes the refusal
    // below about the enablement rather than about the name.
    assert_served(
        case,
        "the delete of the version nobody enabled",
        &delete_framework(&emulator, &environment, other_version).await,
    );

    // While either project enables it, the delete is refused.
    assert_failure(
        case,
        &delete_framework(&emulator, &environment, VERSION).await,
        409,
        CONFLICT,
        &state::framework_enabled_message(FRAMEWORK, VERSION),
    );
    assert_served(
        case,
        "the disable in the first project",
        &disable_framework(&emulator, &environment, VERSION, PROJECT).await,
    );
    assert_failure(
        "one project still enabling the version",
        &delete_framework(&emulator, &environment, VERSION).await,
        409,
        CONFLICT,
        &state::framework_enabled_message(FRAMEWORK, VERSION),
    );

    // Disabled in every project, the same delete is served and the version is gone.
    assert_served(
        case,
        "the disable in the second project",
        &disable_framework(&emulator, &environment, VERSION, other_project).await,
    );
    assert_served(
        case,
        "the delete once every project disabled it",
        &delete_framework(&emulator, &environment, VERSION).await,
    );
    assert_failure(
        case,
        &crate::framework_lifecycle::get_framework(&emulator, &environment, FRAMEWORK, VERSION)
            .await,
        404,
        NOT_FOUND,
        &state::framework_not_found_message(FRAMEWORK),
    );
}

/// The FIXED text of every message this suite's rule is worded with, pinned as literals so a
/// change of wording fails this test instead of passing unnoticed. The variable parts are
/// interpolated from the request, exactly where the handlers take them from.
#[test]
fn the_fixed_text_of_every_precondition_message_is_pinned() {
    for (case, worded, expected) in [
        (
            "a control group that still holds child controls",
            state::control_group_not_empty_message(),
            "Control group contains controls. Delete all controls in the group first.".to_string(),
        ),
        (
            "a framework version a project still enables",
            state::framework_enabled_message(FRAMEWORK, VERSION),
            format!(
                "Framework {FRAMEWORK} version {VERSION} is currently enabled and must be \
                 disabled before deletion"
            ),
        ),
        (
            "an environment that still holds projects",
            state::environment_has_projects_message(),
            "The environment has projects. Delete the environment's projects, then delete the \
             environment"
                .to_string(),
        ),
        (
            "a framework version nobody published",
            state::framework_not_published_message(FRAMEWORK, VERSION),
            format!(
                "Framework {FRAMEWORK} version {VERSION} is not published. Publish it before \
                 enabling."
            ),
        ),
        (
            "a leaf control its framework version does not hold",
            state::control_not_found_message(FRAMEWORK, CONTROL_ID),
            format!("Control not found: {FRAMEWORK}/{CONTROL_ID}"),
        ),
        (
            "a leaf control identifier the framework version already holds",
            state::control_conflict_message(CONTROL_ID),
            format!("Control already exists: {CONTROL_ID}"),
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}
