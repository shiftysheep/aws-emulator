// SPDX-License-Identifier: CC0-1.0

//! The rules a `CreateControl` request is held to BEFORE anything is stored, and the publish that
//! closes a framework version to every edit, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: `CreateControl` models no output members
//! (`smithy_query(query="operation",operation="CreateControl")`: `output` is empty), so what a
//! create did or did not achieve is asked for again through `GetControl`.
//!
//! The rules these cases pin:
//!
//! * a node of a framework version's control tree is identified in the case AWS's own managed
//!   control identifiers are written in, so a create naming a lower-cased identifier is the
//!   modelled `ValidationException` at HTTP 400;
//! * a control group and a leaf control are two kinds of node of ONE tree, identified out of one
//!   namespace within a framework version, so a create naming an identifier the other kind
//!   already holds is the modelled `ConflictException` at HTTP 409;
//! * a requirement is addressed by the identifier this service issues for it within its control,
//!   so a requirement list whose entry names no requirement of that control, or two of whose
//!   entries name the same one, is the modelled `ValidationException` at HTTP 400;
//! * an assessment scans a leaf control for the intents it was classified by, so a create asking
//!   for the scanning workflow while classifying the control by none is the modelled
//!   `ValidationException` at HTTP 400;
//! * a published framework version is the definition the publish released, so every call that
//!   would change its control tree is the modelled `ConflictException` at HTTP 409;
//! * and a call any of these refuses writes NOTHING, so the identifier it named stays free for
//!   the corrected create that follows and the tree it would have hung off stays deletable.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateControlGroupInput, CreateControlInput, CreateFrameworkInput, DeleteControlGroupInput,
    DeleteControlInput, DeleteFrameworkInput, GetControlGroupInput, GetControlInput,
    GetControlOutput, PublishFrameworkInput, Requirement, UpdateControlGroupInput,
    CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, DELETE_CONTROL_GROUP_INPUT_SCHEMA,
    DELETE_CONTROL_INPUT_SCHEMA, DELETE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_GROUP_INPUT_SCHEMA,
    GET_CONTROL_INPUT_SCHEMA, PUBLISH_FRAMEWORK_INPUT_SCHEMA, UPDATE_CONTROL_GROUP_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework name every case in this suite works under.
const FRAMEWORK: &str = "access-controls";

/// The version of that framework every case works under.
const VERSION: &str = "2024.1";

/// The identifier of the control group every created control in this suite hangs off, which is
/// also the identifier the shared-namespace cases collide with.
const GROUP_ID: &str = "ACCESS";

/// The error class a request outside one of these rules is answered with.
const VALIDATION: &str = "ValidationException";

/// The error class a request naming an identifier another node already holds is answered with.
const CONFLICT: &str = "ConflictException";

/// The error class a request naming a record this service does not hold is answered with.
const NOT_FOUND: &str = "ResourceNotFoundException";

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
        title: "Access to card data is reviewed".to_string(),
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
                title: "Access management".to_string(),
                description: None,
                display_order: None,
            },
        )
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

/// Ask this service for one control group of the framework version under test.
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

/// Ask this service to delete one leaf control of the framework version under test.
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

/// Ask this service to delete one control group of the framework version under test.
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

/// Ask this service to delete the framework version under test.
async fn delete_framework(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "DeleteFramework",
            DELETE_FRAMEWORK_INPUT_SCHEMA,
            &DeleteFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
            },
        )
        .await
}

/// Ask this service to create the framework version under test.
async fn create_framework(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                title: None,
                description: None,
            },
        )
        .await
}

/// Ask this service to publish the framework version under test.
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

/// Ask this service to rewrite the title of one control group of the version under test.
async fn update_control_group(emulator: &Assurance, environment: &str, control_id: &str) -> Answer {
    emulator
        .call(
            "UpdateControlGroup",
            UPDATE_CONTROL_GROUP_INPUT_SCHEMA,
            &UpdateControlGroupInput {
                environment_arn: environment.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.to_string(),
                title: Some("Access management, reworded".to_string()),
                description: None,
                display_order: None,
            },
        )
        .await
}

