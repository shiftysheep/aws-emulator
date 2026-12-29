// SPDX-License-Identifier: CC0-1.0

//! How this service ADDRESSES a control group it cannot find, and how it words the emptiness
//! precondition of a framework delete, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Two rules, each asserted over a table whose rows differ along what the rule generalises over
//! and each on the WHOLE message decoded from the error envelope, so prose around the template
//! fails here rather than passing as a substring match:
//!
//! * a refusal about a control group the addressed framework version does not hold names the
//!   group by the identity every request addresses one by — the framework name together with
//!   the group's own `controlId`, joined by a literal slash — so the message is the fixed text
//!   "Control group not found: " followed by `<framework>/<controlId>`, both halves taken from
//!   the request. The rows span the form of the framework name and of the identifier
//!   (`FrameworkName` admits `.`, `:` and `-`; `ControlID` admits `.`, `(`, `)` and `-`, from
//!   `smithy_query(query="shape",shape="FrameworkName,ControlID")`) and both operations that
//!   address a group this service holds none under: the read of the group itself, and the
//!   create of a leaf control that names it as the parent.
//! * the refusal of a delete of a PENDING framework version that is not empty is WHOLLY fixed
//!   text — it names the kind of child that blocks the delete and the remediation, and
//!   interpolates nothing from the request — so two deletes addressed at different framework
//!   names and versions are worded identically. The rows differ in the framework name, its
//!   version, and the number of control groups holding the delete back.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateControlGroupInput, CreateControlInput, CreateFrameworkInput, DeleteFrameworkInput,
    GetControlGroupInput, CREATE_CONTROL_GROUP_INPUT_SCHEMA, CREATE_CONTROL_INPUT_SCHEMA,
    CREATE_FRAMEWORK_INPUT_SCHEMA, DELETE_FRAMEWORK_INPUT_SCHEMA, GET_CONTROL_GROUP_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{Answer, Assurance};
use crate::resource_state_message_wording::assert_worded;

/// The error class a request naming a control group this service holds none under is answered
/// with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error class an unmet delete precondition is answered with.
const CONFLICT: &str = "ConflictException";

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

/// Create one control group within a framework version of `environment`.
async fn create_control_group(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
    control_id: &str,
) {
    let created = emulator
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
        .await;
    assert_eq!(
        created.status,
        200,
        "creating the control group {control_id:?} expected 200, got {} with body {}",
        created.status,
        created.render()
    );
}

/// Ask this service for one control group of one framework version.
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

/// Ask this service to create a leaf control inside the control group `parent` names.
async fn create_control(
    emulator: &Assurance,
    environment: &str,
    framework: &str,
    version: &str,
    parent: &str,
    control_id: &str,
) -> Answer {
    emulator
        .call(
            "CreateControl",
            CREATE_CONTROL_INPUT_SCHEMA,
            &CreateControlInput {
                environment_arn: environment.to_string(),
                framework: framework.to_string(),
                framework_version: version.to_string(),
                control_id: control_id.to_string(),
                parent_control_id: parent.to_string(),
                title: "Card data at rest is encrypted".to_string(),
                description: None,
                requirements: None,
                display_order: None,
                control_intents: None,
                workflow_type: None,
            },
        )
        .await
}

/// Ask this service to delete one framework version.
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

