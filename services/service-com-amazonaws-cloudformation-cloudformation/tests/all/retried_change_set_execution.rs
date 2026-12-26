// SPDX-License-Identifier: CC0-1.0

//! A repeated `ExecuteChangeSet` carrying the token the first one ran under.
//!
//! RULE: `ExecuteChangeSetInput$ClientRequestToken` is "a unique identifier for this
//! `ExecuteChangeSet` request", so the token names ONE execution of ONE change set: a call
//! repeating it for that same change set is a RETRY of that one request and is answered as the
//! first was — HTTP 200, the empty `ExecuteChangeSetResult`, with the stack, its resources and
//! its template left exactly as that execution left them — whatever execution status the plan
//! has reached by then, while the same token presented for ANOTHER change set of the stack
//! names another operation and is the duplicate submission `TokenAlreadyExistsException`
//! refuses ("A client request token already exists", `httpError` 400) with nothing applied.
//!
//! That is what makes the member a *client request* token: every SDK and the CLI retry
//! `ExecuteChangeSet` on a transport error under the token they sent, so the retry of a
//! deployment that did go through must not be answered as a refusal.
//!
//! The rows differ along what the rule generalises over: whether the executed plan is the
//! change set that BRINGS ITS STACK INTO EXISTENCE (`ChangeSetType=CREATE`) or one that
//! updates a stack already there, HOW the retry addresses the change set (by the name it was
//! created under beside its stack, or by the change set's own ARN, the two forms
//! `ChangeSetName` admits), and the token's own value across the published bounds of
//! `ClientRequestToken` (`@length(1..128)`, `@pattern("^[a-zA-Z0-9][-a-zA-Z0-9]*$")`).
//!
//! Everything goes over the awsQuery wire of the router the harness builds, so what is
//! asserted is what a client sees.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    create_change_set, create_creating_change_set, deployed_logical_ids, settle_the_store,
    stack_once_settled,
};
use crate::harness::{
    call, create_stack, get_template, member, router_with_engine, xml_text, SETTLE_DEADLINE,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The wire code a request presenting a token another operation of the stack already claimed
/// is refused under (`TokenAlreadyExistsException`'s `awsQueryError` code).
const ALREADY_USED: &str = "TokenAlreadyExistsException";

/// The template the executed plan deploys.
const DEPLOYED: &str =
    r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// The template a row's stack already carries where the executed plan UPDATES it, so the plan
/// really changes something ("No updates are to be performed." is what a plan changing nothing
/// would settle as).
const IN_FORCE: &str =
    r#"{"Resources":{"Kept":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// A third template, for the plan a row presents the spent token for: it declares a resource
/// neither of the two above does, so whether it was applied is readable off the stack.
const NEVER_APPLIED: &str = r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"},"Unwanted":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

/// The name every row's executed plan is created under.
const PLAN: &str = "initial";

/// The name of the plan a row presents the already-spent token for.
const SECOND_PLAN: &str = "second";

/// How a retry ADDRESSES the change set it repeats — the two forms `ChangeSetName` takes ("if
/// you specified the name of a change set, specify the stack name or ID that's associated with
/// the change set", and the change set's own ARN, which names it on its own).
#[derive(Clone, Copy, Debug)]
enum Addressed {
    /// The name the plan was created under, with the stack beside it.
    NameWithStack,
    /// The change set's own ARN, alone.
    Arn,
}

/// One row: one stack, one executed plan, one token.
struct Case {
    case: &'static str,
    stack: &'static str,
    /// Whether the executed plan is the change set that creates its stack.
    creates_the_stack: bool,
    addressed: Addressed,
    /// The `ClientRequestToken` the execution runs under.
    token: String,
}

/// The table. The token values span the published bounds of the modelled member
/// (`@length(1..128)`, `@pattern("^[a-zA-Z0-9][-a-zA-Z0-9]*$")`): one character, a
/// digit-leading value, a hyphenated one and one at the 128-character maximum.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a CREATE plan retried by name, one-character token",
            stack: "retry-create-name",
            creates_the_stack: true,
            addressed: Addressed::NameWithStack,
            token: "a".to_string(),
        },
        Case {
            case: "a CREATE plan retried by the change set's own ARN",
            stack: "retry-create-arn",
            creates_the_stack: true,
            addressed: Addressed::Arn,
            token: "Console-ExecuteChangeSet-7f59c3cf-00d2-40c7-b2ff-e75db0987002".to_string(),
        },
        Case {
            case: "an UPDATE plan retried by name, digit-leading token",
            stack: "retry-update-name",
            creates_the_stack: false,
            addressed: Addressed::NameWithStack,
            token: "0".to_string(),
        },
        Case {
            case: "an UPDATE plan retried by ARN, a 128-character token",
            stack: "retry-update-arn",
            creates_the_stack: false,
            addressed: Addressed::Arn,
            token: format!("t{}", "a".repeat(127)),
        },
    ]
}

