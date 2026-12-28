// SPDX-License-Identifier: CC0-1.0

//! The WORDS of three refusals this service writes itself — not the constraint envelope the
//! boundary walk states (`tests/all/refused_subject_follows_the_member_shape.rs`), but the
//! sentences a HANDLER chooses once the request is well formed — driven end-to-end over the
//! same `MultiServiceRouter` the emulator boots.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one request:
//!
//! 1. **A read of a test RESULT it cannot resolve names the TEST and nothing else**: the
//!    refusal is `404` `ResourceNotFoundException` carrying
//!    `Test case not found for test case id: <testCaseId>` — the id the request's URI
//!    carried is the only variable part, and neither the policy ARN nor the build workflow id
//!    the same URI spells appears in it. The rows span WHY the result cannot be resolved (a
//!    test this policy never minted, a test another policy holds, a test this policy holds
//!    that no test workflow has run) and the FORM of the id refused, over two policies.
//! 2. **A create re-submitting the router that already holds a name states that name and its
//!    holder**:
//!    the refusal is `400` `ConflictException` carrying
//!    `A router named <promptRouterName> already exists: <routerId>.` — the name comes from
//!    the request and the id from the router holding it, and that router still
//!    reads back `200`. A
//!    create asking for a DIFFERENT router under that name is the
//!    other refusal, held by [`crate::prompt_router_name_collision_is_a_conflict`].
//!    The rows span the name's form and length, including the modelled maximum.
//! 3. **A delete refused for a stale `lastUpdatedAt` states the concurrency fault alone**:
//!    the refusal is `400` `ConflictException` carrying one FIXED sentence about the
//!    `lastUpdateTime` provided, over two policies and two workflows of different types and
//!    statuses, and instants on both sides of the stored one — so no part of the request
//!    reaches it.
//!
//! Every status and error class is derived from the model, cited per rule
//! (`smithy_query(query="operation",operation="GetAutomatedReasoningPolicyTestResult,CreatePromptRouter,DeleteAutomatedReasoningPolicyBuildWorkflow")`:
//! `ResourceNotFoundException` 404, `ConflictException` 400, `ValidationException` 400). The
//! requests go through
//! `crate::support` — the ONE harness every suite in this crate drives the emulator with.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use crate::automated_reasoning_policy_test_cases::{create_policy, create_test_case};
use crate::support::{
    at_millis, emulator, epoch_millis, label, seed_build_workflow, Emulator, Reply, REGION,
};

// ---------------------------------------------------------------------------------------
// 1. `GetAutomatedReasoningPolicyTestResult` names the test it cannot resolve.
// ---------------------------------------------------------------------------------------

/// A `AutomatedReasoningPolicyTestCaseId` nothing mints, in the `^[0-9A-Z]{12}$` form the
/// member admits (`smithy_query(query="shape",shape="AutomatedReasoningPolicyTestCaseId")`).
const UNMINTED_TEST_CASE_IDS: &[&str] = &["ZZZZZZZZZZZZ", "AAAAAAAAAAAA", "0123456789AB"];

/// One value `AutomatedReasoningPolicyBuildWorkflowType` declares (`query="shape"`), for the
/// workflows these rows run their tests against.
const INGEST_CONTENT: &str = "INGEST_CONTENT";

/// Another, so a row that needs a second workflow does not reuse the first one's type.
const REFINE_POLICY: &str = "REFINE_POLICY";

/// `GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/test-cases/{testCaseId}/test-results`,
/// as the model binds the operation: three path labels.
async fn get_test_result(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    test_case_id: &str,
) -> Reply {
    emu.call(
        "GET",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{}/test-cases/{}/test-results",
            label(policy_arn),
            label(build_workflow_id),
            label(test_case_id)
        ),
        None,
    )
    .await
}

/// A build workflow of `policy_arn` holding the terminal status a test workflow may run
/// against, seeded through the ONE harness every suite of this crate seeds this record with
/// so a seeded workflow is the workflow a start would have left — and seeded rather than
/// waited for, so no row sleeps.
fn completed_workflow(emu: &Emulator, policy_arn: &str, workflow_type: &str) -> String {
    seed_build_workflow(
        emu,
        policy_arn,
        workflow_type,
        Duration::from_secs(3_600),
        |record| {
            record.status = bedrock::state::BUILD_WORKFLOW_STATUS_COMPLETED;
            record.forget_owed_transitions();
        },
    )
}

