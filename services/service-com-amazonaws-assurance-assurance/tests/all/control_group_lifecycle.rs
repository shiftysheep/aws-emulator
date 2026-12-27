// SPDX-License-Identifier: CC0-1.0

//! Control groups of a custom framework version, end to end over this service's own
//! `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: `CreateControlGroup` models no output
//! members at all, so a created group is read back through `GetControlGroup` rather than from
//! what the create returned.
//!
//! The rules these cases pin:
//!
//! * a control group is held under the framework VERSION the create named, inside the
//!   governance environment that owns it, and every member the create supplied is reported
//!   unchanged by a later read of the same identifier — with the lifecycle values the model
//!   specifies: `CUSTOM`, and the release status of the framework version it belongs to;
//! * the `controlId` is the group's identity WITHIN its framework version, so one identifier
//!   held by one version of a name is not held by another version of that name, and a second
//!   create of the same identifier is a conflict that leaves the first record untouched;
//! * an environment, a framework version or an identifier no create minted is not found, and
//!   the store is bounded.

use service_com_amazonaws_assurance_assurance::ops::types::{
    ControlGroup, CreateControlGroupInput, CreateFrameworkInput, GetControlGroupInput,
    GetControlGroupOutput, PublishFrameworkInput, CREATE_CONTROL_GROUP_INPUT_SCHEMA,
    CREATE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_GROUP_INPUT_SCHEMA, PUBLISH_FRAMEWORK_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The framework version every case in this suite holds its groups under.
const FRAMEWORK: &str = "payments-controls";

/// The version of that framework.
const VERSION: &str = "2024.1";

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

/// Read one control group back, by the environment reference, the framework name, the version
/// and the identifier that together name it.
async fn get_control_group(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    framework_version: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "GetControlGroup",
            GET_CONTROL_GROUP_INPUT_SCHEMA,
            &GetControlGroupInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: framework_version.to_string(),
                control_id: control_id.to_string(),
            },
        )
        .await
}

/// An environment holding one custom framework version, which is where every case starts.
async fn environment_with_framework(emulator: &Assurance, name: &str) -> String {
    let environment_arn = emulator.environment(name).await;
    create_framework(emulator, &environment_arn, FRAMEWORK, VERSION).await;
    environment_arn
}

/// Create one custom framework version under `environment`.
async fn create_framework(emulator: &Assurance, environment: &str, name: &str, version: &str) {
    let created = emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment.to_string(),
                framework: name.to_string(),
                framework_version: version.to_string(),
                title: None,
                description: None,
            },
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "creating the framework {name:?} version {version:?} expected 200, got {} with body {}",
        created.status,
        created.render()
    );
}

/// A create that was served.
async fn create_ok(emulator: &Assurance, case: &str, input: &CreateControlGroupInput) {
    let created = create_control_group(emulator, input).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected HTTP 200 from the create, got {} with body {}",
        created.status,
        created.render()
    );
    assert_envelope(case, &created);
}

