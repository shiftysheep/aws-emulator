// SPDX-License-Identifier: CC0-1.0

//! The tidy-up delete a deployment tool sends BEFORE it plans the next deploy of a stack it has
//! already deployed, driven end to end over the awsQuery wire.
//!
//! RULE: `DeleteChangeSet` discards a change-set record CloudFormation has no operation of its
//! own in flight on — a creation that has concluded, in WHATEVER `ExecutionStatus` that record has
//! settled in — and answers the operation's own empty result (HTTP 200, the
//! `DeleteChangeSetResponse` envelope with no member of its own: the modelled
//! `DeleteChangeSetOutput` declares none, and `InvalidChangeSetStatusException` is the only error
//! the operation models, for a record still in flight). Nothing of the stack goes with it, so the
//! deploy that sent the delete goes on to plan under that very name, execute, and put its new
//! template on the stack.
//!
//! The table spans HOW the plan the last deploy left behind settled, each row reached through the
//! service's own flow rather than written into the store: a plan nothing executed (`AVAILABLE`), a
//! plan the execution of a sibling plan superseded (`OBSOLETE`), and the plan whose execution was
//! carried out (`EXECUTE_COMPLETE`) — the row a tool redeploying an already-deployed stack sends.
//! Each row states which form of `ChangeSetName` reaches its record, because only a plan the stack
//! still HOLDS under its name is addressed by that name; a record the stack carries as its own
//! revision, and one an execution superseded, are addressed by the ARN CloudFormation minted.
//!
//! `change_set_status_refusals.rs` holds the same guard over every `ExecutionStatus` the model
//! declares, including the one record CloudFormation refuses to discard; this suite is the deploy
//! that follows the delete, and the one place the stack's served TEMPLATE is read after it.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::{execution_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, awaiting_execution_status, create_change_set, delete_change_set,
    deployed_logical_ids, describe_change_set, execute_change_set, listed_change_set_names,
    settle_the_store, stack_once_settled, AddressedBy, DEPLOY_SET,
};
use crate::harness::{get_template, member, refusal, router_with_engine, xml_text};

/// The name a plan of the SAME stack other than the deploy's own carries, used by the row whose
/// leftover plan is superseded by another plan's execution.
const SIBLING_SET: &str = "sibling-change-set";

/// How long a case waits for a transition this emulator owes, and far longer than the span it
/// gives one: every case asserts the CONDITION it waits for, never how long the host took.
const DEADLINE: Duration = Duration::from_secs(180);

/// What the first deploy puts on the stack.
const FIRST_TEMPLATE: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"first"}}}}"#;

/// The plan a deploy left behind without executing it.
const LEFTOVER_TEMPLATE: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"leftover"}}}}"#;

/// The plan whose execution supersedes the leftover one.
const SIBLING_TEMPLATE: &str =
    r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"sibling"}}}}"#;

/// What the redeploy puts on the stack: one property changed and one resource added, so both the
/// template the stack serves and the resources it carries say which deploy is in force.
const REDEPLOYED_TEMPLATE: &str = r#"{"Resources":{
        "Topic":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"redeployed"}},
        "Group":{"Type":"AWS::Logs::LogGroup"}}}"#;

/// How the plan the last deploy left behind settled: one row of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leftover {
    /// A plan created and never executed: the deploy that planned it stopped before executing it.
    NothingExecutedIt,
    /// A plan another plan's execution superseded.
    SupersededByAnotherExecution,
    /// The plan whose execution was carried out — what every deploy of an already-deployed stack
    /// leaves behind.
    ItsExecutionWasCarriedOut,
}

