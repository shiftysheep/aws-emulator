// SPDX-License-Identifier: CC0-1.0

//! Which of the two resources a `(planArn, executionId)` pair addresses a refusal is about.
//!
//! THE RULE UNDER TEST: an operation addressed at an execution by that pair resolves the
//! PLAN first — a `planArn` this emulator holds no plan under is refused
//! `ResourceNotFoundException` (404) with the service's plan-not-found sentence, whatever
//! `executionId` the request carried, and only a request whose plan IS stored, holding no
//! execution under the id, is refused about the execution.
//!
//! Every operation of this service that takes the pair is covered
//! (`smithy_query(query="digest", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`):
//! the two reads `GetPlanExecution` and `ListPlanExecutionEvents`, and the operator calls
//! `UpdatePlanExecution`, `UpdatePlanExecutionStep`, `ApprovePlanExecutionStep` and
//! `CancelPlanExecution`.
//!
//! The tables span what the rule generalises over: the operation asked, the form of the
//! unresolvable ARN (plan name length, account, partition, and a plan that was deleted),
//! and the execution id supplied beside it — including the id of an execution that really
//! exists, under ANOTHER plan.

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;

use crate::switch_support::{
    approval_step, error_code, error_message, plan_with_steps, start_execution, Emulator, ACCOUNT,
    REGION,
};

/// The status `ResourceNotFoundException`'s `@httpError` names
/// (`smithy_query(query="shape", shape="ResourceNotFoundException", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
const NOT_FOUND_STATUS: u16 = 404;

/// One operation addressed at an execution by `(planArn, executionId)`, and the other
/// required members its request carries beside the pair.
struct PairOperation {
    operation: &'static str,
    /// The remaining `@required` members, from the operation's own input shape.
    extra: fn() -> Value,
}

/// Every operation of this service whose input carries the pair, with the rest of its
/// required members: `action` for `UpdatePlanExecution` (`UpdatePlanExecutionAction`),
/// `comment`, `stepName` and `actionToTake` for `UpdatePlanExecutionStep`
/// (`UpdatePlanExecutionStepAction`), `stepName` and `approval` for
/// `ApprovePlanExecutionStep`; the two reads and `CancelPlanExecution` need none.
const PAIR_OPERATIONS: &[PairOperation] = &[
    PairOperation {
        operation: "GetPlanExecution",
        extra: || json!({}),
    },
    PairOperation {
        operation: "ListPlanExecutionEvents",
        extra: || json!({}),
    },
    PairOperation {
        operation: "UpdatePlanExecution",
        extra: || json!({"action": "pause"}),
    },
    PairOperation {
        operation: "UpdatePlanExecutionStep",
        extra: || json!({"comment": "runbook", "stepName": "Approve", "actionToTake": "skip"}),
    },
    PairOperation {
        operation: "ApprovePlanExecutionStep",
        extra: || json!({"stepName": "Approve", "approval": "approve"}),
    },
    PairOperation {
        operation: "CancelPlanExecution",
        extra: || json!({}),
    },
];

/// The request `operation` takes for one `(planArn, executionId)` pair.
fn request_for(operation: &PairOperation, plan_arn: &str, execution_id: &str) -> Value {
    let mut body = (operation.extra)();
    let members = body.as_object_mut().expect("an object request body");
    members.insert("planArn".to_string(), json!(plan_arn));
    members.insert("executionId".to_string(), json!(execution_id));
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

/// Assert `operation`, asked for `plan_arn` and `execution_id`, answered the service's
/// plan-not-found refusal: the modelled shape, its wire code, its status, and the sentence
/// built from the ARN the REQUEST carried.
async fn assert_plan_not_found(
    emulator: &Emulator,
    case: &str,
    operation: &PairOperation,
    plan_arn: &str,
    execution_id: &str,
) {
    let body = request_for(operation, plan_arn, execution_id);
    let (status, refused) = emulator.call(operation.operation, &body).await;
    let case = format!("{case} via {}", operation.operation);
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (NOT_FOUND_STATUS, "ResourceNotFoundException"),
        "case {case:?}: expected {NOT_FOUND_STATUS} ResourceNotFoundException, got {status} \
         with {refused}"
    );
    let message = error_message(&refused);
    assert_eq!(
        message,
        state::plan_not_found_message(plan_arn),
        "case {case:?}: expected the plan sentence for the ARN the request carried, got \
         {message:?}"
    );
}

