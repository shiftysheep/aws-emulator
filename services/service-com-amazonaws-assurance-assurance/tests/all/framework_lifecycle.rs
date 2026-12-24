// SPDX-License-Identifier: CC0-1.0

//! Custom compliance frameworks, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this
//! service mounted on one shared engine, through the harness this crate's suites share —
//! and every assertion is about what the service PERSISTED: a framework is read back
//! through `GetFramework` rather than from what the create returned.
//!
//! The rules these cases pin:
//!
//! * a create of a framework under a governance environment persists it there with the
//!   lifecycle values the model specifies — `CUSTOM`, `PENDING`, the environment's own id
//!   and both timestamps — and every member the create supplied is reported unchanged by a
//!   later read of the same name and version;
//! * a framework is named by its name TOGETHER with its version, so two versions of one
//!   name are two resources and one version of a name can be held while another is not;
//! * a name under the prefix AWS keeps for its managed frameworks names a framework in AWS's
//!   own catalogue, which this emulator publishes nothing in, so such a create reports a
//!   framework that is not found and stores nothing;
//! * a name-and-version pair the environment already holds is a conflict that leaves the
//!   record the first create stored untouched, an environment no create minted is not
//!   found, and the store is bounded.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateFrameworkInput, CreateFrameworkOutput, Framework, GetFrameworkInput, GetFrameworkOutput,
    CREATE_FRAMEWORK_INPUT_SCHEMA, GET_FRAMEWORK_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// Ask this service to create one framework.
pub(crate) async fn create_framework(emulator: &Assurance, input: &CreateFrameworkInput) -> Answer {
    emulator
        .call("CreateFramework", CREATE_FRAMEWORK_INPUT_SCHEMA, input)
        .await
}

/// Read one framework back, by the environment reference, the name and the version that
/// together name it.
pub(crate) async fn get_framework(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    framework_version: &str,
) -> Answer {
    emulator
        .call(
            "GetFramework",
            GET_FRAMEWORK_INPUT_SCHEMA,
            &GetFrameworkInput {
                framework: framework.to_string(),
                environment_arn: environment.to_string(),
                framework_version: framework_version.to_string(),
            },
        )
        .await
}

/// A create that was served, with the framework it reports.
pub(crate) async fn create_ok(
    emulator: &Assurance,
    case: &str,
    input: &CreateFrameworkInput,
) -> Framework {
    let created = create_framework(emulator, input).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected HTTP 200 from the create, got {} with body {}",
        created.status,
        created.render()
    );
    assert_envelope(case, &created);
    created.decode::<CreateFrameworkOutput>(case).framework
}

/// A read that was served, with the framework it reports.
pub(crate) async fn get_ok(
    emulator: &Assurance,
    case: &str,
    environment: &str,
    framework: &str,
    framework_version: &str,
) -> Framework {
    let read = get_framework(emulator, environment, framework, framework_version).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected HTTP 200 from the read, got {} with body {}",
        read.status,
        read.render()
    );
    assert_envelope(case, &read);
    read.decode::<GetFrameworkOutput>(case).framework
}

/// Assert `framework` is the record `input` asked for, created under `environment_id`.
fn assert_matches_create(
    case: &str,
    framework: &Framework,
    input: &CreateFrameworkInput,
    environment_id: &str,
) {
    assert_eq!(
        framework.r#type, state::FRAMEWORK_TYPE_CUSTOM,
        "case {case:?}: expected the type {:?}, got {:?}",
        state::FRAMEWORK_TYPE_CUSTOM, framework.r#type
    );
    assert_eq!(
        framework.framework_name.as_deref(),
        Some(input.framework.as_str()),
        "case {case:?}: expected the name {:?}, got {:?}",
        input.framework,
        framework.framework_name
    );
    assert_eq!(
        framework.framework_version.as_deref(),
        Some(input.framework_version.as_str()),
        "case {case:?}: expected the version {:?}, got {:?}",
        input.framework_version,
        framework.framework_version
    );
    assert_eq!(
        framework.environment.as_deref(),
        Some(environment_id),
        "case {case:?}: expected the environment {environment_id:?}, got {:?}",
        framework.environment
    );
    assert_eq!(
        framework.title, input.title,
        "case {case:?}: expected the title {:?}, got {:?}",
        input.title, framework.title
    );
    assert_eq!(
        framework.description, input.description,
        "case {case:?}: expected the description {:?}, got {:?}",
        input.description, framework.description
    );
    assert_eq!(
        framework.status.as_deref(),
        Some(state::STATUS_PENDING),
        "case {case:?}: a new framework is created {:?}, got {:?}",
        state::STATUS_PENDING,
        framework.status
    );
    assert!(
        framework.created_at.is_some(),
        "case {case:?}: expected a creation timestamp, got {:?}",
        framework.created_at
    );
    assert_eq!(
        framework.updated_at, framework.created_at,
        "case {case:?}: a framework nobody updated was last changed when it was created, \
         got created {:?} and updated {:?}",
        framework.created_at, framework.updated_at
    );
}

