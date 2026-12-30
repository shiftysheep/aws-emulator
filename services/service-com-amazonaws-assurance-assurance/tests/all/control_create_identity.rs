// SPDX-License-Identifier: CC0-1.0

//! What identifies a leaf control a create stored, end to end over this service's own
//! `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: `CreateControl` models no output members
//! (`smithy_query(query="operation",operation="CreateControl")`: `output` is empty), so what a
//! create achieved is asked for again through `GetControl`.
//!
//! The rule these cases pin: a leaf control's identity is its `controlId` WITHIN one framework
//! version of one environment, so
//!
//! * a create stores the control under that identity only once the environment, that framework
//!   version and the parent control group all exist, and a create whose owner is missing stores
//!   nothing;
//! * a second create of an identity the framework version already holds is the modelled
//!   `ConflictException` at HTTP 409 and leaves the record the first create stored exactly as it
//!   was, rather than overwriting it;
//! * the same `controlId` under a SIBLING framework version, or under another framework name, is
//!   a different control, each read back with its own attributes.

use service_com_amazonaws_assurance_assurance::ops::types::{
    Control, CreateControlGroupInput, CreateControlInput, CreateControlOutput, CreateFrameworkInput,
    GetControlInput, GetControlOutput, Requirement, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework name most cases in this suite work under.
const FRAMEWORK: &str = "payments-controls";

/// The version of that framework the single-version cases use.
const VERSION: &str = "2024.1";

/// The identifier of the control group every created control in this suite hangs off.
const GROUP_ID: &str = "PAY-1";

/// The error class a second create of a held identity is answered with.
const CONFLICT: &str = "ConflictException";

/// The error class a request naming a record this service does not hold is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Assert one write was served, so a later read is about what it stored.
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
    framework: &str,
    version: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
                title: "Payments".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await
}

/// Ask this service to create one leaf control.
async fn create_control(emulator: &Assurance, input: &CreateControlInput) -> Answer {
    emulator
        .call("CreateControl", CREATE_CONTROL_INPUT_SCHEMA, input)
        .await
}

