// SPDX-License-Identifier: CC0-1.0

//! What an `UpdateControl` writes and what a leaf control reads back as, end to end over this
//! service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: `UpdateControl` models no output members
//! (`smithy_query(query="operation",operation="UpdateControl")`: `output` is empty), so what an
//! update did or did not achieve is asked for again through `GetControl`.
//!
//! The rules these cases pin:
//!
//! * "Supply only the fields you want to change; the operation leaves omitted fields unchanged"
//!   (`smithy_query(query="doc",shape="UpdateControl")`), so every member an update supplies is
//!   the one the next read reports and every member it omits keeps the value the control already
//!   carries — a group move, a new title, a new description, a new classification, a new workflow
//!   and a new display order alike;
//! * "The replacement set of requirements. Supplying this replaces the control's existing
//!   requirements in full" (`UpdateControlInput$requirements`), so the submitted list becomes the
//!   control's requirements exactly, rather than being merged into the stored ones;
//! * a requirement is addressed by the identifier this service ISSUES for it within its control,
//!   so an update stores each one under that identifier whichever accepted form the request wrote
//!   it as — the same rule a create's list is held to;
//! * "How AWS Assurance evaluates the control" (`Control$workflowType`) is reported for every leaf
//!   control, so a request that names no workflow is settled one: the scanning workflow when the
//!   control is classified by at least one intent, and the workflow that evaluates uploaded
//!   documents when it is classified by none;
//! * "The technical control intents classify how an assessment evaluates this leaf control"
//!   (`Control$controlIntents`), so the member is always present and a control classified by none
//!   carries the empty classification;
//! * and an update this service refuses writes NOTHING, so the control still reads back exactly
//!   as the last served call left it.