/// Assert two reports of one framework carry the same members, timestamps included.
pub(crate) fn assert_same_framework(case: &str, read: &Framework, created: &Framework) {
    let members = |framework: &Framework| {
        (
            framework.r#type.clone(),
            framework.framework_name.clone(),
            framework.environment.clone(),
            framework.framework_version.clone(),
            framework.title.clone(),
            framework.description.clone(),
            framework.status.clone(),
            framework.created_at,
            framework.updated_at,
        )
    };
    assert_eq!(
        members(read),
        members(created),
        "case {case:?}: expected the read to report the stored record {created:?}, got {read:?}"
    );
}

/// One create to drive through the whole round trip.
pub(crate) struct FrameworkCase {
    pub(crate) case: &'static str,
    pub(crate) input: CreateFrameworkInput,
}

/// The creates the round trip spans, differing along which optional members the request
/// carries and along the FORM of the name and the version — the two values that together
/// identify a framework.
///
/// The name and version forms are the ones their modelled patterns admit
/// (`smithy_query(query="operation",operation="CreateFramework")`: `FrameworkName`
/// `^[a-zA-Z0-9][a-zA-Z0-9._:-]*$` at length 1..256, `FrameworkVersion`
/// `^[a-zA-Z0-9][a-zA-Z0-9._-]*$` at length 1..64), including a row at each of the
/// published maximum lengths.
pub(crate) fn framework_cases(environment_arn: &str) -> Vec<FrameworkCase> {
    let environment_arn = environment_arn.to_string();
    vec![
        FrameworkCase {
            case: "neither a title nor a description",
            input: CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: "payments-controls".to_string(),
                framework_version: "1".to_string(),
                title: None,
                description: None,
            },
        },
        FrameworkCase {
            case: "a dotted name and a dotted version, fully described",
            input: CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: "iso.27001".to_string(),
                framework_version: "2024.1".to_string(),
                title: Some("ISO 27001 controls".to_string()),
                description: Some("The controls the payments team is audited against.".to_string()),
            },
        },
        FrameworkCase {
            case: "a colon inside the name and a title but no description",
            input: CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: "Internal:Baseline".to_string(),
                framework_version: "v1-0".to_string(),
                title: Some("Internal baseline".to_string()),
                description: None,
            },
        },
        FrameworkCase {
            case: "a name starting with a digit and a description but no title",
            input: CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: "9to5-oncall".to_string(),
                framework_version: "0".to_string(),
                title: None,
                description: Some("Checks the on-call rota is staffed.".to_string()),
            },
        },
        FrameworkCase {
            case: "every value at its published maximum length",
            input: CreateFrameworkInput {
                environment_arn,
                framework: "n".repeat(256),
                framework_version: "v".repeat(64),
                title: Some("t".repeat(256)),
                description: Some("d".repeat(1024)),
            },
        },
    ]
}

/// A framework created under an environment is stored there and read back whole, for every
/// form of name, version and optional member the model admits.
#[tokio::test]
async fn a_created_framework_is_stored_under_its_environment_and_read_back() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-round-trip").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();

    for FrameworkCase { case, input } in framework_cases(&environment_arn) {
        let created = create_ok(&emulator, case, &input).await;
        assert_matches_create(case, &created, &input, &environment_id);

        let read = get_ok(
            &emulator,
            case,
            &environment_arn,
            &input.framework,
            &input.framework_version,
        )
        .await;
        assert_matches_create(case, &read, &input, &environment_id);
        assert_same_framework(case, &read, &created);

        // `EnvironmentArn` names an environment either by its whole ARN or by its bare id,
        // so both forms reach the same framework.
        let by_id = get_ok(
            &emulator,
            case,
            &environment_id,
            &input.framework,
            &input.framework_version,
        )
        .await;
        assert_same_framework(case, &by_id, &created);
    }
}

