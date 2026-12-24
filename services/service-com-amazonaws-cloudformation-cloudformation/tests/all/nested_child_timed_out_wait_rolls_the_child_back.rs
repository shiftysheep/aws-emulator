// SPDX-License-Identifier: CC0-1.0

//! A nested stack whose own update is failed by a wait that ran out, end to end over the
//! awsQuery wire.
//!
//! RULE: a nested stack is a stack, so the terminal `StackStatus` a client reads off the CHILD
//! is the one the CHILD's own operation ended in: an update of it that failed rolls itself back
//! and settles at `UPDATE_ROLLBACK_COMPLETE`, holding the pre-update configuration, whatever the
//! parent that declared it goes on to do. A parent putting that same configuration back — the
//! rollback of its own failed update, whether the stack took it itself or a client asked for it
//! later — finds the child already in the state it is asking for and asks it for nothing, so
//! nothing writes a carried-through status over the child's rollback.
//!
//! Why it matters: the documented way to follow a nested failure is to read the child's own
//! status, and a waiter that treats `UPDATE_COMPLETE` as success inverts the verdict of the
//! whole deployment for a child reporting it while serving its pre-update outputs.
//!
//! The rows differ along what the rule generalises over: WHICH declaration of the child's
//! revision opens the wait its update is failed by — an `AWS::CloudFormation::WaitCondition` the
//! revision adds, and a `CreationPolicy`'s `ResourceSignal` on a resource of another type the
//! revision adds — so the rule holds for a child failed by either wait rather than for one
//! declaration. The two tests differ along WHEN the parent puts that configuration back: as part
//! of its own rollback, while the child is still undoing its update, and on a client's later
//! `RollbackStack` of a failure its `DisableRollback` parked, by which time the child has
//! already settled in its rollback.
//!
//! `nested_child_keeps_its_rollback_status.rs` reads the same rule for a parent that rolls
//! itself back, over the wait condition and over a replacement an owning service refused; what
//! this suite adds is the wait a `CreationPolicy` declares and the reading a client's own
//! `RollbackStack` takes, where the child's rollback has already ENDED before the parent asks
//! for that configuration.

use serde_json::json;

use crate::harness::{
    call, create_stack, member, physical_resource_id, router_with_engine, settled_stack,
    settled_stack_status, stack_event_reasons, xml_blocks, xml_text, REGION,
};
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::stack_outputs::{output_for, wire_outputs};
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

/// The logical id the parent declares its nested stack under, the handle the child always has,
/// and the resource the child's revision adds — the one whose wait never receives a signal.
const CHILD: &str = "Child";
const HANDLE: &str = "Handle";
const WAITING: &str = "Fast";

/// The output key the child publishes, and its value in each revision: the pre-update value is
/// what a rolled-back child goes on publishing.
const VERSION: &str = "Version";
const FIRST: &str = "v1";
const SECOND: &str = "v2";

/// How long the wait the child's revision opens runs for, in the units each declaration states
/// it in: `AWS::CloudFormation::WaitCondition`'s `Timeout` is "the number of seconds to wait",
/// and `CreationPolicy`'s `ResourceSignal.Timeout` is "in ISO8601 duration format".
const TIMEOUT_SECONDS: &str = "1";
const TIMEOUT_ISO8601: &str = "PT1S";

/// Which declaration of the child's revision opens the wait that runs out.
#[derive(Debug, Clone, Copy)]
enum Waits {
    /// An `AWS::CloudFormation::WaitCondition` the revision adds — the recorded shape of the
    /// defect.
    WaitCondition,
    /// A `CreationPolicy`'s `ResourceSignal` on a resource of another type the revision adds.
    CreationPolicy,
}

/// One row: a parent with one nested stack, whose revision of that child cannot come up.
struct Row {
    case: &'static str,
    /// The name the row's parent stack is created under, which every name of the row is built
    /// from, so the rows share one router without colliding.
    name: String,
    waits: Waits,
    /// The reason the child records for the resource whose wait ran out, as CloudFormation
    /// words the expiry of the declaration that opened it: a wait condition reports the signals
    /// it had against the ones it expected, a creation policy the ones it never got.
    reason: &'static str,
}