use service_com_amazonaws_assurance_assurance::ops::types::{
    Control, CreateControlGroupInput, CreateControlInput, CreateFrameworkInput, GetControlInput,
    GetControlOutput, PublishFrameworkInput, Requirement, UpdateControlInput,
    CREATE_CONTROL_GROUP_INPUT_SCHEMA, CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA,
    GET_CONTROL_INPUT_SCHEMA, PUBLISH_FRAMEWORK_INPUT_SCHEMA, UPDATE_CONTROL_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework name every case in this suite works under.
const FRAMEWORK: &str = "backup-controls";

/// The version of that framework every case works under.
const VERSION: &str = "2026.1";

/// The identifier of the control group every created control in this suite hangs off.
const GROUP_ID: &str = "DATA";

/// The identifier of the second control group of the same framework version, which a move takes
/// a control into.
const OTHER_GROUP_ID: &str = "OPS";

/// The title every create in this suite names, so a row that rewrites it is telling the two
/// apart.
const CREATED_TITLE: &str = "Retain backups";

/// The error class a request outside one of these rules is answered with.
const VALIDATION: &str = "ValidationException";

/// The error class a request naming a record this service does not hold is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error class a request against a released framework version is answered with.
const CONFLICT: &str = "ConflictException";

/// Assert one call was served, so a later read is about what it stored.
fn assert_served(case: &str, what: &str, answer: &Answer) {
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected {what} to be served with HTTP 200, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert_envelope(case, answer);
}

/// One `CreateControl` request, with every optional member left to the case to fill in.
fn leaf_control(environment: &str, control_id: &str) -> CreateControlInput {
    CreateControlInput {
        environment_arn: environment.to_string(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: control_id.to_string(),
        parent_control_id: GROUP_ID.to_string(),
        title: CREATED_TITLE.to_string(),
        description: None,
        requirements: None,
        display_order: None,
        control_intents: None,
        workflow_type: None,
    }
}

/// One `UpdateControl` request naming a control, with every optional member left to the case.
fn edit(environment: &str, control_id: &str) -> UpdateControlInput {
    UpdateControlInput {
        environment_arn: environment.to_string(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: control_id.to_string(),
        parent_control_id: None,
        title: None,
        description: None,
        requirements: None,
        display_order: None,
        control_intents: None,
        workflow_type: None,
    }
}

/// Ask this service to create one leaf control.
async fn create_control(emulator: &Assurance, input: &CreateControlInput) -> Answer {
    emulator
        .call("CreateControl", CREATE_CONTROL_INPUT_SCHEMA, input)
        .await
}

/// Ask this service to rewrite one leaf control.
async fn update_control(emulator: &Assurance, input: &UpdateControlInput) -> Answer {
    emulator
        .call("UpdateControl", UPDATE_CONTROL_INPUT_SCHEMA, input)
        .await
}

/// Ask this service for one leaf control of the framework version under test.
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

/// The leaf control `control_id` reads back as, through the implemented reader.
async fn read_back(case: &str, emulator: &Assurance, environment: &str, control_id: &str) -> Control {
    let answer = get_control(emulator, environment, control_id).await;
    assert_served(case, "the control read", &answer);
    answer.decode::<GetControlOutput>(case).control
}

/// Ask this service to create one control group of the framework version under test.
async fn create_control_group(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
                title: "Backup and restore".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await
}

/// Set up one environment holding one framework version with the two control groups the cases
/// move controls between, and answer the environment's ARN.
async fn set_up(emulator: &Assurance, name: &str) -> String {
    let environment = emulator.environment(name).await;
    assert_served(
        name,
        "the framework create",
        &emulator
            .call(
                "CreateFramework",
                CREATE_FRAMEWORK_INPUT_SCHEMA,
                &CreateFrameworkInput {
                    environment_arn: environment.clone(),
                    framework: FRAMEWORK.to_string(),
                    framework_version: VERSION.to_string(),
                    title: None,
                    description: None,
                },
            )
            .await,
    );
    for group in [GROUP_ID, OTHER_GROUP_ID] {
        assert_served(
            name,
            "the control group create",
            &create_control_group(emulator, &environment, group).await,
        );
    }
    environment
}

/// Build a requirement list out of the identifiers a request writes, with one description per
/// entry.
fn requirements(ids: &[&str]) -> Option<Vec<Requirement>> {
    Some(
        ids.iter()
            .map(|id| Requirement {
                id: (*id).to_string(),
                description: format!("Checked as {id}."),
            })
            .collect(),
    )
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

/// One requirement as it is READ BACK: the identifier this service issues for the `number`th
/// requirement of `control_id`, with the description the request wrote under the identifier
/// `submitted`.
fn issued(control_id: &str, number: u32, submitted: &str) -> (String, String) {
    (
        format!("{control_id}-R{number}"),
        format!("Checked as {submitted}."),
    )
}

/// What one row expects the control to read back as once its update has been applied.
struct Expected {
    group_id: &'static str,
    title: &'static str,
    description: Option<&'static str>,
    requirements: Vec<(String, String)>,
    control_intents: Vec<&'static str>,
    workflow_type: &'static str,
}

/// One control, the update that rewrites it, and the record the update leaves behind.
struct UpdateCase {
    case: &'static str,
    control_id: &'static str,
    /// The create that sets the row's starting point, beyond the shared default.
    create: CreateControlInput,
    /// The members the update supplies.
    update: UpdateControlInput,
    expected: Expected,
}

/// The updates the table spans, differing along WHICH members the request supplies, along the
/// SIZE of the requirement list it replaces the stored one with (longer, shorter, empty), and
/// along the FORM each submitted requirement identifier is written in.
///
/// Every member is one `UpdateControlInput` declares
/// (`smithy_query(query="operation",operation="UpdateControl")`: `parentControlId`, `title`,
/// `description`, `requirements`, `displayOrder`, `controlIntents`, `workflowType`), and the
/// workflows are the ones `WorkflowType` declares (`automated-scan`, `document`, `hybrid`).
fn update_cases(environment: &str) -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            case: "a title alone, on a control with no requirements",
            control_id: "DATA-1",
            create: leaf_control(environment, "DATA-1"),
            update: UpdateControlInput {
                title: Some("Semiannual access review".to_string()),
                ..edit(environment, "DATA-1")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: "Semiannual access review",
                description: None,
                requirements: Vec::new(),
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        },
        UpdateCase {
            case: "a group move, a new title and a replacement requirement list",
            control_id: "DATA-2",
            create: CreateControlInput {
                requirements: requirements(&["R1"]),
                ..leaf_control(environment, "DATA-2")
            },
            update: UpdateControlInput {
                parent_control_id: Some(OTHER_GROUP_ID.to_string()),
                title: Some("Retain and test backups".to_string()),
                requirements: requirements(&["R2", "R3"]),
                ..edit(environment, "DATA-2")
            },
            expected: Expected {
                group_id: OTHER_GROUP_ID,
                title: "Retain and test backups",
                description: None,
                // Replaced in full: the requirement the create supplied is no longer one of the
                // control's.
                requirements: vec![issued("DATA-2", 2, "R2"), issued("DATA-2", 3, "R3")],
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        },
        UpdateCase {
            case: "a shorter requirement list replaces a longer one",
            control_id: "DATA-3",
            create: CreateControlInput {
                requirements: requirements(&["R1", "R2", "R3"]),
                ..leaf_control(environment, "DATA-3")
            },
            update: UpdateControlInput {
                requirements: requirements(&["R2"]),
                ..edit(environment, "DATA-3")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: None,
                requirements: vec![issued("DATA-3", 2, "R2")],
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        },
        UpdateCase {
            case: "an empty requirement list leaves the control with none",
            control_id: "DATA-4",
            create: CreateControlInput {
                requirements: requirements(&["R1"]),
                ..leaf_control(environment, "DATA-4")
            },
            update: UpdateControlInput {
                requirements: Some(Vec::new()),
                ..edit(environment, "DATA-4")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: None,
                // "Absent when the control has none" (`Control$requirements`).
                requirements: Vec::new(),
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        },
        UpdateCase {
            case: "requirement identifiers in every form a request may write one in",
            control_id: "DATA-5",
            create: leaf_control(environment, "DATA-5"),
            update: UpdateControlInput {
                requirements: requirements(&["R1", "DATA-5.R2", "DATA-5-R3", "r4"]),
                ..edit(environment, "DATA-5")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: None,
                requirements: vec![
                    issued("DATA-5", 1, "R1"),
                    issued("DATA-5", 2, "DATA-5.R2"),
                    issued("DATA-5", 3, "DATA-5-R3"),
                    issued("DATA-5", 4, "r4"),
                ],
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        },
        UpdateCase {
            case: "an update that supplies no member at all",
            control_id: "DATA-6",
            create: CreateControlInput {
                description: Some("As the create worded it.".to_string()),
                requirements: requirements(&["R1"]),
                control_intents: Some(vec!["encryption-at-rest".to_string()]),
                ..leaf_control(environment, "DATA-6")
            },
            update: edit(environment, "DATA-6"),
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: Some("As the create worded it."),
                requirements: vec![issued("DATA-6", 1, "R1")],
                control_intents: vec!["encryption-at-rest"],
                // Settled by the create's classification and left alone by an update that named
                // no workflow.
                workflow_type: state::DEFAULT_WORKFLOW_TYPE,
            },
        },
        UpdateCase {
            case: "a classification and the workflow that scans for it",
            control_id: "DATA-7",
            create: leaf_control(environment, "DATA-7"),
            update: UpdateControlInput {
                control_intents: Some(vec![
                    "encryption-at-rest".to_string(),
                    "backup-enabled".to_string(),
                ]),
                workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE.to_string()),
                ..edit(environment, "DATA-7")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: None,
                requirements: Vec::new(),
                control_intents: vec!["encryption-at-rest", "backup-enabled"],
                workflow_type: state::DEFAULT_WORKFLOW_TYPE,
            },
        },
        UpdateCase {
            case: "a description and a display order, with the title left alone",
            control_id: "DATA-8",
            create: CreateControlInput {
                description: Some("As the create worded it.".to_string()),
                ..leaf_control(environment, "DATA-8")
            },
            update: UpdateControlInput {
                description: Some("Reworded by the update.".to_string()),
                display_order: Some(-3),
                ..edit(environment, "DATA-8")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: Some("Reworded by the update."),
                requirements: Vec::new(),
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        },
        UpdateCase {
            case: "the workflow alone, on a control already classified by an intent",
            control_id: "DATA-9",
            create: CreateControlInput {
                control_intents: Some(vec!["encryption-at-rest".to_string()]),
                ..leaf_control(environment, "DATA-9")
            },
            update: UpdateControlInput {
                workflow_type: Some("hybrid".to_string()),
                ..edit(environment, "DATA-9")
            },
            expected: Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: None,
                requirements: Vec::new(),
                control_intents: vec!["encryption-at-rest"],
                workflow_type: "hybrid",
            },
        },
    ]
}

/// Assert `control` is the record the row expects.
fn assert_reads_back(case: &str, control: &Control, expected: &Expected) {
    assert_eq!(
        control.group_id.as_deref(),
        Some(expected.group_id),
        "case {case:?}: expected the group {:?}, got {:?}",
        expected.group_id,
        control.group_id
    );
    assert_eq!(
        control.title.as_deref(),
        Some(expected.title),
        "case {case:?}: expected the title {:?}, got {:?}",
        expected.title,
        control.title
    );
    assert_eq!(
        control.description.as_deref(),
        expected.description,
        "case {case:?}: expected the description {:?}, got {:?}",
        expected.description,
        control.description
    );
    assert_eq!(
        requirement_pairs(control.requirements.as_ref()),
        expected.requirements,
        "case {case:?}: expected the requirements {:?}, got {:?}",
        expected.requirements,
        control.requirements
    );
    let classification: Vec<String> = expected
        .control_intents
        .iter()
        .map(|intent| (*intent).to_string())
        .collect();
    assert_eq!(
        control.control_intents.as_ref(),
        Some(&classification),
        "case {case:?}: expected the control intents {classification:?}, got {:?}",
        control.control_intents
    );
    assert_eq!(
        control.workflow_type.as_deref(),
        Some(expected.workflow_type),
        "case {case:?}: expected the workflow type {:?}, got {:?}",
        expected.workflow_type,
        control.workflow_type
    );
}

/// Every member an update supplies is what the next read reports, every member it omits keeps the
/// value the control already carries, and a supplied requirement list replaces the stored one in
/// full — under the identifiers this service issues.
#[tokio::test]
async fn an_update_rewrites_every_member_it_supplies_and_leaves_the_rest() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "control-updates").await;

    for UpdateCase {
        case,
        control_id,
        create,
        update,
        expected,
    } in update_cases(&environment)
    {
        assert_served(case, "the control create", &create_control(&emulator, &create).await);
        let created = read_back(case, &emulator, &environment, control_id).await;
        assert_served(case, "the control update", &update_control(&emulator, &update).await);

        let control = read_back(case, &emulator, &environment, control_id).await;
        assert_reads_back(case, &control, &expected);
        // The identity the update addressed the control by is not something it rewrites.
        assert_eq!(
            control.control_id.as_deref(),
            Some(control_id),
            "case {case:?}: expected the identifier {control_id:?}, got {:?}",
            control.control_id
        );
        // `Control$createdAt` is the instant the create wrote, which no update moves.
        assert_eq!(
            control.created_at, created.created_at,
            "case {case:?}: expected the created instant {:?} to be left alone, got {:?}",
            created.created_at, control.created_at
        );
    }
}

/// One create naming how its leaf control is evaluated, and the workflow the control reports once
/// the create has settled it.
struct WorkflowCase {
    case: &'static str,
    control_id: &'static str,
    workflow_type: Option<&'static str>,
    control_intents: Option<Vec<String>>,
    expected: &'static str,
}

/// The creates the workflow table spans, differing along whether the request names a workflow and
/// whether it classifies the control by any intent — which is what the default turns on.
///
/// The workflows are the ones the model declares
/// (`smithy_query(query="shape",shape="WorkflowType")`: `automated-scan`, `document`, `hybrid`).
fn workflow_cases() -> Vec<WorkflowCase> {
    let intent = || Some(vec!["encryption-at-rest".to_string()]);
    vec![
        WorkflowCase {
            case: "neither a workflow nor a classification",
            control_id: "WORK-1",
            workflow_type: None,
            control_intents: None,
            expected: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
        },
        WorkflowCase {
            case: "no workflow and an empty classification",
            control_id: "WORK-2",
            workflow_type: None,
            control_intents: Some(Vec::new()),
            expected: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
        },
        WorkflowCase {
            case: "no workflow, with one control intent to scan for",
            control_id: "WORK-3",
            workflow_type: None,
            control_intents: intent(),
            expected: state::DEFAULT_WORKFLOW_TYPE,
        },
        WorkflowCase {
            case: "the document workflow the create named",
            control_id: "WORK-4",
            workflow_type: Some(state::WORKFLOW_TYPE_FROM_DOCUMENTS),
            control_intents: None,
            expected: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
        },
        WorkflowCase {
            case: "the hybrid workflow the create named",
            control_id: "WORK-5",
            workflow_type: Some("hybrid"),
            control_intents: None,
            expected: "hybrid",
        },
        WorkflowCase {
            case: "the scanning workflow the create named, with a classification",
            control_id: "WORK-6",
            workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE),
            control_intents: intent(),
            expected: state::DEFAULT_WORKFLOW_TYPE,
        },
    ]
}

/// Every leaf control reports how it is evaluated and what it is classified by: a create that
/// named no workflow is settled one, and a control classified by no intent carries the empty
/// classification rather than an absent member.
#[tokio::test]
async fn a_leaf_control_always_reports_its_workflow_and_its_classification() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "workflow-defaults").await;

    for WorkflowCase {
        case,
        control_id,
        workflow_type,
        control_intents,
        expected,
    } in workflow_cases()
    {
        let classified = control_intents.clone().unwrap_or_default();
        let input = CreateControlInput {
            workflow_type: workflow_type.map(str::to_string),
            control_intents,
            ..leaf_control(&environment, control_id)
        };
        assert_served(case, "the control create", &create_control(&emulator, &input).await);

        let control = read_back(case, &emulator, &environment, control_id).await;
        assert_eq!(
            control.workflow_type.as_deref(),
            Some(expected),
            "case {case:?}: expected the workflow type {expected:?}, got {:?}",
            control.workflow_type
        );
        assert_eq!(
            control.control_intents.as_ref(),
            Some(&classified),
            "case {case:?}: expected the control intents {classified:?}, got {:?}",
            control.control_intents
        );
    }
}