/// Set up one environment holding one framework version with the control group every case hangs
/// its controls off, and answer the environment's ARN.
async fn set_up(emulator: &Assurance, name: &str) -> String {
    let environment = emulator.environment(name).await;
    assert_served(
        name,
        "the framework create",
        &create_framework(emulator, &environment).await,
    );
    assert_served(
        name,
        "the control group create",
        &create_control_group(emulator, &environment, GROUP_ID).await,
    );
    environment
}

/// Build a requirement list out of ids, with one description per entry.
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

/// An identifier a create names a leaf control under, and whether this service holds a node under
/// an identifier written that way.
struct IdCase {
    case: &'static str,
    control_id: String,
}

/// The identifiers the case table spans, differing along WHERE the lower-case letter sits and
/// along the size of the identifier.
///
/// Every value is one the model admits on its own
/// (`smithy_query(query="shape",shape="ControlID")`: len 1..256, pattern
/// `^[a-zA-Z0-9][a-zA-Z0-9._()-]*$`), including a row at each published length bound, so what the
/// rule adds is tested rather than the modelled pattern.
fn lower_cased_identifiers() -> Vec<IdCase> {
    vec![
        IdCase {
            case: "a hyphenated identifier written entirely in lower case",
            control_id: "access-1".to_string(),
        },
        IdCase {
            case: "a lower-case letter inside parentheses",
            control_id: "A.1(a)".to_string(),
        },
        IdCase {
            case: "an identifier of the minimum length",
            control_id: "c".to_string(),
        },
        IdCase {
            case: "one lower-case letter at the end of an identifier of the maximum length",
            control_id: format!("{}c", "C".repeat(255)),
        },
        IdCase {
            case: "a leading lower-case letter before digits",
            control_id: "a1".to_string(),
        },
    ]
}

/// The identifiers the rule leaves alone, differing along the punctuation and the size the model
/// admits, with a row of digits alone (which has no case at all) and one at each length bound.
fn upper_cased_identifiers() -> Vec<IdCase> {
    vec![
        IdCase {
            case: "a hyphenated identifier in upper case",
            control_id: "ACCESS-1".to_string(),
        },
        IdCase {
            case: "an upper-cased letter inside parentheses",
            control_id: "A.1(A)".to_string(),
        },
        IdCase {
            case: "digits alone, which carry no case",
            control_id: "1".to_string(),
        },
        IdCase {
            case: "an identifier of the maximum length",
            control_id: "C".repeat(256),
        },
        IdCase {
            case: "an identifier of the minimum length",
            control_id: "C".to_string(),
        },
    ]
}

/// A create naming a lower-cased identifier is refused as the modelled `ValidationException`,
/// stores nothing, and leaves the upper-cased identifier the message spells out free to create.
#[tokio::test]
async fn a_lower_cased_control_id_is_refused_and_stores_nothing() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "control-id-case").await;

    for IdCase { case, control_id } in lower_cased_identifiers() {
        let refused = create_control(&emulator, &leaf_control(&environment, &control_id)).await;
        assert_failure(
            case,
            &refused,
            400,
            VALIDATION,
            &state::control_id_not_upper_case_message(&control_id),
        );

        // The refused create stored nothing: the framework version holds no control under the
        // identifier it named.
        assert_failure(
            case,
            &get_control(&emulator, &environment, &control_id).await,
            404,
            NOT_FOUND,
            &state::control_not_found_message(FRAMEWORK, &control_id),
        );

        // The identifier the message spells out IS accepted, so the refusal was about the case of
        // the identifier rather than about the request as a whole.
        let upper_cased = control_id.to_uppercase();
        assert_served(
            case,
            "the create of the upper-cased identifier",
            &create_control(&emulator, &leaf_control(&environment, &upper_cased)).await,
        );
        assert_served(
            case,
            "the read of the upper-cased identifier",
            &get_control(&emulator, &environment, &upper_cased).await,
        );
    }
}

