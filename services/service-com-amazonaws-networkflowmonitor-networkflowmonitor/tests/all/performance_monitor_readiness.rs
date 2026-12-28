// SPDX-License-Identifier: CC0-1.0

//! A performance monitor's READINESS, and whose scope coverage a scope-suggestions read
//! reports.
//!
//! Two rules, each over a table rather than over one request:
//!
//! 1. A performance monitor is SERVED in its terminal status: its create answers
//!    `monitorStatus` `ACTIVE`, so nothing about the record is owed to the clock — the
//!    reader and the listing answer `ACTIVE` from the first call, the status filter of
//!    `ListPerformanceMonitors` selects it under `ACTIVE` and under no other value, and
//!    `modifiedAt` stays at `createdAt` until something actually changes the record. (A
//!    MONITOR is the other case: its create answers the non-terminal status the model
//!    documents and the clock owes it `ACTIVE`, which `scope_monitor_lifecycle.rs` drives.)
//! 2. `GetMonitorScopeSuggestions` reports the coverage of the monitoring scope of whichever
//!    monitor its `monitorArn` names. `MonitorArn`
//!    (`smithy_query(query="shape",shape="MonitorArn")`) is the one ARN shape BOTH families
//!    of this service report, so a performance monitor's own ARN is answered, not refused;
//!    the answer carries the `@required` `accountsToAdd` — an empty list where there is no
//!    account to suggest — and a `status` from `ScopeCoverageStatus`
//!    (`smithy_query(query="shape",shape="ScopeCoverageStatus")`).

use serde_json::{json, Value};

use crate::harness::{client_token, Answer, Emulator, REGION};
use crate::scope_monitor_lifecycle::query_encoded;

/// `ScopeCoverageStatus`' declared value set
/// (`smithy_query(query="shape",shape="ScopeCoverageStatus")`), the set a reported coverage
/// status is one of.
const SCOPE_COVERAGE_STATUS_VALUES: &[&str] = &["COMPLETE", "INCOMPLETE", "PENDING", "STALE"];

/// `MonitorStatus`' declared value set
/// (`smithy_query(query="shape",shape="MonitorStatus")`), which is also what the
/// `monitorStatus` filter of `ListPerformanceMonitors` admits.
const MONITOR_STATUS_VALUES: &[&str] = &["ACTIVE", "DELETING", "ERROR", "INACTIVE", "PENDING"];

/// A `PerformanceMonitorTarget` for the `index`-th VPC of this suite.
fn vpc_target(index: usize) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// `count` distinct VPC targets.
fn vpc_targets(count: usize) -> Value {
    Value::Array((0..count).map(vpc_target).collect())
}

/// One row of the readiness table: what the create carries, so the rule is asserted over the
/// dimensions a create varies along rather than over one body.
struct ReadyRow {
    case: &'static str,
    name: &'static str,
    targets: usize,
    /// Whether the create names the scope the store holds (`scopeArn` is optional here).
    with_scope: bool,
    tags: Option<Value>,
    /// Whether the create carries an `@idempotencyToken`.
    with_token: bool,
}

fn ready_rows() -> Vec<ReadyRow> {
    vec![
        ReadyRow {
            case: "one target, no scope, no tags",
            name: "ready-plain",
            targets: 1,
            with_scope: false,
            tags: None,
            with_token: false,
        },
        ReadyRow {
            case: "three targets under a named scope",
            name: "ready-scoped",
            targets: 3,
            with_scope: true,
            tags: None,
            with_token: false,
        },
        ReadyRow {
            case: "tagged, and created with a clientToken",
            name: "ready_tagged.1",
            targets: 2,
            with_scope: false,
            tags: Some(json!({ "team": "net" })),
            with_token: true,
        },
    ]
}

/// The suggestions read for `monitor_arn`.
async fn suggestions_for(emulator: &Emulator, monitor_arn: &str) -> Answer {
    emulator
        .monitor_scope_suggestions(&format!("?monitorArn={}", query_encoded(monitor_arn)))
        .await
}

/// Assert a scope-coverage answer is served whole: the modelled 200, the `@required`
/// `accountsToAdd` present (empty, because this emulator observes no traffic outside any
/// scope), and a `status` from the modelled value set.
fn assert_coverage_answer(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.member("accountsToAdd"),
        &json!([]),
        "case {case:?}: the required accountsToAdd is present and empty, got {:?}",
        answer.member("accountsToAdd")
    );
    let status = answer.text("status");
    assert!(
        SCOPE_COVERAGE_STATUS_VALUES.contains(&status.as_str()),
        "case {case:?}: expected one of {SCOPE_COVERAGE_STATUS_VALUES:?}, got {status:?}"
    );
}

