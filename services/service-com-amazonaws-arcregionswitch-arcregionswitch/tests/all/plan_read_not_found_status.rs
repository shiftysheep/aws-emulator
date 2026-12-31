// SPDX-License-Identifier: CC0-1.0

//! The HTTP status this service answers a plan ARN it resolves no plan from with.
//!
//! THE RULE UNDER TEST: an operation handed a plan ARN that resolves to no plan answers
//! the service's one not-found refusal — the modelled `ResourceNotFoundException` shape,
//! its wire error code and the sentence built from the ARN the request carried — and the
//! HTTP status that refusal carries is decided by the CLASS of the operation, not by the
//! ARN: a READ of the plan (`state::PLAN_READ_OPERATIONS`) answers it at
//! `state::PLAN_READ_NOT_FOUND_STATUS`, while an operation that writes the plan, or that
//! addresses one execution within it, answers it at the status
//! `ResourceNotFoundException`'s `@httpError` names.
//!
//! The rows span what the rule generalises over: WHICH operation (all seven reads, and
//! all eleven plan-addressed operations that are not reads, each with the member the
//! MODEL gives its plan ARN rather than one typed in here), and WHY the ARN resolves to
//! nothing (a name nothing was created under, the shortest and the longest name the
//! pattern admits, a stored plan's name under another suffix, another account's plan,
//! another partition's plan, and a plan that was created and deleted). Every ARN
//! satisfies `PlanArn`'s pattern, so the boundary validator passes each one to the
//! handler; a plan that IS stored is driven through the same reads as the control, so no
//! case can pass by refusing everything.
//!
//! The third test pins the catalog `state::PLAN_READ_OPERATIONS` against the model it is
//! read from, so the set the status follows cannot drift from the operations the model
//! marks `@readonly` without an `executionId`.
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
/// a plan ARN, in which member, and which of them only report. Carried into the test
/// binary at compile time, so nothing here reads the host at run time.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json");

/// The shape an input member must target for its operation to address a plan.
const PLAN_ARN_SHAPE: &str = "com.amazonaws.arcregionswitch#PlanArn";

/// The member an operation addressed at one execution of a plan carries beside the ARN.
const EXECUTION_ID_MEMBER: &str = "executionId";

/// The Regions every plan this suite creates covers; the first is the Region the requests
/// are signed for.
const REGIONS: [&str; 2] = [REGION, "us-west-2"];

/// One operation addressed by plan ARN, with what its request carries BESIDE that ARN:
/// the remaining `@required` members of its input shape.
struct Addressed {
    operation: &'static str,
    extra: fn() -> Value,
}

/// An `executionId` of the documented `<region>/<id>` form that nothing started: the
/// operations addressed at an execution carry one beside the plan ARN, and the plan is
/// resolved first, so which id it is cannot matter.
fn absent_execution_id() -> String {
    format!("{REGION}/0123456789abcdef")
}

/// The seven READS of a plan: each takes the plan ARN and nothing else.
fn plan_reads() -> Vec<Addressed> {
    vec![
        Addressed {
            operation: "GetPlan",
            extra: || json!({}),
        },
        Addressed {
            operation: "GetPlanEvaluationStatus",
            extra: || json!({}),
        },
        Addressed {
            operation: "GetPlanInRegion",
            extra: || json!({}),
        },
        Addressed {
            operation: "ListPlanExecutions",
            extra: || json!({}),
        },
        Addressed {
            operation: "ListRoute53HealthChecks",
            extra: || json!({}),
        },
        Addressed {
            operation: "ListRoute53HealthChecksInRegion",
            extra: || json!({}),
        },
        Addressed {
            operation: "ListTagsForResource",
            extra: || json!({}),
        },
    ]
}

/// Every other plan-addressed operation: the ones that WRITE the plan, and the ones
/// addressed at one execution within it, with the rest of their required members taken
/// from their own input shapes.
fn not_plan_reads() -> Vec<Addressed> {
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
        },
        Addressed {
            operation: "CancelPlanExecution",
            extra: || json!({"executionId": absent_execution_id()}),
        },
        Addressed {
            operation: "DeletePlan",
            extra: || json!({}),
        },
        Addressed {
            operation: "GetPlanExecution",
            extra: || json!({"executionId": absent_execution_id()}),
        },
        Addressed {
            operation: "ListPlanExecutionEvents",
            extra: || json!({"executionId": absent_execution_id()}),
        },
        Addressed {
            operation: "StartPlanExecution",
            extra: || json!({"targetRegion": REGION, "action": "activate"}),
        },
        Addressed {
            operation: "TagResource",
            extra: || json!({"tags": {"owner": "payments"}}),
        },
        Addressed {
            operation: "UntagResource",
            extra: || json!({"resourceTagKeys": ["owner"]}),
        },
        Addressed {
            operation: "UpdatePlan",
            extra: || {
                json!({
                    "workflows": [workflow_of("activate", vec![unperformable_step("shift")])],
                    "executionRole": role_arn("ArcRegionSwitchRole"),
                })
            },
        },
        Addressed {
            operation: "UpdatePlanExecution",
            extra: || json!({"executionId": absent_execution_id(), "action": "pause"}),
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
        },
    ]
}

