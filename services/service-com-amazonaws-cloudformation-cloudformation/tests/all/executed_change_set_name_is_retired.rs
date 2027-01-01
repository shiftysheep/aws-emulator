// SPDX-License-Identifier: CC0-1.0

//! What a change set's NAME addresses once the stack has taken the plan it described, driven the
//! whole way over the awsQuery wire.
//!
//! RULE: a change set is addressed by the `ChangeSetName` it was created under beside its stack
//! only for as long as that stack still has a change set under the name. An execution that has
//! been CARRIED OUT retires the stack's change sets — the plan the stack took became its revision
//! — so every operation that resolves a change set by name is then answered the modelled
//! `ChangeSetNotFound` (HTTP 404, wire code `ChangeSetNotFound`, message
//! `ChangeSet [<the identifier exactly as the request carried it>] does not exist`), the stack
//! lists no change set, and the name is free for the next plan. The RECORD stays, addressed by
//! the ARN CloudFormation minted for it — the one value that names a change set on its own — so
//! a read of that ARN still reports the execution it carried out, and an EXECUTION naming the
//! record either way is refused on that status rather than answered not-found
//! (`executed_plan_answers_a_later_execution.rs` holds that part of the rule over every way a
//! request addresses the record).
//!
//! The rows span what the rule generalises over: WHICH operation reads the name (every operation
//! of this service that READS a change set it takes a `ChangeSetName` for: the two reads of the
//! change set and the read of its template), WHICH value names the stack beside it (its name and
//! its id, the two `StackName` admits) and WHAT the plan was (a `CREATE` change set that brought
//! its stack into existence, and an `UPDATE` of a stack that already carried a revision).
//!
//! The discriminator is the execution being carried OUT, not merely begun: while the execution is
//! still being applied the plan is the stack's own and the name goes on addressing it, which the
//! second test pins. `change_set_record_addressing.rs` holds the same rule over the other
//! statuses a record settles in, and `executed_change_set_frees_its_name.rs` over what the stack
//! still HOLDS.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::execution_status;
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    awaiting_execution_status, create_change_set, describe_change_set, execute_change_set,
    settle_the_store,
};
use crate::harness::{
    call, create_stack, member, refusal, router_with_engine, xml_text, xml_texts,
};

/// The templates the rows deploy: the plan each row carries out, and a different one for the plan
/// that re-uses the freed name afterwards.
const TOPIC: &str = r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"}}}"#;
const TOPIC_AND_GROUP: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"},"G":{"Type":"AWS::Logs::LogGroup"}}}"#;
const RENAMED_TOPIC: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"renamed"}}}}"#;

/// How long a case waits for the conclusion of the stack operation an execution started. Far
/// longer than the span this emulator gives any transition, so neither a loaded nor a fast host
/// can decide a case: what is asserted is the CONDITION, never the time it took.
const DEADLINE: Duration = Duration::from_secs(120);

/// Every operation of this service that READS a change set it resolves from a `ChangeSetName`
/// beside a `StackName` — the two reads of the change set and the read of its template
/// (`smithy_query(query="digest")` lists these among the operations whose input carries
/// `ChangeSetName`; `DeleteChangeSet`, which models no not-found error, is held to the same
/// addressing by `executed_change_set_delete_refusal.rs`, and `ExecuteChangeSet`, which is
/// answered on the execution the record carried out rather than on what its name addresses, by
/// `executed_plan_answers_a_later_execution.rs`).
const RESOLVING_OPERATIONS: [&str; 3] = [
    "DescribeChangeSet",
    "DescribeChangeSetHooks",
    "GetTemplate",
];

/// One `operation` call carrying `change_set` as its `ChangeSetName`, with `stack` beside it.
async fn resolving(
    router: &MultiServiceRouter,
    operation: &str,
    change_set: &str,
    stack: Option<&str>,
) -> (u16, String) {
    let mut members = vec![member("ChangeSetName", change_set)];
    if let Some(stack) = stack {
        members.push(member("StackName", stack));
    }
    call(router, operation, &members).await
}

/// The change-set names `ListChangeSets` reports for one stack.
async fn listed(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (code, body) = call(router, "ListChangeSets", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: ListChangeSets must succeed, got {code} {body}"
    );
    xml_texts(&body, "ChangeSetName")
}

