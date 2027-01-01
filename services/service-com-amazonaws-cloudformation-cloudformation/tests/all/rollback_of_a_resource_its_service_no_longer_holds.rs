// SPDX-License-Identifier: CC0-1.0

//! What the ROLLBACK of a failed update does about a resource the service that owns it NO LONGER
//! HOLDS.
//!
//! RULE under test: **when the service that owns a resource refuses that resource's update
//! because it no longer holds the resource — its own read of the resource answering the same —
//! nothing of the update was applied there and no call can apply the previous configuration
//! either, so the rollback of the failed update asks that service for nothing about it: the
//! resource is reported back the way it was, at `UPDATE_COMPLETE` under the physical id it
//! already carried, and the stack reaches `UPDATE_ROLLBACK_COMPLETE`. Every other resource the
//! update really changed is put back through that service's own update API as before.**
//!
//! Why it matters: `UPDATE_ROLLBACK_FAILED` is not self-healing — such a stack takes no further
//! `UpdateStack` and leaves the resources the update changed unrestored until an operator calls
//! `ContinueUpdateRollback` — so a stack parked there over a resource that is simply GONE leaves
//! every OTHER resource of the stack carrying the failed update's values.
//!
//! The rows differ along what the rule generalises over: where in the template the resource whose
//! record is gone is declared, how many resources the update really changed beside it, and the
//! values the update moves them to. The resource the rollback could not put back in the
//! `UPDATE_ROLLBACK_FAILED` case AWS documents — one the owning service STILL HOLDS and refuses
//! the revert of, "a stack [that] attempts to roll back to an old database that was deleted
//! outside of CloudFormation", where the delete lands AFTER the update changed the resource — is
//! the other side of the same rule and is pinned by `update_rollback_recovery`.
//!
//! Two services have to agree for the rule to hold (CloudFormation decides what the rollback
//! declares, Amazon EventBridge holds the archives and answers for them), so EventBridge is
//! mounted beside CloudFormation on the one engine, through the same mounting and the same
//! EventBridge caller `events_rule_tags` uses.
//!
//! Nothing here waits out a span: every stack is polled by this target's own shared waiter until
//! it rests in a terminal status or a generous deadline passes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::events_rule_tags::{build_router, events};
use crate::harness::{
    call_in, failed_resource_reason, member, physical_resource_id_in, settled_stack_status,
    xml_blocks, xml_text,
};

/// The Region every request below is signed for, which is the Region the stack and the archives
/// live in.
const REGION: &str = "us-east-1";

/// The statuses this suite waits for and asserts.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const UPDATE_FAILED: &str = "UPDATE_FAILED";

/// The error code Amazon EventBridge answers for an archive it does not hold
/// (`smithy_query(operation="DescribeArchive")` lists `ResourceNotFoundException`).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The `HandlerErrorCode` class CloudFormation files such a refusal under, which the resource's
/// own event carries.
const NOT_FOUND_CLASS: &str = "HandlerErrorCode: NotFound";

/// One archive the row's template declares: the logical id it is declared under, the name it is
/// created with (its physical id), and whether this row deletes it out of band before the update.
struct Archive {
    logical_id: &'static str,
    name: &'static str,
    deleted_out_of_band: bool,
}

/// One row of the table.
struct Row {
    case: &'static str,
    stack: &'static str,
    archives: &'static [Archive],
    /// The `RetentionDays` the stack is created with, and the one the update states instead.
    created_retention: u64,
    updated_retention: u64,
}

const ROWS: &[Row] = &[
    Row {
        case: "the archive whose record is gone is declared first, beside one still held",
        stack: "archive-gone-first",
        archives: &[
            Archive {
                logical_id: "Archive",
                name: "rollback-gone-first",
                deleted_out_of_band: true,
            },
            Archive {
                logical_id: "ArchiveControl",
                name: "rollback-held-first",
                deleted_out_of_band: false,
            },
        ],
        created_retention: 7,
        updated_retention: 30,
    },
    Row {
        case: "the archive whose record is gone is declared last, beside two still held",
        stack: "archive-gone-last",
        archives: &[
            Archive {
                logical_id: "ArchiveControlOne",
                name: "rollback-held-one",
                deleted_out_of_band: false,
            },
            Archive {
                logical_id: "ArchiveControlTwo",
                name: "rollback-held-two",
                deleted_out_of_band: false,
            },
            Archive {
                logical_id: "Archive",
                name: "rollback-gone-last",
                deleted_out_of_band: true,
            },
        ],
        created_retention: 1,
        updated_retention: 90,
    },
];