/// A test of `policy_arn` carrying `claim`, as its `testCaseId`.
async fn test_case(emu: &Emulator, policy_arn: &str, claim: &str) -> String {
    let created = create_test_case(
        emu,
        policy_arn,
        json!({
            "guardContent": claim,
            // One value of `AutomatedReasoningCheckResult` (`query="shape"`).
            "expectedAggregatedFindingsResult": "VALID",
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {claim:?}: CreateAutomatedReasoningPolicyTestCase must answer 200, got {} {:?}",
        created.status, created.body
    );
    created.text("testCaseId")
}

/// `POST /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/test-workflows`:
/// every test the policy holds runs against that workflow.
async fn start_test_workflow(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) {
    let started = emu
        .call(
            "POST",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{}/test-workflows",
                label(policy_arn),
                label(build_workflow_id)
            ),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "case {build_workflow_id:?}: StartAutomatedReasoningPolicyTestWorkflow must answer \
         200, got {} {:?}",
        started.status, started.body
    );
}

/// The sentence a read of a result it cannot resolve must carry, for the test the request
/// named.
fn test_case_not_found(test_case_id: &str) -> String {
    format!("Test case not found for test case id: {test_case_id}")
}

#[tokio::test]
async fn a_test_result_read_names_only_the_test_it_cannot_resolve() {
    let emu = emulator();
    let policy_arn = create_policy(&emu, "result wording policy").await;
    let other_arn = create_policy(&emu, "other result wording policy").await;
    let workflow_id = completed_workflow(&emu, &policy_arn, INGEST_CONTENT);
    let other_workflow_id = completed_workflow(&emu, &other_arn, REFINE_POLICY);

    // A test of each policy, and a run of each policy's tests: the rows below are refused
    // for the test they name and not against an empty store.
    let run = test_case(&emu, &policy_arn, "returns close after 30 days").await;
    let other_run = test_case(&emu, &other_arn, "refunds are issued in full").await;
    start_test_workflow(&emu, &policy_arn, &workflow_id).await;
    start_test_workflow(&emu, &other_arn, &other_workflow_id).await;
    // A test minted AFTER the test workflow started: the policy holds it and no run of it
    // exists, which is the third reason a result cannot be resolved.
    let unrun = test_case(&emu, &policy_arn, "exchanges need the receipt").await;

    let mut rows: Vec<(String, String, String, String)> = Vec::new();
    for unminted in UNMINTED_TEST_CASE_IDS {
        rows.push((
            format!("the test {unminted}, which nothing minted"),
            policy_arn.clone(),
            workflow_id.clone(),
            (*unminted).to_string(),
        ));
    }
    rows.push((
        "the test another policy holds".to_string(),
        policy_arn.clone(),
        workflow_id.clone(),
        other_run.clone(),
    ));
    rows.push((
        "this policy's test under the other policy's workflow".to_string(),
        other_arn.clone(),
        other_workflow_id.clone(),
        run.clone(),
    ));
    rows.push((
        "the test no test workflow has run".to_string(),
        policy_arn.clone(),
        workflow_id.clone(),
        unrun.clone(),
    ));

    for (case, arn, workflow, test) in rows {
        let reply = get_test_result(&emu, &arn, &workflow, &test).await;
        assert_eq!(
            (reply.status, reply.error.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?}",
            reply.status,
            reply.body
        );
        let expected = test_case_not_found(&test);
        let stated = reply.text("message");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        // The invariant the whole-message assertion rests on, stated on its own so a failure
        // names it: the sentence is scoped to the TEST, so nothing else the URI carried
        // reaches it.
        assert!(
            !stated.contains(&arn) && !stated.contains(&workflow),
            "case {case:?}: the sentence must carry neither the policy ARN nor the build \
             workflow id, got {stated:?}"
        );
    }

    // The result that IS there still reads back, so every row above was refused on the test
    // it named rather than on the surface.
    let served = get_test_result(&emu, &policy_arn, &workflow_id, &run).await;
    assert_eq!(
        served.status, 200,
        "case \"the test a workflow ran\": the result must be served, got {} {:?}",
        served.status, served.body
    );
}

// ---------------------------------------------------------------------------------------
// 2. `CreatePromptRouter` names the router that already holds the name.
// ---------------------------------------------------------------------------------------

/// `PromptRouterName` is `@length(min: 1, max: 64)` with `@pattern ^([0-9a-zA-Z][ _-]?)+$`
/// (`smithy_query(query="operation",operation="CreatePromptRouter")`), so the longest name a
/// row can carry is this many characters.
const PROMPT_ROUTER_NAME_MAX_LENGTH: usize = 64;

/// Two `PromptRouterTargetModel` ARNs the create's `models` and `fallbackModel` name: the
/// foundation-model ARN form `PromptRouterTargetModel$modelArn` admits (`query="shape"`).
fn model_arn(model_id: &str) -> String {
    format!("arn:aws:bedrock:{REGION}::foundation-model/{model_id}")
}

/// A `CreatePromptRouter` body whose only interesting member is the name.
fn create_body(name: &str) -> Value {
    json!({
        "promptRouterName": name,
        "models": [{ "modelArn": model_arn("amazon.nova-lite-v1:0") }],
        "fallbackModel": { "modelArn": model_arn("amazon.nova-pro-v1:0") },
        // A multiple of the step the service accepts inside the modelled `@range(0..100)`.
        "routingCriteria": { "responseQualityDifference": 5.0 },
    })
}

async fn create_router(emu: &Emulator, name: &str) -> Reply {
    emu.call("POST", "/prompt-routers", Some(create_body(name)))
        .await
}

#[tokio::test]
async fn a_duplicate_router_name_names_the_name_that_is_already_taken() {
    let emu = emulator();
    // The rows differ along the name's FORM and LENGTH: the separators the pattern admits,
    // a single character at the modelled minimum, and a name at the modelled maximum.
    let longest = "n".repeat(PROMPT_ROUTER_NAME_MAX_LENGTH);
    assert_eq!(
        longest.len(),
        PROMPT_ROUTER_NAME_MAX_LENGTH,
        "case \"the longest name\": the row must sit AT the modelled maximum, got {}",
        longest.len()
    );
    for name in [
        "conflict one",
        "conflict_two-3",
        "C",
        longest.as_str(),
    ] {
        let first = create_router(&emu, name).await;
        assert_eq!(
            first.status, 200,
            "case {name:?}: the first create must be admitted, got {} {:?}",
            first.status, first.body
        );
        let arn = first.text("promptRouterArn");

        let again = create_router(&emu, name).await;
        assert_eq!(
            (again.status, again.error.as_deref()),
            (
                400,
                Some(crate::prompt_router_name_collision_is_a_conflict::COLLISION_CLASS)
            ),
            "case {name:?}: a create re-submitting the router holding the name is refused as \
             the conflict with that router, got {} {:?}",
            again.status,
            again.body
        );
        let expected = crate::prompt_router_name_collision_is_a_conflict::already_exists(
            name,
            crate::prompt_router_name_collision_is_a_conflict::router_id(&arn),
        );
        let stated = again.text("message");
        assert_eq!(
            stated, expected,
            "case {name:?}: expected {expected:?}, got {stated:?}"
        );
        assert!(
            stated.contains(name),
            "case {name:?}: the sentence names the name the request asked for, got {stated:?}"
        );

        // The refusal changed nothing: the router holding that name still reads back.
        let read = emu
            .call("GET", &format!("/prompt-routers/{}", label(&arn)), None)
            .await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: the router holding the name must read back, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.text("promptRouterName"),
            name,
            "case {name:?}: the router the refusal was about must be the one holding the name, \
             got {:?}",
            read.get("promptRouterName")
        );
    }
}