/// Ask this service for one leaf control of one framework version.
async fn get_control(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "GetControl",
            GET_CONTROL_INPUT_SCHEMA,
            &GetControlInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// One `CreateControl` request, with every optional member left to the case to fill in.
fn leaf_control(
    environment: &str,
    framework: &str,
    version: &str,
    group: &str,
    control_id: &str,
) -> CreateControlInput {
    CreateControlInput {
        environment_arn: environment.to_string(),
        framework: framework.to_string(),
        framework_version: version.to_string(),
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

/// Read one control back and assert it is the record `input` asked for, under the coordinates
/// `input` addressed.
async fn read_back(case: &str, emulator: &Assurance, input: &CreateControlInput) -> Control {
    let read = get_control(
        emulator,
        &input.environment_arn,
        &input.framework,
        &input.framework_version,
        &input.control_id,
    )
    .await;
    assert_served(case, "the control read", &read);
    let control = read.decode::<GetControlOutput>(case).control;
    assert_eq!(
        control.control_id.as_deref(),
        Some(input.control_id.as_str()),
        "case {case:?}: expected the identifier {:?}, got {:?}",
        input.control_id,
        control.control_id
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
        control.group_id.as_deref(),
        Some(input.parent_control_id.as_str()),
        "case {case:?}: expected the parent group {:?}, got {:?}",
        input.parent_control_id,
        control.group_id
    );
    assert_eq!(
        control.title.as_deref(),
        Some(input.title.as_str()),
        "case {case:?}: expected the title {:?}, got {:?}",
        input.title,
        control.title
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
    control
}

/// Set up one environment holding one framework version with one control group in it, and
/// answer the environment's ARN.
async fn set_up(emulator: &Assurance, name: &str) -> String {
    let environment = emulator.environment(name).await;
    assert_served(
        name,
        "the framework create",
        &create_framework(emulator, &environment, FRAMEWORK, VERSION).await,
    );
    assert_served(
        name,
        "the control group create",
        &create_control_group(emulator, &environment, FRAMEWORK, VERSION, GROUP_ID).await,
    );
    environment
}

/// The identifiers the conflict table spans, differing along the FORM and the SIZE of the
/// identity a control is created under.
///
/// Every value is one the model admits (`smithy_query(query="shape",shape="ControlID")`: len
/// 1..256, pattern `^[a-zA-Z0-9][a-zA-Z0-9._()-]*$`), with a row at each published bound.
fn held_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("a dotted identifier", "A.1".to_string()),
        ("a parenthesised identifier", "A.1(A)".to_string()),
        ("a hyphenated identifier", "PAY-1-2".to_string()),
        ("an identifier of the minimum length", "C".to_string()),
        (
            "an identifier of the maximum length",
            "C".repeat(256),
        ),
    ]
}

/// A second create of an identity the framework version already holds is refused as a conflict
/// and changes NOTHING about the record the first create stored.
#[tokio::test]
async fn a_second_create_of_a_held_identifier_is_refused_and_keeps_the_stored_record() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "control-identity-conflict").await;

    for (case, control_id) in held_identifiers() {
        let first = CreateControlInput {
            description: Some("As the first create worded it.".to_string()),
            requirements: Some(vec![Requirement {
                id: "R1".to_string(),
                description: "Checked by the first create.".to_string(),
            }]),
            ..leaf_control(&environment, FRAMEWORK, VERSION, GROUP_ID, &control_id)
        };
        assert_served(case, "the first control create", &create_control(&emulator, &first).await);
        let stored = read_back(case, &emulator, &first).await;
        // Nothing has updated the control, so it was last changed when it was created.
        assert_eq!(
            stored.created_at, stored.updated_at,
            "case {case:?}: expected a control nobody updated to carry one instant, got created \
             {:?} and updated {:?}",
            stored.created_at, stored.updated_at
        );

        // The same identity again, asking for a different record in every member a create can
        // supply.
        let again = CreateControlInput {
            title: "Rewritten by the second create".to_string(),
            description: Some("As the second create worded it.".to_string()),
            requirements: Some(vec![Requirement {
                id: "R2".to_string(),
                description: "Checked by the second create.".to_string(),
            }]),
            control_intents: Some(vec!["encryption-at-rest".to_string()]),
            // A workflow neither the first create named nor its classification settles, so the
            // read-back below tells the two creates apart.
            workflow_type: Some("hybrid".to_string()),
            display_order: Some(7),
            ..leaf_control(&environment, FRAMEWORK, VERSION, GROUP_ID, &control_id)
        };
        assert_failure(
            case,
            &create_control(&emulator, &again).await,
            409,
            CONFLICT,
            &state::control_conflict_message(&control_id),
        );

        // The refused create stored nothing: every member still reads back as the FIRST create
        // left it, including the instant it was created at.
        let kept = read_back(case, &emulator, &first).await;
        assert_eq!(
            kept.control_intents,
            Some(Vec::new()),
            "case {case:?}: expected the empty classification from the refused create, got {:?}",
            kept.control_intents
        );
        assert_eq!(
            kept.workflow_type.as_deref(),
            Some(state::WORKFLOW_TYPE_FROM_DOCUMENTS),
            "case {case:?}: expected the workflow the FIRST create settled, not the one the \
             refused create named, got {:?}",
            kept.workflow_type
        );
        assert_eq!(
            (kept.created_at, kept.updated_at),
            (stored.created_at, stored.updated_at),
            "case {case:?}: expected the refused create to leave both instants alone, got created \
             {:?} and updated {:?}",
            kept.created_at,
            kept.updated_at
        );
    }
}

/// One framework version a control of the same identifier is created in.
struct VersionCase {
    case: &'static str,
    framework: &'static str,
    version: &'static str,
    title: &'static str,
}