/// Every operation the shipped model gives an input member targeting `PlanArn`, mapped to
/// that member's name — read out of the model, so the member each request carries the ARN
/// in is the model's.
fn plan_arn_members() -> BTreeMap<String, String> {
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
        if let Some((member, _)) = members
            .iter()
            .find(|(_, member)| member["target"] == json!(PLAN_ARN_SHAPE))
        {
            addressed.insert(operation, member.clone());
        }
    }
    addressed
}

/// The operations the model marks `@readonly` whose input carries no `executionId`: the
/// plan-addressed operations whose subject is the plan itself.
fn reads_in_model() -> BTreeSet<String> {
    let model: Value = serde_json::from_str(MODEL).expect("the Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the Smithy model declares shapes");
    let mut reads = BTreeSet::new();
    for operation in plan_arn_members().into_keys() {
        let shape = &shapes[&format!("com.amazonaws.arcregionswitch#{operation}")];
        let readonly = shape["traits"]
            .get("smithy.api#readonly")
            .is_some_and(|trait_value| !trait_value.is_null());
        let input = shape["input"]["target"]
            .as_str()
            .unwrap_or_else(|| panic!("case {operation:?}: the operation names an input shape"));
        let addresses_an_execution = shapes[input]["members"]
            .get(EXECUTION_ID_MEMBER)
            .is_some_and(|member| !member.is_null());
        if readonly && !addresses_an_execution {
            reads.insert(operation);
        }
    }
    reads
}

/// The request `operation` takes for one plan ARN: its other required members, plus the
/// ARN in the member the MODEL gives it.
fn request_for(operation: &Addressed, members: &BTreeMap<String, String>, arn: &str) -> Value {
    let arn_member = members
        .get(operation.operation)
        .unwrap_or_else(|| panic!("case {:?}: the model addresses it by plan ARN", operation.operation));
    let mut body = (operation.extra)();
    let object = body.as_object_mut().expect("an object request body");
    object.insert(arn_member.clone(), json!(arn));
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

/// The emulator with one plan stored and one stored then deleted, and the ARNs that
/// resolve to no plan at all: the fixture both refusal tests drive.
async fn unresolvable_arns(emulator: &Emulator) -> (String, Vec<(&'static str, String)>) {
    let kept = plan_with_steps(
        emulator,
        "the stored plan",
        "status-kept",
        vec![unperformable_step("shift")],
    )
    .await;
    let deleted = plan_with_steps(
        emulator,
        "the deleted plan",
        "status-doomed",
        vec![unperformable_step("shift")],
    )
    .await;
    let (status, dropped) = emulator.call("DeletePlan", &json!({"arn": deleted})).await;
    assert_eq!(
        status, 200,
        "case \"the deleted plan\": DeletePlan expected 200, got {status} with {dropped}"
    );

    let arns = vec![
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
            plan_arn_of("aws", ACCOUNT, "status-kept", "zzzzzz"),
        ),
        (
            "another account's plan",
            plan_arn_of("aws", "123456789012", "status-kept", "aa11bb"),
        ),
        (
            "another partition's plan",
            plan_arn_of("aws-us-gov", ACCOUNT, "status-kept", "aa11bb"),
        ),
        ("a plan that was created and deleted", deleted),
    ];
    (kept, arns)
}

/// RULE: every READ of a plan answers an ARN it resolves no plan from with the modelled
/// `ResourceNotFoundException`, its one plan-not-found sentence and the status this
/// service answers a plan read's unresolvable ARN with — whichever read, and whatever the
/// ARN resolves to nothing for.
#[tokio::test]
async fn every_read_of_a_plan_answers_an_unresolvable_arn_at_the_plan_read_status() {
    let emulator = Emulator::new();
    let members = plan_arn_members();
    let reads = plan_reads();

    // The reads driven here are exactly the ones the crate names, so a case keyed to an
    // operation outside that set would prove nothing about the rule.
    let driven: BTreeSet<&str> = reads.iter().map(|read| read.operation).collect();
    let named: BTreeSet<&str> = state::PLAN_READ_OPERATIONS.iter().copied().collect();
    assert_eq!(
        driven, named,
        "case \"the reads driven\": expected a request for every read {named:?}, got {driven:?}"
    );

    let (kept, arns) = unresolvable_arns(&emulator).await;
    for (why, arn) in &arns {
        assert_ne!(
            arn, &kept,
            "case {why:?}: the row must not name the stored plan"
        );
        for read in &reads {
            let case = format!("{} on {why}", read.operation);
            let (status, refused) = emulator
                .call(read.operation, &request_for(read, &members, arn))
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (
                    state::PLAN_READ_NOT_FOUND_STATUS,
                    "ResourceNotFoundException"
                ),
                "case {case:?}: expected {} ResourceNotFoundException, got {status} with {refused}",
                state::PLAN_READ_NOT_FOUND_STATUS
            );
            let message = error_message(&refused);
            assert_eq!(
                message,
                state::plan_not_found_message(arn),
                "case {case:?}: expected the sentence built from the ARN the request carried, \
                 got {message:?}"
            );
        }
    }

    // The refusals changed nothing a later caller sees: the plan that IS stored still
    // reads back through every one of those reads.
    for read in &reads {
        let case = format!("{} on the stored plan", read.operation);
        let (status, body) = emulator
            .call(read.operation, &request_for(read, &members, &kept))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
    }
}

