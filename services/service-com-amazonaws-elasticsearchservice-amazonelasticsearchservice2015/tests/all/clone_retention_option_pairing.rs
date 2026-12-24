// SPDX-License-Identifier: CC0-1.0

//! `UpdateClone`'s rule for the RETENTION PERIOD of the cluster a domain cuts over from.
//!
//! The period counts "the number of hours to keep the cluster that you cut over from" and
//! "starts when cutover completes" (`RetentionOptions$RetentionInHours`), so it is a
//! parameter OF the cutover onto the cloned cluster:
//!
//! 1. a request carrying `RetentionInHours` without cutting the domain over to the cloned
//!    cluster is refused with the service's fixed sentence for that rule, whatever else it
//!    names — and, since the rule reads the request alone, it is answered before the domain
//!    is resolved, so a request naming a domain nobody created is refused by the rule and
//!    not as a missing resource;
//! 2. `RetentionInHours` named WITH a cutover onto the cloned cluster is accepted, for
//!    every period from the published minimum upwards, and is the period the upgrade then
//!    holds — which the change the call records and a later read of it both report.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The region every call in this suite is signed for.
const REGION: &str = "us-east-1";

/// How long a poll loop waits for a transition the clock owes before it gives up.
///
/// Generous on purpose: the condition decides when the loop ends, not the clock, so a slow
/// or loaded host only polls more times.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The release a domain in this suite is created on, and the one its upgrade targets — a
/// pair the service offers (`GetCompatibleElasticsearchVersions`).
const SOURCE_RELEASE: &str = "7.10";
const TARGET_RELEASE: &str = "OpenSearch_1.3";

/// The whole sentence a request carrying `RetentionInHours` outside a cutover onto the
/// cloned cluster is refused with: fixed text naming the input member the request carries,
/// with no variable part, spelled out here so the wording is the expectation.
const RETENTION_NEEDS_CLONE_CUTOVER: &str =
    "RetentionInHours is only valid when cutting over to the cloned cluster";

/// The shortest period the service publishes for `RetentionInHours`: "The minimum is 1
/// hour" (`smithy_query(query="shape",shape="RetentionOptions")`).
const MINIMUM_HOURS: i64 = 1;

/// A traffic shift, as `TrafficSplitRequestOptions` carries one.
fn traffic_split(percent: i64) -> Value {
    json!({"Strategy": "ShiftReadTrafficPercent", "CloneReadTrafficPercent": percent})
}

async fn call(router: &MultiServiceRouter, method: &str, path: &str, body: Option<&Value>) -> Answer {
    call_in(router, REGION, method, path, body).await
}

async fn create(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({
            "DomainName": name,
            "ElasticsearchVersion": SOURCE_RELEASE,
            "ElasticsearchClusterConfig": {
                "InstanceType": "t2.small.elasticsearch",
                "InstanceCount": 2
            }
        })),
    )
    .await
}

async fn update_clone(router: &MultiServiceRouter, name: &str, body: &Value) -> Answer {
    call(
        router,
        "POST",
        &format!("/2015-01-01/es/domain/{name}/clone"),
        Some(body),
    )
    .await
}

async fn progress(router: &MultiServiceRouter, name: &str, change_id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/2015-01-01/es/domain/{name}/progress?changeid={change_id}"),
        None,
    )
    .await
}

/// A domain with a cloned blue/green upgrade in progress whose clone is ready, so the
/// upgrade is waiting on the caller: the state every `UpdateClone` here is made against.
async fn given_clone_waiting_on_the_caller(router: &MultiServiceRouter, name: &str) {
    let created = create(router, name).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the domain must be created, got {} {}",
        created.status, created.body
    );
    let started = call(
        router,
        "POST",
        "/2015-01-01/es/upgradeDomain",
        Some(&json!({
            "DomainName": name,
            "TargetVersion": TARGET_RELEASE,
            "DeploymentStrategyOptions": {"DeploymentStrategy": "ClonedBlueGreen"}
        })),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case {name:?}: the cloned blue/green upgrade must be accepted, got {} {}",
        started.status, started.body
    );
    let change_id = started.text(name, "/ChangeProgressDetails/ChangeId");
    poll_until(
        name,
        || progress(router, name, &change_id),
        |answer| {
            answer
                .body
                .pointer("/ChangeProgressStatus/ConfigChangeStatus")
                == Some(&json!("PendingUserInput"))
        },
    )
    .await;
}