/// A read that was served, with the control group it reports.
async fn get_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    framework: &str,
    framework_version: &str,
    control_id: &str,
) -> ControlGroup {
    let read = get_control_group(
        emulator,
        environment,
        framework,
        framework_version,
        control_id,
    )
    .await;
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

/// Assert `group` is the record `input` asked for, within the framework version it named.
fn assert_matches_create(case: &str, group: &ControlGroup, input: &CreateControlGroupInput) {
    assert_eq!(
        group.r#type, state::CONTROL_TYPE_CUSTOM,
        "case {case:?}: expected the type {:?}, got {:?}",
        state::CONTROL_TYPE_CUSTOM, group.r#type
    );
    assert_eq!(
        group.control_id.as_deref(),
        Some(input.control_id.as_str()),
        "case {case:?}: expected the identifier {:?}, got {:?}",
        input.control_id,
        group.control_id
    );
    assert_eq!(
        group.framework.as_deref(),
        Some(input.framework.as_str()),
        "case {case:?}: expected the framework {:?}, got {:?}",
        input.framework,
        group.framework
    );
    assert_eq!(
        group.framework_version.as_deref(),
        Some(input.framework_version.as_str()),
        "case {case:?}: expected the version {:?}, got {:?}",
        input.framework_version,
        group.framework_version
    );
    assert_eq!(
        group.title.as_deref(),
        Some(input.title.as_str()),
        "case {case:?}: expected the title {:?}, got {:?}",
        input.title,
        group.title
    );
    assert_eq!(
        group.description, input.description,
        "case {case:?}: expected the description {:?}, got {:?}",
        input.description, group.description
    );
    // A group has no publish of its own: the framework version is the unit `PublishFramework`
    // moves, so a group within a version nobody published is reported in that version's
    // status.
    assert_eq!(
        group.status.as_deref(),
        Some(state::STATUS_PENDING),
        "case {case:?}: expected the status of the framework version holding it, {:?}, got {:?}",
        state::STATUS_PENDING,
        group.status
    );
}

/// One create to drive through the whole round trip.
struct ControlGroupCase {
    case: &'static str,
    input: CreateControlGroupInput,
}

/// The creates the round trip spans, differing along which optional members the request
/// carries and along the FORM and the SIZE of the identifier that names the group.
///
/// The identifier forms are the ones the service admits for a NEW group: inside the modelled
/// pattern (`smithy_query(query="operation",operation="CreateControlGroup")`: `ControlID`
/// `^[a-zA-Z0-9][a-zA-Z0-9._()-]*$`) and carrying no lower-case letter, including a row at the
/// longest identifier a group may be created under ([`state::MAX_CONTROL_GROUP_ID_LENGTH`]) and
/// at each other value's published maximum length (`ControlTitle` len ..512,
/// `ControlDescription` len ..4096).
fn control_group_cases(environment_arn: &str) -> Vec<ControlGroupCase> {
    let input = |control_id: String,
                 title: String,
                 description: Option<String>,
                 display_order: Option<i32>| {
        CreateControlGroupInput {
            environment_arn: environment_arn.to_string(),
            framework: FRAMEWORK.to_string(),
            framework_version: VERSION.to_string(),
            control_id,
            title,
            description,
            display_order,
        }
    };
    vec![
        ControlGroupCase {
            case: "a dotted identifier with neither a description nor a display order",
            input: input("A.1".to_string(), "Access control".to_string(), None, None),
        },
        ControlGroupCase {
            case: "a parenthesised identifier, fully described and ordered",
            input: input(
                "A.1(A)".to_string(),
                "Access control, first part".to_string(),
                Some("The controls the payments team is audited against.".to_string()),
                Some(10),
            ),
        },
        ControlGroupCase {
            case: "an identifier starting with a digit and a display order but no description",
            input: input(
                "9-ONCALL".to_string(),
                "On-call rota".to_string(),
                None,
                Some(-3),
            ),
        },
        ControlGroupCase {
            case: "an underscore-free hyphenated identifier with a description but no order",
            input: input(
                "CC6-1".to_string(),
                "Logical access".to_string(),
                Some("Who may reach production.".to_string()),
                None,
            ),
        },
        ControlGroupCase {
            case: "an empty title, which the modelled minimum length admits",
            input: input("A.2".to_string(), String::new(), None, Some(0)),
        },
        ControlGroupCase {
            case: "every value at the longest the service accepts",
            input: input(
                "C".repeat(state::MAX_CONTROL_GROUP_ID_LENGTH),
                "t".repeat(512),
                Some("d".repeat(4096)),
                Some(i32::MAX),
            ),
        },
    ]
}

/// A control group created within a framework version is held there and read back whole, for
/// every form of identifier and optional member the model admits.
#[tokio::test]
async fn a_created_control_group_is_held_under_its_framework_version_and_read_back() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_framework(&emulator, "control-group-round-trip").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();

    for ControlGroupCase { case, input } in control_group_cases(&environment_arn) {
        create_ok(&emulator, case, &input).await;

        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            FRAMEWORK,
            VERSION,
            &input.control_id,
        )
        .await;
        assert_matches_create(case, &read, &input);

        // `EnvironmentArn` names an environment either by its whole ARN or by its bare id, so
        // both forms reach the same control group.
        let by_id = get_ok(
            &emulator,
            case,
            &environment_id,
            FRAMEWORK,
            VERSION,
            &input.control_id,
        )
        .await;
        assert_matches_create(case, &by_id, &input);
    }
}

