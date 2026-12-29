// SPDX-License-Identifier: CC0-1.0

//! RULE: a request naming more entries in a list-shaped member than the record it
//! writes holds is refused with the modelled 400 naming THAT member — the first
//! member past the ceiling, in the order the request's members are examined, with
//! the length the request names for it.
//!
//! Every write path of this service decides that one rule in the one place that
//! states it (`state::list_overflow`), whichever record and whichever ceiling is
//! being held: the monitor resource lists on `CreateMonitor` and on `UpdateMonitor`
//! (both the request's own lists and the merged result), and a scope's `targets` on
//! `CreateScope` and on `UpdateScope` (likewise). This suite drives that shared path
//! through an operation of each of those four, over a TABLE whose rows differ along
//! what the rule generalises over: which record is written, which member of it is
//! over the ceiling, how far past it the request reaches, which of two over-long
//! members is named when both are, and whether the overflow is the request's own
//! list or the list the write would leave behind. Each row asserts the class, the
//! member named and the length measured, and the table ends by reading every record
//! back: a refused call writes nothing.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares.

use serde_json::{json, Value};
use service_com_amazonaws_networkflowmonitor_networkflowmonitor::state::{
    too_many_resources, too_many_targets, MAX_MONITOR_RESOURCES, MAX_SCOPE_TARGETS,
};

// The request shapes and the list-length reader come from the one harness this
// crate's suites share, so this suite copies neither.
use crate::harness::{
    count_of, distinct_targets, extra_region, monitor_resources as resources, Emulator,
};

/// The call one row makes, as the operation it is and the request it carries.
enum Request {
    /// `POST /monitors`.
    CreateMonitor(Value),
    /// `PATCH /monitors/{monitorName}` against the named monitor.
    UpdateMonitor(String, Value),
    /// `POST /scopes`, signed for the Region named (a scope is one per
    /// account/Region, so a create needs a Region with a free slot).
    CreateScope(String, Value),
    /// `PATCH /scopes/{scopeId}` against the scope with that id.
    UpdateScope(String, Value),
}

/// One row: the request, the member its refusal must name and the length that
/// refusal must report for it.
struct Row {
    case: &'static str,
    request: Request,
    member: &'static str,
    length: usize,
    /// The family's own renderer for "this many is more than one record holds",
    /// which is what the shared path words the reason with.
    reason: fn(usize) -> String,
}