impl Leftover {
    /// The `ExecutionStatus` the record reports in this row, read back before the delete.
    fn execution_status(self) -> &'static str {
        match self {
            Self::NothingExecutedIt => execution_status::AVAILABLE,
            Self::SupersededByAnotherExecution => execution_status::OBSOLETE,
            Self::ItsExecutionWasCarriedOut => execution_status::EXECUTE_COMPLETE,
        }
    }

    /// How the tidy-up delete addresses the record: the deploy name still holds the plan nothing
    /// acted on, while a superseded plan and a plan the stack took as its revision are no longer
    /// change sets the stack holds under that name, so each is addressed by its own ARN.
    fn addressed_by(self) -> AddressedBy {
        match self {
            Self::NothingExecutedIt => AddressedBy::NameAndStack,
            Self::SupersededByAnotherExecution | Self::ItsExecutionWasCarriedOut => {
                AddressedBy::Arn
            }
        }
    }
}

/// Plan under `change_set_name` and answer the ARN the create minted for it.
async fn planned(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
    change_set_name: &str,
    change_set_type: &str,
    template: &str,
) -> String {
    let (code, body) = create_change_set(
        router,
        stack,
        change_set_name,
        &[
            member("ChangeSetType", change_set_type),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan under {change_set_name:?} must be created, got {code} {body}"
    );
    let arn = xml_text(&body, "Id")
        .unwrap_or_else(|| panic!("case {case:?}: CreateChangeSet answers the change set's ARN"));
    settle_the_store(router, engine).await;
    arn
}

/// Execute the plan at `arn` and wait for the stack operation it started to be carried out.
async fn carried_out(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    arn: &str,
) {
    let (code, body) = execute_change_set(router, arn, None).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must execute, got {code} {body}"
    );
    awaiting_execution_status(
        case,
        router,
        engine,
        arn,
        execution_status::EXECUTE_COMPLETE,
        DEADLINE,
    )
    .await;
}

/// Bring the stack into existence through its own `CREATE` plan, the way a deployment tool's first
/// deploy does, and answer the ARN of the record that execution left behind.
async fn first_deploy(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
) -> String {
    let arn = planned(
        case, router, engine, stack, DEPLOY_SET, "CREATE", FIRST_TEMPLATE,
    )
    .await;
    carried_out(case, router, engine, &arn).await;
    arn
}

/// Put the stack into the state this row's tidy-up delete is sent in, and answer the ARN of the
/// record that delete must discard.
async fn leftover_record(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    stack: &str,
    leftover: Leftover,
) -> String {
    let executed = first_deploy(case, router, engine, stack).await;
    match leftover {
        Leftover::ItsExecutionWasCarriedOut => executed,
        Leftover::NothingExecutedIt | Leftover::SupersededByAnotherExecution => {
            // The deploy before this row's tidied its own executed record away, so the row is
            // about the plan the NEXT deploy left behind rather than about that one.
            let (code, body) = delete_change_set(router, &executed, None).await;
            assert_empty_delete_result(&format!("{case} setup"), code, &body);
            let plan = planned(
                case,
                router,
                engine,
                stack,
                DEPLOY_SET,
                "UPDATE",
                LEFTOVER_TEMPLATE,
            )
            .await;
            if leftover == Leftover::SupersededByAnotherExecution {
                // "When you execute a change set, CloudFormation deletes all other change sets
                // associated with the stack because they aren't valid for the updated stack":
                // executing a sibling plan is what puts this row's record into OBSOLETE.
                let sibling = planned(
                    case,
                    router,
                    engine,
                    stack,
                    SIBLING_SET,
                    "UPDATE",
                    SIBLING_TEMPLATE,
                )
                .await;
                carried_out(case, router, engine, &sibling).await;
            }
            plan
        }
    }
}