// ---------------------------------------------------------------------------------------
// 3. `DeleteAutomatedReasoningPolicyBuildWorkflow` states the concurrency fault alone.
// ---------------------------------------------------------------------------------------

/// The fixed sentence a delete refused for a stale `lastUpdatedAt` must carry, spelled out
/// here rather than read off the service so this suite can fail if the service's own wording
/// changes: the conflict it is about, and that the `lastUpdateTime` the request PROVIDED is
/// not the one stored.
const STALE_UPDATE_TIME_CONFLICT: &str = "Conflict with updating workflow status: The \
                                         lastUpdateTime provided is different from what is \
                                         currently stored in the table";

/// `DELETE /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}`,
/// carrying `lastUpdatedAt` in the `updatedAt` query parameter the model binds it to.
async fn delete_workflow(
    emu: &Emulator,
    policy_arn: &str,
    build_workflow_id: &str,
    last_updated_at: &str,
) -> Reply {
    emu.call(
        "DELETE",
        &format!(
            "/automated-reasoning-policies/{}/build-workflows/{}?updatedAt={}",
            label(policy_arn),
            label(build_workflow_id),
            label(last_updated_at)
        ),
        None,
    )
    .await
}

/// The `updatedAt` a read of the workflow reports, as the `date-time` text the wire carries.
async fn stored_updated_at(emu: &Emulator, policy_arn: &str, build_workflow_id: &str) -> String {
    let read = emu
        .call(
            "GET",
            &format!(
                "/automated-reasoning-policies/{}/build-workflows/{}",
                label(policy_arn),
                label(build_workflow_id)
            ),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case {build_workflow_id:?}: the workflow must be readable, got {} {:?}",
        read.status, read.body
    );
    read.text("updatedAt")
}