/// One update this service refuses, and the refusal it is answered with.
struct RefusalCase {
    case: &'static str,
    update: UpdateControlInput,
    status: u16,
    code: &'static str,
    message: String,
}

/// The updates the refusal table spans, differing along WHICH part of the request names something
/// this service cannot serve: a control nobody created, a parent control group nobody created, a
/// requirement identifier naming no requirement of the control, two requirements naming the same
/// one, and the scanning workflow with nothing classified to scan for.
fn refusal_cases(environment: &str, control_id: &str) -> Vec<RefusalCase> {
    vec![
        RefusalCase {
            case: "a control the framework version holds none of",
            update: UpdateControlInput {
                title: Some("Renamed".to_string()),
                ..edit(environment, "DATA-404")
            },
            status: 404,
            code: NOT_FOUND,
            message: state::control_not_found_message(FRAMEWORK, "DATA-404"),
        },
        RefusalCase {
            case: "a move into a control group nobody created",
            update: UpdateControlInput {
                parent_control_id: Some("NOWHERE".to_string()),
                ..edit(environment, control_id)
            },
            status: 404,
            code: NOT_FOUND,
            message: state::named_control_group_not_found_message("NOWHERE"),
        },
        RefusalCase {
            case: "a requirement identifier naming no requirement of the control",
            update: UpdateControlInput {
                requirements: requirements(&["STEP-4"]),
                ..edit(environment, control_id)
            },
            status: 400,
            code: VALIDATION,
            message: state::requirement_id_unsupported_form_message(control_id, "STEP-4"),
        },
        RefusalCase {
            case: "two requirements naming the same requirement of the control",
            update: UpdateControlInput {
                requirements: requirements(&["R1", &format!("{control_id}.r1")]),
                ..edit(environment, control_id)
            },
            status: 400,
            code: VALIDATION,
            message: state::duplicate_requirement_message(
                "R1",
                &format!("{control_id}.r1"),
                control_id,
                &format!("{control_id}-R1"),
            ),
        },
        RefusalCase {
            case: "the scanning workflow with nothing classified to scan for",
            update: UpdateControlInput {
                workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE.to_string()),
                ..edit(environment, control_id)
            },
            status: 400,
            code: VALIDATION,
            message: state::workflow_without_a_control_intent_message(state::DEFAULT_WORKFLOW_TYPE),
        },
    ]
}

