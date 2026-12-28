// SPDX-License-Identifier: CC0-1.0

//! The WIRE FORM of every instant this service carries.
//!
//! RULE: a timestamp member travels in the form its MODEL declares — a member carrying
//! `@timestampFormat("date-time")` as an RFC 3339 date-time STRING, and a member that
//! declares no format at all in the form this `restJson1` wire gives a format-less
//! timestamp, which is a JSON NUMBER of seconds since the epoch. This model declares
//! both: the window each `StartQuery*` operation READS declares `date-time`, while every
//! instant this service REPORTS targets `Iso8601Timestamp` — a bare `timestamp` whose
//! NAME is not a format trait, so those members carry the number.
//!
//! The number's resolution is the one this service keeps its records at
//! (`state::reported_instant`): whole MILLISECONDS, so at most three fractional digits.
//!
//! Two tests:
//!
//! 1. The partition the service's protocol seam is built on is re-derived from the
//!    shipped model itself: every timestamp member the model declares either carries
//!    `date-time` — and is then named in the service's own transcription of that set,
//!    `service::date_time_members::DATE_TIME_MEMBERS` — or declares no format and
//!    targets `Iso8601Timestamp`. A refreshed model that moves a member between the two,
//!    or introduces a third form, fails here rather than on a client.
//! 2. Every door that reports an instant is driven end to end and its instants are
//!    asserted to be epoch-seconds numbers, of at most millisecond precision, naming an
//!    instant around the call: both monitor families' create and read, the
//!    performance-monitor update, and the scope-coverage report of each family.
//!
//! The READ half of the rule — a `date-time` member accepting the RFC 3339 string its
//! model declares, at every precision and for every member that declares it — is driven
//! in `query_lifecycle.rs`, which owns the query windows, and is not repeated here.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_networkflowmonitor_networkflowmonitor as nfm;

use crate::harness::{Emulator, REGION};
use crate::scope_monitor_lifecycle::query_encoded;

/// The model this service is generated from, embedded at compile time so the claim below
/// is checked against the model rather than against a copy of it.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json"
));

/// The one `@timestampFormat` value a member of this model declares.
const DATE_TIME: &str = "date-time";

/// This service's own timestamp shape, which every member REPORTING an instant targets
/// and which declares no format of its own
/// (`smithy_query(query="shape",shape="Iso8601Timestamp")`).
const ISO_8601_TIMESTAMP: &str = "com.amazonaws.networkflowmonitor#Iso8601Timestamp";

/// The most fractional-second digits a reported instant carries: this service's records
/// name their instants to the millisecond (`state::reported_instant`).
const MAX_FRACTION_DIGITS: usize = 3;

/// How far a reported instant may be from the call that produced it: generous, so a loaded
/// host never decides the outcome, while still refusing an instant from another era (the
/// epoch itself, a number read as milliseconds, a year in the future).
const AROUND_NOW_SECONDS: f64 = 3_600.0;

/// The shipped model's `shapes` object.
fn model_shapes() -> serde_json::Map<String, Value> {
    let parsed: Value = serde_json::from_str(MODEL).expect("the model document is JSON");
    parsed["shapes"]
        .as_object()
        .expect("the model document carries a shapes object")
        .clone()
}

/// Every timestamp member the shipped model declares, as
/// `("<namespace>#<Shape>$<member>", the shape it targets, its own @timestampFormat)`.
///
/// A member is a timestamp member when the shape it targets is of type `timestamp`, so the
/// list is derived from the model's shapes rather than from the member names. A list's
/// single element declaration is named `<List>$member`, the way the model names it.
fn modelled_timestamp_members() -> Vec<(String, String, Option<String>)> {
    let shapes = model_shapes();
    // A member is a timestamp member when it targets the prelude's own timestamp or a
    // shape of this model declared `timestamp`.
    let is_timestamp = |target: &str| {
        target == "smithy.api#Timestamp"
            || shapes
                .get(target)
                .is_some_and(|shape| shape["type"] == "timestamp")
    };
    let format = |declaration: &Value| {
        declaration["traits"]["smithy.api#timestampFormat"]
            .as_str()
            .map(ToString::to_string)
    };
    let mut members = Vec::new();
    for (shape_id, shape) in &shapes {
        // A structure's or a union's members, each named as its member schema is.
        for (member, declaration) in shape["members"].as_object().into_iter().flatten() {
            let Some(target) = declaration["target"].as_str() else {
                continue;
            };
            if is_timestamp(target) {
                members.push((
                    format!("{shape_id}${member}"),
                    target.to_string(),
                    format(declaration),
                ));
            }
        }
        // A list's single element declaration, whose member schema is named `member`.
        if let Some(target) = shape["member"]["target"].as_str() {
            if is_timestamp(target) {
                members.push((
                    format!("{shape_id}$member"),
                    target.to_string(),
                    format(&shape["member"]),
                ));
            }
        }
    }
    members.sort();
    members
}

