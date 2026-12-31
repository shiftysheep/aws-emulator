// SPDX-License-Identifier: CC0-1.0

//! Which operations of this service the plan-not-found sentence written once in `state`
//! governs.
//!
//! THE RULE UNDER TEST: the set an operation belongs to is decided by the model, not by a
//! reading of the code — every operation whose input carries a member targeting `PlanArn`
//! resolves that ARN to a stored plan before anything else it is asked for, and an ARN
//! this emulator holds no plan under is refused by every one of them with the modelled
//! `ResourceNotFoundException` and this service's one plan-not-found sentence, built from
//! the ARN the request carried. `state::PLAN_ADDRESSED_OPERATIONS` is that set written
//! down once, and it is checked here against the shipped model — anything the model gives
//! a plan ARN and the set omits is an operation a change to the sentence would silently
//! reach.
//!
//! Only the status differs between them: the READS of a plan
//! (`state::PLAN_READ_OPERATIONS`) answer it at `state::PLAN_READ_NOT_FOUND_STATUS`, and
//! every other operation of the set at the one `ResourceNotFoundException`'s `@httpError`
//! names ([`crate::in_region_unresolvable_plan`] is the suite about the Region-scoped
//! reads, and [`crate::plan_read_not_found_status`] the one about that split).
//!
//! The cases span the set: every operation the model addresses by plan ARN, each over a
//! table of ARNs no plan is stored under whose rows differ along WHY the ARN resolves to
//! nothing — the plan name's length, the account, the partition, and a plan that was
//! created and deleted — with the member the ARN travels in taken from the model rather
//! than typed in here. A stored plan is driven through the same set as the control, so a
//! case cannot pass by refusing everything.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;

use crate::switch_support::{
    create_plan, error_code, error_message, plan_request, plan_with_steps, role_arn,
    unperformable_step, workflow_of, Emulator, ACCOUNT, REGION,
};

/// The Smithy model this crate is generated from — the authority on which operations take
/// a plan ARN. Carried into the test binary at compile time, so nothing here reads the
/// host at run time and the suite cannot miss the model it is checking against.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json");

/// The shape a member must target for its operation to address a plan.
const PLAN_ARN_SHAPE: &str = "com.amazonaws.arcregionswitch#PlanArn";

/// The status `ResourceNotFoundException`'s `@httpError` names
/// (`smithy_query(query="shape", shape="ResourceNotFoundException", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// which every plan-addressed operation that is not a READ of the plan answers the refusal
/// at.
const MODELLED_NOT_FOUND_STATUS: u16 = 404;

/// The status the READS of a plan answer the refusal at.
const READ_NOT_FOUND_STATUS: u16 = state::PLAN_READ_NOT_FOUND_STATUS;

/// The Regions every plan this suite creates covers; the first is the Region the requests
/// are scoped to.
const REGIONS: [&str; 2] = [REGION, "us-west-2"];

/// Every operation the shipped model gives an input member targeting `PlanArn`, mapped to
/// the name of that member — read out of the model, so the test's idea of which
/// operations address a plan is the model's.
fn plan_addressed_in_model() -> BTreeMap<String, String> {
    let model: Value = serde_json::from_str(MODEL).expect("the Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the Smithy model declares shapes");
    let mut addressed = BTreeMap::new();
    for (shape_id, shape) in shapes {
        if shape["type"] != json!("operation") {
            continue;
        }
        let operation = shape_id.rsplit('#').next().unwrap_or(shape_id).to_string();
        let input = shape["input"]["target"]
            .as_str()
            .unwrap_or_else(|| panic!("case {operation:?}: the operation names an input shape"));
        let members = shapes[input]["members"]
            .as_object()
            .unwrap_or_else(|| panic!("case {operation:?}: {input} declares members"));
        let mut plan_arn_members = members
            .iter()
            .filter(|(_, member)| member["target"] == json!(PLAN_ARN_SHAPE))
            .map(|(name, _)| name.clone());
        if let Some(member) = plan_arn_members.next() {
            let others: Vec<String> = plan_arn_members.collect();
            assert!(
                others.is_empty(),
                "case {operation:?}: expected one member targeting {PLAN_ARN_SHAPE}, got \
                 {member:?} and {others:?}"
            );
            addressed.insert(operation, member);
        }
    }
    addressed
}

/// One operation of the census, with what its request carries BESIDE the plan ARN.
struct Addressed {
    operation: &'static str,
    /// The remaining `@required` members of its input shape, from that shape's own
    /// definition.
    extra: fn() -> Value,
    /// The status this operation answers the refusal with.
    status: u16,
}

/// An `executionId` of the documented `<region>/<id>` form that nothing started: the
/// operations addressed at an execution carry one beside the plan ARN, and the plan is
/// resolved first, so which id it is cannot matter.
fn absent_execution_id() -> String {
    format!("{REGION}/0123456789abcdef")
}

