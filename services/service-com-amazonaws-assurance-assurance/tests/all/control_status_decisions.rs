// SPDX-License-Identifier: CC0-1.0

//! The not-applicable DECISIONS a project declares on a control and on its requirements, end to
//! end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: a decision is read back through
//! `GetControlStatus` rather than from what the declaration answered.
//!
//! The rules these cases pin:
//!
//! * a decision declared with `NOT_APPLICABLE` is held under the project it was declared for and
//!   reported by a later read, with the reason it carried, the principal that declared it and
//!   the instant it was declared;
//! * declaring it again replaces the reason and the instant on the one record rather than
//!   adding a second, and `NONE` removes only the record the request addressed — the decisions
//!   on a control's individual requirements stay in place when the control's own is removed;
//! * the effective status combines those decisions: a control declared not applicable, or one
//!   every requirement of which is, is `NOT_APPLICABLE`, and a control no assessment has
//!   produced an outcome for is `NOT_ASSESSED` with each applicable requirement
//!   `unable_to_assess`;
//! * a declaration that carries no reason, a reason that is nothing but whitespace, or a reason
//!   where the decision removes one is refused, and so is a requirement that is not the
//!   control's — each leaves the decision the project already held exactly as it was;
//! * an environment, a project, a framework version or a control nothing created is reported as
//!   not found, and a framework version the project does not enable is refused.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateControlGroupInput, CreateControlInput, CreateFrameworkInput, CreateProjectInput,
    EnableFrameworkInput, GetControlStatusInput, GetControlStatusOutput, PublishFrameworkInput,
    PutControlStatusOverrideInput, PutControlStatusOverrideOutput, Requirement, RequirementStatus,
    CREATE_CONTROL_GROUP_INPUT_SCHEMA, CREATE_CONTROL_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA,
    CREATE_PROJECT_INPUT_SCHEMA, ENABLE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_STATUS_INPUT_SCHEMA,
    PUBLISH_FRAMEWORK_INPUT_SCHEMA, PUT_CONTROL_STATUS_OVERRIDE_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The project every case declares its decisions for.
const PROJECT: &str = "payments-prod";

/// The framework version every case works under.
const FRAMEWORK: &str = "payments-controls";

/// That framework's version.
const VERSION: &str = "2024.1";

/// The control group the control hangs off.
const GROUP_ID: &str = "PAY-1";

/// The leaf control every decision in this suite is about.
const CONTROL_ID: &str = "PAY-1.1";

/// The identifiers of that control's two requirements, as this service ISSUES them — a
/// requirement is addressed within its control, so the identifier is the control's own followed by
/// the requirement's sequence number (`state::issued_requirement_id`).
const REQUIREMENTS: [&str; 2] = ["PAY-1.1-R1", "PAY-1.1-R2"];

/// The reason the first declaration of a case carries.
const REASON: &str = "card data is handled by the processor";

/// The error class a refused request is answered with.
const VALIDATION: &str = "ValidationException";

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

/// One environment with [`PROJECT`] created under it and [`FRAMEWORK`] at [`VERSION`] published
/// and enabled for that project, holding [`CONTROL_ID`] with its two requirements — the state
/// every case starts from. Answers the environment's ARN.
async fn governed_project(emulator: &Assurance, case: &str) -> String {
    let environment_arn = emulator.environment(&format!("assurance-{case}")).await;
    let created = emulator
        .call(
            "CreateProject",
            CREATE_PROJECT_INPUT_SCHEMA,
            &CreateProjectInput {
                environment_arn: environment_arn.clone(),
                project: PROJECT.to_string(),
                resource_filters: None,
            },
        )
        .await;
    assert_served(case, "the project", &created);

    let framework = emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                title: None,
                description: None,
            },
        )
        .await;
    assert_served(case, "the framework", &framework);

    let group = emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: GROUP_ID.to_string(),
                title: "Payments".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await;
    assert_served(case, "the control group", &group);

    let control = emulator
        .call(
            "CreateControl",
            CREATE_CONTROL_INPUT_SCHEMA,
            &CreateControlInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: CONTROL_ID.to_string(),
                parent_control_id: GROUP_ID.to_string(),
                title: "Card data at rest is encrypted".to_string(),
                description: None,
                requirements: Some(
                    REQUIREMENTS
                        .iter()
                        .map(|id| Requirement {
                            id: (*id).to_string(),
                            description: format!("what {id} checks"),
                        })
                        .collect(),
                ),
                display_order: None,
                control_intents: None,
                workflow_type: None,
            },
        )
        .await;
    assert_served(case, "the control", &control);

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
    assert_served(case, "the publish", &published);

    let enabled = emulator
        .call(
            "EnableFramework",
            ENABLE_FRAMEWORK_INPUT_SCHEMA,
            &EnableFrameworkInput {
                environment_arn: environment_arn.clone(),
                framework: FRAMEWORK.to_string(),
                project: PROJECT.to_string(),
                framework_version: Some(VERSION.to_string()),
                assessment_mode: None,
            },
        )
        .await;
    assert_served(case, "the enable", &enabled);

    environment_arn
}

