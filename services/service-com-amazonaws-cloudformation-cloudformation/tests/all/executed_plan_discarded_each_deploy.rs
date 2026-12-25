// SPDX-License-Identifier: CC0-1.0

//! The deploy CYCLE a deployment tool repeats against one stack: plan under a fixed change-set
//! name, execute the plan, wait for the stack to settle, then discard the change set it just
//! executed — and plan the next deployment under that same name.
//!
//! The rule every case here holds the service to: `DeleteChangeSet` discards the record of a
//! change set whose execution has SETTLED, whatever that execution came to and whatever the plan
//! was — the stack's own creation, or a change to a revision that stack already carried — and
//! answers the operation's own empty result: HTTP 200, the `DeleteChangeSetResponse` envelope
//! carrying a `RequestId` and no member of its own (the modelled output shape declares none), and
//! no error. The call takes nothing but the change set it addressed — the record its
//! `ChangeSetName` resolves: the stack the executed plan changed stays in the status that
//! execution left it and keeps every resource it applied, a request that addresses no record at
//! all is the same empty success that takes nothing, and asking twice changes nothing — so the
//! plan, execute and tidy-up cycle runs again over the same stack under the very same name.
//!
//! WHICH requests reach the record of the execution: its own ARN does, for as long as the record
//! is there, and the name the plan deployed under does not — the execution that was carried out
//! retired the stack's change sets, so a delete carrying that name addresses no record and the
//! executed record stays where it is (`executed_change_set_delete_refusal.rs` holds that same
//! rule over each change-set type). The name is free for the next round either way, which is
//! what lets the cycle repeat.
//!
//! The table spans the ROUND of the cycle — a deployment tool diverged on the second round, which
//! is one row here — the kind of change each round plans (a stack brought into existence, a
//! resource of another type added, a property changed in place), and both forms `ChangeSetName`
//! admits: the executed record's own ARN, and the name it deployed under beside its stack.
//!
//! `change_set_status_refusals.rs` holds the same guard over every `ExecutionStatus` the model
//! declares and `executed_change_set_delete_refusal.rs` over one execution's conclusion; this
//! suite is the repeated client cycle. The call helpers, the readers of the stack's plans and
//! resources, the empty-result assertion and the addressing enum every such suite shares live in
//! `change_set_lifecycle.rs`.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::execution_status;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, awaiting_execution_status, create_change_set, delete_change_set,
    deployed_logical_ids, describe_change_set, execute_change_set, listed_change_set_names,
    settle_the_store, AddressedBy, DEPLOY_SET,
};
use crate::harness::{member, refusal, router_with_engine, xml_text};
use crate::stack_lifecycle::describe_stack;

const TOPIC: &str = r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"}}}"#;
const TOPIC_AND_GROUP: &str =
    r#"{"Resources":{"A":{"Type":"AWS::SNS::Topic"},"G":{"Type":"AWS::Logs::LogGroup"}}}"#;
const RENAMED_TOPIC_AND_GROUP: &str = r#"{"Resources":{
        "A":{"Type":"AWS::SNS::Topic","Properties":{"DisplayName":"renamed"}},
        "G":{"Type":"AWS::Logs::LogGroup"}}}"#;

/// What each round plans, and the logical ids the stack must carry once that round's plan has
/// been carried out: the stack is brought into existence, then a resource of another type is
/// added, then a property of one is changed in place — so the cycle is driven over the kinds of
/// change a redeployment makes rather than over one of them.
const ROUNDS: [(&str, &[&str]); 3] = [
    (TOPIC, &["A"]),
    (TOPIC_AND_GROUP, &["A", "G"]),
    (RENAMED_TOPIC_AND_GROUP, &["A", "G"]),
];

/// How long a round waits for the change set to report the conclusion of the stack operation its
/// execution started. Far longer than the spans this emulator gives a transition, so neither a
/// loaded nor a fast host can decide a case: what is asserted is the CONDITION, never the time it
/// took. The waiter itself is the shared
/// [`crate::change_set_lifecycle::awaiting_execution_status`].
const EXECUTION_DEADLINE: Duration = Duration::from_secs(180);

