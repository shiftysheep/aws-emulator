// SPDX-License-Identifier: CC0-1.0

//! A stack REDEPLOYED in place reports the operation that LAST acted on it.
//!
//! RULE: a stack's `StackStatus` is the status of the last operation performed on it
//! ("Current status of the stack", `Stack$StackStatus`), so an update that is carried out
//! settles on `UPDATE_COMPLETE` — never on the status its create wrote — whatever the
//! revision changed and whichever path performed it; and a revision that differs from what is
//! in force in the stack's own configuration alone (its `Tags`) IS such an update, so the plan
//! a client creates for it is offered for execution rather than reported as containing no
//! changes. `smithy_query(query="shape",shape="StackStatus")` lists `CREATE_COMPLETE`,
//! `UPDATE_IN_PROGRESS`, `UPDATE_COMPLETE_CLEANUP_IN_PROGRESS` and `UPDATE_COMPLETE` among the
//! closed enum's members, and the create's status is never the terminal status of an update.
//!
//! The recorded trace this suite was written for is ONE row of the table below: a toolkit
//! stack deployed a second time with a changed user tag, through the plan-then-execute
//! sequence a deploy tool drives (`CreateChangeSet` of type `UPDATE`, `DescribeChangeSet`
//! until the plan is available, `ExecuteChangeSet`, then `DescribeStacks` until the operation
//! concludes). Such a tool reads the plan's own status to decide whether the redeployment is a
//! no-op, so each row asserts the plan was offered for execution BESIDE the status the stack
//! settled in, the tags the stack reports afterwards, and that the resource was updated in
//! place rather than replaced — a row cannot pass against a redeployment that only moved the
//! status, nor against one nobody performed.
//!
//! The rows differ along what the rule generalises over: which stack-level tag the redeploy
//! revises (a value changed, a key added, a key withdrawn, the set left exactly as it is), and
//! whether the template is revised beside the tags. `tags_only_stack_updates.rs` pins the same
//! rule for the `UpdateStack` path and the refusal a redeployment that restates the stack
//! exactly earns; what this suite adds is the change-set path a deploy tool drives, and the
//! SECOND redeployment of one stack.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status, status,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    assert_empty_delete_result, create_change_set, delete_change_set, describe_change_set,
    execute_change_set, settle_the_store, stack_once_settled,
};
use crate::harness::{
    create_stack, member, physical_resource_id, router_with_engine, xml_blocks, xml_text,
    xml_texts,
};

/// How long a poll loop waits for a stack operation to conclude. Generous: what a case asserts
/// is the CONDITION (an operation that is over), never the time it took, so a loaded host
/// cannot fail one.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The change-set name a deploy tool reuses for every deployment of one stack, so each
/// redeployment discards the plan the previous one executed before planning the next.
const PLAN: &str = "deploy-change-set";

/// The logical id of the resource every row's template declares.
const LOGICAL_ID: &str = "Assets";

/// One row of the redeployment table: the tags the create puts in force, the tags the
/// redeployment submits, and whether it revises the template too.
struct Redeploy {
    case: &'static str,
    stack: &'static str,
    created_with: &'static [(&'static str, &'static str)],
    redeployed_with: &'static [(&'static str, &'static str)],
    /// Whether the redeployed template differs from the one in force, so the rule is held on a
    /// revision that changes a RESOURCE as well as on one that changes the stack's tags alone.
    revises_template: bool,
}

fn redeploy_rows() -> Vec<Redeploy> {
    vec![
        Redeploy {
            case: "one tag's value changed",
            stack: "redeployed-tag-value",
            created_with: &[("env", "dev"), ("owner", "platform")],
            redeployed_with: &[("env", "staging"), ("owner", "platform")],
            revises_template: false,
        },
        Redeploy {
            case: "a tag added beside the one in force",
            stack: "redeployed-tag-added",
            created_with: &[("env", "dev")],
            redeployed_with: &[("env", "dev"), ("tier", "gold")],
            revises_template: false,
        },
        Redeploy {
            case: "a tag withdrawn",
            stack: "redeployed-tag-withdrawn",
            created_with: &[("env", "dev"), ("tier", "gold")],
            redeployed_with: &[("env", "dev")],
            revises_template: false,
        },
        Redeploy {
            case: "the template revised beside the tags",
            stack: "redeployed-template-and-tags",
            created_with: &[("env", "dev")],
            redeployed_with: &[("env", "prod")],
            revises_template: true,
        },
        Redeploy {
            case: "the tags restated and the template revised",
            stack: "redeployed-template-only",
            created_with: &[("env", "dev")],
            redeployed_with: &[("env", "dev")],
            revises_template: true,
        },
    ]
}