/// One declaration, as a case addresses it: at the control itself when `requirement` is `None`,
/// at that requirement of it otherwise.
fn declaration(
    environment: &str,
    requirement: Option<&str>,
    decision: &str,
    justification: Option<&str>,
) -> PutControlStatusOverrideInput {
    PutControlStatusOverrideInput {
        environment_arn: environment.to_string(),
        project: PROJECT.to_string(),
        framework: FRAMEWORK.to_string(),
        framework_version: VERSION.to_string(),
        control_id: CONTROL_ID.to_string(),
        requirement_id: requirement.map(str::to_string),
        r#type: decision.to_string(),
        justification: justification.map(str::to_string),
    }
}

/// Ask this service to declare or remove one decision.
async fn declare(emulator: &Assurance, input: &PutControlStatusOverrideInput) -> Answer {
    emulator
        .call(
            "PutControlStatusOverride",
            PUT_CONTROL_STATUS_OVERRIDE_INPUT_SCHEMA,
            input,
        )
        .await
}

/// A declaration that was served, with the decision it reports.
async fn declare_ok(
    emulator: &Assurance,
    case: &str,
    input: &PutControlStatusOverrideInput,
) -> PutControlStatusOverrideOutput {
    let answered = declare(emulator, input).await;
    assert_served(case, "the declaration", &answered);
    answered.decode::<PutControlStatusOverrideOutput>(case)
}

/// Read the control's effective status in [`PROJECT`] back.
async fn get_control_status(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "GetControlStatus",
            GET_CONTROL_STATUS_INPUT_SCHEMA,
            &GetControlStatusInput {
                environment_arn: environment.to_string(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: VERSION.to_string(),
                control_id: CONTROL_ID.to_string(),
            },
        )
        .await
}

/// That read, served, as the status it reports.
async fn status_ok(emulator: &Assurance, case: &str, environment: &str) -> GetControlStatusOutput {
    let answered = get_control_status(emulator, environment).await;
    assert_served(case, "the status read", &answered);
    answered.decode::<GetControlStatusOutput>(case)
}

/// The reported status of one requirement of the control, by id.
fn requirement_status<'a>(
    case: &str,
    status: &'a GetControlStatusOutput,
    requirement_id: &str,
) -> &'a RequirementStatus {
    status
        .requirement_statuses
        .iter()
        .find(|reported| reported.requirement_id == requirement_id)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a status for {requirement_id}, got {:?}",
                status.requirement_statuses
            )
        })
}