/// Every identifier the case rule leaves alone is created and read back, so the rule refuses the
/// lower-cased identifier and nothing else.
#[tokio::test]
async fn an_upper_cased_control_id_is_created() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "control-id-upper-case").await;

    for IdCase { case, control_id } in upper_cased_identifiers() {
        assert_served(
            case,
            "the control create",
            &create_control(&emulator, &leaf_control(&environment, &control_id)).await,
        );
        assert_served(
            case,
            "the control read",
            &get_control(&emulator, &environment, &control_id).await,
        );
    }
}

/// A leaf control and a control group are identified out of ONE namespace within a framework
/// version: whichever kind of node holds the identifier, a create of the other kind under it is
/// refused as the modelled `ConflictException` and leaves the node that holds it untouched.
///
/// The rows differ along the form and the size of the shared identifier.
#[tokio::test]
async fn a_control_and_a_control_group_share_one_identifier_namespace() {
    for IdCase { case, control_id } in [
        IdCase {
            case: "a plain upper-case identifier",
            control_id: "REVIEW".to_string(),
        },
        IdCase {
            case: "a dotted identifier",
            control_id: "A.1".to_string(),
        },
        IdCase {
            case: "an identifier of the minimum length",
            control_id: "C".to_string(),
        },
        IdCase {
            // The longest identifier BOTH kinds of node may be created under, which is the
            // narrower control-group ceiling (`state::MAX_CONTROL_GROUP_ID_LENGTH`).
            case: "an identifier of the maximum length a group may carry",
            control_id: "C".repeat(state::MAX_CONTROL_GROUP_ID_LENGTH),
        },
    ] {
        let emulator = Assurance::new();
        let environment = set_up(&emulator, "control-id-namespace").await;

        // A control GROUP holds the identifier first: the leaf control create under it is the
        // conflict, and the group is still read back as a group afterwards.
        assert_served(
            case,
            "the control group create",
            &create_control_group(&emulator, &environment, &control_id).await,
        );
        assert_failure(
            case,
            &create_control(&emulator, &leaf_control(&environment, &control_id)).await,
            409,
            CONFLICT,
            &state::control_group_holds_id_message(&control_id),
        );
        assert_failure(
            case,
            &get_control(&emulator, &environment, &control_id).await,
            404,
            NOT_FOUND,
            &state::control_not_found_message(FRAMEWORK, &control_id),
        );
        assert_served(
            case,
            "the read of the group that holds the identifier",
            &get_control_group(&emulator, &environment, &control_id).await,
        );

        // And the other way around: a LEAF control holds an identifier, and the control group
        // create under it is the conflict.
        let held_by_control = format!("{GROUP_ID}-1");
        assert_served(
            case,
            "the leaf control create",
            &create_control(&emulator, &leaf_control(&environment, &held_by_control)).await,
        );
        assert_failure(
            case,
            &create_control_group(&emulator, &environment, &held_by_control).await,
            409,
            CONFLICT,
            &state::control_holds_id_message(&held_by_control),
        );
        assert_failure(
            case,
            &get_control_group(&emulator, &environment, &held_by_control).await,
            404,
            NOT_FOUND,
            &state::control_group_not_found_message(FRAMEWORK, &held_by_control),
        );
        assert_served(
            case,
            "the read of the control that holds the identifier",
            &get_control(&emulator, &environment, &held_by_control).await,
        );
    }
}

