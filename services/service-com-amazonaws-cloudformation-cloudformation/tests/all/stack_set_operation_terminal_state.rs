// SPDX-License-Identifier: CC0-1.0

//! A StackSet OPERATION reaching a terminal state, and what a stack set is free to do once it
//! has — end to end over the awsQuery wire.
//!
//! Three rules, each asserted over a table of inputs rather than over one reported request:
//!
//! 1. **An `OperationId` a stack set already holds an operation under IS that operation**: "the
//!    operation ID also functions as an idempotency token, to ensure that CloudFormation
//!    performs the StackSet operation only once, even if you retry the request multiple times",
//!    so a `DetectStackSetDrift` repeating it is answered with that operation's id, starts no
//!    second detection, and leaves the one it names exactly as it stood — whether it is still
//!    running or has already concluded. A stack set whose operations have all concluded is
//!    therefore free: `DeleteStackSet` answers 200, and every read of it afterwards is
//!    `StackSetNotFoundException`.
//! 2. **A drift detection reports both STAGES and the accounts it targeted**: the
//!    role-provisioning stage "is present with a `Status` of `NOT_APPLICABLE`" for an operation
//!    that provisions no role, the stack-instances deployment stage likewise for one that "does
//!    not deploy stack instances, such as a drift detection operation", and
//!    `TotalAccountsCount` is "the total number of accounts targeted by this StackSet
//!    operation" — the accounts whose instances the detection covered. The rows differ along
//!    the instance counts a stack set can have, which is what the account total is counted over.
//! 3. **Two spellings of one preference are a refused request, not a state error**: "you can
//!    specify either `FailureToleranceCount` or `FailureTolerancePercentage`, but not both", and
//!    likewise `MaxConcurrentCount` / `MaxConcurrentPercentage` — so a request naming both is
//!    refused 400 `ValidationError` before any stack set is resolved, whatever the store holds.
//!    The rows span every operation that takes `OperationPreferences`, both pairs, and the two
//!    state errors the refusal has to precede (a stack set that does not exist, and one holding
//!    an operation that is still running).
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client driving StackSets sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::stack_set_progress::stage_status;
use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    operation_action, operation_status,
};