/// RULE: the effective status of a control combines the decisions the project holds on it and on
/// its requirements — a control declared not applicable, or one every requirement of which is, is
/// NOT_APPLICABLE, and every requirement that still applies cannot be assessed because no
/// assessment has produced an outcome for it.
///
/// The rows span what the rule generalises over: where the decisions were declared (the control,
/// one requirement of several, every requirement, nowhere) and how many of the control's
/// requirements each combination leaves applicable.
#[tokio::test]
async fn the_status_a_read_reports_follows_the_decisions_the_project_holds() {
    /// One case: its name, the targets declared not applicable (`None` being the control
    /// itself), the effective status, and the applicable and excluded requirement counts.
    type Case = (
        &'static str,
        Vec<Option<&'static str>>,
        &'static str,
        i32,
        i32,
    );

    let rows: Vec<Case> = vec![
        ("no-decision", Vec::new(), "NOT_ASSESSED", 2, 0),
        ("on-the-control", vec![None], "NOT_APPLICABLE", 0, 2),
        (
            "on-one-requirement",
            vec![Some(REQUIREMENTS[0])],
            "NOT_ASSESSED",
            1,
            1,
        ),
        (
            "on-every-requirement",
            vec![Some(REQUIREMENTS[0]), Some(REQUIREMENTS[1])],
            "NOT_APPLICABLE",
            0,
            2,
        ),
    ];

    for (case, targets, expected_status, applicable, excluded) in rows {
        let emulator = Assurance::new();
        let environment = governed_project(&emulator, case).await;
        for target in &targets {
            declare_ok(
                &emulator,
                case,
                &declaration(&environment, *target, "NOT_APPLICABLE", Some(REASON)),
            )
            .await;
        }

        let status = status_ok(&emulator, case, &environment).await;
        assert_eq!(
            (
                status.status.as_str(),
                status.applicable_requirement_count,
                status.excluded_requirement_count
            ),
            (expected_status, applicable, excluded),
            "case {case:?}: expected {expected_status} with {applicable} applicable and \
             {excluded} excluded, got {status:?}"
        );
        assert_eq!(
            status.control_id, CONTROL_ID,
            "case {case:?}: expected the control the request named, got {status:?}"
        );
        assert_eq!(
            status.control_group_id.as_deref(),
            Some(GROUP_ID),
            "case {case:?}: expected the group the control was created inside, got {status:?}"
        );
        // Nothing has assessed this control, so there is no percentage, no assessment and no
        // instant to report for one.
        assert_eq!(
            (
                status.outcome_percentage,
                status.last_assessment_id.as_deref(),
                status.last_assessment_status.as_deref()
            ),
            (None, None, None),
            "case {case:?}: expected no assessment reported, got {status:?}"
        );

        // The control reports its own decision only, and each requirement the one declared
        // directly on it.
        assert_eq!(
            status.status_override.is_some(),
            targets.contains(&None),
            "case {case:?}: expected the control's own decision reported only when declared, got \
             {:?}",
            status.status_override
        );
        for requirement_id in REQUIREMENTS {
            let reported = requirement_status(case, &status, requirement_id);
            let declared_on_it = targets.contains(&Some(requirement_id));
            let not_applicable = declared_on_it || targets.contains(&None);
            assert_eq!(
                (
                    reported.status.as_str(),
                    reported.status_override.is_some(),
                    reported.description.as_str()
                ),
                (
                    if not_applicable {
                        "not_applicable"
                    } else {
                        "unable_to_assess"
                    },
                    declared_on_it,
                    format!("what {requirement_id} checks").as_str()
                ),
                "case {case:?}: unexpected status for {requirement_id}, got {reported:?}"
            );
        }
    }
}

/// RULE: a declaration carries the reason it was made for, the principal that made it and the
/// instant it was made, and declaring the same decision again replaces all three on the one
/// record the control or requirement holds rather than adding a second.
///
/// The rows span what the rule generalises over: whether the decision is declared on the control
/// or on one of its requirements.
#[tokio::test]
async fn redeclaring_a_decision_replaces_its_reason_and_its_time() {
    let rows: Vec<(&str, Option<&str>)> = vec![
        ("redeclared-on-the-control", None),
        ("redeclared-on-a-requirement", Some(REQUIREMENTS[0])),
    ];

    for (case, target) in rows {
        let emulator = Assurance::new();
        let environment = governed_project(&emulator, case).await;

        let first = declare_ok(
            &emulator,
            case,
            &declaration(&environment, target, "NOT_APPLICABLE", Some(REASON)),
        )
        .await
        .status_override
        .unwrap_or_else(|| panic!("case {case:?}: expected the declared decision reported back"));
        assert_eq!(
            (
                first.r#type.as_str(),
                first.justification.as_str(),
                first.declared_by.as_str()
            ),
            (
                "NOT_APPLICABLE",
                REASON,
                ::service_common::caller_principal::ambient_user_arn().as_str()
            ),
            "case {case:?}: expected the decision the request declared, got {first:?}"
        );

        let replaced = "the processor is out of scope for this project";
        let second = declare_ok(
            &emulator,
            case,
            &declaration(&environment, target, "NOT_APPLICABLE", Some(replaced)),
        )
        .await
        .status_override
        .unwrap_or_else(|| panic!("case {case:?}: expected the redeclared decision reported back"));
        assert_eq!(
            second.justification, replaced,
            "case {case:?}: expected the new reason to replace the first, got {second:?}"
        );
        assert!(
            second.declared_at.secs() >= first.declared_at.secs(),
            "case {case:?}: expected the instant to be updated, got {:?} after {:?}",
            second.declared_at,
            first.declared_at
        );

        // And the project holds ONE decision for that target, carrying what the second
        // declaration said.
        let status = status_ok(&emulator, case, &environment).await;
        let held = match target {
            Some(requirement_id) => requirement_status(case, &status, requirement_id)
                .status_override
                .clone(),
            None => status.status_override.clone(),
        };
        assert_eq!(
            held.as_ref().map(|decision| decision.justification.as_str()),
            Some(replaced),
            "case {case:?}: expected the read to report the replaced reason, got {held:?}"
        );
    }
}