/// A group belongs to one framework VERSION: the same identifier under two versions of one
/// name is two records, and a version that holds no such group reports it as not found even
/// when another version does.
#[tokio::test]
async fn each_framework_version_holds_its_own_control_groups() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_framework(&emulator, "control-group-versions").await;
    let control_id = "A.1";

    // A second version of the same framework name, and a differently named framework.
    create_framework(&emulator, &environment_arn, FRAMEWORK, "2025.1").await;
    create_framework(&emulator, &environment_arn, "iso.27001", VERSION).await;

    for (case, framework, version, title) in [
        ("the first version", FRAMEWORK, VERSION, "As audited in 2024"),
        ("the next version", FRAMEWORK, "2025.1", "As audited in 2025"),
        ("another framework", "iso.27001", VERSION, "ISO access control"),
    ] {
        let input = CreateControlGroupInput {
            environment_arn: environment_arn.clone(),
            framework: framework.to_string(),
            framework_version: version.to_string(),
            control_id: control_id.to_string(),
            title: title.to_string(),
            description: None,
            display_order: None,
        };
        create_ok(&emulator, case, &input).await;
        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            framework,
            version,
            control_id,
        )
        .await;
        assert_matches_create(case, &read, &input);
    }

    // A group nobody created in a version the environment holds, and a framework version
    // nobody created, are each reported for what is missing.
    let missing = get_control_group(&emulator, &environment_arn, FRAMEWORK, VERSION, "A.2").await;
    assert_failure(
        "an identifier the framework version does not hold",
        &missing,
        404,
        "ResourceNotFoundException",
        &state::control_group_not_found_message(FRAMEWORK, "A.2"),
    );

    let unknown_version =
        get_control_group(&emulator, &environment_arn, FRAMEWORK, "2026.1", control_id).await;
    assert_failure(
        "a framework version nobody created",
        &unknown_version,
        404,
        "ResourceNotFoundException",
        &state::framework_not_found_message(FRAMEWORK),
    );
}

/// One identifier is claimed once within a framework version: the second create is a conflict
/// and the record the first one stored is left as it was.
#[tokio::test]
async fn a_control_group_identifier_is_claimed_only_once_per_framework_version() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_framework(&emulator, "control-group-conflicts").await;
    let case = "an identifier the framework version already holds";

    let first = CreateControlGroupInput {
        environment_arn: environment_arn.clone(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: "A.1".to_string(),
        title: "The first title".to_string(),
        description: Some("The first description".to_string()),
        display_order: Some(1),
    };
    create_ok(&emulator, case, &first).await;

    let again = create_control_group(
        &emulator,
        &CreateControlGroupInput {
            title: "A second title".to_string(),
            description: None,
            display_order: Some(2),
            ..first.clone()
        },
    )
    .await;
    assert_failure(
        case,
        &again,
        409,
        "ConflictException",
        &state::control_group_conflict_message(&first.control_id),
    );

    let read = get_ok(
        &emulator,
        case,
        &environment_arn,
        FRAMEWORK,
        VERSION,
        &first.control_id,
    )
    .await;
    assert_matches_create(case, &read, &first);
}

/// Both control-group operations report an owner no create minted — the environment and the
/// framework version alike — rather than inventing a store for it.
#[tokio::test]
async fn an_unknown_owner_is_reported_by_both_control_group_operations() {
    let emulator = Assurance::new();
    // A reference `EnvironmentArn` admits that no create ever minted.
    let unknown_environment = "a9999999-0000-4000-8000-999999999999";
    let environment_arn = environment_with_framework(&emulator, "control-group-unknown").await;

    let input = |environment: &str, framework: &str| CreateControlGroupInput {
        environment_arn: environment.to_string(),
        framework: framework.to_string(),
        framework_version: VERSION.to_string(),
        control_id: "A.1".to_string(),
        title: "Access control".to_string(),
        description: None,
        display_order: None,
    };

    for (case, environment, framework, message) in [
        (
            "an environment nobody minted",
            unknown_environment,
            FRAMEWORK,
            state::environment_not_found_message(unknown_environment),
        ),
        (
            "a framework name nobody created",
            environment_arn.as_str(),
            "iso.27001",
            state::framework_not_found_message("iso.27001"),
        ),
        (
            // A name under the prefix AWS keeps for its managed frameworks names a framework
            // in AWS's own catalogue, which this emulator publishes nothing in.
            "a name reserved for AWS managed frameworks",
            environment_arn.as_str(),
            "AWS:FedRAMP-Moderate",
            state::framework_not_found_message("AWS:FedRAMP-Moderate"),
        ),
    ] {
        let created = create_control_group(&emulator, &input(environment, framework)).await;
        assert_failure(case, &created, 404, "ResourceNotFoundException", &message);

        let read = get_control_group(&emulator, environment, framework, VERSION, "A.1").await;
        assert_failure(case, &read, 404, "ResourceNotFoundException", &message);
    }
}