/// `ExecuteChangeSet` as a client sends it: the change set, the stack beside it when the case
/// names one, and the token when it carries one.
async fn execute(
    router: &MultiServiceRouter,
    change_set: &str,
    stack: Option<&str>,
    token: Option<&str>,
) -> (u16, String) {
    let mut members = vec![member("ChangeSetName", change_set)];
    if let Some(stack) = stack {
        members.push(member("StackName", stack));
    }
    if let Some(token) = token {
        members.push(member("ClientRequestToken", token));
    }
    call(router, "ExecuteChangeSet", &members).await
}

/// Assert one answer is `ExecuteChangeSet`'s own empty result: HTTP 200, its envelope, a
/// request id in it and no error element — the modelled `ExecuteChangeSetOutput` declares no
/// member at all.
fn assert_empty_execute_result(case: &str, http_status: u16, body: &str) {
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected the execution to be answered, got {http_status} {body}"
    );
    assert!(
        body.contains("<ExecuteChangeSetResponse"),
        "case {case:?}: expected an ExecuteChangeSetResponse envelope, got {body}"
    );
    assert!(
        xml_text(body, "RequestId").is_some(),
        "case {case:?}: the response must carry a RequestId, got {body}"
    );
    assert!(
        !body.contains("<Error>"),
        "case {case:?}: the retry must not be refused, got {body}"
    );
}

/// The resources the stack carries and the template it holds, which is what "the stack is
/// untouched" is read off.
async fn stack_contents(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> (Vec<String>, String) {
    let resources = deployed_logical_ids(case, router, stack).await;
    let (code, body) = get_template(router, stack, None).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetTemplate must succeed, got {code} {body}"
    );
    (
        resources,
        xml_text(&body, "TemplateBody").unwrap_or_default(),
    )
}

/// Create the row's executed plan and answer its ARN.
async fn planned(
    case: &str,
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Case,
) -> String {
    let (code, body) = if row.creates_the_stack {
        create_creating_change_set(router, row.stack, PLAN, DEPLOYED).await
    } else {
        let (code, created) = create_stack(router, row.stack, IN_FORCE, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the stack the plan updates must be created, got {code} {created}"
        );
        stack_once_settled(case, router, engine, row.stack, SETTLE_DEADLINE).await;
        create_change_set(
            router,
            row.stack,
            PLAN,
            &[member("TemplateBody", DEPLOYED)],
        )
        .await
    };
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must be created, got {code} {body}"
    );
    let id = xml_text(&body, "Id")
        .unwrap_or_else(|| panic!("case {case:?}: expected the change set's Id, got {body}"));
    settle_the_store(router, engine).await;
    id
}