#[tokio::test]
async fn every_list_past_its_ceiling_is_refused_by_the_one_rule() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // A list AT the ceiling is accepted on every write path, so the rows below are
    // about the ceiling and not about the handler refusing long lists in general.
    let small = emulator
        .create_monitor(json!({
            "monitorName": "small",
            "scopeArn": scope_arn,
            "localResources": resources("AWS::EC2::Subnet", "small-subnet", 1),
        }))
        .await;
    assert_eq!(
        small.status, 200,
        "case a one-resource monitor: the create is accepted, got {} with body {}",
        small.status, small.body
    );
    let local_full = emulator
        .create_monitor(json!({
            "monitorName": "local-at-the-ceiling",
            "scopeArn": scope_arn,
            "localResources": resources("AWS::EC2::Subnet", "subnet", MAX_MONITOR_RESOURCES),
        }))
        .await;
    assert_eq!(
        local_full.status, 200,
        "case {MAX_MONITOR_RESOURCES} localResources: a create AT the ceiling is accepted, got {} with body {}",
        local_full.status, local_full.body
    );
    let remote_full = emulator
        .create_monitor(json!({
            "monitorName": "remote-at-the-ceiling",
            "scopeArn": scope_arn,
            "localResources": resources("AWS::EC2::Subnet", "remote-owner-subnet", 1),
            "remoteResources": resources("AWS::AWSService", "svc", MAX_MONITOR_RESOURCES),
        }))
        .await;
    assert_eq!(
        remote_full.status, 200,
        "case {MAX_MONITOR_RESOURCES} remoteResources: a create AT the ceiling is accepted, got {} with body {}",
        remote_full.status, remote_full.body
    );

    // The scope the monitors hang off holds one target; a SECOND scope, in its own
    // Region (a scope is one per account/Region), is created at the targets ceiling,
    // so an addition onto it is the merged-result overflow of the scope family.
    let own_scope = emulator.list_scopes("").await;
    let own_scope_id = own_scope
        .member("scopes")
        .get(0)
        .and_then(|scope| scope.get("scopeId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !own_scope_id.is_empty(),
        "case the parent scope: ListScopes reports the scope the monitors hang off, got body {}",
        own_scope.body
    );
    let full_region = extra_region(0);
    let full_scope = emulator
        .create_scope_in(
            full_region,
            json!({ "targets": distinct_targets(MAX_SCOPE_TARGETS, 0, full_region) }),
        )
        .await;
    assert_eq!(
        full_scope.status, 200,
        "case {MAX_SCOPE_TARGETS} targets: a create AT the ceiling is accepted, got {} with body {}",
        full_scope.status, full_scope.body
    );
    let full_scope_id = full_scope.text("scopeId");

    let fresh_region = extra_region(1);
    let rows = vec![
        Row {
            case: "CreateMonitor, localResources one past the ceiling",
            request: Request::CreateMonitor(json!({
                "monitorName": "refused-local",
                "scopeArn": scope_arn,
                "localResources": resources(
                    "AWS::EC2::Subnet",
                    "over-subnet",
                    MAX_MONITOR_RESOURCES + 1,
                ),
            })),
            member: "localResources",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "CreateMonitor, a short localResources and a remoteResources well past the ceiling",
            request: Request::CreateMonitor(json!({
                "monitorName": "refused-remote",
                "scopeArn": scope_arn,
                "localResources": resources("AWS::EC2::Subnet", "over-subnet", 1),
                "remoteResources": resources(
                    "AWS::AWSService",
                    "over-svc",
                    MAX_MONITOR_RESOURCES + 37,
                ),
            })),
            member: "remoteResources",
            length: MAX_MONITOR_RESOURCES + 37,
            reason: too_many_resources,
        },
        Row {
            case: "CreateMonitor, BOTH lists past the ceiling: the first member is named",
            request: Request::CreateMonitor(json!({
                "monitorName": "refused-both",
                "scopeArn": scope_arn,
                "localResources": resources(
                    "AWS::EC2::Subnet",
                    "over-subnet",
                    MAX_MONITOR_RESOURCES + 1,
                ),
                "remoteResources": resources(
                    "AWS::AWSService",
                    "over-svc",
                    MAX_MONITOR_RESOURCES + 9,
                ),
            })),
            member: "localResources",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, localResourcesToAdd past the ceiling",
            request: Request::UpdateMonitor(
                "small".to_string(),
                json!({
                    "localResourcesToAdd": resources(
                        "AWS::EC2::Subnet",
                        "add-subnet",
                        MAX_MONITOR_RESOURCES + 1,
                    ),
                }),
            ),
            member: "localResourcesToAdd",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, localResourcesToRemove past the ceiling",
            request: Request::UpdateMonitor(
                "small".to_string(),
                json!({
                    "localResourcesToRemove": resources(
                        "AWS::EC2::Subnet",
                        "drop-subnet",
                        MAX_MONITOR_RESOURCES + 4,
                    ),
                }),
            ),
            member: "localResourcesToRemove",
            length: MAX_MONITOR_RESOURCES + 4,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, remoteResourcesToAdd past the ceiling",
            request: Request::UpdateMonitor(
                "small".to_string(),
                json!({
                    "remoteResourcesToAdd": resources(
                        "AWS::AWSService",
                        "add-svc",
                        MAX_MONITOR_RESOURCES + 1,
                    ),
                }),
            ),
            member: "remoteResourcesToAdd",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, remoteResourcesToRemove past the ceiling",
            request: Request::UpdateMonitor(
                "small".to_string(),
                json!({
                    "remoteResourcesToRemove": resources(
                        "AWS::AWSService",
                        "drop-svc",
                        MAX_MONITOR_RESOURCES + 2,
                    ),
                }),
            ),
            member: "remoteResourcesToRemove",
            length: MAX_MONITOR_RESOURCES + 2,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, a removal list and a later addition list both past the ceiling: \
                   the first member is named",
            request: Request::UpdateMonitor(
                "small".to_string(),
                json!({
                    "localResourcesToRemove": resources(
                        "AWS::EC2::Subnet",
                        "drop-subnet",
                        MAX_MONITOR_RESOURCES + 1,
                    ),
                    "remoteResourcesToAdd": resources(
                        "AWS::AWSService",
                        "add-svc",
                        MAX_MONITOR_RESOURCES + 5,
                    ),
                }),
            ),
            member: "localResourcesToRemove",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, one addition onto a localResources already AT the ceiling: \
                   the MERGED result is what the ceiling holds",
            request: Request::UpdateMonitor(
                "local-at-the-ceiling".to_string(),
                json!({
                    "localResourcesToAdd": resources("AWS::EC2::VPC", "one-more-vpc", 1),
                }),
            ),
            member: "localResourcesToAdd",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "UpdateMonitor, one addition onto a remoteResources already AT the ceiling",
            request: Request::UpdateMonitor(
                "remote-at-the-ceiling".to_string(),
                json!({
                    "remoteResourcesToAdd": resources("AWS::AWSService", "one-more-svc", 1),
                }),
            ),
            member: "remoteResourcesToAdd",
            length: MAX_MONITOR_RESOURCES + 1,
            reason: too_many_resources,
        },
        Row {
            case: "CreateScope, targets one past the ceiling",
            request: Request::CreateScope(
                fresh_region.to_string(),
                json!({ "targets": distinct_targets(MAX_SCOPE_TARGETS + 1, 1_000, fresh_region) }),
            ),
            member: "targets",
            length: MAX_SCOPE_TARGETS + 1,
            reason: too_many_targets,
        },
        Row {
            case: "UpdateScope, resourcesToAdd past the ceiling",
            request: Request::UpdateScope(
                own_scope_id.clone(),
                json!({
                    "resourcesToAdd": distinct_targets(
                        MAX_SCOPE_TARGETS + 1,
                        2_000,
                        extra_region(2),
                    ),
                }),
            ),
            member: "resourcesToAdd",
            length: MAX_SCOPE_TARGETS + 1,
            reason: too_many_targets,
        },
        Row {
            case: "UpdateScope, resourcesToDelete well past the ceiling",
            request: Request::UpdateScope(
                own_scope_id.clone(),
                json!({
                    "resourcesToDelete": distinct_targets(
                        MAX_SCOPE_TARGETS + 23,
                        3_000,
                        extra_region(2),
                    ),
                }),
            ),
            member: "resourcesToDelete",
            length: MAX_SCOPE_TARGETS + 23,
            reason: too_many_targets,
        },
        Row {
            case: "UpdateScope, BOTH lists past the ceiling: the first member is named",
            request: Request::UpdateScope(
                own_scope_id.clone(),
                json!({
                    "resourcesToAdd": distinct_targets(
                        MAX_SCOPE_TARGETS + 3,
                        4_000,
                        extra_region(2),
                    ),
                    "resourcesToDelete": distinct_targets(
                        MAX_SCOPE_TARGETS + 1,
                        5_000,
                        extra_region(2),
                    ),
                }),
            ),
            member: "resourcesToAdd",
            length: MAX_SCOPE_TARGETS + 3,
            reason: too_many_targets,
        },
        Row {
            case: "UpdateScope, one addition onto a scope already AT the targets ceiling: \
                   the MERGED result is what the ceiling holds",
            request: Request::UpdateScope(
                full_scope_id.clone(),
                json!({ "resourcesToAdd": distinct_targets(1, 6_000, full_region) }),
            ),
            member: "resourcesToAdd",
            length: MAX_SCOPE_TARGETS + 1,
            reason: too_many_targets,
        },
    ];

    for row in &rows {
        let answer = match &row.request {
            Request::CreateMonitor(body) => emulator.create_monitor(body.clone()).await,
            Request::UpdateMonitor(name, body) => {
                emulator.update_monitor(name, body.clone()).await
            }
            Request::CreateScope(region, body) => {
                emulator.create_scope_in(region, body.clone()).await
            }
            Request::UpdateScope(scope_id, body) => {
                emulator.update_scope(scope_id, body.clone()).await
            }
        };
        let case = row.case;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected status 400, got {} with body {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.class(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?} with body {}",
            answer.class(),
            answer.body
        );
        let expected = format!("{}: {}", row.member, (row.reason)(row.length));
        assert_eq!(
            answer.sentence(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.sentence()
        );
    }

    // Every record a refused call named is exactly as it was: the rule is decided
    // before anything is written, on every one of the four paths.
    let untouched = [
        ("small", 1usize, 0usize),
        ("local-at-the-ceiling", MAX_MONITOR_RESOURCES, 0),
        ("remote-at-the-ceiling", 1, MAX_MONITOR_RESOURCES),
    ];
    for (name, local, remote) in untouched {
        let read = emulator.get_monitor(name).await;
        assert_eq!(
            read.status, 200,
            "case {name:?} after the refusals: the monitor is still readable, got {} with body {}",
            read.status, read.body
        );
        assert_eq!(
            count_of(read.member("localResources")),
            local,
            "case {name:?} after the refusals: localResources is as it was, got {}",
            count_of(read.member("localResources"))
        );
        assert_eq!(
            count_of(read.member("remoteResources")),
            remote,
            "case {name:?} after the refusals: remoteResources is as it was, got {}",
            count_of(read.member("remoteResources"))
        );
    }
    for (scope_id, held) in [(&own_scope_id, 1usize), (&full_scope_id, MAX_SCOPE_TARGETS)] {
        let read = emulator.get_scope(scope_id).await;
        assert_eq!(
            read.status, 200,
            "case scope {scope_id:?} after the refusals: the scope is still readable, got {} with \
             body {}",
            read.status, read.body
        );
        assert_eq!(
            count_of(read.member("targets")),
            held,
            "case scope {scope_id:?} after the refusals: targets is as it was, got {}",
            count_of(read.member("targets"))
        );
    }
    let refused_create = emulator.list_scopes("").await;
    let scopes_held = count_of(refused_create.member("scopes"));
    assert_eq!(
        scopes_held, 2,
        "case CreateScope past the ceiling: no scope is stored for a refused create, so the store \
         holds the two accepted ones, got {scopes_held} with body {}",
        refused_create.body
    );
    for name in ["refused-local", "refused-remote", "refused-both"] {
        let absent = emulator.get_monitor(name).await;
        assert_eq!(
            absent.status, 404,
            "case {name:?}: no monitor is stored for a refused create, got {} with body {}",
            absent.status, absent.body
        );
    }
}

/// The SENTENCE each family words that refusal with, spelled out here rather than
/// taken from the crate, so this suite pins the wording on its own: the member, the
/// length the request named for it and the ceiling it passed, one row per family.
#[tokio::test]
async fn the_refusal_names_the_member_the_length_and_the_ceiling() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    let monitor = emulator
        .create_monitor(json!({
            "monitorName": "worded-refusal",
            "scopeArn": scope_arn,
            "localResources": resources(
                "AWS::EC2::Subnet",
                "worded-subnet",
                MAX_MONITOR_RESOURCES + 1,
            ),
        }))
        .await;
    let expected = format!(
        "localResources: {} resources, more than the {MAX_MONITOR_RESOURCES} one monitor list \
         holds in this emulator",
        MAX_MONITOR_RESOURCES + 1
    );
    assert_eq!(
        monitor.sentence(),
        expected,
        "case CreateMonitor past the resources ceiling: expected {expected:?}, got {:?}",
        monitor.sentence()
    );

    let region = extra_region(0);
    let scope = emulator
        .create_scope_in(
            region,
            json!({ "targets": distinct_targets(MAX_SCOPE_TARGETS + 1, 0, region) }),
        )
        .await;
    let expected = format!(
        "targets: {} targets, more than the {MAX_SCOPE_TARGETS} one scope holds in this emulator",
        MAX_SCOPE_TARGETS + 1
    );
    assert_eq!(
        scope.sentence(),
        expected,
        "case CreateScope past the targets ceiling: expected {expected:?}, got {:?}",
        scope.sentence()
    );
}