/// RULE: `NONE` removes the decision on the control or requirement the request addressed and
/// nothing else — the decisions on a control's individual requirements stay in place when the
/// control's own is removed — and the call reports no decision, because none now applies.
#[tokio::test]
async fn removing_a_decision_leaves_every_other_decision_in_place() {
    let case = "removal";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case).await;

    declare_ok(
        &emulator,
        case,
        &declaration(&environment, None, "NOT_APPLICABLE", Some(REASON)),
    )
    .await;
    declare_ok(
        &emulator,
        case,
        &declaration(
            &environment,
            Some(REQUIREMENTS[0]),
            "NOT_APPLICABLE",
            Some(REASON),
        ),
    )
    .await;

    let removed = declare_ok(
        &emulator,
        case,
        &declaration(&environment, None, "NONE", None),
    )
    .await;
    assert!(
        removed.status_override.is_none(),
        "case {case:?}: expected no decision reported for a removal, got {removed:?}"
    );

    let status = status_ok(&emulator, case, &environment).await;
    assert!(
        status.status_override.is_none(),
        "case {case:?}: expected the control's decision gone, got {:?}",
        status.status_override
    );
    let kept = requirement_status(case, &status, REQUIREMENTS[0]);
    assert_eq!(
        kept.status_override
            .as_ref()
            .map(|decision| decision.justification.as_str()),
        Some(REASON),
        "case {case:?}: expected the requirement's own decision kept, got {kept:?}"
    );
    // One requirement stays excluded, so the control is assessed again rather than being not
    // applicable.
    assert_eq!(
        (
            status.status.as_str(),
            status.applicable_requirement_count,
            status.excluded_requirement_count
        ),
        ("NOT_ASSESSED", 1, 1),
        "case {case:?}: expected the status to follow the one decision left, got {status:?}"
    );

    // And removing the requirement's decision leaves the control applicable again.
    declare_ok(
        &emulator,
        case,
        &declaration(&environment, Some(REQUIREMENTS[0]), "NONE", None),
    )
    .await;
    let status = status_ok(&emulator, case, &environment).await;
    assert_eq!(
        (
            status.status.as_str(),
            status.applicable_requirement_count,
            status.excluded_requirement_count,
            status.status_override.is_some()
        ),
        ("NOT_ASSESSED", 2, 0, false),
        "case {case:?}: expected no decision left at all, got {status:?}"
    );
}