#[tokio::test]
async fn every_deploy_discards_the_plan_its_execution_carried_out() {
    for addressed_by in [AddressedBy::Arn, AddressedBy::NameAndStack] {
        let (router, engine) = router_with_engine();
        let stack = format!("deploy-cycle-{addressed_by:?}").to_lowercase();
        // The ARN each round's plan reported, so no round can be answered with another's record.
        let mut arns: Vec<String> = Vec::new();

        for (round, (template, expected_ids)) in ROUNDS.iter().enumerate() {
            let case = format!("{addressed_by:?} round {round}");
            let change_set_type = if round == 0 { "CREATE" } else { "UPDATE" };
            let (code, body) = create_change_set(
                &router,
                &stack,
                DEPLOY_SET,
                &[
                    member("ChangeSetType", change_set_type),
                    member("TemplateBody", template),
                ],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: the round must plan under the shared name, got {code} {body}"
            );
            let arn = xml_text(&body, "Id").unwrap_or_else(|| {
                panic!("case {case:?}: CreateChangeSet answers the change set's ARN")
            });
            assert!(
                !arns.contains(&arn),
                "case {case:?}: expected a record of its own, got the ARN {arn:?} an earlier \
                 round already reported"
            );
            arns.push(arn.clone());
            settle_the_store(&router, &engine).await;

            let (code, body) = execute_change_set(&router, DEPLOY_SET, Some(&stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the round's plan must execute, got {code} {body}"
            );
            awaiting_execution_status(
                &case,
                &router,
                &engine,
                &arn,
                execution_status::EXECUTE_COMPLETE,
                EXECUTION_DEADLINE,
            )
            .await;

            // What the stack looks like after the deployment and BEFORE the delete: the delete
            // must leave all of it exactly as it is.
            let (code, deployed) = describe_stack(&router, &stack).await;
            let status_before = xml_text(&deployed, "StackStatus").unwrap_or_default();
            assert_eq!(
                code, 200,
                "case {case:?}: the deployed stack must be readable, got {code} {deployed}"
            );
            assert!(
                status_before.ends_with("_COMPLETE"),
                "case {case:?}: the execution must have carried the change through, got \
                 {status_before:?}"
            );

            // The delete the tool issues straight after the execution settles, in the form it
            // addresses the change set by. Its own ARN reaches the record of that execution: the
            // execution has settled, so the record is CloudFormation's to discard whatever the
            // plan was. The name the plan deployed under reaches nothing — that execution
            // retired the stack's change sets — so the call is the same empty success and the
            // record stays where it is. Either way the call is answered with the operation's own
            // empty result.
            let addressed = match addressed_by {
                AddressedBy::Arn => arn.as_str(),
                AddressedBy::NameAndStack => DEPLOY_SET,
            };
            let (code, body) = delete_change_set(&router, addressed, Some(&stack)).await;
            assert_empty_delete_result(&case, code, &body);
            // ...and asking again changes nothing: the same request is the same empty success,
            // now addressing no record at all.
            let (code, body) = delete_change_set(&router, addressed, Some(&stack)).await;
            assert_empty_delete_result(&format!("{case} repeated"), code, &body);

            // What the delete reached: the ARN took the record away, so a read of it is the
            // modelled not-found; the retired name took nothing, so the record of the execution
            // is still there under its ARN.
            let (code, body) = describe_change_set(&router, &arn, None).await;
            match addressed_by {
                AddressedBy::Arn => assert_eq!(
                    (code, refusal(&body)),
                    (
                        404,
                        (
                            "ChangeSetNotFound".to_string(),
                            format!("ChangeSet [{arn}] does not exist"),
                        ),
                    ),
                    "case {case:?}: expected the discarded record to read back as not found, \
                     got {code} {body}"
                ),
                AddressedBy::NameAndStack => assert_eq!(
                    (code, xml_text(&body, "ExecutionStatus").unwrap_or_default()),
                    (200, execution_status::EXECUTE_COMPLETE.to_string()),
                    "case {case:?}: a delete carrying the retired name reaches no record, so \
                     the executed record stays, got {code} {body}"
                ),
            }

            // The stack holds no plan, so the next round plans under the same name...
            let names = listed_change_set_names(&case, &router, &stack).await;
            assert!(
                names.is_empty(),
                "case {case:?}: expected the stack to hold no plan, got {names:?}"
            );
            // ...and the delete took nothing of the stack itself: it is in the status its
            // execution left it in and carries every resource that execution applied.
            let (code, after) = describe_stack(&router, &stack).await;
            assert_eq!(
                (code, xml_text(&after, "StackStatus").unwrap_or_default()),
                (200, status_before.clone()),
                "case {case:?}: discarding a plan leaves its stack alone, got {code} {after}"
            );
            let expected: Vec<String> = {
                let mut ids: Vec<String> =
                    expected_ids.iter().map(|id| (*id).to_string()).collect();
                ids.sort();
                ids
            };
            let carried = deployed_logical_ids(&case, &router, &stack).await;
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the stack to carry {expected:?}, got {carried:?}"
            );
        }
    }
}
