// SPDX-License-Identifier: CC0-1.0

//! How a monitor addressed BY ARN is reported missing.
//!
//! THE RULE UNDER TEST: a monitor this store holds none of is reported the ONE way this
//! service words that condition, whichever operation had to resolve the monitor — the
//! sentence `Monitor [<arn>] doesn't exist`, closed by the envelope of the call that decided
//! it, over the ARN that names the monitor the request addressed. An operation that resolves
//! the monitor by NAME names it by the ARN this service mints for that name (its own partition
//! and account, the Region the request was signed for, the `monitor` resource type); the one
//! that resolves it BY ARN names it by that ARN, which for an ARN of the form this service
//! mints is the very same text — so one condition reads one way however the request named the
//! monitor, and no answer states the absence of a monitor the request never named.
//!
//! `GetMonitorScopeSuggestions` is the only operation of this service that addresses a monitor
//! by ARN (`smithy_query(query="operation",operation="GetMonitorScopeSuggestions")`:
//! `monitorArn`, length 20..512, pattern `^arn:.*$`), so the rows below span the forms such an
//! ARN can take — this service's own monitor ARN, the `monitor:<id>` resource spelling, a
//! monitor ARN of another partition, Region and account, another SERVICE's `monitor/<id>` ARN,
//! the ARN of another resource type of this service (the parent scope), the ARN of a
//! performance monitor this store holds none of, another service's resource, one whose
//! resource field carries no separator at all, and the ARN of a monitor that existed and was
//! deleted — and the Region the request is signed for. A `MonitorArn` names EITHER kind of
//! monitor this service mints, so the ARN of a LIVE performance monitor is answered rather
//! than reported absent, which is asserted here too.
//! The rows carrying the ARN this service mints for a name are compared with `GetMonitor` on
//! that name, which is what makes this a rule about the CONDITION rather than about one
//! handler.

use serde_json::json;

use crate::harness::{
    answered_call, client_token, extra_region, Answer, Emulator, ACCOUNT_ID, REGION, SIGNING_NAME,
};
use crate::scope_monitor_lifecycle::query_encoded;

/// `GetMonitorScopeSuggestions` addressing the monitor by `monitor_arn`.
async fn suggestions_for(emulator: &Emulator, monitor_arn: &str) -> Answer {
    emulator
        .monitor_scope_suggestions(&format!("?monitorArn={}", query_encoded(monitor_arn)))
        .await
}

/// The ARN this service mints for the monitor `name` in `region`: the form the operations
/// that resolve a monitor by name report it missing by (`state::resource_arn` over
/// `state::MONITOR_RESOURCE`).
fn minted_monitor_arn(region: &str, name: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:monitor/{name}")
}

/// Assert `answer` reports the monitor `reported_arn` names as missing: the status and class
/// the model declares for the condition, the one sentence over that ARN, and the envelope of
/// the call that decided it closing it.
fn assert_missing_monitor(case: &str, answer: &Answer, reported_arn: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    let sentence = format!("Monitor [{reported_arn}] doesn't exist");
    let expected = format!("{sentence}{}", answered_call(404, &answer.request_id));
    assert_eq!(
        answer.text("message"),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.text("message")
    );
}

/// One row: the `monitorArn` the request carries, and — when that ARN is the one this service
/// mints for a monitor in the Region the request is signed for — the NAME it carries, so the
/// row is compared with the operation that resolves a monitor by that name.
struct ArnRow {
    /// What this row varies, named in every assertion.
    case: &'static str,
    monitor_arn: String,
    minted_for: Option<String>,
}