/// RULE, the other side: the plan-read status is the READS' status. Every other
/// plan-addressed operation — the writes, and the ones addressed at one execution within
/// the plan — answers the SAME shape, code and sentence at the status
/// `ResourceNotFoundException`'s `@httpError` names, so the refusal is one refusal and the
/// status is what the operation's class decides.
#[tokio::test]
async fn an_operation_that_is_not_a_read_of_the_plan_answers_it_at_the_modelled_status() {
    let emulator = Emulator::new();
    let members = plan_arn_members();
    let others = not_plan_reads();

    // Together with the reads, these are every operation the model addresses by plan ARN:
    // nothing the rule has to classify is left undriven.
    let classified: BTreeSet<String> = plan_reads()
        .iter()
        .chain(others.iter())
        .map(|row| row.operation.to_string())
        .collect();
    let addressed: BTreeSet<String> = plan_arn_members().into_keys().collect();
    assert_eq!(
        classified, addressed,
        "case \"every plan-addressed operation\": expected the model's set {addressed:?}, got \
         {classified:?}"
    );

    let (kept, arns) = unresolvable_arns(&emulator).await;
    for (why, arn) in &arns {
        assert_ne!(
            arn, &kept,
            "case {why:?}: the row must not name the stored plan"
        );
        for row in &others {
            let case = format!("{} on {why}", row.operation);
            let (status, refused) = emulator
                .call(row.operation, &request_for(row, &members, arn))
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (
                    state::MODELLED_NOT_FOUND_STATUS,
                    "ResourceNotFoundException"
                ),
                "case {case:?}: expected {} ResourceNotFoundException, got {status} with {refused}",
                state::MODELLED_NOT_FOUND_STATUS
            );
            let message = error_message(&refused);
            assert_eq!(
                message,
                state::plan_not_found_message(arn),
                "case {case:?}: expected the sentence built from the ARN the request carried, \
                 got {message:?}"
            );
        }
    }

    // A stored plan is addressed rather than refused about the plan, so the rows above are
    // about the ARN resolving to nothing and not about the operations refusing everything.
    // Each row gets a plan of its own, since some of these operations write.
    for (index, row) in others.iter().enumerate() {
        let case = format!("{} on the stored plan", row.operation);
        let arn = create_plan(
            &emulator,
            &case,
            &plan_request(
                &format!("status-stored-{index}"),
                REGIONS,
                &role_arn("ArcRegionSwitchRole"),
                json!([workflow_of("activate", vec![unperformable_step("shift")])]),
            ),
        )
        .await;
        let (status, body) = emulator
            .call(row.operation, &request_for(row, &members, &arn))
            .await;
        assert!(
            status < 500,
            "case {case:?}: a stored plan must be addressed, not faulted on, got {status} with \
             {body}"
        );
        assert_ne!(
            error_message(&body),
            state::plan_not_found_message(&arn),
            "case {case:?}: a stored plan must not be refused about the plan, got {status} with \
             {body}"
        );
    }
}

/// RULE: which operations the plan-read status governs is the MODEL's decision, not a
/// reading of the code — `state::PLAN_READ_OPERATIONS` is exactly the plan-addressed
/// operations the model marks `@readonly` whose input carries no `executionId`.
#[test]
fn the_reads_the_crate_names_are_the_reads_the_model_declares() {
    let in_model = reads_in_model();
    let named: BTreeSet<String> = state::PLAN_READ_OPERATIONS
        .iter()
        .map(|operation| operation.to_string())
        .collect();
    assert_eq!(
        named, in_model,
        "case \"the reads against the model\": expected the @readonly plan-addressed operations \
         carrying no {EXECUTION_ID_MEMBER:?} {in_model:?}, got {named:?}"
    );
}