/// The rows of one test, named under its own prefix.
fn rows(prefix: &str) -> Vec<Row> {
    vec![
        Row {
            case: "a wait condition the child's revision adds",
            name: format!("{prefix}-wait-condition"),
            waits: Waits::WaitCondition,
            reason: "WaitCondition timed out. Received 0 conditions when expecting 1",
        },
        Row {
            case: "a creation policy on a resource the child's revision adds",
            name: format!("{prefix}-creation-policy"),
            waits: Waits::CreationPolicy,
            reason: "Failed to receive 1 resource signal(s) within the specified duration",
        },
    ]
}

/// The staged object key of one revision of the row's child template.
fn child_key(row: &Row, revision: &str) -> String {
    format!("{}-child-{revision}.json", row.name)
}

/// The child's template: the handle it always has, the output it publishes, and — in the
/// revision — the resource whose wait never receives a signal.
fn child_template(row: &Row, updated: bool) -> String {
    let mut resources = json!({
        HANDLE: {"Type": "AWS::CloudFormation::WaitConditionHandle"}
    });
    if updated {
        let added = match row.waits {
            Waits::WaitCondition => json!({
                "Type": "AWS::CloudFormation::WaitCondition",
                "Properties": {
                    "Handle": {"Ref": HANDLE},
                    "Timeout": TIMEOUT_SECONDS,
                    "Count": 1
                }
            }),
            Waits::CreationPolicy => json!({
                "Type": "AWS::SNS::Topic",
                "Properties": {"DisplayName": "the signalled topic"},
                "CreationPolicy": {
                    "ResourceSignal": {"Count": 1, "Timeout": TIMEOUT_ISO8601}
                }
            }),
        };
        resources[WAITING] = added;
    }
    let version = if updated { SECOND } else { FIRST };
    json!({"Resources": resources, "Outputs": {VERSION: {"Value": version}}}).to_string()
}

/// The parent's template: one nested stack, addressing the revision of the child this
/// deployment deploys, and an output reading the child's own.
fn parent_template(row: &Row, updated: bool) -> String {
    let revision = if updated { SECOND } else { FIRST };
    json!({
        "Resources": {
            CHILD: {
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(&child_key(row, revision))}
            }
        },
        "Outputs": {
            VERSION: {"Value": {"Fn::GetAtt": [CHILD, format!("Outputs.{VERSION}")]}}
        }
    })
    .to_string()
}