/// An update this service refuses writes nothing: the control still reads back exactly as the
/// create left it.
#[tokio::test]
async fn a_refused_update_leaves_the_stored_control_alone() {
    let emulator = Assurance::new();
    let case = "the refused updates";
    let environment = set_up(&emulator, "refused-updates").await;
    let control_id = "DATA-1";
    let created = CreateControlInput {
        description: Some("As the create worded it.".to_string()),
        requirements: requirements(&["R1"]),
        ..leaf_control(&environment, control_id)
    };
    assert_served(case, "the control create", &create_control(&emulator, &created).await);
    let before = read_back(case, &emulator, &environment, control_id).await;

    for RefusalCase {
        case,
        update,
        status,
        code,
        message,
    } in refusal_cases(&environment, control_id)
    {
        assert_failure(
            case,
            &update_control(&emulator, &update).await,
            status,
            code,
            &message,
        );

        let after = read_back(case, &emulator, &environment, control_id).await;
        assert_reads_back(
            case,
            &after,
            &Expected {
                group_id: GROUP_ID,
                title: CREATED_TITLE,
                description: Some("As the create worded it."),
                requirements: vec![issued(control_id, 1, "R1")],
                control_intents: Vec::new(),
                workflow_type: state::WORKFLOW_TYPE_FROM_DOCUMENTS,
            },
        );
        assert_eq!(
            after.updated_at, before.updated_at,
            "case {case:?}: expected the refused update to leave the updated instant {:?} alone, \
             got {:?}",
            before.updated_at, after.updated_at
        );
    }
}

