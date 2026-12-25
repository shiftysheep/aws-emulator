// SPDX-License-Identifier: CC0-1.0

//! What `DeleteChangeSet` does with a change set its stack has already acted on, driven the
//! whole way over the awsQuery wire.
//!
//! The rule every case here holds the service to: **`DeleteChangeSet` takes away the RECORD. A
//! change set nothing has executed is taken away outright, and so is the record of an execution
//! that has SETTLED — whether that execution brought the stack into being or changed a revision
//! the stack already carried: the call succeeds, no read of the stack's change sets reports the
//! record any more — `DescribeChangeSet` for it answers the modelled `ChangeSetNotFound` — and the
//! one thing the delete makes sure of is that nobody executes that plan again, so
//! `ExecuteChangeSet` for it is still answered on the execution it carried out. What CloudFormation
//! will not discard is a record it has an operation of its own IN FLIGHT on: an execution it is
//! applying to the stack right now, refused with HTTP 400, the modelled `InvalidChangeSetStatus`
//! and `Cannot delete ChangeSet in execution status <ExecutionStatus>` — fixed text followed by the
//! status read off this service's own state. A refusal writes nothing, and a delete that
//! succeeds takes only the change set it addressed: the stack whose change the executed plan
//! carried out is left exactly where that execution left it.**
//!
//! A record whose plan is still the stack's — one being applied to it right now among them — is
//! addressed BOTH ways: by its own ARN and by the name it was created under. An execution that
//! has been CARRIED OUT retires the stack's change sets, so from then on only the ARN addresses
//! the record and the name it deployed under is answered the modelled `ChangeSetNotFound`.
//!
//! `change_set_status_refusals.rs` holds the same rule over every `ExecutionStatus` the model
//! declares, by putting a change set in each; this suite reaches the one the REAL path produces
//! — the execution the stack carries through — for each change-set type whose execution changes
//! a stack, addressing the change set both ways a request may (by ARN, and by name beside its
//! stack), with the execution still in flight as the refusing control.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::execution_status;
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_refused_delete, awaiting_execution_status, create_change_set, describe_change_set,
    execute_change_set, settle_the_store, AddressedBy,
};
use crate::harness::{call, create_stack, member, router_with_engine, xml_text};
use crate::stack_lifecycle::describe_stack;

/// The template the stack is created from, and the ones its change sets plan: a second
/// resource beside the topic, and a renamed topic, so each change set plans a real change.
const TOPIC: &str = r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"}}}"#;
const TOPIC_AND_GROUP: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"},"G":{"Type":"AWS::Logs::LogGroup"}}}"#;
const RENAMED_TOPIC: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"renamed"}}}}"#;

/// How long a case waits for a change set to reach the execution status the stack operation
/// it started owes it. Far longer than the spans this emulator gives a transition, so neither a
/// loaded host nor a busy test run can decide a case: what is asserted is the CONDITION, never
/// the time it took. The waiter itself is the shared
/// [`crate::change_set_lifecycle::awaiting_execution_status`].
const EXECUTION_DEADLINE: Duration = Duration::from_secs(180);

async fn delete_change_set(
    router: &MultiServiceRouter,
    change_set: &str,
    stack_name: Option<&str>,
) -> (u16, String) {
    let mut members = vec![member("ChangeSetName", change_set)];
    if let Some(stack_name) = stack_name {
        members.push(member("StackName", stack_name));
    }
    call(router, "DeleteChangeSet", &members).await
}

/// The `(Code, Message)` of a refusal envelope.
fn refused(body: &str) -> (String, String) {
    (
        xml_text(body, "Code").unwrap_or_default(),
        xml_text(body, "Message").unwrap_or_default(),
    )
}