/// A requirement names one sequence number of its control, and this service issues it the
/// identifier `<controlId>-R<n>` — whether the caller wrote the whole identifier, the number
/// alone, or the two joined by a dot, in either case of the letter.
///
/// The rows differ along WHICH of the accepted forms the submitted identifier takes and how the
/// number is written; the forms are the ones
/// [`state::requirement_id_unsupported_form_message`] spells out.
#[test]
fn a_requirement_is_issued_an_identifier_namespaced_to_its_control() {
    // (case, the control, the submitted id, the identifier issued)
    for (case, control_id, submitted, expected) in [
        ("the number alone", "ACCESS-1", "R1", "ACCESS-1-R1"),
        (
            "the whole namespaced identifier",
            "ACCESS-1",
            "ACCESS-1-R1",
            "ACCESS-1-R1",
        ),
        (
            "the control and the number joined by a dot",
            "STORE-1",
            "STORE-1.R2",
            "STORE-1-R2",
        ),
        (
            "a lower-cased letter after the dot",
            "STORE-1",
            "STORE-1.r2",
            "STORE-1-R2",
        ),
        ("a number with a leading zero", "A.1", "R07", "A.1-R7"),
        ("a number past the first ten", "A.1", "A.1-R100", "A.1-R100"),
    ] {
        let issued = state::issued_requirement_id(control_id, submitted);
        assert_eq!(
            issued.as_deref(),
            Some(expected),
            "case {case:?}: expected the identifier {expected:?}, got {issued:?}"
        );
    }
}

/// One submitted requirement identifier naming no requirement of its control.
struct FormCase {
    case: &'static str,
    control_id: &'static str,
    requirement_id: &'static str,
}

/// The identifiers the unsupported-form table spans, differing along HOW each misses the forms a
/// requirement may be named by: another letter, no number, a number before the first, the
/// separator missing, and another control's identifier in front.
fn unsupported_requirement_ids() -> Vec<FormCase> {
    vec![
        FormCase {
            case: "another letter in front of the number",
            control_id: "ACCESS-1",
            requirement_id: "Q1",
        },
        FormCase {
            case: "the letter with no number after it",
            control_id: "ACCESS-1",
            requirement_id: "R",
        },
        FormCase {
            case: "the number before the control's first requirement",
            control_id: "ACCESS-1",
            requirement_id: "R0",
        },
        FormCase {
            case: "the number with no letter at all",
            control_id: "ACCESS-1",
            requirement_id: "1",
        },
        FormCase {
            case: "the control's identifier with no separator after it",
            control_id: "ACCESS-1",
            requirement_id: "ACCESS-1R1",
        },
        FormCase {
            case: "another control's identifier in front of the number",
            control_id: "ACCESS-1",
            requirement_id: "ACCESS-2-R1",
        },
    ]
}

/// A requirement identifier naming no requirement of the control it was submitted for is refused
/// as the modelled `ValidationException` at HTTP 400, spelling the accepted forms out, and the
/// create stores nothing.
#[tokio::test]
async fn a_requirement_id_in_no_supported_form_is_refused() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "requirement-id-form").await;

    for FormCase {
        case,
        control_id,
        requirement_id,
    } in unsupported_requirement_ids()
    {
        // The identifier names no requirement of the control, whatever a create does with it.
        assert_eq!(
            state::issued_requirement_id(control_id, requirement_id),
            None,
            "case {case:?}: expected {requirement_id:?} to name no requirement of {control_id:?}, \
             got {:?}",
            state::issued_requirement_id(control_id, requirement_id)
        );

        let submitted = CreateControlInput {
            requirements: requirements(&[requirement_id]),
            ..leaf_control(&environment, control_id)
        };
        assert_failure(
            case,
            &create_control(&emulator, &submitted).await,
            400,
            VALIDATION,
            &state::requirement_id_unsupported_form_message(control_id, requirement_id),
        );

        // The refused create stored nothing, so the same control identifier is still free for the
        // corrected list.
        assert_failure(
            case,
            &get_control(&emulator, &environment, control_id).await,
            404,
            NOT_FOUND,
            &state::control_not_found_message(FRAMEWORK, control_id),
        );
        let corrected = CreateControlInput {
            requirements: requirements(&["R1"]),
            ..leaf_control(&environment, control_id)
        };
        assert_served(
            case,
            "the create of the corrected requirement list",
            &create_control(&emulator, &corrected).await,
        );
        assert_served(
            case,
            "the read of the corrected control",
            &get_control(&emulator, &environment, control_id).await,
        );
        assert_served(
            case,
            "the delete of the corrected control",
            &delete_control(&emulator, &environment, control_id).await,
        );
    }
}