/// Stage the row's two child revisions, create the parent on the first of them, and answer the
/// stack id of the child it provisioned — the premise both tests start from.
async fn created_hierarchy(case: &str, router: &MultiServiceRouter, row: &Row) -> String {
    stage(router, &child_key(row, FIRST), &child_template(row, false)).await;
    stage(router, &child_key(row, SECOND), &child_template(row, true)).await;
    let (code, body) = create_stack(router, &row.name, &parent_template(row, false), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let created = settled_stack_status(case, router, REGION, &row.name).await;
    assert_eq!(
        created,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the parent and its child created, got {created:?} with the \
         reasons {:?}",
        stack_event_reasons(router, REGION, &row.name).await
    );
    physical_resource_id(router, case, &row.name, CHILD).await
}

/// The logical ids `DescribeStackResources` reports for one stack, sorted.
async fn resource_ids(case: &str, router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (code, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources({stack}) must answer 200, got {code} {body}"
    );
    let mut ids: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .filter_map(|entry| xml_text(entry, "LogicalResourceId"))
        .collect();
    ids.sort();
    ids
}

/// The value one stack publishes under the output key, or `None` where it publishes none.
fn published(body: &str) -> Option<String> {
    output_for(&wire_outputs(body), VERSION).and_then(|output| output.value.clone())
}

/// Every event one stack recorded, as the three members these tests read.
async fn events(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// What a child that rolled its own update back must report: the rollback it settled in, the
/// pre-update output value, and only the resources the pre-update template declared.
async fn assert_rolled_back(case: &str, router: &MultiServiceRouter, child_stack: &str) {
    let settled = settled_stack(case, router, REGION, child_stack).await;
    let child_status = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        child_status,
        status::UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: expected the child to rest in its own rollback, got {child_status:?} \
         with the reasons {:?}",
        stack_event_reasons(router, REGION, child_stack).await
    );
    assert_eq!(
        published(&settled).as_deref(),
        Some(FIRST),
        "case {case:?}: expected the rolled-back child to publish the pre-update value, got \
         {settled}"
    );
    let held = resource_ids(case, router, child_stack).await;
    assert_eq!(
        held,
        vec![HANDLE.to_string()],
        "case {case:?}: expected the rolled-back child to hold only the pre-update resources, \
         got {held:?}"
    );
}

#[tokio::test]
async fn a_child_whose_wait_ran_out_settles_in_its_own_rollback() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in rows("nest-rolled") {
        let case = row.case;
        let child_stack = created_hierarchy(case, &router, &row).await;

        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &row.name),
                member("TemplateBody", &parent_template(&row, true)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );

        // The parent rolls its own update back, which is what a client polling the top of the
        // hierarchy waits for — publishing the child's rolled-back output as its own.
        let parent = settled_stack(case, &router, REGION, &row.name).await;
        let parent_status = xml_text(&parent, "StackStatus").unwrap_or_default();
        assert_eq!(
            parent_status,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the parent to roll its own update back, got \
             {parent_status:?} with the reasons {:?}",
            stack_event_reasons(&router, REGION, &row.name).await
        );
        assert_eq!(
            published(&parent).as_deref(),
            Some(FIRST),
            "case {case:?}: expected the parent to publish the rolled-back child's output, got \
             {parent}"
        );

        // THE RULE: the child's own update failed, so the child rests in the rollback of that
        // update — not in a status saying the update was carried through.
        assert_rolled_back(case, &router, &child_stack).await;

        // ...and the resource whose wait ran out is the one the child reports as never created,
        // with the wait's own expiry as its reason.
        let recorded = events(case, &router, &child_stack).await;
        let failed: Vec<(String, String)> = recorded
            .iter()
            .filter(|(logical_id, event_status, _)| {
                logical_id == WAITING && event_status == resource_status::CREATE_FAILED
            })
            .map(|(logical_id, _, reason)| (logical_id.clone(), reason.clone()))
            .collect();
        assert_eq!(
            failed,
            vec![(WAITING.to_string(), row.reason.to_string())],
            "case {case:?}: expected one {} event for {WAITING} reading {:?}, got {recorded:?}",
            resource_status::CREATE_FAILED,
            row.reason
        );
    }
}

#[tokio::test]
async fn a_requested_rollback_leaves_the_childs_own_rollback_standing() {
    let (router, _engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in rows("nest-kept") {
        let case = row.case;
        let child_stack = created_hierarchy(case, &router, &row).await;

        // "DisableRollback: Preserve the state of previously provisioned resources when an
        // operation fails": the PARENT keeps its failed update, so nothing of its own puts the
        // child back and the child is left resting in the rollback of its own update.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", &row.name),
                member("TemplateBody", &parent_template(&row, true)),
                member("DisableRollback", "true"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );
        let parked = settled_stack_status(case, &router, REGION, &row.name).await;
        assert_eq!(
            parked,
            status::UPDATE_FAILED,
            "case {case:?}: expected DisableRollback to park the parent's failed update, got \
             {parked:?} with the reasons {:?}",
            stack_event_reasons(&router, REGION, &row.name).await
        );
        assert_rolled_back(case, &router, &child_stack).await;

        // THE RULE, at the reading a client's own rollback takes: the child has ALREADY settled
        // in its rollback, which is the configuration this request puts back, so the parent
        // reaches `UPDATE_ROLLBACK_COMPLETE` without the child being updated at all.
        let (code, body) = call(&router, "RollbackStack", &[member("StackName", &row.name)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: RollbackStack must answer 200, got {code} {body}"
        );
        let rolled = settled_stack(case, &router, REGION, &row.name).await;
        let rolled_status = xml_text(&rolled, "StackStatus").unwrap_or_default();
        assert_eq!(
            rolled_status,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the requested rollback to complete, got {rolled_status:?} \
             with the reasons {:?}",
            stack_event_reasons(&router, REGION, &row.name).await
        );
        assert_eq!(
            published(&rolled).as_deref(),
            Some(FIRST),
            "case {case:?}: expected the parent to publish the rolled-back child's output, got \
             {rolled}"
        );
        assert_rolled_back(case, &router, &child_stack).await;
    }
}