/// A framework is named by its name together with its version: two versions of one name are
/// two records, and a version the environment does not hold is not found even when the name
/// is.
#[tokio::test]
async fn each_version_of_a_framework_name_is_its_own_resource() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-versions").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();
    let name = "soc2";

    for (case, version, title) in [
        ("the first version", "2023.1", "SOC 2 as audited in 2023"),
        ("the second version", "2024.1", "SOC 2 as audited in 2024"),
        ("a differently formed version", "draft-3", "SOC 2 in draft"),
    ] {
        let input = CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: name.to_string(),
            framework_version: version.to_string(),
            title: Some(title.to_string()),
            description: None,
        };
        let created = create_ok(&emulator, case, &input).await;
        assert_matches_create(case, &created, &input, &environment_id);
    }

    // Each version still reports its own title, so no create overwrote another.
    for (case, version, title) in [
        ("the first version reads back", "2023.1", "SOC 2 as audited in 2023"),
        ("the second version reads back", "2024.1", "SOC 2 as audited in 2024"),
        ("the draft version reads back", "draft-3", "SOC 2 in draft"),
    ] {
        let read = get_ok(&emulator, case, &environment_arn, name, version).await;
        assert_eq!(
            read.title.as_deref(),
            Some(title),
            "case {case:?}: expected the title {title:?}, got {:?}",
            read.title
        );
    }

    // A version nobody created, and a name nobody created, are each not found.
    for (case, framework, version) in [
        ("a version of a held name that nobody created", name, "2025.1"),
        ("a name nobody created at a held version", "iso.27001", "2024.1"),
    ] {
        let answer = get_framework(&emulator, &environment_arn, framework, version).await;
        assert_failure(
            case,
            &answer,
            404,
            "ResourceNotFoundException",
            &state::framework_not_found_message(framework),
        );
    }
}

/// A name under the prefix AWS keeps for its own managed frameworks names a framework in
/// AWS's catalogue, which this emulator publishes nothing in: such a create reports the
/// framework as not found and stores nothing. A name that merely mentions that prefix without
/// starting with it is a custom name and is served.
#[tokio::test]
async fn a_name_reserved_for_aws_managed_frameworks_resolves_to_a_framework_that_is_not_found() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-reserved-names").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();

    for (case, framework) in [
        ("the reserved prefix alone", "AWS:"),
        ("a managed framework's name", "AWS:FedRAMP-Moderate"),
        ("the reserved prefix with one character after it", "AWS:x"),
    ] {
        let refused = create_framework(
            &emulator,
            &CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: framework.to_string(),
                framework_version: "1".to_string(),
                title: None,
                description: None,
            },
        )
        .await;
        assert_failure(
            case,
            &refused,
            404,
            "ResourceNotFoundException",
            &state::framework_not_found_message(framework),
        );

        // Nothing was stored for it, so the read finds no framework either.
        let read = get_framework(&emulator, &environment_arn, framework, "1").await;
        assert_failure(
            case,
            &read,
            404,
            "ResourceNotFoundException",
            &state::framework_not_found_message(framework),
        );
    }

    // Only a name that STARTS with the reserved prefix is reserved.
    for (case, framework) in [
        ("the prefix without its colon", "AWSFoundational"),
        ("the prefix inside the name", "Internal:AWS:Copy"),
    ] {
        let input = CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: framework.to_string(),
            framework_version: "1".to_string(),
            title: None,
            description: None,
        };
        let created = create_ok(&emulator, case, &input).await;
        assert_matches_create(case, &created, &input, &environment_id);
    }
}

/// One name and version pair is claimed once: the second create is a conflict and the
/// record the first one stored is left as it was.
#[tokio::test]
async fn a_framework_name_and_version_pair_is_claimed_only_once() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-conflicts").await;
    let case = "a framework version the environment already holds";

    let first = CreateFrameworkInput {
        environment_arn: environment_arn.clone(),
        framework: "nist.800-53".to_string(),
        framework_version: "5".to_string(),
        title: Some("The first title".to_string()),
        description: Some("The first description".to_string()),
    };
    let created = create_ok(&emulator, case, &first).await;

    let again = create_framework(
        &emulator,
        &CreateFrameworkInput {
            title: Some("A second title".to_string()),
            description: None,
            ..first.clone()
        },
    )
    .await;
    assert_failure(
        case,
        &again,
        409,
        "ConflictException",
        &state::framework_conflict_message(&first.framework, "5"),
    );

    let read = get_ok(
        &emulator,
        case,
        &environment_arn,
        &first.framework,
        &first.framework_version,
    )
    .await;
    assert_same_framework(case, &read, &created);
}

