// SPDX-License-Identifier: CC0-1.0

//! Rewriting a control group, and the length the identifier it is created under is held to,
//! end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: `UpdateControlGroup` and
//! `CreateControlGroup` model no output members at all, so what a write achieved is read back
//! through `GetControlGroup`.
//!
//! The rules these cases pin:
//!
//! * an update applies the optional members the request CARRIES to the stored control group and
//!   leaves every member it omits as it was ("Omit to leave it unchanged",
//!   `smithy_query(query="operation",operation="UpdateControlGroup")`), so a later read reports
//!   the value last written and a group of another framework version is untouched;
//! * an update addressed at an environment, a framework version or an identifier no create
//!   minted is the modelled not-found, and it writes nothing;
//! * the identifier a control group is created under is held to this service's id rules, which
//!   the modelled `ControlID` constraints do not express: it is at most
//!   [`state::MAX_CONTROL_GROUP_ID_LENGTH`] characters (against the modelled `length 1..256`)
//!   and carries no lower-case letter (against a pattern whose character class admits both
//!   cases), so a create breaking either is the modelled `ValidationException` at HTTP 400 and
//!   stores nothing, while one at the ceiling, in upper case, is served.

use service_com_amazonaws_assurance_assurance::ops::types::{
    ControlGroup, CreateControlGroupInput, CreateFrameworkInput, GetControlGroupInput,
    GetControlGroupOutput, UpdateControlGroupInput, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_GROUP_INPUT_SCHEMA,
    UPDATE_CONTROL_GROUP_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework version every case in this suite holds its groups under.
const FRAMEWORK: &str = "payments-controls";

/// The version of that framework.
const VERSION: &str = "2024.1";

/// The identifier of the group every update case rewrites.
const GROUP: &str = "A.1";

/// The title the group is created with, which an update that says nothing about it keeps.
const CREATED_TITLE: &str = "Access management";

/// The description the group is created with, kept the same way.
const CREATED_DESCRIPTION: &str = "Groups the access review controls.";

/// Create one custom framework version under `environment`.
async fn create_framework(emulator: &Assurance, environment: &str, framework: &str, version: &str) {
    let created = emulator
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
        .await;
    assert_eq!(
        created.status,
        200,
        "creating the framework {framework:?} version {version:?} expected 200, got {} with \
         body {}",
        created.status,
        created.render()
    );
}

/// Ask this service to create one control group.
async fn create_control_group(emulator: &Assurance, input: &CreateControlGroupInput) -> Answer {
    emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            input,
        )
        .await
}

/// Ask this service to rewrite one control group.
async fn update_control_group(emulator: &Assurance, input: &UpdateControlGroupInput) -> Answer {
    emulator
        .call(
            "UpdateControlGroup",
            UPDATE_CONTROL_GROUP_INPUT_SCHEMA,
            input,
        )
        .await
}

/// Read one control group back.
async fn get_control_group(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "GetControlGroup",
            GET_CONTROL_GROUP_INPUT_SCHEMA,
            &GetControlGroupInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// The control group a read reports, which is the record the last write left.
async fn read_group(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    framework: &str,
    version: &str,
    control_id: &str,
) -> ControlGroup {
    let read = get_control_group(emulator, environment, framework, version, control_id).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected HTTP 200 from the read, got {} with body {}",
        read.status,
        read.render()
    );
    assert_envelope(case, &read);
    read.decode::<GetControlGroupOutput>(case).control_group
}

/// An environment holding one framework version with one described control group in it.
async fn environment_with_group(emulator: &Assurance, name: &str) -> String {
    let environment = emulator.environment(name).await;
    create_framework(emulator, &environment, FRAMEWORK, VERSION).await;
    let created = create_control_group(
        emulator,
        &CreateControlGroupInput {
            environment_arn: environment.clone(),
            framework: FRAMEWORK.to_string(),
            framework_version: VERSION.to_string(),
            control_id: GROUP.to_string(),
            title: CREATED_TITLE.to_string(),
            description: Some(CREATED_DESCRIPTION.to_string()),
            display_order: Some(1),
        },
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "creating the control group expected 200, got {} with body {}",
        created.status,
        created.render()
    );
    environment
}

/// One update to apply, and the record it must leave behind.
struct UpdateCase {
    case: &'static str,
    title: Option<String>,
    description: Option<String>,
    display_order: Option<i32>,
    expected_title: String,
    expected_description: Option<String>,
}