/// A published framework version is the definition the publish released, so an update of one of
/// its controls is refused and the control keeps the title it was published under.
#[tokio::test]
async fn an_update_of_a_published_frameworks_control_is_refused() {
    let emulator = Assurance::new();
    let case = "an update after the publish";
    let environment = set_up(&emulator, "published-control-updates").await;
    let control_id = "DATA-1";
    assert_served(
        case,
        "the control create",
        &create_control(&emulator, &leaf_control(&environment, control_id)).await,
    );
    assert_served(
        case,
        "the framework publish",
        &emulator
            .call(
                "PublishFramework",
                PUBLISH_FRAMEWORK_INPUT_SCHEMA,
                &PublishFrameworkInput {
                    environment_arn: environment.clone(),
                    framework: FRAMEWORK.to_string(),
                    framework_version: VERSION.to_string(),
                },
            )
            .await,
    );

    assert_failure(
        case,
        &update_control(
            &emulator,
            &UpdateControlInput {
                title: Some("Renamed after the publish".to_string()),
                ..edit(&environment, control_id)
            },
        )
        .await,
        409,
        CONFLICT,
        &state::framework_published_message(FRAMEWORK, VERSION),
    );

    let control = read_back(case, &emulator, &environment, control_id).await;
    assert_eq!(
        control.title.as_deref(),
        Some(CREATED_TITLE),
        "case {case:?}: expected the published title {CREATED_TITLE:?}, got {:?}",
        control.title
    );
}