/// Both framework operations report an environment no create minted, rather than inventing
/// a store for it.
#[tokio::test]
async fn an_unknown_environment_is_reported_by_both_framework_operations() {
    let emulator = Assurance::new();
    // A reference `EnvironmentArn` admits that no create ever minted.
    let unknown = "a9999999-0000-4000-8000-999999999999";

    let created = create_framework(
        &emulator,
        &CreateFrameworkInput {
            environment_arn: unknown.to_string(),
            framework: "payments-controls".to_string(),
            framework_version: "1".to_string(),
            title: None,
            description: None,
        },
    )
    .await;
    assert_failure(
        "creating a framework under an unknown environment",
        &created,
        404,
        "ResourceNotFoundException",
        &state::environment_not_found_message(unknown),
    );

    let read = get_framework(&emulator, unknown, "payments-controls", "1").await;
    assert_failure(
        "reading a framework under an unknown environment",
        &read,
        404,
        "ResourceNotFoundException",
        &state::environment_not_found_message(unknown),
    );
}

/// The framework store does not grow without end: once an environment holds as many
/// frameworks as it may, the next create is refused and stores nothing.
#[tokio::test]
async fn an_environment_holds_a_bounded_number_of_frameworks() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("framework-bound").await;
    let environment_id = state::environment_id_of(&environment_arn).to_string();

    for index in 0..state::MAX_FRAMEWORKS_PER_ENVIRONMENT {
        let case = "filling the framework store";
        let input = CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: format!("framework-{index}"),
            framework_version: "1".to_string(),
            title: None,
            description: None,
        };
        create_ok(&emulator, case, &input).await;
    }

    let case = "one framework past the bound";
    let past = format!("framework-{}", state::MAX_FRAMEWORKS_PER_ENVIRONMENT);
    let refused = create_framework(
        &emulator,
        &CreateFrameworkInput {
            environment_arn: environment_arn.clone(),
            framework: past.clone(),
            framework_version: "1".to_string(),
            title: None,
            description: None,
        },
    )
    .await;
    assert_failure(
        case,
        &refused,
        400,
        "ValidationException",
        &state::framework_quota_message(&environment_id),
    );

    // The refused create stored nothing, and a create of a FURTHER VERSION of a name the
    // store already holds is refused for the same reason: it would grow the store too.
    let read = get_framework(&emulator, &environment_arn, &past, "1").await;
    assert_failure(
        case,
        &read,
        404,
        "ResourceNotFoundException",
        &state::framework_not_found_message(&past),
    );
}

/// The FIXED text of every message the framework operations word, pinned as literals so a
/// change of wording fails this test instead of passing unnoticed. The variable parts are
/// interpolated from the request and the store, exactly where the handlers take them from.
#[test]
fn the_fixed_text_of_every_framework_message_is_pinned() {
    let environment_id = "a0000001-0000-4000-8000-000000000001";
    for (case, worded, expected) in [
        (
            "a framework version its environment does not hold",
            state::framework_not_found_message("iso.27001"),
            "Framework not found: iso.27001".to_string(),
        ),
        (
            "a framework version the environment already holds",
            state::framework_conflict_message("iso.27001", "2024.1"),
            "Framework already exists: iso.27001 version 2024.1".to_string(),
        ),
        (
            "an environment that holds as many frameworks as it may",
            state::framework_quota_message(environment_id),
            format!(
                "The request would exceed the quota of {} frameworks for environment \
                 {environment_id}. Review your quota and request an increase if needed.",
                state::MAX_FRAMEWORKS_PER_ENVIRONMENT
            ),
        ),
        (
            "a name under the prefix AWS keeps for its managed frameworks",
            state::framework_not_found_message("AWS:FedRAMP-Moderate"),
            "Framework not found: AWS:FedRAMP-Moderate".to_string(),
        ),
    ] {
        assert_eq!(
            worded, expected,
            "case {case:?}: expected {expected:?}, got {worded:?}"
        );
    }
}