/// The template one row deploys: a single bucket, in the revision the redeployment installs or
/// in the one the create put in force.
///
/// The revised body changes a property the owning service applies IN PLACE, so a row that
/// revises the template is still a row about an update, not about a replacement.
fn bucket_template(stack: &str, revised: bool) -> String {
    let properties = if revised {
        format!(r#"{{"BucketName":"{stack}-assets","VersioningConfiguration":{{"Status":"Enabled"}}}}"#)
    } else {
        format!(r#"{{"BucketName":"{stack}-assets"}}"#)
    };
    format!(
        r#"{{"Resources":{{"{LOGICAL_ID}":{{"Type":"AWS::S3::Bucket","Properties":{properties}}}}}}}"#
    )
}

/// The request members one row's tags travel on.
fn tag_members(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .enumerate()
        .flat_map(|(index, (key, value))| {
            let position = index + 1;
            [
                member(&format!("Tags.member.{position}.Key"), key),
                member(&format!("Tags.member.{position}.Value"), value),
            ]
        })
        .collect()
}

/// The tag pairs one `DescribeStacks` body reports for the stack, in wire order.
///
/// Read INSIDE the `<Tags>` block, so a `<Key>` of another list the envelope carries (an
/// output's, a parameter's) cannot be swept up with it.
fn reported_tags(body: &str) -> Vec<(String, String)> {
    match xml_blocks(body, "Tags").first() {
        Some(block) => xml_texts(block, "Key")
            .into_iter()
            .zip(xml_texts(block, "Value"))
            .collect(),
        None => Vec::new(),
    }
}

/// The pairs a row expects back.
fn expected_tags(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Plan and execute one redeployment of `stack` the way a deploy tool does, and answer the
/// `DescribeStacks` body the concluded operation was reported by.
///
/// `discard_previous` says whether a plan from an earlier deployment is still stored under
/// [`PLAN`] and has to be discarded first, which is what a tool redeploying the same stack
/// again does before it plans.
async fn redeploy_through_a_change_set(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    stack: &str,
    template: &str,
    tags: &[(&str, &str)],
    discard_previous: bool,
) -> String {
    if discard_previous {
        let (code, body) = delete_change_set(router, PLAN, Some(stack)).await;
        assert_empty_delete_result(case, code, &body);
    }
    let mut members = vec![
        member("ChangeSetType", "UPDATE"),
        member("TemplateBody", template),
    ];
    members.extend(tag_members(tags));
    let (code, body) = create_change_set(router, stack, PLAN, &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the redeployment's plan must be accepted, got {code} {body}"
    );
    settle_the_store(router, engine).await;

    // What a deploy tool reads to decide whether the redeployment is a no-op: a plan reported
    // as containing no changes is one such a tool SKIPS, leaving the stack in the status its
    // previous operation wrote.
    let (code, body) = describe_change_set(router, PLAN, Some(stack)).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must be describable, got {code} {body}"
    );
    assert_eq!(
        (
            xml_text(&body, "Status").as_deref(),
            xml_text(&body, "ExecutionStatus").as_deref(),
        ),
        (
            Some(change_set_status::CREATE_COMPLETE),
            Some(execution_status::AVAILABLE),
        ),
        "case {case:?}: expected a plan offered for execution, got {body}"
    );

    let (code, body) = execute_change_set(router, PLAN, Some(stack)).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the plan must be executed, got {code} {body}"
    );
    stack_once_settled(case, router, engine, stack, SETTLE_DEADLINE).await
}

#[tokio::test]
async fn a_redeployed_stack_settles_update_complete_with_the_revision_in_force() {
    let (router, engine) = router_with_engine();

    for row in redeploy_rows() {
        let case = row.case;
        let created = bucket_template(row.stack, false);
        let (code, body) = create_stack(
            &router,
            row.stack,
            &created,
            &tag_members(row.created_with),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the stack must be created, got {code} {body}"
        );
        let settled = stack_once_settled(case, &router, &engine, row.stack, SETTLE_DEADLINE).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the create must leave CREATE_COMPLETE, got {settled}"
        );
        let before = physical_resource_id(&router, case, row.stack, LOGICAL_ID).await;

        let redeployed = bucket_template(row.stack, row.revises_template);
        let settled = redeploy_through_a_change_set(
            case,
            &router,
            &engine,
            row.stack,
            &redeployed,
            row.redeployed_with,
            false,
        )
        .await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: a redeployment that was carried out settles UPDATE_COMPLETE, got \
             {settled}"
        );
        assert_eq!(
            reported_tags(&settled),
            expected_tags(row.redeployed_with),
            "case {case:?}: the stack must report the redeployed tags, got {settled}"
        );
        let after = physical_resource_id(&router, case, row.stack, LOGICAL_ID).await;
        assert_eq!(
            after, before,
            "case {case:?}: the redeployment updates the resource in place, so it keeps the \
             identifier it had"
        );
    }
}

#[tokio::test]
async fn a_second_redeployment_of_one_stack_still_settles_update_complete() {
    let (router, engine) = router_with_engine();
    let case = "a stack redeployed twice, each time with another tag value";
    let stack = "redeployed-twice";
    let template = bucket_template(stack, false);

    let (code, body) = create_stack(
        &router,
        stack,
        &template,
        &tag_members(&[("env", "dev")]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack must be created, got {code} {body}"
    );
    let settled = stack_once_settled(case, &router, &engine, stack, SETTLE_DEADLINE).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the create must leave CREATE_COMPLETE, got {settled}"
    );

    // Each later deployment reuses the plan's name, discarding the plan the previous one
    // executed first — the sequence a deploy tool drives when it is run again.
    for (round, tags) in [
        (1, &[("env", "staging")] as &[(&str, &str)]),
        (2, &[("env", "staging"), ("tier", "gold")]),
    ] {
        let settled = redeploy_through_a_change_set(
            case,
            &router,
            &engine,
            stack,
            &template,
            tags,
            round > 1,
        )
        .await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: redeployment {round} settles UPDATE_COMPLETE, got {settled}"
        );
        assert_eq!(
            reported_tags(&settled),
            expected_tags(tags),
            "case {case:?}: redeployment {round} must leave its own tags in force, got {settled}"
        );
    }
}