/// The updates the rule spans, applied in order to one group so each row also proves the
/// PREVIOUS row's write survived: the rows differ along WHICH optional members the request
/// carries (one, the other, both, neither, only the ordering key) and along the size of the
/// values written (a word, the empty title the modelled minimum admits, and each value at its
/// published maximum — `ControlTitle` len ..512, `ControlDescription` len ..4096, from
/// `smithy_query(query="operation",operation="UpdateControlGroup")`).
fn update_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            case: "only the title",
            title: Some("Identity and access management".to_string()),
            description: None,
            display_order: None,
            expected_title: "Identity and access management".to_string(),
            expected_description: Some(CREATED_DESCRIPTION.to_string()),
        },
        UpdateCase {
            case: "only the description",
            title: None,
            description: Some("Covers sign-in and access reviews.".to_string()),
            display_order: None,
            expected_title: "Identity and access management".to_string(),
            expected_description: Some("Covers sign-in and access reviews.".to_string()),
        },
        UpdateCase {
            case: "the title and the description together",
            title: Some("Access reviews".to_string()),
            description: Some("Who may reach production, and who checks.".to_string()),
            display_order: None,
            expected_title: "Access reviews".to_string(),
            expected_description: Some("Who may reach production, and who checks.".to_string()),
        },
        UpdateCase {
            case: "neither member, which rewrites nothing",
            title: None,
            description: None,
            display_order: None,
            expected_title: "Access reviews".to_string(),
            expected_description: Some("Who may reach production, and who checks.".to_string()),
        },
        UpdateCase {
            case: "only the ordering key, which leaves the reported members alone",
            title: None,
            description: None,
            display_order: Some(42),
            expected_title: "Access reviews".to_string(),
            expected_description: Some("Who may reach production, and who checks.".to_string()),
        },
        UpdateCase {
            case: "an empty title, which the modelled minimum length admits",
            title: Some(String::new()),
            description: None,
            display_order: None,
            expected_title: String::new(),
            expected_description: Some("Who may reach production, and who checks.".to_string()),
        },
        UpdateCase {
            case: "both members at their published maximum length",
            title: Some("t".repeat(512)),
            description: Some("d".repeat(4096)),
            display_order: Some(-7),
            expected_title: "t".repeat(512),
            expected_description: Some("d".repeat(4096)),
        },
    ]
}

/// An update writes the members it carries and leaves the ones it omits, and the group of
/// another framework version holding the same identifier is not touched by any of it.
#[tokio::test]
async fn an_update_writes_the_members_it_carries_and_leaves_the_rest() {
    let emulator = Assurance::new();
    let environment = environment_with_group(&emulator, "control-group-updates").await;

    // A second version of the same framework name holding the same identifier: a group belongs
    // to one framework VERSION, so nothing written below may reach this one.
    create_framework(&emulator, &environment, FRAMEWORK, "2025.1").await;
    let other_version = CreateControlGroupInput {
        environment_arn: environment.clone(),
        framework: FRAMEWORK.to_string(),
        framework_version: "2025.1".to_string(),
        control_id: GROUP.to_string(),
        title: "The next year's wording".to_string(),
        description: None,
        display_order: None,
    };
    let created = create_control_group(&emulator, &other_version).await;
    assert_eq!(
        created.status,
        200,
        "creating the other version's group expected 200, got {} with body {}",
        created.status,
        created.render()
    );

    for UpdateCase {
        case,
        title,
        description,
        display_order,
        expected_title,
        expected_description,
    } in update_cases()
    {
        let updated = update_control_group(
            &emulator,
            &UpdateControlGroupInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: GROUP.to_string(),
                title,
                description,
                display_order,
            },
        )
        .await;
        assert_eq!(
            updated.status,
            200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            updated.status,
            updated.render()
        );
        assert_envelope(case, &updated);

        let read = read_group(&emulator, case, &environment, FRAMEWORK, VERSION, GROUP).await;
        assert_eq!(
            read.title.as_deref(),
            Some(expected_title.as_str()),
            "case {case:?}: expected the title {expected_title:?}, got {:?}",
            read.title
        );
        assert_eq!(
            read.description, expected_description,
            "case {case:?}: expected the description {expected_description:?}, got {:?}",
            read.description
        );
        // The identity the update addressed the group by is not rewritten by it.
        assert_eq!(
            read.control_id.as_deref(),
            Some(GROUP),
            "case {case:?}: expected the identifier {GROUP:?}, got {:?}",
            read.control_id
        );
        assert_eq!(
            read.framework_version.as_deref(),
            Some(VERSION),
            "case {case:?}: expected the version {VERSION:?}, got {:?}",
            read.framework_version
        );

        // The same identifier under the other version of the same name still reports what its
        // own create stored.
        let untouched = read_group(
            &emulator,
            case,
            &environment,
            FRAMEWORK,
            "2025.1",
            GROUP,
        )
        .await;
        assert_eq!(
            untouched.title.as_deref(),
            Some(other_version.title.as_str()),
            "case {case:?}: expected the other version's title {:?}, got {:?}",
            other_version.title,
            untouched.title
        );
        assert_eq!(
            untouched.description, None,
            "case {case:?}: expected the other version's group to carry no description, got {:?}",
            untouched.description
        );
    }
}