/// The same `controlId` under a sibling framework version, or under another framework name, is a
/// DIFFERENT control: each create is served and each version reports its own record.
#[tokio::test]
async fn one_identifier_names_a_different_control_in_every_framework_version() {
    let emulator = Assurance::new();
    let environment = emulator.environment("control-identity-scoping").await;
    let control_id = "A.1(A)";

    // The rows differ along what the identity is scoped BY: the framework version, and the
    // framework name.
    let cases = [
        VersionCase {
            case: "the first version of the framework",
            framework: FRAMEWORK,
            version: VERSION,
            title: "Card data at rest is encrypted",
        },
        VersionCase {
            case: "a sibling version of the same framework",
            framework: FRAMEWORK,
            version: "2025.07",
            title: "Card data at rest is encrypted with a rotated key",
        },
        VersionCase {
            case: "the same version of another framework name",
            framework: "iso.27001",
            version: VERSION,
            title: "Information at rest is encrypted",
        },
    ];

    for VersionCase {
        case,
        framework,
        version,
        title,
    } in &cases
    {
        assert_served(
            case,
            "the framework create",
            &create_framework(&emulator, &environment, framework, version).await,
        );
        assert_served(
            case,
            "the control group create",
            &create_control_group(&emulator, &environment, framework, version, GROUP_ID).await,
        );
        // Before the create, the version holds no control under this identifier — the identity
        // is not shared with the version that already holds one.
        assert_failure(
            case,
            &get_control(&emulator, &environment, framework, version, control_id).await,
            404,
            NOT_FOUND,
            &state::control_not_found_message(framework, control_id),
        );

        let input = CreateControlInput {
            title: (*title).to_string(),
            ..leaf_control(&environment, framework, version, GROUP_ID, control_id)
        };
        assert_served(case, "the control create", &create_control(&emulator, &input).await);
        read_back(case, &emulator, &input).await;
    }

    // Every version still reports the record IT was created with, so no create overwrote
    // another version's control.
    for VersionCase {
        case,
        framework,
        version,
        title,
    } in &cases
    {
        let input = CreateControlInput {
            title: (*title).to_string(),
            ..leaf_control(&environment, framework, version, GROUP_ID, control_id)
        };
        let control = read_back(case, &emulator, &input).await;
        assert_eq!(
            control.title.as_deref(),
            Some(*title),
            "case {case:?}: expected the title this version was created with, {title:?}, got {:?}",
            control.title
        );
    }
}

/// One create whose owner this service holds nothing for.
struct MissingOwner {
    case: &'static str,
    /// How the request addresses the control, given the environment that DOES exist.
    input: fn(&str) -> CreateControlInput,
    /// The refusal the missing owner is reported as.
    message: fn(&str) -> String,
}

/// A create every one of whose owners must exist is refused with the modelled
/// `ResourceNotFoundException` at HTTP 404 naming the owner that is missing, and stores nothing:
/// the control is not readable afterwards under the coordinates that DO exist.
///
/// The rows differ along WHICH owner of the three a create resolves is missing.
#[tokio::test]
async fn a_create_whose_owner_is_missing_stores_nothing() {
    for MissingOwner {
        case,
        input,
        message,
    } in [
        MissingOwner {
            case: "an environment nobody created",
            input: |_environment| {
                leaf_control("no-such-environment", FRAMEWORK, VERSION, GROUP_ID, "A.1")
            },
            message: |_environment| state::environment_not_found_message("no-such-environment"),
        },
        MissingOwner {
            case: "a framework name nobody created",
            input: |environment| {
                leaf_control(environment, "iso.27001", VERSION, GROUP_ID, "A.1")
            },
            message: |_environment| state::framework_not_found_message("iso.27001"),
        },
        MissingOwner {
            case: "a version of a framework name that does exist",
            input: |environment| leaf_control(environment, FRAMEWORK, "2099.1", GROUP_ID, "A.1"),
            message: |_environment| state::framework_not_found_message(FRAMEWORK),
        },
        MissingOwner {
            case: "a parent control group the framework version holds none under",
            input: |environment| leaf_control(environment, FRAMEWORK, VERSION, "PAY-9", "A.1"),
            message: |_environment| state::named_control_group_not_found_message("PAY-9"),
        },
    ] {
        let emulator = Assurance::new();
        let environment = set_up(&emulator, "control-missing-owner").await;

        assert_failure(
            case,
            &create_control(&emulator, &input(&environment)).await,
            404,
            NOT_FOUND,
            &message(&environment),
        );

        // The refused create stored nothing: the identifier it named is held by no framework
        // version, the one that exists included.
        assert_failure(
            case,
            &get_control(&emulator, &environment, FRAMEWORK, VERSION, "A.1").await,
            404,
            NOT_FOUND,
            &state::control_not_found_message(FRAMEWORK, "A.1"),
        );

        // And the create it was refused in place of is served, so the refusal was about the
        // owner the row took away rather than about the request as a whole.
        let served = leaf_control(&environment, FRAMEWORK, VERSION, GROUP_ID, "A.1");
        let answer = create_control(&emulator, &served).await;
        assert_served(case, "the create with every owner in place", &answer);
        answer.decode::<CreateControlOutput>(case);
        read_back(case, &emulator, &served).await;
    }
}