/// One requirement list a create submits, and the pair of entries that name one requirement.
struct DuplicateCase {
    case: &'static str,
    control_id: &'static str,
    ids: &'static [&'static str],
    /// The two identifiers the refusal names, in submission order, and the identifier they both
    /// issue.
    collision: (&'static str, &'static str, &'static str),
}

/// A requirement list two of whose entries issue the same requirement identifier is refused as the
/// modelled `ValidationException` at HTTP 400 — naming both entries, their control and the
/// identifier they collide on — and stores nothing, so the SAME control id is still free for the
/// corrected list.
///
/// The rows differ along how the two colliding entries are written and where in the list they sit.
#[tokio::test]
async fn requirements_that_name_one_requirement_twice_are_refused() {
    for DuplicateCase {
        case,
        control_id,
        ids,
        collision: (first, second, requirement_id),
    } in [
        DuplicateCase {
            case: "the number alone and the whole namespaced identifier",
            control_id: "ACCESS-1",
            ids: &["R1", "ACCESS-1-R1"],
            collision: ("R1", "ACCESS-1-R1", "ACCESS-1-R1"),
        },
        DuplicateCase {
            case: "the same identifier submitted twice",
            control_id: "ACCESS-2",
            ids: &["R2", "R2"],
            collision: ("R2", "R2", "ACCESS-2-R2"),
        },
        DuplicateCase {
            case: "the number alone and the control's identifier joined by a dot",
            control_id: "ACCESS-3",
            ids: &["R3", "ACCESS-3.r3"],
            collision: ("R3", "ACCESS-3.r3", "ACCESS-3-R3"),
        },
        DuplicateCase {
            case: "a collision between the last two of three entries",
            control_id: "ACCESS-4",
            ids: &["R1", "R2", "ACCESS-4-R2"],
            collision: ("R2", "ACCESS-4-R2", "ACCESS-4-R2"),
        },
        DuplicateCase {
            case: "the same number written with a leading zero",
            control_id: "ACCESS-5",
            ids: &["R5", "R05"],
            collision: ("R5", "R05", "ACCESS-5-R5"),
        },
    ] {
        let emulator = Assurance::new();
        let environment = set_up(&emulator, "requirement-uniqueness").await;

        let submitted = CreateControlInput {
            requirements: requirements(ids),
            ..leaf_control(&environment, control_id)
        };
        assert_failure(
            case,
            &create_control(&emulator, &submitted).await,
            400,
            VALIDATION,
            &state::duplicate_requirement_message(first, second, control_id, requirement_id),
        );

        // The refused create stored nothing: the framework version holds no control under the
        // identifier it named.
        assert_failure(
            case,
            &get_control(&emulator, &environment, control_id).await,
            404,
            NOT_FOUND,
            &state::control_not_found_message(FRAMEWORK, control_id),
        );

        // The same create with the duplicate entry dropped IS served under the very same control
        // identifier, so the refusal was about the requirement list and left the identifier free.
        let corrected = CreateControlInput {
            requirements: requirements(&ids[..ids.len() - 1]),
            ..leaf_control(&environment, control_id)
        };
        assert_served(
            case,
            "the create of the corrected requirement list",
            &create_control(&emulator, &corrected).await,
        );
        assert_served(
            case,
            "the read of the corrected control",
            &get_control(&emulator, &environment, control_id).await,
        );
    }
}

