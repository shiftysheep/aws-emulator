// SPDX-License-Identifier: CC0-1.0

//! What a caller's stop does to the stages AppConfig had still OWED the deployment.
//!
//! RULE: `StopDeployment` applies to a deployment the service is still working on — one
//! rolling out, validating or baking — which it rolls back: it answers its modelled 202 with
//! that deployment's own projection in the terminal `DeploymentState` `ROLLED_BACK`,
//! available to no target, the rollback's completion appended as the newest entry of the
//! event log the deployment already had, and every transition the clock still owed that
//! deployment CANCELLED — so the deployment never reports a completion, however long after
//! the stop, and however often, it is read.
//!
//! The rows span what that rule generalises over: the pacing of the deployment the stop
//! arrives at (both `GrowthType` values, the published bounds of `GrowthFactor` and of
//! `MinutesBetween0And24Hours`, a window with no bake and a bake with no window), the phase
//! of flight the stop arrives in (`DEPLOYING` and `BAKING`), the share of its targets the
//! rollout had reached by then, and what the request says about a revert — which changes
//! nothing for a deployment that has not completed. The recorded trajectory, an
//! all-at-once rollout stopped inside its final bake, is one row of it.
//!
//! Each row also reads the sequence the deployment numbers come from through that same
//! trajectory: a start the environment refuses while it is working on this deployment
//! creates nothing, so the deployment accepted after the stop is numbered one past the
//! stopped one.
//!
//! Nothing here waits out a declared span: a row waits for the CONDITION its phase makes
//! true, re-read until it holds, and the stages that fall due only after the stop are
//! brought forward on the record instead of being slept through.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::appconfig_workflow::{
    bring_the_schedule_forward, create_application, create_environment, create_profile,
    deployment_in_state, router_on,
};
use crate::deployment_wire_fidelity::{
    create_strategy, event_log, event_types, host_version, member, Row,
};
use crate::stop_deployment::{get_deployment, start, stop, IDENTITY_MEMBERS};

/// The `DeploymentState` a stopped deployment ends in.
const ROLLED_BACK: &str = "ROLLED_BACK";

/// The `DeploymentEventType` a settled rollback records, and the one a deployment that ran
/// to completion would have recorded instead
/// (`smithy_query(query="shape",shape="DeploymentEventType")`).
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";
const DEPLOYMENT_COMPLETED: &str = "DEPLOYMENT_COMPLETED";

/// The fixed text AppConfig gives the event of a rollback a request asked for.
const ROLLED_BACK_BY_USER: &str = "Deployment rolled back by user request";

/// One row: the deployment the stop arrives at, and what it had reached by then.
struct Case {
    /// The criteria of the strategy pacing it — `DeploymentDurationInMinutes`,
    /// `GrowthFactor`, `GrowthType`, `FinalBakeTimeInMinutes` — with the label a failing
    /// assertion names the row by.
    row: Row,
    /// The in-flight `DeploymentState` the row waits for before it stops the deployment.
    phase: &'static str,
    /// The share of its targets the rollout has reached in that phase: every target once
    /// the grid is exhausted and the deployment is monitoring its bake, and none while a
    /// rollout paced over a window has not reached its first step yet.
    reached: f64,
    /// What the stop request says about a revert: absent, denied, or allowed.
    allow_revert: Option<bool>,
}

/// The deployments stopped in flight. `MinutesBetween0And24Hours` is `range 0..1440` and
/// `Percentage` is `range 1..100`
/// (`smithy_query(query="shape",shape="DeploymentStrategy")`), so the rows pace their
/// deployments at those published bounds.
const CASES: &[Case] = &[
    Case {
        // The recorded trajectory's own pacing: every target at once, then a bake to
        // monitor — which is what `AppConfig.AllAtOnce` declares.
        row: ("no rollout window, a ten-minute bake", 0, 100.0, "LINEAR", 10),
        phase: "BAKING",
        reached: 100.0,
        allow_revert: None,
    },
    Case {
        row: (
            "no rollout window, the longest bake the model allows",
            0,
            100.0,
            "LINEAR",
            1440,
        ),
        phase: "BAKING",
        reached: 100.0,
        allow_revert: Some(false),
    },
    Case {
        // Half the targets per step, so the grid is exhausted in two steps and the bake
        // follows: a rollout that reached every target by a route of its own.
        row: ("no rollout window, half the targets a step", 0, 50.0, "LINEAR", 10),
        phase: "BAKING",
        reached: 100.0,
        allow_revert: None,
    },
    Case {
        // The longest window the model allows grown one percent at a time: a hundred steps,
        // so the stop arrives while the rollout has reached none of its targets yet.
        row: (
            "the longest rollout, one percent at a time, no bake",
            1440,
            1.0,
            "LINEAR",
            0,
        ),
        phase: "DEPLOYING",
        reached: 0.0,
        allow_revert: None,
    },
    Case {
        row: (
            "an exponential rollout at the smallest growth factor, with the longest bake",
            1440,
            1.0,
            "EXPONENTIAL",
            1440,
        ),
        phase: "DEPLOYING",
        reached: 0.0,
        allow_revert: Some(true),
    },
];

