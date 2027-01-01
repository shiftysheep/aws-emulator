// SPDX-License-Identifier: CC0-1.0

//! What `ExecuteChangeSet` answers for a change set CloudFormation has ALREADY applied an
//! execution for, driven the whole way over the awsQuery wire.
//!
//! RULE: a request to execute a change set an execution has already been applied for is refused
//! with the modelled `InvalidChangeSetStatusException` — HTTP 400, wire code
//! `InvalidChangeSetStatus`, message `ChangeSet [<the record's own ARN>] cannot be executed in
//! its current execution status of [<its ExecutionStatus>]` — however the request addresses the
//! record (by the ARN CloudFormation minted for it, or by the `ChangeSetName` it was created
//! under beside either value `StackName` admits) and whether or not a `DeleteChangeSet` has since
//! discarded it. Neither the execution being carried out nor the delete leaves the record
//! executable again: "deleting change sets ensures that no one executes the wrong change set",
//! and the one thing nobody may do with a plan the stack has taken is execute it a second time.
//! The modelled `ChangeSetNotFound` is for a request that addresses no record at all, and a plan
//! created under that name afterwards is the record the name addresses, so it executes like any
//! other.
//!
//! The rows span what the rule generalises over: WHICH identifier the request carries (the three
//! forms `ChangeSetName` and `StackName` admit between them) and WHETHER the record has been
//! discarded since — the state `executed_change_set_delete_refusal.rs` reaches by ARN alone.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::execution_status;
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, awaiting_execution_status, create_change_set, delete_change_set,
    execute_change_set, settle_the_store,
};
use crate::harness::{member, refusal, router_with_engine, xml_text};

/// The template the executed plan carries, and the one a later plan would deploy over it.
const TOPIC: &str = r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"}}}"#;
const TOPIC_AND_GROUP: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"},"G":{"Type":"AWS::Logs::LogGroup"}}}"#;

/// How long a case waits for the execution to reach the status the stack operation it started
/// owes it. Far longer than the span this emulator gives any transition, so neither a loaded nor
/// a fast host can decide a case: what is asserted is the CONDITION, never the time it took.
const DEADLINE: Duration = Duration::from_secs(120);

/// The name every case plans under, as a deployment tool does: one stable change-set name per
/// stack, deleted and planned again on each deployment.
const DEPLOY_SET: &str = "deploy-change-set";

/// Which identifier a request carries for the change set, and what goes beside it as `StackName`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddressedBy {
    /// The ARN CloudFormation minted for the record, which names it on its own.
    Arn,
    /// The `ChangeSetName` it was created under, beside the stack's name.
    NameAndStackName,
    /// The same name, beside the stack's id — the other value `StackName` admits.
    NameAndStackId,
}

/// One case's stack, with a `CREATE` change set of its own executed and settled: answers the
/// record's ARN and the stack's id.
async fn an_executed_plan(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stack: &str,
) -> (String, String) {
    let (code, body) = create_change_set(
        router,
        stack,
        DEPLOY_SET,
        &[
            member("ChangeSetType", "CREATE"),
            member("TemplateBody", TOPIC),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must be created, got {code} {body}"
    );
    let arn = xml_text(&body, "Id")
        .unwrap_or_else(|| panic!("case {case:?}: CreateChangeSet answers the record's ARN, got {body}"));
    let stack_id = xml_text(&body, "StackId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateChangeSet answers the stack's id, got {body}"));
    settle_the_store(router, engine).await;
    let (code, body) = execute_change_set(router, &arn, None).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must execute, got {code} {body}"
    );
    awaiting_execution_status(
        case,
        router,
        engine,
        &arn,
        execution_status::EXECUTE_COMPLETE,
        DEADLINE,
    )
    .await;
    (arn, stack_id)
}

#[tokio::test]
async fn an_applied_execution_refuses_a_later_one_however_the_record_is_addressed() {
    let (router, engine) = router_with_engine();
    for addressed_by in [
        AddressedBy::Arn,
        AddressedBy::NameAndStackName,
        AddressedBy::NameAndStackId,
    ] {
        // ...both while the record is still the store's to report, and once a delete has
        // discarded it: neither leaves the plan executable again.
        for discarded in [false, true] {
            let case = format!("{addressed_by:?}/discarded={discarded}");
            let stack = format!(
                "applied-{}-{discarded}",
                format!("{addressed_by:?}").to_lowercase()
            );
            let (arn, stack_id) = an_executed_plan(&case, &router, &engine, &stack).await;

            if discarded {
                let (code, body) = delete_change_set(&router, &arn, None).await;
                assert_empty_delete_result(&case, code, &body);
            }

            let (addressed, named_stack) = match addressed_by {
                AddressedBy::Arn => (arn.as_str(), None),
                AddressedBy::NameAndStackName => (DEPLOY_SET, Some(stack.as_str())),
                AddressedBy::NameAndStackId => (DEPLOY_SET, Some(stack_id.as_str())),
            };
            let expected = format!(
                "ChangeSet [{arn}] cannot be executed in its current execution status of [{}]",
                execution_status::EXECUTE_COMPLETE
            );
            let (code, body) = execute_change_set(&router, addressed, named_stack).await;
            assert_eq!(
                (code, refusal(&body)),
                (
                    400,
                    ("InvalidChangeSetStatus".to_string(), expected.clone())
                ),
                "case {case:?}: expected the execution already applied to refuse the call with \
                 {expected:?}, got {code} {body}"
            );
        }
    }
}

/// The other side of the rule: the refusal is the EXECUTION's, not the name's. A name no record
/// of the stack answers for at all is the modelled not-found, and a plan created under the name
/// an execution deployed under is the record that name then addresses — so it executes like any
/// other plan.
#[tokio::test]
async fn a_name_no_execution_answers_for_is_the_modelled_not_found() {
    let (router, engine) = router_with_engine();
    let stack = "applied-then-replanned";
    let (arn, _) = an_executed_plan("the plan the stack took", &router, &engine, stack).await;

    // A name nothing was ever created under, beside a stack that exists.
    let unknown = "never-created-set";
    let not_found = format!("ChangeSet [{unknown}] does not exist");
    let (code, body) = execute_change_set(&router, unknown, Some(stack)).await;
    assert_eq!(
        (code, refusal(&body)),
        (404, ("ChangeSetNotFound".to_string(), not_found.clone())),
        "case {unknown:?}: expected a name no record answers for to be the modelled not-found \
         {not_found:?}, got {code} {body}"
    );

    // ...and the next plan under the name the execution deployed under is a record of its own,
    // which that name addresses and which executes.
    let (code, body) = create_change_set(
        &router,
        stack,
        DEPLOY_SET,
        &[
            member("ChangeSetType", "UPDATE"),
            member("TemplateBody", TOPIC_AND_GROUP),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "the next plan must take the name the execution deployed under, got {code} {body}"
    );
    let next_arn = xml_text(&body, "Id")
        .unwrap_or_else(|| panic!("CreateChangeSet answers the new record's ARN, got {body}"));
    assert_ne!(
        next_arn, arn,
        "the next plan must be a record of its own, got the executed one's ARN"
    );
    settle_the_store(&router, &engine).await;
    let (code, body) = execute_change_set(&router, DEPLOY_SET, Some(stack)).await;
    assert_eq!(
        code, 200,
        "the plan the name now addresses must execute, got {code} {body}"
    );
}