/// One row: what the plan that gets carried out is, and the template the plan re-using the freed
/// name states afterwards.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// `ChangeSetType`, exactly as `CreateChangeSet` carries it.
    change_set_type: &'static str,
    /// Whether the stack already carries a revision before the plan is created.
    stack_stands_first: bool,
    applied: &'static str,
    next: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a CREATE change set that brought its stack into existence",
        stack: "retired-name-create",
        change_set_type: "CREATE",
        stack_stands_first: false,
        applied: TOPIC,
        next: TOPIC_AND_GROUP,
    },
    Row {
        case: "an UPDATE change set of a stack that already carried a revision",
        stack: "retired-name-update",
        change_set_type: "UPDATE",
        stack_stands_first: true,
        applied: TOPIC_AND_GROUP,
        next: RENAMED_TOPIC,
    },
];

/// The name every row plans under, as a deployment tool does: one stable change-set name per
/// stack, probed before each deployment to find out whether a plan is outstanding.
const DEPLOY_SET: &str = "deploy-change-set";

#[tokio::test]
async fn an_executed_plans_name_addresses_no_change_set_of_its_stack() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        if row.stack_stands_first {
            let (code, body) = create_stack(&router, row.stack, TOPIC, &[]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the stack the plan updates must exist, got {code} {body}"
            );
            settle_the_store(&router, &engine).await;
        }

        let (code, body) = create_change_set(
            &router,
            row.stack,
            DEPLOY_SET,
            &[
                member("ChangeSetType", row.change_set_type),
                member("TemplateBody", row.applied),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the plan must be created, got {code} {body}"
        );
        let arn = xml_text(&body, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: CreateChangeSet answers the ARN, {body}"));
        let stack_id = xml_text(&body, "StackId").unwrap_or_else(|| {
            panic!("case {case:?}: CreateChangeSet answers the stack's id, {body}")
        });
        settle_the_store(&router, &engine).await;

        // The control: while the plan is one the stack holds, the name addresses it beside both
        // values `StackName` admits.
        for named_stack in [row.stack, stack_id.as_str()] {
            let (code, body) = describe_change_set(&router, DEPLOY_SET, Some(named_stack)).await;
            assert_eq!(
                (code, xml_text(&body, "ChangeSetId").unwrap_or_default()),
                (200, arn.clone()),
                "case {case:?}: the name must address the plan the stack holds beside \
                 {named_stack:?}, got {code} {body}"
            );
        }

        let (code, body) = execute_change_set(&router, &arn, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the plan must execute, got {code} {body}"
        );
        awaiting_execution_status(
            case,
            &router,
            &engine,
            &arn,
            execution_status::EXECUTE_COMPLETE,
            DEADLINE,
        )
        .await;

        // The execution was carried out, so the stack's change sets are retired: every operation
        // that READS a change set it resolves from a `ChangeSetName` is answered the modelled
        // not-found, naming the identifier the request carried, beside either value `StackName`
        // admits.
        let not_found = format!("ChangeSet [{DEPLOY_SET}] does not exist");
        for operation in RESOLVING_OPERATIONS {
            for named_stack in [row.stack, stack_id.as_str()] {
                let (code, body) =
                    resolving(&router, operation, DEPLOY_SET, Some(named_stack)).await;
                assert_eq!(
                    (code, refusal(&body)),
                    (404, ("ChangeSetNotFound".to_string(), not_found.clone())),
                    "case {case:?}: expected {operation} naming the retired plan beside \
                     {named_stack:?} to be answered {not_found:?}, got {code} {body}"
                );
            }
        }
        // ...and the stack reports no plan at all.
        let names = listed(case, &router, row.stack).await;
        assert!(
            names.is_empty(),
            "case {case:?}: expected the settled stack to list no change set, got {names:?}"
        );

        // The RECORD is still there, under the ARN that names it on its own: it reports the
        // execution it carried out, and a second execution of it is refused on that status
        // rather than answered as a change set that never existed.
        let (code, body) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (
                code,
                xml_text(&body, "ChangeSetId").unwrap_or_default(),
                xml_text(&body, "ExecutionStatus").unwrap_or_default(),
            ),
            (
                200,
                arn.clone(),
                execution_status::EXECUTE_COMPLETE.to_string()
            ),
            "case {case:?}: the ARN must go on addressing the executed record, got {code} {body}"
        );
        let refused = format!(
            "ChangeSet [{arn}] cannot be executed in its current execution status of [{}]",
            execution_status::EXECUTE_COMPLETE
        );
        for addressed in [arn.as_str(), DEPLOY_SET] {
            let named_stack = (addressed == DEPLOY_SET).then_some(row.stack);
            let (code, body) = execute_change_set(&router, addressed, named_stack).await;
            assert_eq!(
                (code, refusal(&body)),
                (
                    400,
                    ("InvalidChangeSetStatus".to_string(), refused.clone())
                ),
                "case {case:?}: expected the execution that happened to refuse {addressed:?}, \
                 got {code} {body}"
            );
        }

        // ...and the retired name is free: the next plan is created under it with no delete in
        // between, and is the record that name now addresses.
        let (code, body) = create_change_set(
            &router,
            row.stack,
            DEPLOY_SET,
            &[
                member("ChangeSetType", "UPDATE"),
                member("TemplateBody", row.next),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the next plan must take the freed name, got {code} {body}"
        );
        let next_arn = xml_text(&body, "Id").unwrap_or_else(|| {
            panic!("case {case:?}: CreateChangeSet answers the new record's ARN, {body}")
        });
        assert_ne!(
            next_arn, arn,
            "case {case:?}: the next plan must be a record of its own"
        );
        settle_the_store(&router, &engine).await;
        let (code, body) = describe_change_set(&router, DEPLOY_SET, Some(row.stack)).await;
        assert_eq!(
            (
                code,
                xml_text(&body, "ChangeSetId").unwrap_or_default(),
                xml_text(&body, "ExecutionStatus").unwrap_or_default(),
            ),
            (
                200,
                next_arn.clone(),
                execution_status::AVAILABLE.to_string()
            ),
            "case {case:?}: the name must address the plan the stack now holds, got {code} {body}"
        );
    }
}