/// The bus each archive records, named after the archive so the row's buses cannot collide with
/// another row's.
fn bus_name(archive: &Archive) -> String {
    format!("{}-bus", archive.name)
}

/// Create the bus `archive` records and answer the ARN EventBridge minted for it, which is the
/// `SourceArn` the declaration states.
async fn given_bus(router: &MultiServiceRouter, case: &str, archive: &Archive) -> String {
    let name = bus_name(archive);
    let (status, created) = events(router, "CreateEventBus", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateEventBus({name}) must answer 200, got {status} {created}"
    );
    created
        .get("EventBusArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateEventBus({name}) reported no EventBusArn: {created}")
        })
        .to_string()
}

/// The row's template: one `AWS::Events::Archive` per declared archive, each on its own bus, all
/// of them stating `retention`.
fn template(archives: &[(&Archive, String)], retention: u64) -> String {
    let resources: serde_json::Map<String, Value> = archives
        .iter()
        .map(|(archive, source_arn)| {
            (
                archive.logical_id.to_string(),
                json!({
                    "Type": "AWS::Events::Archive",
                    "Properties": {
                        "ArchiveName": archive.name,
                        "SourceArn": source_arn,
                        "EventPattern": { "source": ["orders"] },
                        "RetentionDays": retention,
                    },
                }),
            )
        })
        .collect();
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
    })
    .to_string()
}

/// What Amazon EventBridge reports for the archive `name`: its `RetentionDays`, or `None` where
/// that service answers that it holds no such archive — judged on its own error CODE, never on a
/// message.
async fn held_retention(router: &MultiServiceRouter, case: &str, name: &str) -> Option<u64> {
    let (status, read) = events(router, "DescribeArchive", &json!({ "ArchiveName": name })).await;
    if status != 200 {
        let code = read
            .get("__type")
            .or_else(|| read.get("code"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            code.contains(RESOURCE_NOT_FOUND),
            "case {case:?}: expected DescribeArchive({name}) to answer {RESOURCE_NOT_FOUND} or the \
             archive, got {status} {read}"
        );
        return None;
    }
    Some(
        read.get("RetentionDays")
            .and_then(Value::as_u64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeArchive({name}) reported no RetentionDays: {read}")
            }),
    )
}

/// The `ResourceStatus` the stack reports for `logical_id` right now.
async fn resource_status(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = call_in(
        router,
        REGION,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({stack}, {logical_id}) must answer 200, got {code} \
         {body}"
    );
    xml_text(&body, "ResourceStatus").unwrap_or_else(|| {
        panic!("case {case:?}: expected a ResourceStatus for {logical_id}, got {body}")
    })
}

/// Every `ResourceStatusReason` the stack recorded for `logical_id` in `resource_status`.
async fn event_reasons(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
    status: &str,
) -> Vec<String> {
    let (code, body) = call_in(
        router,
        REGION,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|entry| {
            xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id)
                && xml_text(entry, "ResourceStatus").as_deref() == Some(status)
        })
        .map(|entry| xml_text(entry, "ResourceStatusReason").unwrap_or_default())
        .collect()
}

/// Deploy `template` as `stack` through `action` and answer the status it settled in.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
    template: &str,
) -> String {
    let (status, answered) = call_in(
        router,
        REGION,
        action,
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must answer 200, got {status} {answered}"
    );
    // Waited for by LOOKING again until the stack rests in a status no operation is in flight in
    // — this target's own waiter, under its own generous deadline — so nothing here turns on how
    // fast the host ran.
    settled_stack_status(case, router, REGION, stack).await
}