/// A requirement list whose entries each name a different requirement is served, and every
/// requirement is read back under the identifier this service ISSUES for it — whichever of its
/// accepted forms the create wrote.
///
/// The rows differ along the count of requirements and along which accepted form each entry's
/// identifier takes, including a list at the published maximum
/// (`smithy_query(query="shape",shape="RequirementList")`: len ..100).
#[tokio::test]
async fn requirements_that_name_different_requirements_are_served() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "requirement-uniqueness-served").await;

    let numbered: Vec<String> = (1..=100).map(|number| format!("R{number}")).collect();
    let at_the_maximum: Vec<&str> = numbered.iter().map(String::as_str).collect();
    let issued_at_the_maximum: Vec<String> = (1..=100)
        .map(|number| format!("SERVED-5-R{number}"))
        .collect();
    let at_the_maximum_issued: Vec<&str> = issued_at_the_maximum.iter().map(String::as_str).collect();

    // (case, the control, the submitted requirement ids, the identifiers issued for them)
    for (case, control_id, ids, issued) in [
        (
            "no requirements at all",
            "SERVED-0",
            Vec::new(),
            Vec::new(),
        ),
        ("one requirement", "SERVED-1", vec!["R1"], vec!["SERVED-1-R1"]),
        (
            "two requirements numbered apart",
            "SERVED-2",
            vec!["R1", "R2"],
            vec!["SERVED-2-R1", "SERVED-2-R2"],
        ),
        (
            "two requirements numbered apart in different accepted forms",
            "SERVED-3",
            vec!["R1", "SERVED-3-R2"],
            vec!["SERVED-3-R1", "SERVED-3-R2"],
        ),
        (
            "two requirements numbered apart, one joined by a dot",
            "SERVED-4",
            vec!["SERVED-4.r1", "R2"],
            vec!["SERVED-4-R1", "SERVED-4-R2"],
        ),
        (
            "a list of the published maximum length",
            "SERVED-5",
            at_the_maximum,
            at_the_maximum_issued,
        ),
    ] {
        let input = CreateControlInput {
            requirements: requirements(&ids),
            ..leaf_control(&environment, control_id)
        };
        assert_served(
            case,
            "the control create",
            &create_control(&emulator, &input).await,
        );
        let read = get_control(&emulator, &environment, control_id).await;
        assert_served(case, "the control read", &read);

        // The round trip: a requirement is read back under the identifier this service issues for
        // it, so a caller that wrote a shorthand is told, and then shown, the identifier a
        // finding, an assessment result or a remediation task references it by.
        let control = read.decode::<GetControlOutput>(case).control;
        let reported: Vec<String> = control
            .requirements
            .unwrap_or_default()
            .into_iter()
            .map(|requirement| requirement.id)
            .collect();
        let expected: Vec<String> = issued.iter().map(ToString::to_string).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the requirements to be read back as {expected:?}, got \
             {reported:?}"
        );
    }
}

/// A sequence of refused creates leaves the framework version exactly as it was: the corrected
/// create of the SAME identifier is served, and once its control is deleted the group and the
/// framework version are empty enough to delete too.
#[tokio::test]
async fn refused_creates_leave_the_tree_deletable() {
    let case = "a corrected create after four refusals";
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "refused-creates-leave-no-trace").await;
    let control_id = "ACCESS-1";

    // Refused for the case of its identifier.
    assert_failure(
        case,
        &create_control(&emulator, &leaf_control(&environment, "access-1")).await,
        400,
        VALIDATION,
        &state::control_id_not_upper_case_message("access-1"),
    );
    // Refused for naming the identifier the control group holds.
    assert_failure(
        case,
        &create_control(&emulator, &leaf_control(&environment, GROUP_ID)).await,
        409,
        CONFLICT,
        &state::control_group_holds_id_message(GROUP_ID),
    );
    // Refused for a requirement list naming one requirement twice.
    assert_failure(
        case,
        &create_control(
            &emulator,
            &CreateControlInput {
                requirements: requirements(&["R1", "ACCESS-1-R1"]),
                ..leaf_control(&environment, control_id)
            },
        )
        .await,
        400,
        VALIDATION,
        &state::duplicate_requirement_message("R1", "ACCESS-1-R1", control_id, "ACCESS-1-R1"),
    );

    // Refused for asking an assessment to scan a control classified by no intent.
    assert_failure(
        case,
        &create_control(
            &emulator,
            &CreateControlInput {
                workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE.to_string()),
                ..leaf_control(&environment, control_id)
            },
        )
        .await,
        400,
        VALIDATION,
        &state::workflow_without_a_control_intent_message(state::DEFAULT_WORKFLOW_TYPE),
    );

    // The corrected create of the same identifier is served.
    assert_served(
        case,
        "the corrected control create",
        &create_control(
            &emulator,
            &CreateControlInput {
                requirements: requirements(&["R1"]),
                ..leaf_control(&environment, control_id)
            },
        )
        .await,
    );

    // And the teardown runs to the end: no refused create left a control behind for the group's
    // emptiness check, nor a group behind for the framework version's.
    assert_served(
        case,
        "the control delete",
        &delete_control(&emulator, &environment, control_id).await,
    );
    assert_served(
        case,
        "the control group delete",
        &delete_control_group(&emulator, &environment, GROUP_ID).await,
    );
    assert_served(
        case,
        "the framework delete",
        &delete_framework(&emulator, &environment).await,
    );
}