/// An ARN no plan is stored under is refused ABOUT THE PLAN by every operation that takes
/// the pair, whatever execution id travels beside it — the id of an execution that really
/// exists under another plan included.
#[tokio::test]
async fn an_arn_no_plan_is_stored_under_is_refused_about_the_plan() {
    let emulator = Emulator::new();
    let case = "a plan whose activate workflow waits for an approval";
    let real_plan = plan_with_steps(&emulator, case, "lookup-real", vec![approval_step("Approve")])
        .await;
    let real_execution = start_execution(&emulator, case, &real_plan, REGION).await;

    // A plan that existed and was deleted: the store keeps nothing of a plan it dropped,
    // so its ARN is as unresolvable as one nothing ever created.
    let deleted = plan_with_steps(
        &emulator,
        case,
        "lookup-deleted",
        vec![approval_step("Approve")],
    )
    .await;
    let (status, dropped) = emulator.call("DeletePlan", &json!({"arn": deleted})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeletePlan expected 200, got {status} with {dropped}"
    );

    // The rows differ along what the rule generalises over: the plan name's length, the
    // account the ARN names, the partition, and whether the plan was ever there.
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
            "another account's plan",
            plan_arn_of("aws", "123456789012", "elsewhere", "aa11bb"),
        ),
        (
            "another partition",
            plan_arn_of("aws-us-gov", ACCOUNT, "elsewhere", "aa11bb"),
        ),
        ("a plan that was deleted", deleted.clone()),
    ];
    // The ids tried beside each ARN: one this emulator really holds an execution under
    // (of ANOTHER plan), and one of the same form it holds none under.
    let ids = [
        ("the id of a real execution of another plan", real_execution.clone()),
        (
            "an id nothing was started under",
            format!("{REGION}/0123456789abcdef"),
        ),
        ("an id carrying no Region part", "0123456789abcdef".to_string()),
    ];

    for (arn_case, plan_arn) in &unresolvable {
        for (id_case, execution_id) in &ids {
            for operation in PAIR_OPERATIONS {
                assert_plan_not_found(
                    &emulator,
                    &format!("{arn_case} with {id_case}"),
                    operation,
                    plan_arn,
                    execution_id,
                )
                .await;
            }
        }
    }

    // The pair that does resolve is still served, so resolving the plan first refuses
    // nothing it should not.
    for operation in ["GetPlanExecution", "ListPlanExecutionEvents"] {
        let (status, served) = emulator
            .call(
                operation,
                &json!({"planArn": real_plan, "executionId": real_execution}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} expected 200 for the stored pair, got {status} with \
             {served}"
        );
    }
}

/// A STORED plan holding no execution under the id is refused about the EXECUTION, and the
/// sentence names the bare id — the part after the `<region>/` prefix.
#[tokio::test]
async fn a_stored_plan_without_that_execution_is_refused_about_the_execution() {
    let emulator = Emulator::new();
    let case = "a stored plan with one execution of its own";
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "lookup-present",
        vec![approval_step("Approve")],
    )
    .await;
    let started = start_execution(&emulator, case, &plan_arn, REGION).await;

    // The rows differ along the form of the id supplied: the Region it names, the bare id,
    // and an id carrying no Region part at all.
    let ids = [
        ("another Region's id", "us-west-2/00000000000000ff".to_string()),
        ("this Region's id", format!("{REGION}/ffffffffffffffff")),
        ("an id with no Region part", "0123456789abcdef".to_string()),
    ];
    for (id_case, execution_id) in &ids {
        assert_ne!(
            execution_id, &started,
            "case {id_case:?}: the row must name an execution that does not exist"
        );
        for operation in ["GetPlanExecution", "ListPlanExecutionEvents"] {
            let (status, refused) = emulator
                .call(
                    operation,
                    &json!({"planArn": plan_arn, "executionId": execution_id}),
                )
                .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (NOT_FOUND_STATUS, "ResourceNotFoundException"),
                "case {id_case:?} via {operation}: expected {NOT_FOUND_STATUS} \
                 ResourceNotFoundException, got {status} with {refused}"
            );
            let message = error_message(&refused);
            assert_eq!(
                message,
                state::execution_not_found_message(execution_id),
                "case {id_case:?} via {operation}: expected the execution sentence, got \
                 {message:?}"
            );
            let (_, bare) = state::execution_id_parts(execution_id);
            assert!(
                message.ends_with(bare) && !message.contains(&plan_arn),
                "case {id_case:?} via {operation}: expected the bare id and nothing of the \
                 plan, got {message:?}"
            );
        }
    }
}