#[tokio::test]
async fn a_redeploy_discards_the_plan_the_last_deploy_left_in_whatever_status_it_settled() {
    for leftover in [
        Leftover::NothingExecutedIt,
        Leftover::SupersededByAnotherExecution,
        Leftover::ItsExecutionWasCarriedOut,
    ] {
        let case = format!("{leftover:?}");
        let (router, engine) = router_with_engine();
        let stack = format!("redeployed-{leftover:?}").to_lowercase();

        let arn = leftover_record(&case, &router, &engine, &stack, leftover).await;

        // The record the tidy-up delete is about, in the status this row left it in: its own ARN
        // addresses it whatever that status is.
        let (code, described) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (
                code,
                xml_text(&described, "ExecutionStatus").unwrap_or_default()
            ),
            (200, leftover.execution_status().to_string()),
            "case {case:?}: expected the leftover record in {}, got {code} {described}",
            leftover.execution_status()
        );
        let before = stack_once_settled(&case, &router, &engine, &stack, DEADLINE).await;
        let status_before = xml_text(&before, "StackStatus").unwrap_or_default();
        assert!(
            status_before.ends_with("_COMPLETE"),
            "case {case:?}: the deployed stack must have settled, got {status_before:?}"
        );

        // The tidy-up delete the next deploy begins with. CloudFormation has no operation of its
        // own in flight on the record, so it is discarded and the call is the empty result — never
        // the modelled refusal, whichever settled status the record is in.
        let addressed = match leftover.addressed_by() {
            AddressedBy::Arn => arn.clone(),
            AddressedBy::NameAndStack => DEPLOY_SET.to_string(),
        };
        let (code, body) = delete_change_set(&router, &addressed, Some(&stack)).await;
        assert_empty_delete_result(&case, code, &body);

        // What the delete took: the record, which reads back as the modelled not-found...
        let (code, body) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (code, refusal(&body).0),
            (404, "ChangeSetNotFound".to_string()),
            "case {case:?}: expected the discarded record to read back as not found, got {code} \
             {body}"
        );
        // ...and nothing else: the stack holds no plan under the deploy name any more, and it is
        // in the status and carries the resources its last execution left it with.
        let names = listed_change_set_names(&case, &router, &stack).await;
        assert!(
            !names.contains(&DEPLOY_SET.to_string()),
            "case {case:?}: expected the deploy name to hold no plan, got {names:?}"
        );
        let after = stack_once_settled(&case, &router, &engine, &stack, DEADLINE).await;
        assert_eq!(
            xml_text(&after, "StackStatus").unwrap_or_default(),
            status_before,
            "case {case:?}: discarding a plan leaves its stack alone, got {after}"
        );
        assert_eq!(
            deployed_logical_ids(&case, &router, &stack).await,
            vec!["Topic".to_string()],
            "case {case:?}: the delete must leave the deployed resources where they were"
        );

        // ...so the deploy that sent the delete plans under that same name, executes, and puts its
        // own template on the stack.
        let redeployed = planned(
            &case,
            &router,
            &engine,
            &stack,
            DEPLOY_SET,
            "UPDATE",
            REDEPLOYED_TEMPLATE,
        )
        .await;
        carried_out(&case, &router, &engine, &redeployed).await;
        let deployed = stack_once_settled(&case, &router, &engine, &stack, DEADLINE).await;
        assert_eq!(
            xml_text(&deployed, "StackStatus").unwrap_or_default(),
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the redeploy to be carried out, got {deployed}"
        );
        assert_eq!(
            deployed_logical_ids(&case, &router, &stack).await,
            vec!["Group".to_string(), "Topic".to_string()],
            "case {case:?}: expected the redeployed stack to carry the resource its template adds"
        );
        let (code, served) = get_template(&router, &stack, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the redeployed stack's template must be readable, got {code} {served}"
        );
        // The template the stack serves is read out of the `TemplateBody` member, so a word
        // elsewhere in the envelope cannot stand in for the body the redeploy put on the stack.
        let body_served = xml_text(&served, "TemplateBody").unwrap_or_else(|| {
            panic!("case {case:?}: GetTemplate answers the stack's TemplateBody, got {served}")
        });
        assert!(
            body_served.contains("redeployed"),
            "case {case:?}: expected the stack to serve the template the redeploy put on it, got \
             {body_served}"
        );
        for earlier in ["first", "leftover", "sibling"] {
            assert!(
                !body_served.contains(earlier),
                "case {case:?}: expected the redeployed template to have replaced the {earlier:?} \
                 one, got {body_served}"
            );
        }
    }
}