/// Every operation of the census, with the rest of its required members: `executionId`
/// for the six addressed at an execution by the `(planArn, executionId)` pair, plus
/// `stepName`/`approval` for `ApprovePlanExecutionStep`, `action` for
/// `UpdatePlanExecution`, `comment`/`stepName`/`actionToTake` for
/// `UpdatePlanExecutionStep`, `targetRegion`/`action` for `StartPlanExecution`, `tags`
/// for `TagResource`, `resourceTagKeys` for `UntagResource` and
/// `workflows`/`executionRole` for `UpdatePlan`.
///
/// The READS of a plan answer the refusal at [`READ_NOT_FOUND_STATUS`]; every other
/// operation answers it at the status the error shape's `@httpError` names.
fn census_requests() -> Vec<Addressed> {
    vec![
        Addressed {
            operation: "ApprovePlanExecutionStep",
            extra: || {
                json!({
                    "executionId": absent_execution_id(),
                    "stepName": "Approve",
                    "approval": "approve",
                })
            },
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "CancelPlanExecution",
            extra: || json!({"executionId": absent_execution_id()}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "DeletePlan",
            extra: || json!({}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "GetPlan",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "GetPlanEvaluationStatus",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "GetPlanExecution",
            extra: || json!({"executionId": absent_execution_id()}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "GetPlanInRegion",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "ListPlanExecutionEvents",
            extra: || json!({"executionId": absent_execution_id()}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "ListPlanExecutions",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "ListRoute53HealthChecks",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "ListRoute53HealthChecksInRegion",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "ListTagsForResource",
            extra: || json!({}),
            status: READ_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "StartPlanExecution",
            extra: || json!({"targetRegion": REGION, "action": "activate"}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "TagResource",
            extra: || json!({"tags": {"owner": "payments"}}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "UntagResource",
            extra: || json!({"resourceTagKeys": ["owner"]}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "UpdatePlan",
            extra: || {
                json!({
                    "workflows": [workflow_of("activate", vec![unperformable_step("shift")])],
                    "executionRole": role_arn("ArcRegionSwitchRole"),
                })
            },
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "UpdatePlanExecution",
            extra: || json!({"executionId": absent_execution_id(), "action": "pause"}),
            status: MODELLED_NOT_FOUND_STATUS,
        },
        Addressed {
            operation: "UpdatePlanExecutionStep",
            extra: || {
                json!({
                    "executionId": absent_execution_id(),
                    "comment": "runbook",
                    "stepName": "Approve",
                    "actionToTake": "skip",
                })
            },
            status: MODELLED_NOT_FOUND_STATUS,
        },
    ]
}

/// The request `operation` takes for one plan ARN: its other required members, plus the
/// ARN in the member the MODEL gives it.
fn request_for(operation: &Addressed, arn_member: &str, arn: &str) -> Value {
    let mut body = (operation.extra)();
    let members = body.as_object_mut().expect("an object request body");
    members.insert(arn_member.to_string(), json!(arn));
    body
}

/// A plan ARN of the documented form, whose plan nothing created: the parts are the ones
/// `PlanArn`'s pattern
/// `^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/([a-zA-Z0-9](?:[a-zA-Z0-9-]{0,30}[a-zA-Z0-9])?):([a-z0-9]{6})$`
/// admits
/// (`smithy_query(query="shape", shape="PlanArn", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
fn plan_arn_of(partition: &str, account: &str, name: &str, suffix: &str) -> String {
    format!("arn:{partition}:arc-region-switch::{account}:plan/{name}:{suffix}")
}

/// RULE: the set the one plan-not-found sentence governs is the set the model addresses by
/// plan ARN, and `state::PLAN_ADDRESSED_OPERATIONS` is that set — no operation the model
/// gives a `PlanArn` member is left out of it, and nothing it names is an operation that
/// takes no plan ARN.
#[test]
fn the_census_names_every_operation_the_model_addresses_by_plan_arn() {
    let in_model: BTreeSet<String> = plan_addressed_in_model().into_keys().collect();
    let census: BTreeSet<String> = state::PLAN_ADDRESSED_OPERATIONS
        .iter()
        .map(|operation| operation.to_string())
        .collect();
    assert_eq!(
        census, in_model,
        "case \"the census against the model\": expected the operations the model gives a \
         member targeting {PLAN_ARN_SHAPE} {in_model:?}, got the census {census:?}"
    );
}

/// RULE: every operation the census names refuses an ARN no plan is stored under with the
/// modelled `ResourceNotFoundException` and this service's one plan-not-found sentence,
/// built from the ARN the request carried — whatever else its request carries, and
/// whatever the ARN resolves to nothing for.
#[tokio::test]
async fn every_operation_the_census_names_refuses_an_unresolvable_arn_in_one_wording() {
    let emulator = Emulator::new();
    let model = plan_addressed_in_model();
    let operations = census_requests();

    // Every operation of the census is driven here, and nothing else is: a case keyed to
    // an operation the census does not name would prove nothing about the rule.
    let driven: BTreeSet<&str> = operations.iter().map(|row| row.operation).collect();
    let census: BTreeSet<&str> = state::PLAN_ADDRESSED_OPERATIONS.iter().copied().collect();
    assert_eq!(
        driven, census,
        "case \"the operations driven\": expected a request for every operation of the \
         census {census:?}, got {driven:?}"
    );

    // A plan that IS stored, so each row is about the ARN it names rather than about an
    // empty store, and one that was stored and deleted.
    let kept = plan_with_steps(
        &emulator,
        "the stored plan",
        "census-kept",
        vec![unperformable_step("shift")],
    )
    .await;
    let deleted = plan_with_steps(
        &emulator,
        "the deleted plan",
        "census-doomed",
        vec![unperformable_step("shift")],
    )
    .await;
    let (status, dropped) = emulator.call("DeletePlan", &json!({"arn": deleted})).await;
    assert_eq!(
        status, 200,
        "case \"the deleted plan\": DeletePlan expected 200, got {status} with {dropped}"
    );

    // The rows differ along WHY the ARN resolves to no plan: the plan name's length, the
    // account, the partition, the suffix, and whether the plan was ever there. Each row
    // satisfies `PlanArn`'s pattern, so the boundary validator passes it to the handler.
    let unresolvable = [
        (
            "a name nothing was created under",
            plan_arn_of("aws", ACCOUNT, "never", "aa11bb"),
        ),
        (
            "the shortest name the pattern admits",
            plan_arn_of("aws", ACCOUNT, "a", "zz9999"),
        ),
        (
            "the longest name the pattern admits",
            plan_arn_of("aws", ACCOUNT, &"n".repeat(32), "abc123"),
        ),
        (
            "a stored plan's name with another suffix",
            plan_arn_of("aws", ACCOUNT, "census-kept", "zzzzzz"),
        ),
        (
            "another account's plan",
            plan_arn_of("aws", "123456789012", "census-kept", "aa11bb"),
        ),
        (
            "another partition's plan",
            plan_arn_of("aws-us-gov", ACCOUNT, "census-kept", "aa11bb"),
        ),
        ("a plan that was created and deleted", deleted.clone()),
    ];

    for (why, arn) in &unresolvable {
        assert_ne!(
            arn, &kept,
            "case {why:?}: the row must not name the stored plan"
        );
        for row in &operations {
            let arn_member = model
                .get(row.operation)
                .unwrap_or_else(|| panic!("case {:?}: the model addresses it", row.operation));
            let case = format!("{} on {why}", row.operation);
            let (status, refused) = emulator
                .call(row.operation, &request_for(row, arn_member, arn))
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (row.status, "ResourceNotFoundException"),
                "case {case:?}: expected {} ResourceNotFoundException, got {status} with \
                 {refused}",
                row.status
            );
            let message = error_message(&refused);
            assert_eq!(
                message,
                state::plan_not_found_message(arn),
                "case {case:?}: expected the sentence built from the ARN the request \
                 carried, got {message:?}"
            );
        }
    }

    // The refusals changed nothing a later caller sees: the plan that IS stored is still
    // there to be read.
    let (status, read) = emulator.call("GetPlan", &json!({"arn": kept})).await;
    assert_eq!(
        status, 200,
        "case \"the stored plan after the refusals\": GetPlan expected 200, got {status} \
         with {read}"
    );
}

/// The control: an ARN a plan IS stored under is not refused that way by any operation of
/// the census, so the sentence is about resolving the ARN rather than something every
/// request gets. Each operation addresses a plan of its own, since some of them write.
#[tokio::test]
async fn an_arn_a_plan_is_stored_under_is_not_refused_about_the_plan() {
    let emulator = Emulator::new();
    let model = plan_addressed_in_model();

    for (index, row) in census_requests().iter().enumerate() {
        let case = format!("{} on a plan of its own", row.operation);
        let arn = create_plan(
            &emulator,
            &case,
            &plan_request(
                &format!("census-{index}"),
                REGIONS,
                &role_arn("ArcRegionSwitchRole"),
                json!([workflow_of(
                    "activate",
                    vec![unperformable_step("shift")]
                )]),
            ),
        )
        .await;
        let arn_member = model
            .get(row.operation)
            .unwrap_or_else(|| panic!("case {case:?}: the model addresses it"));
        let (status, body) = emulator
            .call(row.operation, &request_for(row, arn_member, &arn))
            .await;
        // The call was served or refused about something else — never answered at all is
        // not a pass for this control, so a server fault is excluded before the wording is
        // compared.
        assert!(
            status < 500,
            "case {case:?}: a stored plan must be addressed, not faulted on, got {status} \
             with {body}"
        );
        let message = error_message(&body);
        assert_ne!(
            message,
            state::plan_not_found_message(&arn),
            "case {case:?}: a stored plan must not be refused about the plan, got {status} \
             with {body}"
        );
    }
}