/// Which members of the model target each shape, so an element declaration's format can be
/// attributed to the member that CARRIES those elements — the schema the codec hands the
/// codec-level writer for a list's elements.
fn members_by_target() -> BTreeMap<String, Vec<String>> {
    let mut by_target: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (shape_id, shape) in &model_shapes() {
        for (member, declaration) in shape["members"].as_object().into_iter().flatten() {
            if let Some(target) = declaration["target"].as_str() {
                by_target
                    .entry(target.to_string())
                    .or_default()
                    .push(format!("{shape_id}${member}"));
            }
        }
    }
    by_target
}

/// The instant a reported member names, asserting on the way that the value IS the form
/// this wire carries one in: a JSON NUMBER of epoch seconds, never a quoted date-time, and
/// never finer than the millisecond the records keep.
fn reported_seconds(case: &str, value: &Value) -> f64 {
    let number = value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an epoch-seconds JSON number, got {value}")
    });
    // The digits the number is written with, read off the value itself rather than
    // recomputed from the float, so the assertion is about the text on the wire.
    let written = value.to_string();
    let fraction = written.split_once('.').map_or("", |(_, digits)| digits);
    assert!(
        fraction.len() <= MAX_FRACTION_DIGITS,
        "case {case:?}: expected at most {MAX_FRACTION_DIGITS} fractional digits, got \
         {written} ({} of them)",
        fraction.len()
    );
    number
}

/// Assert `value` is an epoch-seconds number naming an instant around the call.
fn assert_reported_instant(case: &str, value: &Value) {
    let reported = reported_seconds(case, value);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a host clock after the epoch")
        .as_secs_f64();
    assert!(
        (reported - now).abs() <= AROUND_NOW_SECONDS,
        "case {case:?}: expected an instant around {now}, got {reported} ({value})"
    );
}

/// A `PerformanceMonitorTarget` for the `index`-th VPC of this suite.
fn vpc_target(index: usize) -> Value {
    json!({
        "type": "AWS::EC2::VPC",
        "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-{index:017x}"),
    })
}

/// `monitorArn` as the `@httpQuery` value of a scope-suggestions request, percent-encoded
/// the way an SDK puts one on the wire ([`query_encoded`]).
fn suggestions_query(monitor_arn: &str) -> String {
    format!("?monitorArn={}", query_encoded(monitor_arn))
}

#[test]
fn the_model_partitions_its_timestamp_members_the_way_the_protocol_seam_does() {
    let members = modelled_timestamp_members();
    assert!(
        !members.is_empty(),
        "the model must declare timestamp members for this rule to be about: found none"
    );
    let by_target = members_by_target();

    // The members the model declares `date-time` on, named the way the codec sees them:
    // a structure member by its own id, and a list's element by the member that carries
    // the list, which is the schema a list's elements are written against.
    let mut declared: BTreeSet<String> = BTreeSet::new();
    for (member, target, format) in &members {
        match format.as_deref() {
            Some(DATE_TIME) => match member.strip_suffix("$member") {
                Some(list) => declared.extend(by_target.get(list).into_iter().flatten().cloned()),
                None => {
                    declared.insert(member.clone());
                }
            },
            // No format: the member takes the protocol's own form, and every such member
            // of this model reports an instant through its own timestamp shape.
            None => assert_eq!(
                target, ISO_8601_TIMESTAMP,
                "case {member:?}: a format-less timestamp member of this model targets \
                 {ISO_8601_TIMESTAMP}, got {target:?}"
            ),
            // A third form would need a third branch at the protocol seam before it could
            // be served, so it is refused here rather than served as one of the two.
            other => panic!(
                "case {member:?}: this model declares `{DATE_TIME}` or no format at all, \
                 got {other:?}"
            ),
        }
    }

    let transcribed: BTreeSet<String> = nfm::service::date_time_members::DATE_TIME_MEMBERS
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    assert_eq!(
        declared, transcribed,
        "the members the protocol seam carries in the {DATE_TIME} form must be exactly the \
         ones the model declares it on: the model says {declared:?}, the seam says \
         {transcribed:?}"
    );
}