/// RULE (above): a repeat of `ExecuteChangeSet` under the token that already executed that very
/// change set is that same request — answered 200, with nothing applied again — while the same
/// token presented for another plan of the stack is refused and applies nothing.
#[tokio::test]
async fn a_retried_execution_under_its_own_token_changes_nothing() {
    let (router, engine) = router_with_engine();

    for row in cases() {
        let case = row.case;
        let token = row.token.as_str();
        let change_set_arn = planned(case, &router, &engine, &row).await;

        // The execution itself, as a deploy tool makes it: by name, beside the stack.
        let (code, executed) = execute(&router, PLAN, Some(row.stack), Some(token)).await;
        assert_empty_execute_result(case, code, &executed);

        // The retry while the operation this execution opened is still IN FLIGHT is that same
        // request too: the token is what says so, and the stack's own status does not refuse it.
        let (code, retried) = execute(&router, PLAN, Some(row.stack), Some(token)).await;
        assert_empty_execute_result(
            &format!("{case} (retried while the operation is in flight)"),
            code,
            &retried,
        );

        // The execution concludes, and what the stack then holds is what a retry must leave
        // alone.
        let settled = stack_once_settled(case, &router, &engine, row.stack, SETTLE_DEADLINE).await;
        let reported = xml_text(&settled, "StackStatus").unwrap_or_default();
        let expected = if row.creates_the_stack {
            status::CREATE_COMPLETE
        } else {
            status::UPDATE_COMPLETE
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: the execution must settle the stack in {expected}, got \
             {reported:?} {settled}"
        );
        let before = stack_contents(case, &router, row.stack).await;

        // ...and the retry of the CARRIED-OUT execution, addressed as the row says.
        let (addressed, beside) = match row.addressed {
            Addressed::NameWithStack => (PLAN, Some(row.stack)),
            Addressed::Arn => (change_set_arn.as_str(), None),
        };
        let (code, retried) = execute(&router, addressed, beside, Some(token)).await;
        assert_empty_execute_result(
            &format!("{case} (retried once the execution was carried out)"),
            code,
            &retried,
        );

        let after_retry = stack_once_settled(case, &router, &engine, row.stack, SETTLE_DEADLINE)
            .await;
        let reported = xml_text(&after_retry, "StackStatus").unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {case:?}: the retry must leave the stack in {expected}, got {reported:?} \
             {after_retry}"
        );
        assert_eq!(
            stack_contents(case, &router, row.stack).await,
            before,
            "case {case:?}: the retry must leave the stack's resources and template alone"
        );

        // The token names THAT execution: another plan of the same stack presented under it is
        // the duplicate submission the modelled error refuses.
        let (code, second) = create_change_set(
            &router,
            row.stack,
            SECOND_PLAN,
            &[member("TemplateBody", NEVER_APPLIED)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the second plan must be created, got {code} {second}"
        );
        settle_the_store(&router, &engine).await;
        let (code, refused) = execute(&router, SECOND_PLAN, Some(row.stack), Some(token)).await;
        assert_eq!(
            code, 400,
            "case {case:?}: a second plan under the spent token must be refused, got {code} \
             {refused}"
        );
        let wire_code = xml_text(&refused, "Code");
        assert_eq!(
            wire_code.as_deref(),
            Some(ALREADY_USED),
            "case {case:?}: expected the wire code {ALREADY_USED}, got {wire_code:?} {refused}"
        );
        let message = xml_text(&refused, "Message").unwrap_or_default();
        assert!(
            message.contains(token),
            "case {case:?}: the refusal must name the token the request reused ({token:?}), \
             got {message:?}"
        );
        assert_eq!(
            stack_contents(case, &router, row.stack).await,
            before,
            "case {case:?}: the refused execution must apply nothing"
        );
    }
}

/// The token is what makes the retry a retry: a repeat of `ExecuteChangeSet` carrying NO token
/// asks for no idempotency at all, so the change set's own execution status refuses it — "the
/// specified change set can't be used to update the stack", the modelled
/// `InvalidChangeSetStatusException`.
#[tokio::test]
async fn a_repeat_without_the_token_is_refused_on_the_execution_status() {
    let (router, engine) = router_with_engine();
    let stack = "retry-untokened";
    let case = "a repeat carrying no client request token";

    let (code, created) = create_creating_change_set(&router, stack, PLAN, DEPLOYED).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must be created, got {code} {created}"
    );
    let change_set_arn = xml_text(&created, "Id")
        .unwrap_or_else(|| panic!("case {case:?}: expected the change set's Id, got {created}"));
    settle_the_store(&router, &engine).await;

    let (code, executed) = execute(&router, PLAN, Some(stack), Some("untokened-execution")).await;
    assert_empty_execute_result(case, code, &executed);
    stack_once_settled(case, &router, &engine, stack, SETTLE_DEADLINE).await;

    // The record is addressed by its ARN: the plan an execution carried out is no longer a
    // change set the stack holds under its name.
    let (code, refused) = execute(&router, &change_set_arn, None, None).await;
    assert_eq!(
        code, 400,
        "case {case:?}: a repeat without a token must be refused, got {code} {refused}"
    );
    let wire_code = xml_text(&refused, "Code");
    assert_eq!(
        wire_code.as_deref(),
        Some("InvalidChangeSetStatus"),
        "case {case:?}: expected the execution-status refusal, got {wire_code:?} {refused}"
    );

    // ...and so is a repeat under a token NOTHING of this stack has claimed: it is not the
    // retry of any request.
    let (code, refused) = execute(&router, &change_set_arn, None, Some("another-token")).await;
    assert_eq!(
        code, 400,
        "case {case:?}: a repeat under an unclaimed token must be refused, got {code} {refused}"
    );
    let wire_code = xml_text(&refused, "Code");
    assert_eq!(
        wire_code.as_deref(),
        Some("InvalidChangeSetStatus"),
        "case {case:?}: expected the execution-status refusal, got {wire_code:?} {refused}"
    );
}