/// One create naming how an assessment evaluates the control, and whether an assessment has
/// anything to evaluate it by.
struct WorkflowCase {
    case: &'static str,
    workflow_type: Option<&'static str>,
    control_intents: Option<Vec<String>>,
    /// Whether the create is served.
    served: bool,
}

/// The creates the workflow table spans, differing along which workflow the create asks for and
/// whether it classifies the control by any intent.
///
/// The workflows are the ones the model declares
/// (`smithy_query(query="shape",shape="WorkflowType")`: `automated-scan`, `document`, `hybrid`),
/// each tested with and without an intent.
fn workflow_cases() -> Vec<WorkflowCase> {
    let intent = || Some(vec!["encryption-at-rest".to_string()]);
    vec![
        WorkflowCase {
            case: "the scanning workflow with no control intent member at all",
            workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE),
            control_intents: None,
            served: false,
        },
        WorkflowCase {
            case: "the scanning workflow with an empty control intent list",
            workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE),
            control_intents: Some(Vec::new()),
            served: false,
        },
        WorkflowCase {
            case: "the scanning workflow with one control intent",
            workflow_type: Some(state::DEFAULT_WORKFLOW_TYPE),
            control_intents: intent(),
            served: true,
        },
        WorkflowCase {
            case: "the document workflow with no control intent",
            workflow_type: Some(state::WORKFLOW_TYPE_FROM_DOCUMENTS),
            control_intents: None,
            served: true,
        },
        WorkflowCase {
            case: "the hybrid workflow with no control intent",
            workflow_type: Some("hybrid"),
            control_intents: None,
            served: true,
        },
        WorkflowCase {
            case: "no workflow named and no control intent",
            workflow_type: None,
            control_intents: None,
            served: true,
        },
        WorkflowCase {
            case: "no workflow named, with one control intent",
            workflow_type: None,
            control_intents: intent(),
            served: true,
        },
    ]
}

/// A create asking an assessment to SCAN a control it classified by no intent is refused as the
/// modelled `ValidationException` at HTTP 400 and stores nothing; every other combination of
/// workflow and intents is served.
#[tokio::test]
async fn the_scanning_workflow_needs_a_control_intent() {
    let emulator = Assurance::new();
    let environment = set_up(&emulator, "workflow-needs-an-intent").await;

    for (index, case) in workflow_cases().into_iter().enumerate() {
        let WorkflowCase {
            case,
            workflow_type,
            control_intents,
            served,
        } = case;
        // One identifier per row, so a served row does not make the next row a conflict.
        let control_id = format!("ACCESS-{}", index + 1);
        let input = CreateControlInput {
            workflow_type: workflow_type.map(str::to_string),
            control_intents,
            ..leaf_control(&environment, &control_id)
        };
        let answer = create_control(&emulator, &input).await;

        if served {
            assert_served(case, "the control create", &answer);
            assert_served(
                case,
                "the control read",
                &get_control(&emulator, &environment, &control_id).await,
            );
        } else {
            assert_failure(
                case,
                &answer,
                400,
                VALIDATION,
                &state::workflow_without_a_control_intent_message(
                    workflow_type.unwrap_or_default(),
                ),
            );
            // The refused create stored nothing.
            assert_failure(
                case,
                &get_control(&emulator, &environment, &control_id).await,
                404,
                NOT_FOUND,
                &state::control_not_found_message(FRAMEWORK, &control_id),
            );
        }
    }
}