/// The `DeploymentNumber` a Deployment document reports.
fn number_of(case: &str, document: &str, body: &Value) -> i64 {
    member(body, "DeploymentNumber")
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: {document} answered no DeploymentNumber, got {body}"))
}

/// The `PercentageComplete` a Deployment document reports.
fn percentage_of(case: &str, document: &str, body: &Value) -> f64 {
    member(body, "PercentageComplete")
        .as_f64()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {document} answered no PercentageComplete, got {body}")
        })
}

/// Everything the rule requires of a deployment a stop rolled back, whichever operation
/// answered the document: the terminal state, no target it is available to, no completion,
/// and a log led by the rollback's completion with nothing a completion would have logged.
fn assert_rolled_back(case: &str, document: &str, body: &Value) {
    assert_eq!(
        member(body, "State").as_str(),
        Some(ROLLED_BACK),
        "case {case:?}: {document} must report the stopped deployment {ROLLED_BACK}, got {body}"
    );
    assert_eq!(
        percentage_of(case, document, body),
        0.0,
        "case {case:?}: {document} must report a withdrawn rollout as available to no target, \
         got {body}"
    );
    assert!(
        member(body, "CompletedAt").is_null(),
        "case {case:?}: {document} describes a deployment that never completed, so it reports \
         no completion instant, got {}",
        member(body, "CompletedAt")
    );
    let log = event_types(&event_log(case, document, body));
    assert_eq!(
        log.first().map(String::as_str),
        Some(ROLLBACK_COMPLETED),
        "case {case:?}: {document}'s newest event is the rollback finishing, got {log:?}"
    );
    assert_eq!(
        log.iter()
            .filter(|event| event.as_str() == ROLLBACK_COMPLETED)
            .count(),
        1,
        "case {case:?}: one stop records one rollback, got {document}'s log {log:?}"
    );
    assert!(
        !log.iter().any(|event| event.as_str() == DEPLOYMENT_COMPLETED),
        "case {case:?}: a deployment the stop rolled back never completed, so nothing logs \
         {DEPLOYMENT_COMPLETED}, got {document}'s log {log:?}"
    );
    assert_eq!(
        log.last().map(String::as_str),
        Some("DEPLOYMENT_STARTED"),
        "case {case:?}: the stop appends to the deployment's own log, whose oldest entry is its \
         start, got {document}'s log {log:?}"
    );
}