#[tokio::test]
async fn an_update_refused_over_a_resource_its_service_lost_rolls_the_stack_back() {
    for row in ROWS {
        let case = row.case;
        let router = build_router();

        // ---- The deployment the failing update is made against. ----
        let declared: Vec<(&Archive, String)> = {
            let mut declared = Vec::new();
            for archive in row.archives {
                let source_arn = given_bus(&router, case, archive).await;
                declared.push((archive, source_arn));
            }
            declared
        };
        let created = template(&declared, row.created_retention);
        let settled = deployed(&router, case, "CreateStack", row.stack, &created).await;
        assert_eq!(
            settled, CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?}"
        );
        for archive in row.archives {
            let held = held_retention(&router, case, archive.name).await;
            assert_eq!(
                held,
                Some(row.created_retention),
                "case {case:?}: expected EventBridge to hold {:?} with RetentionDays {}, got \
                 {held:?}",
                archive.name,
                row.created_retention
            );
        }

        // ---- The record of one archive goes away BEHIND CloudFormation's back. ----
        for archive in row.archives.iter().filter(|a| a.deleted_out_of_band) {
            let (status, answered) = events(
                &router,
                "DeleteArchive",
                &json!({ "ArchiveName": archive.name }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteArchive({:?}) must answer 200, got {status} {answered}",
                archive.name
            );
            let held = held_retention(&router, case, archive.name).await;
            assert_eq!(
                held, None,
                "case {case:?}: expected EventBridge to hold no archive {:?} once it is deleted, \
                 got {held:?}",
                archive.name
            );
        }

        // ---- The update states another retention for every archive, and is refused over the
        // one that is gone. ----
        let updated = template(&declared, row.updated_retention);
        let settled = deployed(&router, case, "UpdateStack", row.stack, &updated).await;
        assert_eq!(
            settled, UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused update to roll the whole stack back, got \
             {settled:?}"
        );

        for archive in row.archives {
            let status = resource_status(&router, case, row.stack, archive.logical_id).await;
            let physical =
                physical_resource_id_in(&router, case, REGION, row.stack, archive.logical_id).await;
            assert_eq!(
                status, UPDATE_COMPLETE,
                "case {case:?}: expected {:?} to report the status its revert left, got \
                 {status:?}",
                archive.logical_id
            );
            assert_eq!(
                physical, archive.name,
                "case {case:?}: expected {:?} to keep the physical id it was created under, got \
                 {physical:?}",
                archive.logical_id
            );

            if archive.deleted_out_of_band {
                // The refusal is reported ONCE, in the owning service's own words, under the
                // class the refusal falls in: the rollback asked that service for nothing more
                // about the resource, so it collected no second refusal.
                let reason = failed_resource_reason(
                    case,
                    &router,
                    REGION,
                    row.stack,
                    archive.logical_id,
                    UPDATE_FAILED,
                )
                .await;
                let quoted = format!("Archive {} does not exist.", archive.name);
                assert!(
                    reason.contains(&quoted) && reason.contains(NOT_FOUND_CLASS),
                    "case {case:?}: expected {:?} to carry the refusal {quoted:?} under \
                     {NOT_FOUND_CLASS:?}, got {reason:?}",
                    archive.logical_id
                );
                let failures =
                    event_reasons(&router, case, row.stack, archive.logical_id, UPDATE_FAILED)
                        .await;
                assert_eq!(
                    failures.len(),
                    1,
                    "case {case:?}: expected exactly one {UPDATE_FAILED} event for {:?}, got \
                     {failures:?}",
                    archive.logical_id
                );
                // ...and nothing was created for it behind the report: the archive is still gone.
                let held = held_retention(&router, case, archive.name).await;
                assert_eq!(
                    held, None,
                    "case {case:?}: expected EventBridge to still hold no archive {:?}, got \
                     {held:?}",
                    archive.name
                );
            } else {
                // Every archive the update really changed is put back through EventBridge's own
                // update API, so what that service holds is the value in force before the
                // update. What the stack REPORTS for such a sibling — whether CloudFormation had
                // its change in flight when the failure landed, and so cancelled it — is a
                // question of its own and is not pinned here.
                let held = held_retention(&router, case, archive.name).await;
                assert_eq!(
                    held,
                    Some(row.created_retention),
                    "case {case:?}: expected the rollback to put {:?} back at RetentionDays {}, \
                     got {held:?}",
                    archive.name,
                    row.created_retention
                );
            }
        }
    }
}