/// Every call that changes a published framework version's control tree is refused as the
/// modelled `ConflictException` at HTTP 409 naming the version and the new version to make the
/// change in, and changes nothing; the same calls against a version still in draft are served.
///
/// The calls differ along WHICH node of the tree each would add, rewrite or remove.
#[tokio::test]
async fn a_published_framework_version_can_no_longer_be_edited() {
    let case = "an edit of a published framework version";
    let emulator = Assurance::new();
    // The same framework version, in one environment published and in the other left in draft, so
    // every call is answered on both sides of the publish.
    let published = set_up(&emulator, "published-version").await;
    let draft = set_up(&emulator, "draft-version").await;
    for environment in [&published, &draft] {
        assert_served(
            case,
            "the leaf control create",
            &create_control(&emulator, &leaf_control(environment, "ACCESS-1")).await,
        );
        assert_served(
            case,
            "the second control group create",
            &create_control_group(&emulator, environment, "NETWORK").await,
        );
    }
    assert_served(
        case,
        "the publish",
        &publish_framework(&emulator, &published).await,
    );

    for (what, answer) in [
        (
            "a control group added",
            create_control_group(&emulator, &published, "EXTRA").await,
        ),
        (
            "a leaf control added",
            create_control(&emulator, &leaf_control(&published, "ACCESS-2")).await,
        ),
        (
            "a control group rewritten",
            update_control_group(&emulator, &published, GROUP_ID).await,
        ),
        (
            "a leaf control removed",
            delete_control(&emulator, &published, "ACCESS-1").await,
        ),
        (
            "a control group removed",
            delete_control_group(&emulator, &published, "NETWORK").await,
        ),
    ] {
        assert_failure(
            what,
            &answer,
            409,
            CONFLICT,
            &state::framework_published_message(FRAMEWORK, VERSION),
        );
    }

    // The refused calls changed nothing: the tree the publish released is still the one it
    // released, and nothing was added to it.
    assert_served(
        case,
        "the read of the published version's control",
        &get_control(&emulator, &published, "ACCESS-1").await,
    );
    for group in [GROUP_ID, "NETWORK"] {
        assert_served(
            case,
            "the read of the published version's control group",
            &get_control_group(&emulator, &published, group).await,
        );
    }
    assert_failure(
        case,
        &get_control(&emulator, &published, "ACCESS-2").await,
        404,
        NOT_FOUND,
        &state::control_not_found_message(FRAMEWORK, "ACCESS-2"),
    );
    assert_failure(
        case,
        &get_control_group(&emulator, &published, "EXTRA").await,
        404,
        NOT_FOUND,
        &state::control_group_not_found_message(FRAMEWORK, "EXTRA"),
    );

    // The same calls against the version still in draft are served, so each refusal was about the
    // publish rather than about the call.
    for (what, answer) in [
        (
            "a control group added",
            create_control_group(&emulator, &draft, "EXTRA").await,
        ),
        (
            "a leaf control added",
            create_control(&emulator, &leaf_control(&draft, "ACCESS-2")).await,
        ),
        (
            "a control group rewritten",
            update_control_group(&emulator, &draft, GROUP_ID).await,
        ),
        (
            "a leaf control removed",
            delete_control(&emulator, &draft, "ACCESS-1").await,
        ),
        (
            "a control group removed",
            delete_control_group(&emulator, &draft, "NETWORK").await,
        ),
    ] {
        assert_served(what, "the same call on the version still in draft", &answer);
    }
}