#[tokio::test]
async fn a_performance_monitor_is_served_in_its_terminal_status() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    for (index, row) in ready_rows().into_iter().enumerate() {
        let mut body = json!({ "monitorName": row.name, "targets": vpc_targets(row.targets) });
        if row.with_scope {
            body["scopeArn"] = json!(scope_arn);
        }
        if let Some(tags) = &row.tags {
            body["tags"] = tags.clone();
        }
        if row.with_token {
            body["clientToken"] = json!(client_token(900 + index as u32));
        }

        let created = emulator.create_performance_monitor(body).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the monitor must be created, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_eq!(
            created.text("monitorStatus"),
            "ACTIVE",
            "case {:?}: a performance monitor is created ACTIVE, got {:?}",
            row.case,
            created.text("monitorStatus")
        );
        let created_at = created.instant("createdAt");
        assert_eq!(
            created.instant("modifiedAt"),
            created_at,
            "case {:?}: nothing has changed the monitor, so modifiedAt is createdAt \
             {created_at}, got {}",
            row.case,
            created.instant("modifiedAt")
        );

        // The reader answers the same status on the very next call: there is no transient
        // status for a caller to wait out.
        let read = emulator.get_performance_monitor(row.name).await;
        assert_eq!(
            read.text("monitorStatus"),
            "ACTIVE",
            "case {:?}: the reader answers the status the create answered, got {:?}",
            row.case,
            read.text("monitorStatus")
        );
        assert_eq!(
            read.instant("modifiedAt"),
            created_at,
            "case {:?}: a read owes the record no change, got {}",
            row.case,
            read.instant("modifiedAt")
        );

        // ...and so does the listing's own summary, under every value of the status filter:
        // exactly the ACTIVE sequence holds this monitor.
        for status in MONITOR_STATUS_VALUES {
            let page = emulator
                .list_performance_monitors(&format!("?monitorStatus={status}"))
                .await;
            assert_eq!(
                page.status, 200,
                "case {:?}/{status}: the listing must answer, got {} with body {}",
                row.case, page.status, page.body
            );
            let names: Vec<String> = page
                .member("monitors")
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|item| {
                    item.get("monitorName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect();
            let listed = names.iter().any(|name| name == row.name);
            assert_eq!(
                listed,
                *status == "ACTIVE",
                "case {:?}: the monitorStatus={status} sequence must {}hold it, got {names:?}",
                row.case,
                if *status == "ACTIVE" { "" } else { "not " }
            );
        }
    }
}

#[tokio::test]
async fn scope_suggestions_report_the_coverage_of_either_kind_of_monitor() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // A monitor and three performance monitors, differing in target count, in whether they
    // name a scope and in whether they carry tags: the ARN resolves the same way for each.
    let monitor = emulator
        .create_monitor(json!({
            "monitorName": "coverage-monitor",
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-coverage" }],
        }))
        .await;
    assert_eq!(
        monitor.status, 200,
        "the monitor must be created, got {} with body {}",
        monitor.status, monitor.body
    );

    let mut rows: Vec<(String, String)> = vec![("a monitor".to_string(), monitor.text("monitorArn"))];
    for row in ready_rows() {
        let mut body = json!({
            "monitorName": format!("coverage-{}", row.name),
            "targets": vpc_targets(row.targets),
        });
        if row.with_scope {
            body["scopeArn"] = json!(scope_arn);
        }
        if let Some(tags) = &row.tags {
            body["tags"] = tags.clone();
        }
        let created = emulator.create_performance_monitor(body).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the performance monitor must be created, got {} with body {}",
            row.case, created.status, created.body
        );
        rows.push((
            format!("a performance monitor: {}", row.case),
            created.text("monitorArn"),
        ));
    }

    for (case, monitor_arn) in &rows {
        let answer = suggestions_for(&emulator, monitor_arn).await;
        assert_coverage_answer(case, &answer);
        // A read changes nothing a later reader would see.
        let again = suggestions_for(&emulator, monitor_arn).await;
        assert_eq!(
            again.body, answer.body,
            "case {case:?}: two reads answer one body, got {} then {}",
            answer.body, again.body
        );
    }

    // The coverage of a performance monitor is reported COMPLETE at the instant it came up,
    // which is the instant its own reader reports as `modifiedAt`: one record, read two ways.
    let (_, performance_arn) = rows.last().expect("the table holds a performance monitor");
    let coverage = suggestions_for(&emulator, performance_arn).await;
    assert_eq!(
        coverage.text("status"),
        "COMPLETE",
        "an ACTIVE monitor with no account to add reports COMPLETE, got {:?}",
        coverage.text("status")
    );
    let read = emulator
        .get_performance_monitor("coverage-ready_tagged.1")
        .await;
    assert_eq!(
        coverage.instant("updatedAt"),
        read.instant("modifiedAt"),
        "the coverage was determined when the monitor came up ({}), got {}",
        read.instant("modifiedAt"),
        coverage.instant("updatedAt")
    );
}