/// RULE: a stop of a deployment in flight rolls it back and cancels every stage the clock
/// still owed it, so the deployment the stop answers stays that record — never reaching the
/// completion its strategy had been pacing it towards — and the environment takes its next
/// deployment numbered one past the stopped one.
#[tokio::test]
async fn a_stop_rolls_the_deployment_back_and_cancels_the_stages_it_owed() {
    // The engine behind the router, because each row's remaining schedule is brought
    // forward on the record rather than waited out.
    let shared: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&shared);
    let application = create_application(&router, "stop-cancels-the-schedule").await;
    let profile = create_profile(&router, &application, "config").await;
    host_version(&router, &application, &profile).await;

    for (index, row) in CASES.iter().enumerate() {
        let case = row.row.0;
        let strategy = create_strategy(&router, 8_200 + index, &row.row).await;
        // One environment per row, so no stop reaches another row's deployment and every
        // row reads the sequence of an environment of its own.
        let environment = create_environment(&router, &application, &format!("env-{strategy}")).await;

        let started = start(&router, &application, &environment, &strategy, &profile).await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: StartDeployment must answer its modelled 201, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let start_body = started.json();
        let number = number_of(case, "StartDeployment", &start_body);
        // The number the URI of every follow-up call addresses this deployment by:
        // `DeploymentNumber` is an `Integer` on the wire.
        let addressed = i32::try_from(number).unwrap_or_default();

        // The phase this row stops the deployment in is owed by the CLOCK: re-read until
        // the deployment reports it.
        let in_flight =
            deployment_in_state(&router, case, &application, &environment, number, &[row.phase])
                .await;
        assert_eq!(
            percentage_of(case, "GetDeployment", &in_flight),
            row.reached,
            "case {case:?}: in {:?} this row's rollout has reached {} of its targets, got {}",
            row.phase,
            row.reached,
            member(&in_flight, "PercentageComplete")
        );
        let before_the_stop = event_types(&event_log(case, "GetDeployment", &in_flight));

        // An environment AppConfig is still working on takes no second deployment, and that
        // refusal creates nothing — so it issues no deployment number either.
        let refused = start(&router, &application, &environment, &strategy, &profile).await;
        assert_eq!(
            refused.status,
            409,
            "case {case:?}: a start into an environment still working on a deployment is \
             refused with the modelled ConflictException's HTTP 409, got {} / {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );

        let stopped = stop(
            &router,
            &application,
            &environment,
            addressed,
            row.allow_revert,
        )
        .await;
        assert_eq!(
            stopped.status,
            202,
            "case {case:?}: StopDeployment of a deployment in flight must answer its modelled \
             202, got {} / {}",
            stopped.status,
            String::from_utf8_lossy(&stopped.body)
        );
        let stop_body = stopped.json();
        assert_rolled_back(case, "StopDeployment", &stop_body);
        let newest = event_log(case, "StopDeployment", &stop_body)
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            member(&newest, "Description").as_str(),
            Some(ROLLED_BACK_BY_USER),
            "case {case:?}: the rollback's event reports what initiated it, got {newest}"
        );
        assert_eq!(
            member(&newest, "TriggeredBy").as_str(),
            Some("USER"),
            "case {case:?}: the request initiated the rollback, got {newest}"
        );
        // The stop APPENDS to the log the deployment already had: everything logged before
        // it is still there, in the order it was logged in, under the one entry the stop
        // added.
        let after_the_stop = event_types(&event_log(case, "StopDeployment", &stop_body));
        assert!(
            after_the_stop.ends_with(&before_the_stop),
            "case {case:?}: the events logged before the stop stay the tail of the log it \
             answers, expected {before_the_stop:?} under it, got {after_the_stop:?}"
        );
        // And it answers the deployment `StartDeployment` minted, not another one.
        for name in IDENTITY_MEMBERS {
            assert_eq!(
                member(&stop_body, name),
                member(&start_body, name),
                "case {case:?}: the stop answers the deployment that was started, so its {name} \
                 is unchanged, got {} then {}",
                member(&start_body, name),
                member(&stop_body, name)
            );
        }

        // The stop was persisted: the implemented reader answers the record it settled.
        let fetched = get_deployment(&router, &application, &environment, addressed).await;
        assert_eq!(
            fetched.status,
            200,
            "case {case:?}: GetDeployment must answer 200, got {} / {}",
            fetched.status,
            String::from_utf8_lossy(&fetched.body)
        );
        assert_eq!(
            fetched.json(),
            stop_body,
            "case {case:?}: GetDeployment must report the settled record the stop answered"
        );

        // The stages the strategy had been pacing this deployment towards are CANCELLED:
        // re-date the record past everything it declared — the whole rollout window, the
        // whole bake, and an hour beyond both — and the deployment is still the one the
        // stop rolled back, read as often as a client polling it would.
        let declared = Duration::from_secs(
            60 * u64::try_from(row.row.1).unwrap_or_default()
                + 60 * u64::try_from(row.row.4).unwrap_or_default(),
        ) + Duration::from_secs(3_600);
        bring_the_schedule_forward(&shared, case, &application, &environment, number, declared);
        for look in 1..=3 {
            let later = get_deployment(&router, &application, &environment, addressed).await;
            assert_eq!(
                later.status,
                200,
                "case {case:?}: GetDeployment must still answer the stopped deployment on look \
                 {look}, got {} / {}",
                later.status,
                String::from_utf8_lossy(&later.body)
            );
            // Past every instant its strategy declared, the deployment is still the one the
            // stop withdrew: nothing completed it, and nothing logged a completion.
            assert_rolled_back(case, "GetDeployment", &later.json());
        }

        // The sequence counts the deployments the environment ACCEPTED: the refused start
        // above issued no number, and the stopped deployment keeps the one it was issued, so
        // the next deployment is numbered one past it.
        let next = start(&router, &application, &environment, &strategy, &profile).await;
        assert_eq!(
            next.status,
            201,
            "case {case:?}: the environment takes a deployment again once the stop settled the \
             one it held, got {} / {}",
            next.status,
            String::from_utf8_lossy(&next.body)
        );
        assert_eq!(
            number_of(case, "StartDeployment", &next.json()),
            number + 1,
            "case {case:?}: the deployment after a stop is numbered one past the stopped one, \
             expected {}, got {}",
            number + 1,
            next.json()
        );
    }
}