/// THE RULE over the forms a caller-supplied monitor ARN can take.
#[tokio::test]
async fn a_monitor_addressed_by_arn_is_reported_missing_the_one_way() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;

    // A monitor that EXISTS, so each refusal below is about the ARN the row names rather
    // than about an empty store, and one that existed and was deleted.
    let held = "arn-addressed-held";
    let created = emulator
        .create_monitor(json!({
            "monitorName": held,
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-held" }],
            "clientToken": client_token(71),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the held monitor must be created: got {} with body {}",
        created.status, created.body
    );
    let held_arn = created.text("monitorArn");

    let gone = "arn-addressed-gone";
    let departed = emulator
        .create_monitor(json!({
            "monitorName": gone,
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-gone" }],
            "clientToken": client_token(72),
        }))
        .await;
    assert_eq!(
        departed.status, 200,
        "the second monitor must be created: got {} with body {}",
        departed.status, departed.body
    );
    let departed_arn = departed.text("monitorArn");
    assert_eq!(
        emulator.delete_monitor(gone).await.status,
        200,
        "the second monitor must delete"
    );

    // The ARN of a LIVE monitor resolves: what follows is the absence, not a handler that
    // refuses every ARN it is given.
    let answered = suggestions_for(&emulator, &held_arn).await;
    assert_eq!(
        answered.status, 200,
        "the ARN of a live monitor resolves: got {} with body {}",
        answered.status, answered.body
    );

    let performance = emulator
        .create_performance_monitor(json!({
            "monitorName": "arn-addressed-performance",
            "targets": [{
                "type": "AWS::EC2::VPC",
                "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-00000000000000001"),
            }],
        }))
        .await;
    assert_eq!(
        performance.status, 201,
        "the performance monitor must be created: got {} with body {}",
        performance.status, performance.body
    );
    let performance_arn = performance.text("monitorArn");
    // A `MonitorArn` names either kind of monitor this service mints, so the ARN of a live
    // PERFORMANCE monitor resolves as well: what the rows below are about is an ARN naming no
    // monitor of either kind.
    let for_performance = suggestions_for(&emulator, &performance_arn).await;
    assert_eq!(
        for_performance.status, 200,
        "the ARN of a live performance monitor resolves: got {} with body {}",
        for_performance.status, for_performance.body
    );

    let absent = "arn-addressed-absent";
    let rows: Vec<ArnRow> = vec![
        ArnRow {
            case: "this service's monitor ARN, for a name nothing was minted for",
            monitor_arn: minted_monitor_arn(REGION, absent),
            minted_for: Some(absent.to_string()),
        },
        ArnRow {
            case: "the ARN of a monitor that was deleted",
            monitor_arn: departed_arn.clone(),
            minted_for: Some(gone.to_string()),
        },
        ArnRow {
            case: "the `type:id` resource spelling of an absent monitor",
            monitor_arn: format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:monitor:{absent}"),
            minted_for: None,
        },
        ArnRow {
            case: "a monitor ARN of another partition, Region and account",
            monitor_arn: format!(
                "arn:aws-cn:{SIGNING_NAME}:cn-north-1:123456789012:monitor/{absent}"
            ),
            minted_for: None,
        },
        ArnRow {
            case: "another partition's ARN for the name this store DOES hold a monitor under",
            monitor_arn: format!("arn:aws-cn:{SIGNING_NAME}:cn-north-1:123456789012:monitor/{held}"),
            minted_for: None,
        },
        ArnRow {
            case: "another SERVICE's monitor resource, under a name nothing was minted for",
            monitor_arn: format!("arn:aws:internetmonitor:{REGION}:{ACCOUNT_ID}:monitor/{absent}"),
            minted_for: None,
        },
        ArnRow {
            case: "a performance monitor ARN for a name nothing was minted for",
            monitor_arn: format!(
                "arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:performancemonitor/{absent}"
            ),
            minted_for: None,
        },
        ArnRow {
            case: "another resource type of this service: the parent scope's ARN",
            monitor_arn: scope_arn.clone(),
            minted_for: None,
        },
        ArnRow {
            case: "another service's ARN",
            monitor_arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT_ID}:vpc/vpc-0a1b2c3d"),
            minted_for: None,
        },
        ArnRow {
            case: "a resource field carrying no separator at all",
            monitor_arn: format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT_ID}:bare-identifier"),
            minted_for: None,
        },
    ];

    for row in &rows {
        let refused = suggestions_for(&emulator, &row.monitor_arn).await;
        // The answer names the monitor by the ARN the request addressed it by — never by an
        // ARN minted from an identifier that resolves to nothing.
        assert_missing_monitor(row.case, &refused, &row.monitor_arn);

        // ONE condition, ONE answer: where the request carried the ARN this service mints for
        // a monitor name, the operation that resolves the monitor BY that name words the very
        // same absence identically, bar the id each answer names its own call by.
        if let Some(name) = &row.minted_for {
            let by_name = emulator.get_monitor(name).await;
            assert_eq!(
                by_name.text("message"),
                format!(
                    "Monitor [{}] doesn't exist{}",
                    row.monitor_arn,
                    answered_call(404, &by_name.request_id)
                ),
                "case {:?}: the condition reads one way whichever operation reported it, got \
                 {:?} from the name and {:?} from the ARN",
                row.case,
                by_name.text("message"),
                refused.text("message")
            );
            assert_ne!(
                by_name.request_id, refused.request_id,
                "case {:?}: each refusal names its own call, got {:?} twice",
                row.case, refused.request_id
            );
        }
    }

    // The monitor this store DOES hold is reported by its own reader whatever a refusal above
    // said about another partition's ARN for that name: no answer here contradicts another.
    let still_there = emulator.get_monitor(held).await;
    assert_eq!(
        still_there.status, 200,
        "the held monitor is still readable by name: got {} with body {}",
        still_there.status, still_there.body
    );

    // The same condition under a request signed for ANOTHER Region: the wording and the
    // closing are unchanged, and the ARN that Region's name-addressed reader reports is the
    // one a request signed there carries.
    let elsewhere = extra_region(6);
    let abroad = Emulator::new_in(elsewhere);
    let abroad_arn = minted_monitor_arn(elsewhere, absent);
    let refused_abroad = suggestions_for(&abroad, &abroad_arn).await;
    assert_missing_monitor("signed elsewhere", &refused_abroad, &abroad_arn);
    let by_name_abroad = abroad.get_monitor(absent).await;
    assert_eq!(
        by_name_abroad.sentence(),
        refused_abroad.sentence(),
        "signed elsewhere: the condition reads one way whichever operation reported it, got \
         {:?} from the name and {:?} from the ARN",
        by_name_abroad.sentence(),
        refused_abroad.sentence()
    );
}