/// RULE: a declaration is refused when the reason it carries does not match the decision it
/// declares — absent or nothing but whitespace for `NOT_APPLICABLE`, present for `NONE` — or
/// when the requirement it names is not one of the control's; a refused declaration stores
/// nothing, so the decision the project already held is still the one a read reports.
///
/// The rows span what the rule generalises over: which half of the reason rule was broken, which
/// whitespace a blank reason is made of and how much of it, where the decision was addressed, and
/// a requirement the control does not hold. A declaration that carries no reason at all and one
/// that carries only whitespace break the SAME requirement, so both expect the one sentence that
/// states it.
#[tokio::test]
async fn a_refused_declaration_keeps_the_decision_the_project_held() {
    /// One case: its name, the declaration as the request carries it, and the message it is
    /// refused with.
    type Case = (
        &'static str,
        Option<&'static str>,
        &'static str,
        Option<String>,
        String,
    );

    let rows: Vec<Case> = vec![
        (
            "no-reason-at-all",
            None,
            "NOT_APPLICABLE",
            None,
            state::control_decisions::justification_required_message(),
        ),
        (
            "no-reason-at-all-on-a-requirement",
            Some(REQUIREMENTS[0]),
            "NOT_APPLICABLE",
            None,
            state::control_decisions::justification_required_message(),
        ),
        (
            "one-space",
            None,
            "NOT_APPLICABLE",
            Some(" ".to_string()),
            state::control_decisions::justification_required_message(),
        ),
        (
            "a-tab",
            None,
            "NOT_APPLICABLE",
            Some("\t".to_string()),
            state::control_decisions::justification_required_message(),
        ),
        (
            "a-newline-on-a-requirement",
            Some(REQUIREMENTS[1]),
            "NOT_APPLICABLE",
            Some("\n".to_string()),
            state::control_decisions::justification_required_message(),
        ),
        (
            "mixed-whitespace",
            None,
            "NOT_APPLICABLE",
            Some(" \t \n ".to_string()),
            state::control_decisions::justification_required_message(),
        ),
        // Whitespace the request spells with characters outside ASCII — a no-break space and an
        // ideographic space — is whitespace all the same, and so is a reason made of as much of
        // it as the member's modelled `@length` max allows: the refusal does not vary with what
        // the request carried.
        (
            "a-no-break-space",
            None,
            "NOT_APPLICABLE",
            Some("\u{a0}\u{3000}".to_string()),
            state::control_decisions::justification_required_message(),
        ),
        (
            "whitespace-at-the-maximum-length",
            None,
            "NOT_APPLICABLE",
            Some(" ".repeat(state::control_decisions::JUSTIFICATION_LENGTH.1)),
            state::control_decisions::justification_required_message(),
        ),
        (
            "a-reason-with-a-removal",
            None,
            "NONE",
            Some(REASON.to_string()),
            state::control_decisions::justification_not_allowed_message(),
        ),
        (
            "a-reason-with-a-removal-on-a-requirement",
            Some(REQUIREMENTS[0]),
            "NONE",
            Some(REASON.to_string()),
            state::control_decisions::justification_not_allowed_message(),
        ),
        (
            "a-requirement-of-another-control",
            Some("REQ-404"),
            "NOT_APPLICABLE",
            Some(REASON.to_string()),
            state::control_decisions::requirement_not_in_control_message("REQ-404", CONTROL_ID),
        ),
    ];

    for (case, target, decision, justification, message) in rows {
        let emulator = Assurance::new();
        let environment = governed_project(&emulator, case).await;
        // The decision the project already holds, which a refused declaration may not disturb.
        declare_ok(
            &emulator,
            case,
            &declaration(&environment, None, "NOT_APPLICABLE", Some(REASON)),
        )
        .await;

        let refused = declare(
            &emulator,
            &declaration(&environment, target, decision, justification.as_deref()),
        )
        .await;
        assert_failure(case, &refused, 400, VALIDATION, &message);

        let status = status_ok(&emulator, case, &environment).await;
        assert_eq!(
            status
                .status_override
                .as_ref()
                .map(|held| held.justification.as_str()),
            Some(REASON),
            "case {case:?}: expected the decision already held to be kept, got {status:?}"
        );
        for requirement_id in REQUIREMENTS {
            let reported = requirement_status(case, &status, requirement_id);
            assert!(
                reported.status_override.is_none(),
                "case {case:?}: expected no decision on {requirement_id}, got {reported:?}"
            );
        }
    }
}