/// An update addressed at an owner or an identifier no create minted is the modelled not-found,
/// and the group the store does hold is left as it was.
#[tokio::test]
async fn an_update_of_a_group_nobody_created_is_not_found_and_writes_nothing() {
    let emulator = Assurance::new();
    let environment = environment_with_group(&emulator, "control-group-update-missing").await;
    // A reference `EnvironmentArn` admits that no create ever minted.
    let unknown_environment = "a9999999-0000-4000-8000-999999999999";

    for (case, target_environment, framework, version, control_id, message) in [
        (
            "an environment nobody minted",
            unknown_environment,
            FRAMEWORK,
            VERSION,
            GROUP,
            state::environment_not_found_message(unknown_environment),
        ),
        (
            "a framework name nobody created",
            environment.as_str(),
            "iso.27001",
            VERSION,
            GROUP,
            state::framework_not_found_message("iso.27001"),
        ),
        (
            "a version of the framework nobody created",
            environment.as_str(),
            FRAMEWORK,
            "2026.1",
            GROUP,
            state::framework_not_found_message(FRAMEWORK),
        ),
        (
            "an identifier the framework version holds no group under",
            environment.as_str(),
            FRAMEWORK,
            VERSION,
            "A.2",
            state::control_group_to_update_not_found_message("A.2"),
        ),
    ] {
        let refused = update_control_group(
            &emulator,
            &UpdateControlGroupInput {
                environment_arn: target_environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
                title: Some("A title nobody may store".to_string()),
                description: Some("A description nobody may store".to_string()),
                display_order: Some(9),
            },
        )
        .await;
        assert_failure(
            case,
            &refused,
            404,
            "ResourceNotFoundException",
            &message,
        );

        // The refused update wrote nothing anywhere: the group the store holds still reports
        // what its create stored.
        let read = read_group(&emulator, case, &environment, FRAMEWORK, VERSION, GROUP).await;
        assert_eq!(
            read.title.as_deref(),
            Some(CREATED_TITLE),
            "case {case:?}: expected the created title {CREATED_TITLE:?}, got {:?}",
            read.title
        );
        assert_eq!(
            read.description.as_deref(),
            Some(CREATED_DESCRIPTION),
            "case {case:?}: expected the created description {CREATED_DESCRIPTION:?}, got {:?}",
            read.description
        );
    }
}