#[tokio::test]
async fn a_stale_last_update_time_states_the_concurrency_fault_alone() {
    let emu = emulator();
    // Two policies, each holding a workflow of a different type in a different terminal
    // status: the sentence is the same for both, so it carries nothing about either.
    let first_arn = create_policy(&emu, "concurrency wording policy").await;
    let second_arn = create_policy(&emu, "other concurrency wording policy").await;
    let first_workflow = seed_build_workflow(
        &emu,
        &first_arn,
        INGEST_CONTENT,
        Duration::from_secs(120),
        |record| {
            record.status = bedrock::state::BUILD_WORKFLOW_STATUS_COMPLETED;
            record.forget_owed_transitions();
        },
    );
    let second_workflow = seed_build_workflow(
        &emu,
        &second_arn,
        REFINE_POLICY,
        Duration::from_secs(30),
        |record| {
            record.status = bedrock::state::BUILD_WORKFLOW_STATUS_CANCELLED;
            record.forget_owed_transitions();
        },
    );

    for (arn, workflow) in [
        (&first_arn, &first_workflow),
        (&second_arn, &second_workflow),
    ] {
        let reported = stored_updated_at(&emu, arn, workflow).await;
        let held = epoch_millis("the stored instant", &reported);
        // Instants on both sides of the write the workflow holds, and the epoch.
        for (case, token) in [
            ("one millisecond earlier", at_millis("earlier", held - 1)),
            ("one millisecond later", at_millis("later", held + 1)),
            ("the epoch", at_millis("the epoch", 0)),
        ] {
            let case = format!("{case} of workflow {workflow}");
            let refused = delete_workflow(&emu, arn, workflow, &token).await;
            assert_eq!(
                (refused.status, refused.error.as_deref()),
                (400, Some("ConflictException")),
                "case {case:?}: expected 400 ConflictException, got {} {:?}",
                refused.status,
                refused.body
            );
            let stated = refused.text("message");
            assert_eq!(
                stated, STALE_UPDATE_TIME_CONFLICT,
                "case {case:?}: expected the service's fixed sentence for a stale \
                 lastUpdateTime, got {stated:?}"
            );
            assert!(
                !stated.contains(workflow.as_str())
                    && !stated.contains(arn.as_str())
                    && !stated.contains(&token)
                    && !stated.contains(&reported),
                "case {case:?}: the sentence must carry no part of the request and no \
                 instant, got {stated:?}"
            );
        }

        // The token the workflow DOES hold deletes it, so every row above was refused on the
        // instant it carried.
        let accepted = delete_workflow(&emu, arn, workflow, &reported).await;
        assert_eq!(
            accepted.status, 202,
            "case {workflow:?}: the delete naming the stored write must be accepted, got {} \
             {:?}",
            accepted.status, accepted.body
        );
    }
}