/// The control-group store does not grow without end: once a framework version holds as many
/// groups as it may, the next create is refused and stores nothing.
#[tokio::test]
async fn a_framework_version_holds_a_bounded_number_of_control_groups() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_framework(&emulator, "control-group-bound").await;

    let input = |control_id: String| CreateControlGroupInput {
        environment_arn: environment_arn.clone(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id,
        title: "Access control".to_string(),
        description: None,
        display_order: None,
    };

    for index in 0..state::MAX_CONTROL_GROUPS_PER_FRAMEWORK {
        create_ok(
            &emulator,
            "filling the control group store",
            &input(format!("GROUP-{index}")),
        )
        .await;
    }

    let case = "one control group past the bound";
    let past = format!("GROUP-{}", state::MAX_CONTROL_GROUPS_PER_FRAMEWORK);
    let refused = create_control_group(&emulator, &input(past.clone())).await;
    assert_failure(
        case,
        &refused,
        400,
        "ValidationException",
        &state::control_group_quota_message(FRAMEWORK, VERSION),
    );

    // The refused create stored nothing.
    let read = get_control_group(&emulator, &environment_arn, FRAMEWORK, VERSION, &past).await;
    assert_failure(
        case,
        &read,
        404,
        "ResourceNotFoundException",
        &state::control_group_not_found_message(FRAMEWORK, &past),
    );

    // The bound is per framework VERSION, so another version of the same name still takes a
    // group.
    create_framework(&emulator, &environment_arn, FRAMEWORK, "2025.1").await;
    create_ok(
        &emulator,
        "the first group of another version of the same name",
        &CreateControlGroupInput {
            framework_version: "2025.1".to_string(),
            ..input(past)
        },
    )
    .await;
}

/// A control group has no publish of its own: the framework VERSION is the unit
/// `PublishFramework` moves from PENDING to ACTIVE, so a read reports the group in the status
/// of the version holding it, and publishing one version leaves another version's groups where
/// they were.
#[tokio::test]
async fn a_control_group_reports_the_release_status_of_its_framework_version() {
    let emulator = Assurance::new();
    let environment_arn = environment_with_framework(&emulator, "control-group-status").await;
    create_framework(&emulator, &environment_arn, FRAMEWORK, "2025.1").await;
    let control_id = "A.1";

    for (case, version) in [
        ("the version to publish", VERSION),
        ("the version left in draft", "2025.1"),
    ] {
        create_ok(
            &emulator,
            case,
            &CreateControlGroupInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
                title: "Access control".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await;
    }

    let published = emulator
        .call(
            "PublishFramework",
            PUBLISH_FRAMEWORK_INPUT_SCHEMA,
            &PublishFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
            },
        )
        .await;
    assert_eq!(
        published.status,
        200,
        "publishing the framework expected 200, got {} with body {}",
        published.status,
        published.render()
    );

    for (case, version, expected) in [
        ("a group of the published version", VERSION, state::STATUS_ACTIVE),
        (
            "a group of the version still in draft",
            "2025.1",
            state::STATUS_PENDING,
        ),
    ] {
        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            FRAMEWORK,
            version,
            control_id,
        )
        .await;
        assert_eq!(
            read.status.as_deref(),
            Some(expected),
            "case {case:?}: expected the status of the framework version holding it, \
             {expected:?}, got {:?}",
            read.status
        );
    }
}

/// The FIXED text of every message the control-group operations word, pinned as literals so a
/// change of wording fails this test instead of passing unnoticed. The variable parts are
/// interpolated from the request, exactly where the handlers take them from.
#[test]
fn the_fixed_text_of_every_control_group_message_is_pinned() {
    for (case, worded, expected) in [
        (
            "an identifier its framework version does not hold",
            state::control_group_not_found_message("payments-controls", "A.1"),
            "Control group not found: payments-controls/A.1".to_string(),
        ),
        (
            "an identifier the framework version already holds",
            state::control_group_conflict_message("A.1(A)"),
            "Control group already exists: A.1(A)".to_string(),
        ),
        (
            "a framework version holding as many groups as it may",
            state::control_group_quota_message("payments-controls", "2024.1"),
            format!(
                "The request would exceed the quota of {} control groups for framework \
                 payments-controls version 2024.1. Review your quota and request an increase \
                 if needed.",
                state::MAX_CONTROL_GROUPS_PER_FRAMEWORK
            ),
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}