/// The identifier a group is created under is held to the service's own ceiling, which is
/// narrower than the modelled one: each length up to it is served and each length past it is
/// refused for its length, with nothing stored.
#[tokio::test]
async fn a_control_group_identifier_is_held_to_the_length_the_service_allows() {
    let emulator = Assurance::new();
    let environment = emulator.environment("control-group-id-length").await;
    create_framework(&emulator, &environment, FRAMEWORK, VERSION).await;
    let cap = state::MAX_CONTROL_GROUP_ID_LENGTH;

    // (case, the identifier's length, whether the create is served). The lengths span the
    // modelled minimum, the ceiling itself, the length one past it, and the modelled maximum
    // (`ControlID` length 1..256, from
    // `smithy_query(query="shape",shape="ControlID")`) — a length the boundary validator still
    // admits, so the service's own ceiling is what refuses it.
    for (case, length, served) in [
        ("the shortest identifier the model admits", 1, true),
        ("a short identifier", 7, true),
        ("one character below the ceiling", cap - 1, true),
        ("the ceiling itself", cap, true),
        ("one character past the ceiling", cap + 1, false),
        ("the modelled maximum, past the ceiling", 256, false),
    ] {
        let control_id = "C".repeat(length);
        let created = create_control_group(
            &emulator,
            &CreateControlGroupInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: control_id.clone(),
                title: "Access management".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await;

        if served {
            assert_eq!(
                created.status,
                200,
                "case {case:?}: expected HTTP 200 for an identifier of {length} characters, got \
                 {} with body {}",
                created.status,
                created.render()
            );
            let read = read_group(&emulator, case, &environment, FRAMEWORK, VERSION, &control_id)
                .await;
            assert_eq!(
                read.control_id.as_deref(),
                Some(control_id.as_str()),
                "case {case:?}: expected the identifier that was created, got {:?}",
                read.control_id
            );
        } else {
            assert_failure(
                case,
                &created,
                400,
                "ValidationException",
                &state::control_group_id_too_long_message(length),
            );
            // The refused create stored nothing under that identifier.
            let read =
                get_control_group(&emulator, &environment, FRAMEWORK, VERSION, &control_id).await;
            assert_failure(
                case,
                &read,
                404,
                "ResourceNotFoundException",
                &state::control_group_not_found_message(FRAMEWORK, &control_id),
            );
        }
    }
}

/// A new group's identifier is written in the case a control identifier is written in: an
/// identifier carrying a lower-case letter anywhere is refused and stores nothing, while the
/// same identifier in upper case is served.
///
/// The rows span where the lower-case letter sits and what else the identifier carries — the
/// characters `ControlID` admits beside letters (`.`, `(`, `)`, `-`) and digits have no case, so
/// they are carried through to the identifier the message spells out.
#[tokio::test]
async fn a_new_control_group_identifier_is_refused_unless_it_is_upper_case() {
    let emulator = Assurance::new();
    let environment = emulator.environment("control-group-id-case").await;
    create_framework(&emulator, &environment, FRAMEWORK, VERSION).await;

    let create = |control_id: &str| CreateControlGroupInput {
        environment_arn: environment.clone(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: control_id.to_string(),
        title: "Access management".to_string(),
        description: None,
        display_order: None,
    };

    // (case, the identifier the create names, whether it is served)
    for (case, control_id, served) in [
        ("a wholly upper-case identifier", "NETWORK", true),
        ("a lower-case tail after an upper-case head", "GRP-Lower", false),
        ("a wholly lower-case identifier", "network", false),
        ("one lower-case letter in the middle", "GRP-aB", false),
        (
            "a lower-case letter inside parentheses the pattern admits",
            "A.1(a)",
            false,
        ),
        (
            "digits and punctuation only, which have no case at all",
            "9-1.2(3)",
            true,
        ),
        ("the upper-case form of a refused identifier", "GRP-LOWER", true),
    ] {
        let created = create_control_group(&emulator, &create(control_id)).await;

        if served {
            assert_eq!(
                created.status,
                200,
                "case {case:?}: expected HTTP 200 for the identifier {control_id:?}, got {} with \
                 body {}",
                created.status,
                created.render()
            );
            let read =
                read_group(&emulator, case, &environment, FRAMEWORK, VERSION, control_id).await;
            assert_eq!(
                read.control_id.as_deref(),
                Some(control_id),
                "case {case:?}: expected the identifier that was created, got {:?}",
                read.control_id
            );
        } else {
            assert_failure(
                case,
                &created,
                400,
                "ValidationException",
                &state::control_group_id_not_upper_case_message(control_id),
            );
            // The refused create stored nothing under that identifier.
            let read =
                get_control_group(&emulator, &environment, FRAMEWORK, VERSION, control_id).await;
            assert_failure(
                case,
                &read,
                404,
                "ResourceNotFoundException",
                &state::control_group_not_found_message(FRAMEWORK, control_id),
            );
        }
    }
}

/// The FIXED text of every message these rules word, pinned as literals so a change of wording
/// fails here instead of passing unnoticed: each limit and sentence is fixed and the values
/// around it come from the request.
#[test]
fn the_fixed_text_of_every_control_group_write_message_is_pinned() {
    for (case, length) in [
        ("one character past the ceiling", 241_usize),
        ("the modelled maximum", 256_usize),
    ] {
        let worded = state::control_group_id_too_long_message(length);
        let expected = format!(
            "controlGroupId must be at most {} characters (got {length})",
            state::MAX_CONTROL_GROUP_ID_LENGTH
        );
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }

    for (case, worded, expected) in [
        (
            "an identifier one character past the ceiling",
            state::control_group_id_too_long_message(241),
            "controlGroupId must be at most 240 characters (got 241)".to_string(),
        ),
        (
            "an identifier carrying lower-case letters",
            state::control_group_id_not_upper_case_message("GRP-Lower"),
            "A new control group id must be upper case, as managed control ids are: controlId \
             \"GRP-Lower\" contains lower-case letters; use \"GRP-LOWER\""
                .to_string(),
        ),
        (
            "an identifier an update found no group under",
            state::control_group_to_update_not_found_message("NETWORK"),
            "Control group not found: NETWORK".to_string(),
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}