/// Poll `read` until `holds` answers true, or [`SETTLE_DEADLINE`] passes.
///
/// The wait is for the CONDITION: nothing here asserts on elapsed time, and the deadline
/// only bounds a loop that would otherwise never end.
async fn poll_until<Read, Fut, Holds>(case: &str, mut read: Read, holds: Holds) -> Answer
where
    Read: FnMut() -> Fut,
    Fut: std::future::Future<Output = Answer>,
    Holds: Fn(&Answer) -> bool,
{
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let answer = read().await;
        if holds(&answer) {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the condition never held, last answer {} {}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE 1: `RetentionInHours` outside a cutover onto the cloned cluster is refused with the
/// service's sentence for that rule — on a domain whose upgrade is waiting on the caller,
/// and on a domain nobody created, because the rule reads the request alone.
#[tokio::test]
async fn retention_in_hours_without_a_cutover_to_the_cloned_cluster_is_refused() {
    let router = router();
    let managed = "retention-pairing";
    given_clone_waiting_on_the_caller(&router, managed).await;

    // Rows differ along WHAT the period is carried beside: nothing, the cutover back to the
    // primary cluster, a traffic shift, and a shift beside that cutover; and along the
    // period itself, including one under the published minimum, which this rule decides
    // before the value is read at all.
    let cases = [
        (
            "the period on its own",
            json!({"RetentionOptions": {"RetentionInHours": 24}}),
        ),
        (
            "the period with a cutover back to the primary cluster",
            json!({
                "CutoverOptions": {"Target": "PrimaryCluster"},
                "RetentionOptions": {"RetentionInHours": 2}
            }),
        ),
        (
            "the period with a traffic shift",
            json!({
                "TrafficSplitOptions": traffic_split(10),
                "RetentionOptions": {"RetentionInHours": MINIMUM_HOURS}
            }),
        ),
        (
            "the period with a shift and a cutover back to the primary cluster",
            json!({
                "TrafficSplitOptions": traffic_split(50),
                "CutoverOptions": {"Target": "PrimaryCluster"},
                "RetentionOptions": {"RetentionInHours": 8760}
            }),
        ),
        (
            "a period under the published minimum, outside a cutover",
            json!({"RetentionOptions": {"RetentionInHours": MINIMUM_HOURS - 1}}),
        ),
    ];
    // The same rule holds whatever domain the request names: one with an upgrade waiting on
    // the caller, and one this account never created.
    for (domain, addressed) in [
        (managed, "a domain with an upgrade in progress"),
        ("retention-pairing-absent", "a domain nobody created"),
    ] {
        for (row, body) in &cases {
            let case = &format!("{row}, against {addressed}")[..];
            let refused = update_clone(&router, domain, body).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected 400, got {} {}",
                refused.status, refused.body
            );
            assert!(
                refused.error_type.contains("ValidationException"),
                "case {case:?}: expected a ValidationException, got {:?}",
                refused.error_type
            );
            assert_eq!(
                refused.text(case, "/message"),
                RETENTION_NEEDS_CLONE_CUTOVER,
                "case {case:?}: expected {RETENTION_NEEDS_CLONE_CUTOVER:?}, got {}",
                refused.body
            );
        }
    }

    // The refusals changed nothing: the cutover the period belongs to is still open, and
    // the upgrade still reports the state it was in.
    let still_open = update_clone(
        &router,
        managed,
        &json!({"CutoverOptions": {"Target": "ClonedCluster"}}),
    )
    .await;
    assert_eq!(
        still_open.status, 200,
        "a refused request leaves the upgrade waiting on the caller, got {} {}",
        still_open.status, still_open.body
    );
    assert!(
        still_open.missing("/RetentionOptions"),
        "no refused period was applied, so the upgrade keeps nothing, got {}",
        still_open.body
    );
}

/// RULE 2: the period named WITH a cutover onto the cloned cluster is accepted and is the
/// period the upgrade holds — for every period from the published minimum upwards.
#[tokio::test]
async fn a_cutover_to_the_cloned_cluster_takes_the_retention_period_with_it() {
    let router = router();
    // Rows differ along the period asked for: the published minimum, a day, and a year.
    let cases = [
        ("the published minimum", "retention-with-cutover-min", MINIMUM_HOURS),
        ("a day", "retention-with-cutover-day", 24),
        ("a year", "retention-with-cutover-year", 8760),
    ];
    for (label, name, hours) in cases {
        given_clone_waiting_on_the_caller(&router, name).await;

        let cut = update_clone(
            &router,
            name,
            &json!({
                "CutoverOptions": {"Target": "ClonedCluster"},
                "RetentionOptions": {"RetentionInHours": hours}
            }),
        )
        .await;
        assert_eq!(
            cut.status, 200,
            "case {label:?}: the cutover carrying the period must be accepted, got {} {}",
            cut.status, cut.body
        );
        assert_eq!(
            cut.at(label, "/CutoverOptions"),
            &json!({"Target": "ClonedCluster", "Status": "InProgress"}),
            "case {label:?}: the cutover the request asked for is reported in flight"
        );
        assert_eq!(
            cut.at(label, "/RetentionOptions"),
            &json!({"RetentionInHours": hours}),
            "case {label:?}: the period the cutover was made with is the one reported back"
        );

        // Read it back out of the stored upgrade: the change this call recorded moved both
        // settings, and the upgrade holds the period until the cutover's clock runs it down.
        let change_id = cut.text(label, "/ChangeId");
        let landed = poll_until(
            label,
            || progress(&router, name, &change_id),
            |answer| {
                answer
                    .body
                    .pointer("/ChangeProgressStatus/ConfigChangeStatus")
                    == Some(&json!("Completed"))
            },
        )
        .await;
        assert_eq!(
            landed.at(label, "/ChangeProgressStatus/CompletedProperties"),
            &json!(["CutoverOptions", "RetentionOptions"]),
            "case {label:?}: the change reports both settings it moved"
        );
        assert_eq!(
            landed.at(
                label,
                "/ChangeProgressStatus/ClonedBlueGreenUpgradeDetails/RetentionInHours"
            ),
            &json!(hours),
            "case {label:?}: the upgrade holds the period the cutover was made with"
        );
    }
}