#[tokio::test]
async fn every_door_reports_its_instants_as_epoch_seconds_numbers() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // A MONITOR: its create and its reader both carry `createdAt` and `modifiedAt`
    // (`Iso8601Timestamp`). The two listings report a SUMMARY each
    // (`smithy_query(query="shape",shape="MonitorSummary,PerformanceMonitorSummary")`),
    // which carries no instant, so they are not doors of this rule.
    let monitor = emulator
        .create_monitor(json!({
            "monitorName": "wire-form-monitor",
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-1" }],
        }))
        .await;
    assert_eq!(
        monitor.status, 200,
        "the monitor must be created, got {} with body {}",
        monitor.status, monitor.body
    );
    let monitor_arn = monitor.text("monitorArn");

    // A PERFORMANCE MONITOR: the same two members, reported by its own family.
    let performance = emulator
        .create_performance_monitor(json!({
            "monitorName": "wire-form-performance",
            "targets": [vpc_target(1), vpc_target(2)],
        }))
        .await;
    assert_eq!(
        performance.status, 201,
        "the performance monitor must be created, got {} with body {}",
        performance.status, performance.body
    );
    let performance_arn = performance.text("monitorArn");

    // (case, the body that carries the instants, the members it carries) — one row per
    // door, so the rule is asserted wherever a member of this model reports an instant
    // rather than on the one response the defect was reported against.
    let read_monitor = emulator.get_monitor("wire-form-monitor").await;
    let read_performance = emulator
        .get_performance_monitor("wire-form-performance")
        .await;
    let updated_performance = emulator
        .update_performance_monitor("wire-form-performance", json!({ "targetsToAdd": [vpc_target(3)] }))
        .await;
    let suggestions_for_monitor = emulator
        .monitor_scope_suggestions(&suggestions_query(&monitor_arn))
        .await;
    let suggestions_for_performance = emulator
        .monitor_scope_suggestions(&suggestions_query(&performance_arn))
        .await;
    for answer in [
        &read_monitor,
        &read_performance,
        &updated_performance,
        &suggestions_for_monitor,
        &suggestions_for_performance,
    ] {
        assert_eq!(
            answer.status, 200,
            "every door must answer, got {} with body {}",
            answer.status, answer.body
        );
    }

    let rows: Vec<(&str, Value, &[&str])> = vec![
        (
            "CreateMonitor",
            monitor.body.clone(),
            &["createdAt", "modifiedAt"],
        ),
        (
            "GetMonitor",
            read_monitor.body.clone(),
            &["createdAt", "modifiedAt"],
        ),
        (
            "CreatePerformanceMonitor",
            performance.body.clone(),
            &["createdAt", "modifiedAt"],
        ),
        (
            "GetPerformanceMonitor",
            read_performance.body.clone(),
            &["createdAt", "modifiedAt"],
        ),
        (
            "UpdatePerformanceMonitor",
            updated_performance.body.clone(),
            &["createdAt", "modifiedAt"],
        ),
        (
            "GetMonitorScopeSuggestions for a performance monitor",
            suggestions_for_performance.body.clone(),
            &["updatedAt"],
        ),
    ];

    for (case, body, members) in rows {
        for member in members {
            let value = body.get(*member).cloned().unwrap_or(Value::Null);
            assert_reported_instant(&format!("{case}/{member}"), &value);
        }
    }

    // The monitor family's coverage report carries `updatedAt` only once the monitor has
    // reached its terminal status, which is the clock's; whichever of the two the read
    // caught, the member it DOES carry is an epoch-seconds number.
    let coverage_instant = suggestions_for_monitor
        .body
        .get("updatedAt")
        .cloned()
        .unwrap_or(Value::Null);
    if !coverage_instant.is_null() {
        assert_reported_instant(
            "GetMonitorScopeSuggestions for a monitor/updatedAt",
            &coverage_instant,
        );
    }
}