/// A READ of a control group the framework version does not hold names the group by
/// `<framework>/<controlId>`, both halves from the request, where a request that merely NAMES the
/// group as part of what it asks about reports the identifier it named alone.
#[tokio::test]
async fn a_control_group_that_is_not_found_is_named_by_its_framework_and_identifier() {
    let emulator = Assurance::new();

    // (case, the framework name, its version, the identifier nobody created under it)
    for (index, (case, framework, version, control_id)) in [
        (
            "a plain framework name and a dotted identifier",
            "payments-controls",
            "2024.1",
            "A.1",
        ),
        (
            "a dotted framework name and a parenthesised identifier",
            "iso.27001",
            "2024.1",
            "A.1(a)",
        ),
        (
            "a colon-qualified framework name and a hyphenated identifier",
            "acme:internal-baseline",
            "v2",
            "GRP-B",
        ),
        (
            "single-character halves on both sides of the slash",
            "F",
            "1",
            "G",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let environment = emulator.environment(&format!("missing-group-{index}")).await;
        create_framework(&emulator, &environment, framework, version).await;
        let expected = format!("Control group not found: {framework}/{control_id}");
        assert_eq!(
            state::control_group_not_found_message(framework, control_id),
            expected,
            "case {case:?}: expected the message {expected:?}, got {:?}",
            state::control_group_not_found_message(framework, control_id)
        );

        // The read that addresses the group itself.
        assert_worded(
            case,
            &get_control_group(&emulator, &environment, framework, version, control_id).await,
            404,
            NOT_FOUND,
            &expected,
        );

        // The create that NAMES the same group as the parent of a leaf control: the group is the
        // resource that is missing, and the create named it by its identifier alone, so that
        // identifier is what the message reports.
        let named = format!("Control group not found: {control_id}");
        assert_eq!(
            state::named_control_group_not_found_message(control_id),
            named,
            "case {case:?}: expected the message {named:?}, got {:?}",
            state::named_control_group_not_found_message(control_id)
        );
        assert_worded(
            case,
            &create_control(
                &emulator,
                &environment,
                framework,
                version,
                control_id,
                "LEAF-1",
            )
            .await,
            404,
            NOT_FOUND,
            &named,
        );

        // A group the framework version DOES hold is not reported as missing, so the refusal
        // is about the identifier the request named rather than about every identifier.
        create_control_group(&emulator, &environment, framework, version, "HELD-1").await;
        let held = get_control_group(&emulator, &environment, framework, version, "HELD-1").await;
        assert_eq!(
            held.status,
            200,
            "case {case:?}: expected the held group to be read back, got {} with body {}",
            held.status,
            held.render()
        );
    }
}

/// The non-empty-framework conflict is fixed text: the same sentence whatever framework name,
/// version or number of groups the request addressed.
#[tokio::test]
async fn the_non_empty_framework_conflict_interpolates_nothing_from_the_request() {
    let emulator = Assurance::new();
    let expected =
        "Framework contains control groups. Delete all control groups before deleting the \
         framework.";
    assert_eq!(
        state::framework_not_empty_message(),
        expected,
        "the pinned fixed text: expected {expected:?}, got {:?}",
        state::framework_not_empty_message()
    );

    // (case, the framework name, its version, the groups holding the delete back)
    for (index, (case, framework, version, groups)) in [
        (
            "one group in a plainly named framework version",
            "payments-controls",
            "2024.1",
            vec!["PAY-1"],
        ),
        (
            "two groups in a dotted framework name at another version",
            "iso.27001",
            "2025.07",
            vec!["A.1", "A.2"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let environment = emulator.environment(&format!("non-empty-{index}")).await;
        create_framework(&emulator, &environment, framework, version).await;
        for group in &groups {
            create_control_group(&emulator, &environment, framework, version, group).await;
        }

        let refused = delete_framework(&emulator, &environment, framework, version).await;
        assert_worded(case, &refused, 409, CONFLICT, expected);
        assert!(
            !refused.mentions(framework) && !refused.mentions(version),
            "case {case:?}: expected no value from the request in the refusal, got {}",
            refused.render()
        );

        // The refused delete removed nothing: the groups that blocked it are still read back.
        for group in &groups {
            let read = get_control_group(&emulator, &environment, framework, version, group).await;
            assert_eq!(
                read.status,
                200,
                "case {case:?}: expected the group {group:?} to survive the refused delete, got \
                 {} with body {}",
                read.status,
                read.render()
            );
        }
    }
}