/// A pair this emulator SERVED stops resolving the moment its plan goes: the id of an
/// execution that really ran is answered about the PLAN once the plan it ran against is
/// deleted, since the plan the request names is the resource that is gone.
#[tokio::test]
async fn an_execution_whose_plan_was_deleted_is_refused_about_the_plan() {
    let emulator = Emulator::new();
    let case = "an execution of a plan deleted after the execution ended";
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "lookup-dropped",
        vec![approval_step("Approve")],
    )
    .await;
    let execution_id = start_execution(&emulator, case, &plan_arn, REGION).await;

    // While the plan is stored, the pair addresses something and both reads serve it.
    for operation in ["GetPlanExecution", "ListPlanExecutionEvents"] {
        let (status, served) = emulator
            .call(
                operation,
                &json!({"planArn": plan_arn, "executionId": execution_id}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} expected 200 while the plan is stored, got {status} \
             with {served}"
        );
    }

    // An execution still running holds its plan, so it is canceled first — a canceled
    // execution has ended and releases it — and the plan is then deleted.
    let (status, canceled) = emulator
        .call(
            "CancelPlanExecution",
            &json!({"planArn": plan_arn, "executionId": execution_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CancelPlanExecution expected 200, got {status} with {canceled}"
    );
    let (status, deleted) = emulator
        .call("DeletePlan", &json!({"arn": plan_arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeletePlan expected 200, got {status} with {deleted}"
    );

    // The same pair, now unresolvable at its FIRST part: every operation that takes it
    // answers the plan sentence, not the execution sentence its own id would render.
    for operation in PAIR_OPERATIONS {
        assert_plan_not_found(
            &emulator,
            "the id of a real execution of a deleted plan",
            operation,
            &plan_arn,
            &execution_id,
        )
        .await;
    }
}

/// The crate's own reading of the rule, straight from the store the handlers read: which
/// miss a pair resolves to, and the sentence each miss renders.
#[tokio::test]
async fn the_two_misses_are_told_apart_by_resolving_the_plan_first() {
    let emulator = Emulator::new();
    let case = "a stored plan with one execution of its own";
    let plan_arn = plan_with_steps(&emulator, case, "lookup-store", vec![approval_step("Approve")])
        .await;
    let started = start_execution(&emulator, case, &plan_arn, REGION).await;
    let absent_plan = plan_arn_of("aws", ACCOUNT, "unit", "aa11bb");
    let absent_execution = format!("{REGION}/0123456789abcdef");

    let state = state::service_state(&*emulator.engine).expect("this service's store");
    let store = state.lock();
    assert!(
        store.execution_addressed(&plan_arn, &started).is_ok(),
        "case {case:?}: the stored pair must resolve, got {:?}",
        store.execution_addressed(&plan_arn, &started).err()
    );
    assert_eq!(
        store.execution_addressed(&absent_plan, &started).err(),
        Some(state::ExecutionMiss::NoSuchPlan),
        "no plan is stored under {absent_plan}, so the miss is the plan's"
    );
    assert_eq!(
        store
            .execution_addressed(&plan_arn, &absent_execution)
            .err(),
        Some(state::ExecutionMiss::NoSuchExecution),
        "with the plan stored and no execution under {absent_execution}, the miss is the \
         execution's"
    );

    let plan_miss = state::ExecutionMiss::NoSuchPlan.message(&absent_plan, &absent_execution);
    assert_eq!(
        plan_miss,
        state::plan_not_found_message(&absent_plan),
        "expected the plan miss to render the plan sentence, got {plan_miss:?}"
    );
    let execution_miss =
        state::ExecutionMiss::NoSuchExecution.message(&absent_plan, &absent_execution);
    assert_eq!(
        execution_miss,
        state::execution_not_found_message(&absent_execution),
        "expected the execution miss to render the execution sentence, got {execution_miss:?}"
    );
}