/// Create one change set of `stack_name` of the type the case is about, and answer the ARN it
/// reports for itself.
async fn plan(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stack_name: &str,
    change_set_name: &str,
    change_set_type: &str,
    template: &str,
) -> String {
    let (code, body) = create_change_set(
        router,
        stack_name,
        change_set_name,
        &[
            member("ChangeSetType", change_set_type),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the change set must be created, got {code} {body}"
    );
    settle_the_store(router, engine).await;
    let (code, described) = describe_change_set(router, change_set_name, Some(stack_name)).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the created change set must be readable, got {code} {described}"
    );
    xml_text(&described, "ChangeSetId")
        .unwrap_or_else(|| panic!("case {case:?}: a described change set carries its ARN"))
}

/// The rule over the statuses the real path reaches, for each change-set type whose execution
/// changes a stack and each way a request may address the change set: the execution still being
/// applied is refused and stays readable, the record of an execution that has settled is discarded
/// and reads back as the modelled not-found however its plan changed the stack, and so is a plan
/// nothing executed — while the stack that execution changed is left exactly where it was.
#[tokio::test]
async fn an_executed_change_sets_record_is_discarded_once_its_execution_has_settled() {
    for addressed_by in [AddressedBy::Arn, AddressedBy::NameAndStack] {
        // Both change-set types whose execution changes a stack: the one that brings the stack
        // into existence, and the one that updates a stack that already exists.
        for change_set_type in ["CREATE", "UPDATE"] {
            let (router, engine) = router_with_engine();
            let case = format!("{addressed_by:?}/{change_set_type}");
            let stack_name = format!("delrecord-{addressed_by:?}-{change_set_type}").to_lowercase();
            // The template the executed plan carries, and the one the second case plans on top
            // of what that execution left in force.
            let (applied_template, control_template) = if change_set_type == "UPDATE" {
                let (code, body) = create_stack(&router, &stack_name, TOPIC, &[]).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: the stack the change set updates must exist, got {code} \
                     {body}"
                );
                settle_the_store(&router, &engine).await;
                (TOPIC_AND_GROUP, RENAMED_TOPIC)
            } else {
                (TOPIC, TOPIC_AND_GROUP)
            };

            let applied_name = format!("{stack_name}-applied");
            let applied_arn = plan(
                &case,
                &router,
                &engine,
                &stack_name,
                &applied_name,
                change_set_type,
                applied_template,
            )
            .await;

            let (code, body) = execute_change_set(&router, &applied_arn, None).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the change set must execute, got {code} {body}"
            );

            let (addressed, stack) = match addressed_by {
                AddressedBy::Arn => (applied_arn.clone(), None),
                AddressedBy::NameAndStack => (applied_name.clone(), Some(stack_name.as_str())),
            };

            // While the execution is being applied CloudFormation has an operation of its own
            // in flight on the record: the delete is refused naming that execution status, and
            // the record is still there afterwards reporting it.
            let (code, body) = describe_change_set(&router, &applied_arn, None).await;
            assert_eq!(
                (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                (200, execution_status::EXECUTE_IN_PROGRESS.to_string()),
                "case {case:?}: the execution is in flight with the stack, got {code} {body}"
            );
            let (code, body) = delete_change_set(&router, &addressed, stack).await;
            assert_refused_delete(&case, code, &body, execution_status::EXECUTE_IN_PROGRESS);
            let (code, body) = describe_change_set(&router, &applied_arn, None).await;
            assert_eq!(
                (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                (200, execution_status::EXECUTE_IN_PROGRESS.to_string()),
                "case {case:?}: a refused delete leaves the change set exactly where it was, \
                 got {code} {body}"
            );

            // Once the stack has carried the change through the execution has settled, so the
            // record is CloudFormation's to discard — by its own ARN, the one value that goes on
            // addressing it: that execution retired the stack's change sets, so the name the plan
            // deployed under addresses no record of the stack and a delete carrying it reaches
            // nothing.
            awaiting_execution_status(
                &case,
                &router,
                &engine,
                &applied_arn,
                execution_status::EXECUTE_COMPLETE,
                EXECUTION_DEADLINE,
            )
            .await;
            let (_, before) = describe_stack(&router, &stack_name).await;
            let stack_status_before = xml_text(&before, "StackStatus").unwrap_or_default();
            if addressed_by == AddressedBy::NameAndStack {
                let (code, body) = delete_change_set(&router, &addressed, stack).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: a delete that addresses no record is the empty success, got \
                     {code} {body}"
                );
                let (code, body) = describe_change_set(&router, &applied_arn, None).await;
                assert_eq!(
                    (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                    (200, execution_status::EXECUTE_COMPLETE.to_string()),
                    "case {case:?}: the retired name reached nothing, so the record stays under \
                     its ARN, got {code} {body}"
                );
            }
            let (code, body) = delete_change_set(&router, &applied_arn, None).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the record of the settled execution is discardable, got \
                 {code} {body}"
            );
            let (code, body) = describe_change_set(&router, &applied_arn, None).await;
            assert_eq!(
                (code, refused(&body)),
                (
                    404,
                    (
                        "ChangeSetNotFound".to_string(),
                        format!("ChangeSet [{applied_arn}] does not exist"),
                    ),
                ),
                "case {case:?}: expected the discarded record to read back as not found, got \
                 {body}"
            );
            // ...and what the delete made sure of is that nobody executes that plan again: a
            // request to execute the record is answered on the execution it carried out rather
            // than as a change set that never existed.
            let (code, body) = execute_change_set(&router, &applied_arn, None).await;
            assert_eq!(
                (code, refused(&body)),
                (
                    400,
                    (
                        "InvalidChangeSetStatus".to_string(),
                        format!(
                            "ChangeSet [{applied_arn}] cannot be executed in its current \
                             execution status of [{}]",
                            execution_status::EXECUTE_COMPLETE
                        ),
                    ),
                ),
                "case {case:?}: expected the execution that happened to refuse the call, got \
                 {code} {body}"
            );
            // The delete took only the change set it addressed: the stack the execution
            // changed is left in the status that execution left it in.
            let (code, after) = describe_stack(&router, &stack_name).await;
            assert_eq!(
                (code, xml_text(&after, "StackStatus").unwrap_or_default()),
                (200, stack_status_before.clone()),
                "case {case:?}: deleting a change set leaves its stack alone, got {code} {after}"
            );
            assert!(
                stack_status_before.ends_with("_COMPLETE"),
                "case {case:?}: the execution must have carried the change through, got \
                 {stack_status_before:?}"
            );

            // The same on the other side of the execution: a plan nothing has executed —
            // created against the template that execution left in force — is deleted just as
            // cleanly.
            let control_name = format!("{stack_name}-untouched");
            let control_arn = plan(
                &case,
                &router,
                &engine,
                &stack_name,
                &control_name,
                "UPDATE",
                control_template,
            )
            .await;
            let (code, body) = describe_change_set(&router, &control_arn, None).await;
            assert_eq!(
                (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                (200, execution_status::AVAILABLE.to_string()),
                "case {case:?}: expected a plan ready to execute, got {code} {body}"
            );
            let (addressed, stack) = match addressed_by {
                AddressedBy::Arn => (control_arn.as_str(), None),
                AddressedBy::NameAndStack => (control_name.as_str(), Some(stack_name.as_str())),
            };
            let (code, body) = delete_change_set(&router, addressed, stack).await;
            assert_eq!(
                code, 200,
                "case {case:?}: a plan nothing acted on is discardable, got {code} {body}"
            );
            let (code, body) = describe_change_set(&router, &control_arn, None).await;
            assert_eq!(
                (code, refused(&body)),
                (
                    404,
                    (
                        "ChangeSetNotFound".to_string(),
                        format!("ChangeSet [{control_arn}] does not exist"),
                    ),
                ),
                "case {case:?}: expected the discarded plan to read back as not found, got \
                 {body}"
            );
            // A plan the delete took away outright has no execution to be answered on, so the
            // same call is the modelled not-found here.
            let (code, body) = execute_change_set(&router, &control_arn, None).await;
            assert_eq!(
                (code, refused(&body).0),
                (404, "ChangeSetNotFound".to_string()),
                "case {case:?}: expected a discarded plan to answer the modelled not-found, \
                 got {code} {body}"
            );
        }
    }
}