/// The discriminator: an execution that has BEGUN is not one that was carried out. While the plan
/// is being applied it is still the stack's own, so the name goes on addressing it and the stack
/// goes on listing it — which is what makes the retirement above the conclusion's doing rather
/// than the execution request's.
#[tokio::test]
async fn an_execution_still_being_applied_leaves_the_name_addressing_its_plan() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        if row.stack_stands_first {
            let (code, body) = create_stack(&router, row.stack, TOPIC, &[]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the stack the plan updates must exist, got {code} {body}"
            );
            settle_the_store(&router, &engine).await;
        }
        let (code, body) = create_change_set(
            &router,
            row.stack,
            DEPLOY_SET,
            &[
                member("ChangeSetType", row.change_set_type),
                member("TemplateBody", row.applied),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the plan must be created, got {code} {body}"
        );
        let arn = xml_text(&body, "Id")
            .unwrap_or_else(|| panic!("case {case:?}: CreateChangeSet answers the ARN, {body}"));
        settle_the_store(&router, &engine).await;

        // Executed, and NOT settled: the stack operation the execution started is in flight.
        let (code, body) = execute_change_set(&router, &arn, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the plan must execute, got {code} {body}"
        );
        let (code, body) = describe_change_set(&router, &arn, None).await;
        assert_eq!(
            (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
            (200, execution_status::EXECUTE_IN_PROGRESS.to_string()),
            "case {case:?}: the execution must be in flight with the stack, got {code} {body}"
        );

        let (code, body) = describe_change_set(&router, DEPLOY_SET, Some(row.stack)).await;
        assert_eq!(
            (
                code,
                xml_text(&body, "ChangeSetId").unwrap_or_default(),
                xml_text(&body, "ExecutionStatus").unwrap_or_default(),
            ),
            (
                200,
                arn.clone(),
                execution_status::EXECUTE_IN_PROGRESS.to_string()
            ),
            "case {case:?}: the name must still address the plan being applied, got {code} {body}"
        );
        assert_eq!(
            listed(case, &router, row.stack).await,
            vec![DEPLOY_SET.to_string()],
            "case {case:?}: the stack still holds the plan being applied"
        );
    }
}