use crate::harness::{
    call, member, refusal, router, router_with_engine, xml_blocks, xml_text, REGION,
    SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::list_members;
use crate::stop_stack_set_operation::hold_the_operation_open;

/// Target accounts beside the emulator's own (`Account` is `@pattern("^[0-9]{12}$")`).
const ACCOUNT_A: &str = "111111111111";
const ACCOUNT_B: &str = "222222222222";

/// The template every stack set here carries: one topic per instance.
const TEMPLATE: &str = r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#;

/// `CreateStackSet` from [`TEMPLATE`].
async fn create_stack_set(case: &str, router: &MultiServiceRouter, stack_set: &str) {
    let (status, body) = call(
        router,
        "CreateStackSet",
        &[
            member("StackSetName", stack_set),
            member("TemplateBody", TEMPLATE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStackSet to answer 200, got {status} with {body}"
    );
}

/// `DetectStackSetDrift`, optionally under an operation id the caller names.
async fn detect_drift(
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: Option<&str>,
) -> (u16, String) {
    let mut members = vec![member("StackSetName", stack_set)];
    if let Some(operation_id) = operation_id {
        members.push(member("OperationId", operation_id));
    }
    call(router, "DetectStackSetDrift", &members).await
}

/// `DescribeStackSetOperation` for one operation.
async fn describe_operation(
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: &str,
) -> (u16, String) {
    call(
        router,
        "DescribeStackSetOperation",
        &[
            member("StackSetName", stack_set),
            member("OperationId", operation_id),
        ],
    )
    .await
}

/// The `DescribeStackSetOperation` body of `operation_id` once its `Status` is terminal,
/// looked for again until it is.
///
/// An operation's conclusion is due at an instant this service records, so what this waits for
/// is that conclusion appearing — never a length of time ([`SETTLE_DEADLINE`] is the generous
/// ceiling that calls it stuck).
async fn settled_operation(
    case: &str,
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: &str,
) -> String {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = describe_operation(router, stack_set, operation_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeStackSetOperation to answer 200, got {status} with \
             {body}"
        );
        if !operation_status::is_in_flight(&xml_text(&body, "Status").unwrap_or_default()) {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the operation never left its in-flight status: {body}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The operation ids a stack set's history holds, newest first.
async fn held_operations(case: &str, router: &MultiServiceRouter, stack_set: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListStackSetOperations",
        &[member("StackSetName", stack_set)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListStackSetOperations to answer 200, got {status} with {body}"
    );
    list_members(&body, "Summaries")
        .iter()
        .filter_map(|summary| xml_text(summary, "OperationId"))
        .collect()
}

/// One named block inside some XML.
fn block(case: &str, inside: &str, tag: &str) -> String {
    xml_blocks(inside, tag)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {tag} element, got {inside}"))
}

/// The `Status` each stage of an operation reports, read off a response that carries `Stages`.
fn stage_statuses(case: &str, body: &str) -> (Option<String>, Option<String>) {
    let stages = block(case, body, "Stages");
    (
        xml_text(&block(case, &stages, "RoleProvisioning"), "Status"),
        xml_text(&block(case, &stages, "StackInstancesDeployment"), "Status"),
    )
}

// ---------------------------------------------------------------------------
// 1. A repeated operation id is the operation it names
// ---------------------------------------------------------------------------

/// Whether the repeated call lands while the detection is still running, or after it ended.
#[derive(Debug, Clone, Copy)]
enum When {
    StillRunning,
    Concluded,
}

/// RULE: a `DetectStackSetDrift` repeating the `OperationId` of an operation the stack set
/// already holds is that operation — answered with its id, starting nothing, and leaving the
/// stack set holding exactly that one operation, with the status and instants it already had.
#[tokio::test]
async fn a_repeated_detection_operation_id_is_the_detection_it_names() {
    // The token forms `ClientRequestToken` admits (`@length(1..128)`,
    // `@pattern ^[a-zA-Z0-9][-a-zA-Z0-9]*$`), crossed with when the repeat arrives.
    let rows: [(&str, &str, String, When); 3] = [
        (
            "a repeat while the detection is still running",
            "drift-replay-running",
            "7d1f0a2b-4c5d-4e6f-8a90-b1c2d3e4f506".to_string(),
            When::StillRunning,
        ),
        (
            "a repeat under the shortest token the member admits, after it concluded",
            "drift-replay-short",
            "x".to_string(),
            When::Concluded,
        ),
        (
            "a repeat under the longest token the member admits, after it concluded",
            "drift-replay-long",
            format!("o{}", "p".repeat(127)),
            When::Concluded,
        ),
    ];

    for (case, stack_set, token, when) in rows {
        let (router, engine) = router_with_engine();
        create_stack_set(case, &router, stack_set).await;

        let (status, body) = detect_drift(&router, stack_set, Some(&token)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the detection to be started, got {status} with {body}"
        );
        assert_eq!(
            xml_text(&body, "OperationId").as_deref(),
            Some(token.as_str()),
            "case {case:?}: expected the detection to run under the token named, got {body}"
        );

        let before = match when {
            When::StillRunning => {
                hold_the_operation_open(&engine, stack_set, &token);
                let (status, body) = describe_operation(&router, stack_set, &token).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the detection to be described, got {status} with \
                     {body}"
                );
                body
            }
            When::Concluded => settled_operation(case, &router, stack_set, &token).await,
        };

        // The repeat is that same operation, answered with its own id.
        let (status, body) = detect_drift(&router, stack_set, Some(&token)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the repeat to be answered, got {status} with {body}"
        );
        assert_eq!(
            xml_text(&body, "OperationId").as_deref(),
            Some(token.as_str()),
            "case {case:?}: expected the repeat to answer the operation it names, got {body}"
        );

        // ...and nothing was performed a second time: the stack set holds that one operation,
        // still reporting what it reported before the repeat.
        assert_eq!(
            held_operations(case, &router, stack_set).await,
            vec![token.clone()],
            "case {case:?}: expected the StackSet to hold exactly one operation"
        );
        let (status, after) = describe_operation(&router, stack_set, &token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the operation to be described, got {status} with {after}"
        );
        for tag in ["Status", "CreationTimestamp", "EndTimestamp"] {
            assert_eq!(
                xml_text(&after, tag),
                xml_text(&before, tag),
                "case {case:?}: expected the repeat to leave {tag} as it was, got {after}"
            );
        }
        if matches!(when, When::Concluded) {
            assert_eq!(
                xml_text(&after, "Status").as_deref(),
                Some(operation_status::SUCCEEDED),
                "case {case:?}: expected the concluded detection to stay concluded, got {after}"
            );
            assert!(
                xml_text(&after, "EndTimestamp").is_some(),
                "case {case:?}: expected the concluded detection to keep its EndTimestamp, got \
                 {after}"
            );
        }
    }
}

/// RULE: a stack set whose operations have all concluded holds nothing in progress, so it can
/// be DELETED — and a deleted stack set is no longer addressable: every read and every
/// operation naming it is `StackSetNotFoundException`, "StackSet &lt;name&gt; not found".
#[tokio::test]
async fn a_stack_set_whose_detection_concluded_can_be_deleted_and_is_then_gone() {
    const STACK_SET: &str = "drift-then-teardown";
    const TOKEN: &str = "teardown-detection-1";
    let case = "a stack set torn down after a drift detection";

    let router = router();
    create_stack_set(case, &router, STACK_SET).await;
    let (status, body) = detect_drift(&router, STACK_SET, Some(TOKEN)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the detection to be started, got {status} with {body}"
    );
    settled_operation(case, &router, STACK_SET, TOKEN).await;
    // A client that retries the detection it already ran holds nothing up either.
    let (status, body) = detect_drift(&router, STACK_SET, Some(TOKEN)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the repeated detection to be answered, got {status} with {body}"
    );

    let (status, body) = call(
        &router,
        "DeleteStackSet",
        &[member("StackSetName", STACK_SET)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteStackSet to answer 200, got {status} with {body}"
    );

    let not_found = format!("StackSet {STACK_SET} not found");
    for action in ["DescribeStackSet", "DetectStackSetDrift"] {
        let (status, body) = call(&router, action, &[member("StackSetName", STACK_SET)]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected {action} on the deleted StackSet to answer 404, got {status} \
             with {body}"
        );
        assert_eq!(
            refusal(&body),
            ("StackSetNotFoundException".to_string(), not_found.clone()),
            "case {case:?}: expected {action} to report the StackSet as gone, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. What a concluded detection reports
// ---------------------------------------------------------------------------

/// `CreateStackInstances` for one account per entry of `accounts`, in this Region, waited out
/// so the stack set is free for the detection that follows.
async fn deploy(case: &str, router: &MultiServiceRouter, stack_set: &str, accounts: &[&str]) {
    if accounts.is_empty() {
        return;
    }
    let mut members = vec![
        member("StackSetName", stack_set),
        member("Regions.member.1", REGION),
    ];
    for (index, account) in accounts.iter().enumerate() {
        members.push(member(&format!("Accounts.member.{}", index + 1), account));
    }
    let (status, body) = call(router, "CreateStackInstances", &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateStackInstances to answer 200, got {status} with {body}"
    );
    let operation_id = xml_text(&body, "OperationId")
        .unwrap_or_else(|| panic!("case {case:?}: expected an OperationId, got {body}"));
    settled_operation(case, router, stack_set, &operation_id).await;
}

/// RULE: a concluded drift detection reports a terminal `Status` with an `EndTimestamp`, both
/// stages present and `NOT_APPLICABLE`, no failed instances, and `TotalAccountsCount` over the
/// accounts whose instances it covered — and `ListStackSetOperations` reports the same.
#[tokio::test]
async fn a_concluded_detection_reports_both_stages_and_the_accounts_it_covered() {
    // The instance counts a stack set can have, which is what the account total is counted
    // over: none at all, one account, and two.
    let rows: [(&str, &str, &[&str]); 3] = [
        ("a StackSet with no stack instance", "detect-targets-none", &[]),
        (
            "a StackSet with one stack instance",
            "detect-targets-one",
            &[ACCOUNT_A],
        ),
        (
            "a StackSet with an instance in each of two accounts",
            "detect-targets-two",
            &[ACCOUNT_A, ACCOUNT_B],
        ),
    ];

    for (case, stack_set, accounts) in rows {
        let router = router();
        create_stack_set(case, &router, stack_set).await;
        deploy(case, &router, stack_set, accounts).await;

        let (status, body) = detect_drift(&router, stack_set, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the detection to be started, got {status} with {body}"
        );
        let operation_id = xml_text(&body, "OperationId")
            .unwrap_or_else(|| panic!("case {case:?}: expected an OperationId, got {body}"));

        let settled = settled_operation(case, &router, stack_set, &operation_id).await;
        assert_eq!(
            xml_text(&settled, "Action").as_deref(),
            Some(operation_action::DETECT_DRIFT),
            "case {case:?}: expected a DETECT_DRIFT operation, got {settled}"
        );
        assert_eq!(
            xml_text(&settled, "Status").as_deref(),
            Some(operation_status::SUCCEEDED),
            "case {case:?}: expected the detection to conclude, got {settled}"
        );
        assert!(
            xml_text(&settled, "EndTimestamp").is_some(),
            "case {case:?}: expected the concluded detection to report when it ended, got \
             {settled}"
        );
        assert_eq!(
            stage_statuses(case, &settled),
            (
                Some(stage_status::NOT_APPLICABLE.to_string()),
                Some(stage_status::NOT_APPLICABLE.to_string()),
            ),
            "case {case:?}: expected both stages to report that they do not apply, got {settled}"
        );
        assert_eq!(
            xml_text(&settled, "TotalAccountsCount").as_deref(),
            Some(accounts.len().to_string().as_str()),
            "case {case:?}: expected the accounts the detection targeted, got {settled}"
        );
        assert_eq!(
            xml_text(&settled, "FailedStackInstancesCount").as_deref(),
            Some("0"),
            "case {case:?}: expected no failed stack instance, got {settled}"
        );

        // The listing reports the same operation: a client polling either read sees it finish.
        let (status, listed) = call(
            &router,
            "ListStackSetOperations",
            &[member("StackSetName", stack_set)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStackSetOperations to answer 200, got {status} with \
             {listed}"
        );
        let summary = list_members(&listed, "Summaries")
            .into_iter()
            .find(|summary| xml_text(summary, "OperationId").as_deref() == Some(&operation_id))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the detection to be listed, got {listed}")
            });
        assert_eq!(
            xml_text(&summary, "Status").as_deref(),
            Some(operation_status::SUCCEEDED),
            "case {case:?}: expected the listing to report the detection concluded, got {summary}"
        );
        assert!(
            xml_text(&summary, "EndTimestamp").is_some(),
            "case {case:?}: expected the listing to report when it ended, got {summary}"
        );
        assert_eq!(
            stage_statuses(case, &summary),
            (
                Some(stage_status::NOT_APPLICABLE.to_string()),
                Some(stage_status::NOT_APPLICABLE.to_string()),
            ),
            "case {case:?}: expected the listing to report both stages, got {summary}"
        );
        assert_eq!(
            xml_text(&summary, "TotalAccountsCount").as_deref(),
            Some(accounts.len().to_string().as_str()),
            "case {case:?}: expected the listing to report the accounts targeted, got {summary}"
        );
        assert_eq!(
            xml_text(&summary, "FailedStackInstancesCount").as_deref(),
            Some("0"),
            "case {case:?}: expected the listing to report no failed stack instance, got {summary}"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. Two spellings of one preference are a refused request
// ---------------------------------------------------------------------------

/// One row of the preferences table: the operation under test, the members its request needs
/// beside the preference pair, and the pair it states both spellings of.
struct Preferences {
    case: &'static str,
    action: &'static str,
    /// The members the request states beside the conflicting pair.
    extra: &'static [(&'static str, &'static str)],
    /// The two members of one pair, in the order the message names them.
    pair: (&'static str, &'static str),
    /// The values the pair is stated with — a count and a percentage, both inside their
    /// `@range`s, so what is refused is the pair and not either value.
    values: (&'static str, &'static str),
}

/// The stack set these rows name, which only the last two rows create.
const PREFERENCES_STACK_SET: &str = "preference-pairs";

/// The rows: every operation that takes `OperationPreferences`, over both pairs.
const PREFERENCES: &[Preferences] = &[
    Preferences {
        case: "DetectStackSetDrift naming both failure tolerances",
        action: "DetectStackSetDrift",
        extra: &[],
        pair: ("FailureToleranceCount", "FailureTolerancePercentage"),
        values: ("1", "50"),
    },
    Preferences {
        case: "DetectStackSetDrift naming both maximum concurrencies",
        action: "DetectStackSetDrift",
        extra: &[],
        pair: ("MaxConcurrentCount", "MaxConcurrentPercentage"),
        values: ("1", "50"),
    },
    Preferences {
        case: "CreateStackInstances naming both failure tolerances",
        action: "CreateStackInstances",
        extra: &[("Accounts.member.1", ACCOUNT_A), ("Regions.member.1", REGION)],
        pair: ("FailureToleranceCount", "FailureTolerancePercentage"),
        values: ("0", "100"),
    },
    Preferences {
        case: "UpdateStackInstances naming both maximum concurrencies",
        action: "UpdateStackInstances",
        extra: &[("Accounts.member.1", ACCOUNT_A), ("Regions.member.1", REGION)],
        pair: ("MaxConcurrentCount", "MaxConcurrentPercentage"),
        values: ("2", "100"),
    },
    Preferences {
        case: "DeleteStackInstances naming both failure tolerances",
        action: "DeleteStackInstances",
        extra: &[
            ("Accounts.member.1", ACCOUNT_A),
            ("Regions.member.1", REGION),
            ("RetainStacks", "true"),
        ],
        pair: ("FailureToleranceCount", "FailureTolerancePercentage"),
        values: ("1", "1"),
    },
    Preferences {
        case: "UpdateStackSet naming both maximum concurrencies",
        action: "UpdateStackSet",
        extra: &[("UsePreviousTemplate", "true")],
        pair: ("MaxConcurrentCount", "MaxConcurrentPercentage"),
        values: ("1", "99"),
    },
    Preferences {
        case: "ImportStacksToStackSet naming both failure tolerances",
        action: "ImportStacksToStackSet",
        extra: &[("StackIds.member.1", "imported-stack")],
        pair: ("FailureToleranceCount", "FailureTolerancePercentage"),
        values: ("0", "0"),
    },
];

/// RULE: a request stating both spellings of one preference is refused 400 `ValidationError`
/// with the sentence naming that pair — and it is refused BEFORE any stack set is resolved, so a
/// stack set that does not exist does not turn the refusal into a not-found one.
#[tokio::test]
async fn both_spellings_of_one_preference_are_refused_before_any_state_is_read() {
    for row in PREFERENCES {
        let case = row.case;
        // No stack set at all: were the request judged against the store first, every row here
        // would be the not-found refusal instead.
        let router = router();
        let mut members = vec![member("StackSetName", PREFERENCES_STACK_SET)];
        for (key, value) in row.extra {
            members.push(member(key, value));
        }
        members.push(member(
            &format!("OperationPreferences.{}", row.pair.0),
            row.values.0,
        ));
        members.push(member(
            &format!("OperationPreferences.{}", row.pair.1),
            row.values.1,
        ));
        let (status, body) = call(&router, row.action, &members).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} with {body}"
        );
        let expected = format!(
            "Exactly one of {} or {} must be specified",
            row.pair.0, row.pair.1
        );
        assert_eq!(
            refusal(&body),
            ("ValidationError".to_string(), expected),
            "case {case:?}: expected the pair to be named as the request's own error, got {body}"
        );
    }
}

/// RULE: the same refusal precedes the SINGLE-FLIGHT one too — a client that sent a malformed
/// `OperationPreferences` is told its request is invalid, not to come back later.
#[tokio::test]
async fn a_conflicting_preference_is_refused_while_an_operation_is_still_running() {
    const STACK_SET: &str = "preference-pairs-in-flight";
    const TOKEN: &str = "held-detection-1";
    let case = "a malformed OperationPreferences while a detection is running";

    let (router, engine) = router_with_engine();
    create_stack_set(case, &router, STACK_SET).await;
    let (status, body) = detect_drift(&router, STACK_SET, Some(TOKEN)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the detection to be started, got {status} with {body}"
    );
    hold_the_operation_open(&engine, STACK_SET, TOKEN);

    // A second detection under a DIFFERENT id is the single-flight refusal...
    let (status, body) = detect_drift(&router, STACK_SET, Some("anotherToken-2")).await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected a second detection to be refused, got {status} with {body}"
    );
    assert_eq!(
        xml_text(&body, "Code").as_deref(),
        Some("OperationInProgressException"),
        "case {case:?}: expected the single-flight refusal, got {body}"
    );

    // ...but a request whose own preferences cannot hold together is refused for THAT, since
    // nothing about the store could make it valid.
    let (status, body) = call(
        &router,
        "DetectStackSetDrift",
        &[
            member("StackSetName", STACK_SET),
            member("OperationId", "anotherToken-3"),
            member("OperationPreferences.FailureToleranceCount", "1"),
            member("OperationPreferences.FailureTolerancePercentage", "50"),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the malformed request to be refused, got {status} with {body}"
    );
    assert_eq!(
        refusal(&body),
        (
            "ValidationError".to_string(),
            "Exactly one of FailureToleranceCount or FailureTolerancePercentage must be \
             specified"
                .to_string()
        ),
        "case {case:?}: expected the request's own error, got {body}"
    );
}