/// RULE: each refusal states the rule the member is held to, as a sentence of its own, with the
/// values the request carried taken from the request — pinned as literals here, so a change of
/// wording is visible rather than only being compared against itself. The refusals of the reason
/// a decision carries name the DECISION the rule belongs to and the bound the member is modelled
/// with, and carry nothing of the request, because the reason is sensitive.
#[test]
fn each_refusal_states_its_own_rule() {
    let rows = [
        (
            "a reason the decision requires, missing or whitespace alone",
            state::control_decisions::justification_required_message(),
            "A NOT_APPLICABLE override requires a justification of 1 to 1024 characters",
        ),
        (
            "a reason sent with a removal",
            state::control_decisions::justification_not_allowed_message(),
            "A NONE override must not include a justification",
        ),
        (
            "a requirement the control does not hold",
            state::control_decisions::requirement_not_in_control_message("REQ-404", CONTROL_ID),
            "Requirement REQ-404 does not belong to control PAY-1.1",
        ),
        (
            "a framework version the project does not enable",
            state::control_decisions::framework_not_enabled_message(FRAMEWORK, VERSION, PROJECT),
            "Framework payments-controls version 2024.1 is not enabled in project payments-prod. \
             Enable it before declaring a decision on its controls.",
        ),
    ];

    for (case, stated, expected) in rows {
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: a decision is about a control of a framework version enabled in a project of an
/// environment, so a request naming one of those that does not exist is reported as not found,
/// and one naming a framework version the project does not enable is refused.
///
/// The rows span what the rule generalises over: which owner the request got wrong, and whether
/// the owner is missing (not found) or merely not enabled (a refusal).
#[tokio::test]
async fn a_declaration_addressed_at_a_missing_owner_is_reported_as_such() {
    let case = "owners";
    let emulator = Assurance::new();
    let environment = governed_project(&emulator, case).await;

    // (case, the declaration, the status, the error class, the message)
    let rows: Vec<(&str, PutControlStatusOverrideInput, u16, &str, String)> = vec![
        (
            "an environment nothing created",
            PutControlStatusOverrideInput {
                environment_arn: "no-such-environment".to_string(),
                ..declaration(&environment, None, "NOT_APPLICABLE", Some(REASON))
            },
            404,
            NOT_FOUND,
            state::environment_not_found_message("no-such-environment"),
        ),
        (
            "a project nothing created",
            PutControlStatusOverrideInput {
                project: "no-such-project".to_string(),
                ..declaration(&environment, None, "NOT_APPLICABLE", Some(REASON))
            },
            404,
            NOT_FOUND,
            state::project_not_found_message("no-such-project"),
        ),
        (
            "a framework version nothing created",
            PutControlStatusOverrideInput {
                framework_version: "2099.1".to_string(),
                ..declaration(&environment, None, "NOT_APPLICABLE", Some(REASON))
            },
            404,
            NOT_FOUND,
            state::framework_version_not_found_message(FRAMEWORK, "2099.1"),
        ),
        (
            "a control the framework version does not hold",
            PutControlStatusOverrideInput {
                control_id: "PAY-9.9".to_string(),
                ..declaration(&environment, None, "NOT_APPLICABLE", Some(REASON))
            },
            404,
            NOT_FOUND,
            state::control_not_found_message(FRAMEWORK, "PAY-9.9"),
        ),
    ];

    for (case, input, status, class, message) in rows {
        let refused = declare(&emulator, &input).await;
        assert_failure(case, &refused, status, class, &message);
    }

    // A framework version that exists but is not enabled in the project: the decision applies
    // only to a version the project assesses against.
    let other_version = "2025.1";
    let created = emulator
        .call(
            "CreateFramework",
            CREATE_FRAMEWORK_INPUT_SCHEMA,
            &CreateFrameworkInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: other_version.to_string(),
                title: None,
                description: None,
            },
        )
        .await;
    assert_served(case, "the sibling framework version", &created);
    let group = emulator
        .call(
            "CreateControlGroup",
            CREATE_CONTROL_GROUP_INPUT_SCHEMA,
            &CreateControlGroupInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: other_version.to_string(),
                control_id: GROUP_ID.to_string(),
                title: "Payments".to_string(),
                description: None,
                display_order: None,
            },
        )
        .await;
    assert_served(case, "the sibling group", &group);
    let control = emulator
        .call(
            "CreateControl",
            CREATE_CONTROL_INPUT_SCHEMA,
            &CreateControlInput {
                environment_arn: environment.clone(),
                framework: FRAMEWORK.to_string(),
                framework_version: other_version.to_string(),
                control_id: CONTROL_ID.to_string(),
                parent_control_id: GROUP_ID.to_string(),
                title: "Card data at rest is encrypted".to_string(),
                description: None,
                requirements: None,
                display_order: None,
                control_intents: None,
                workflow_type: None,
            },
        )
        .await;
    assert_served(case, "the sibling control", &control);

    let not_enabled = declare(
        &emulator,
        &PutControlStatusOverrideInput {
            framework_version: other_version.to_string(),
            ..declaration(&environment, None, "NOT_APPLICABLE", Some(REASON))
        },
    )
    .await;
    assert_failure(
        "a framework version the project does not enable",
        &not_enabled,
        400,
        VALIDATION,
        &state::control_decisions::framework_not_enabled_message(FRAMEWORK, other_version, PROJECT),
    );

    // And the read of that version's control is refused the same way, so neither call reports a
    // status for a version the project does not assess against.
    let read = emulator
        .call(
            "GetControlStatus",
            GET_CONTROL_STATUS_INPUT_SCHEMA,
            &GetControlStatusInput {
                environment_arn: environment.clone(),
                project: PROJECT.to_string(),
                framework: FRAMEWORK.to_string(),
                framework_version: other_version.to_string(),
                control_id: CONTROL_ID.to_string(),
            },
        )
        .await;
    assert_failure(
        "reading a framework version the project does not enable",
        &read,
        400,
        VALIDATION,
        &state::control_decisions::framework_not_enabled_message(FRAMEWORK, other_version, PROJECT),
    );
}
