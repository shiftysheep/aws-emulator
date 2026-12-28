// SPDX-License-Identifier: CC0-1.0

//! WHEN a deployment paced by one of AppConfig's OWN published strategies first reports a
//! share of its targets, read over the wire through `GetDeployment`: one growth interval of
//! that strategy after `StartDeployment` answered, and not before.
//!
//! RULE: `DeploymentDurationInMinutes` is the "total amount of time for a deployment to last"
//! and `GrowthFactor` is "the percentage of targets to receive a deployed configuration
//! during each interval" (`smithy_query(query="shape",shape="DeploymentStrategy")`,
//! `smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthFactor")`),
//! so ONE growth interval is the declared window divided across the steps the growth type
//! takes to reach every target — `LINEAR` adding the factor per step and `EXPONENTIAL`
//! reaching `G*(2^N)` at step `N`
//! (`smithy_query(query="doc",shape="CreateDeploymentStrategyRequest",member="GrowthType")`) —
//! and the share of a step has received the configuration once that step's own interval has
//! ELAPSED. `Deployment$PercentageComplete`, "the percentage of targets for which the
//! deployment is available"
//! (`smithy_query(query="doc",shape="Deployment",member="PercentageComplete")`), therefore
//! reports no target reached for the whole first interval of the window and the growth
//! factor's own share from the end of it — the interval being a property of the strategy and
//! the request, never a span of the emulator's choosing.
//!
//! This suite holds that rule for the strategies a caller does NOT create: AppConfig's
//! predefined catalogue, whose declared window, growth type, growth factor and final bake
//! time are published facts and whose names state the resulting cadence. Every row is driven
//! end to end — `StartDeployment` with the published id, then `GetDeployment` — so the
//! instant the first share falls due is held on the wire path a client actually watches a
//! canary through, and the strategy's published criteria are asserted on the deployment the
//! call answered.
//!
//! The rows are the WHOLE published catalogue (`state::PREDEFINED_DEPLOYMENT_STRATEGIES`), so
//! they span both `GrowthType` values, growth factors from a fifth of the fleet to every
//! target at once, and declared windows from none at all to half an hour: a strategy whose
//! grid reaches every target in the step AppConfig begins with has no growth for its window to
//! pace at all, and that end of the range is pinned by `crate::rollout_with_no_growth_to_pace`.
//!
//! Nothing here waits a published window out and no part of the outcome is the host's speed:
//! a declared window keeps its declared minutes, so each row drives the clock its schedule is
//! measured on (`crate::appconfig_workflow::bring_the_schedule_forward`) and reads the
//! deployment half an interval either side of the instant its first share falls due.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use service_com_amazonaws_appconfig_amazonappconfig::state::PREDEFINED_DEPLOYMENT_STRATEGIES;

use crate::appconfig_workflow::{
    bring_the_schedule_forward, create_application, create_environment, create_profile, router_on,
};
use crate::deployment_wire_fidelity::{event_log, event_types, host_version, member};
use crate::stop_deployment::{get_deployment, start};

/// How far two percentages may differ and still be the same share: the member is a float on
/// the wire.
const SHARE_SLACK: f64 = 0.01;

/// The `DeploymentState` a rollout that is still growing through its window reports, as
/// `Deployment$State` goes on the wire.
const DEPLOYING: &str = "DEPLOYING";

/// The `DeploymentEvent$EventType` logged for a share the rollout reached.
const PERCENTAGE_UPDATED: &str = "PERCENTAGE_UPDATED";

/// What AppConfig's published catalogue says about one predefined strategy's rollout: the
/// cadence its growth steps are spaced by, and the share its FIRST step reaches.
struct Published {
    /// The strategy id, which for a predefined strategy is also its name.
    id: &'static str,
    /// One growth interval, as the published catalogue and the strategy's own name state it.
    /// `None` for a strategy that declares no rollout window, which has no window to divide
    /// and no growth to pace.
    interval: Option<Duration>,
    /// The share the first growth step reaches, which under either growth rule is the growth
    /// factor itself.
    first_share: f64,
}

/// The published catalogue's rollout cadences, written out by hand from the AWS AppConfig
/// User Guide's "Predefined deployment strategies" table and the names those strategies carry
/// rather than read back from the code under test. It covers the WHOLE catalogue: a strategy
/// `state::PREDEFINED_DEPLOYMENT_STRATEGIES` holds and this table does not fails the suite
/// below rather than going unchecked.
const PUBLISHED: &[Published] = &[
    Published {
        // 10 minutes of bake and no rollout window at all: every target at once, so no
        // interval of a window paces it.
        id: "AppConfig.AllAtOnce",
        interval: None,
        first_share: 100.0,
    },
    Published {
        // The name states the cadence: half the fleet every 30 seconds, i.e. a one-minute
        // window across the two steps 50% takes to reach every target.
        id: "AppConfig.Linear50PercentEvery30Seconds",
        interval: Some(Duration::from_secs(30)),
        first_share: 50.0,
    },
    Published {
        // A 10% canary doubling to every target over 20 minutes: 10, 20, 40, 80, 100 — five
        // steps, so four minutes apart.
        id: "AppConfig.Canary10Percent20Minutes",
        interval: Some(Duration::from_secs(4 * 60)),
        first_share: 10.0,
    },
    Published {
        // The name states this one too: a fifth of the fleet every 6 minutes, i.e. a
        // 30-minute window across the five steps 20% takes.
        id: "AppConfig.Linear20PercentEvery6Minutes",
        interval: Some(Duration::from_secs(6 * 60)),
        first_share: 20.0,
    },
];

/// What the published table says about the strategy `id` names.
fn published(id: &str) -> &'static Published {
    PUBLISHED.iter().find(|row| row.id == id).unwrap_or_else(|| {
        panic!(
            "the predefined strategy {id:?} has no published rollout cadence in this suite's \
             table; add it from the published catalogue"
        )
    })
}

/// The `PercentageComplete` a Deployment document reports.
fn share(case: &str, document: &str, body: &Value) -> f64 {
    member(body, "PercentageComplete")
        .as_f64()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {document} must report a PercentageComplete, got {body}")
        })
}

/// The `State` a Deployment document reports.
fn deployment_state(case: &str, document: &str, body: &Value) -> String {
    member(body, "State")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {document} must report a State, got {body}"))
        .to_string()
}

/// How many `PERCENTAGE_UPDATED` entries a Deployment document's event log carries, which is
/// one per share the rollout has reached.
fn shares_logged(case: &str, document: &str, body: &Value) -> usize {
    event_types(&event_log(case, document, body))
        .iter()
        .filter(|event_type| *event_type == PERCENTAGE_UPDATED)
        .count()
}

/// RULE over the wire, for every strategy AppConfig publishes: a deployment paced by one
/// reports the published criteria it was paced by, has reached NO target for the whole first
/// interval of its declared window, and reports exactly the share that window's first growth
/// step receives once that interval has elapsed.
#[tokio::test]
async fn a_published_strategy_holds_its_rollout_for_its_first_interval() {
    for (index, predefined) in PREDEFINED_DEPLOYMENT_STRATEGIES.iter().enumerate() {
        let case = predefined.id;
        let row = published(predefined.id);

        // The engine behind the router, because a published window keeps the minutes the
        // catalogue declares and this suite drives that clock rather than waiting it out.
        let shared: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&shared);
        let application = create_application(&router, &format!("published-{index}")).await;
        let environment = create_environment(&router, &application, "production").await;
        let profile = create_profile(&router, &application, "flags").await;
        host_version(&router, &application, &profile).await;

        let started = start(&router, &application, &environment, case, &profile).await;
        assert_eq!(
            started.status,
            201,
            "case {case:?}: StartDeployment must answer 201, got {} / {}",
            started.status,
            String::from_utf8_lossy(&started.body)
        );
        let accepted = started.json();
        let number = member(&accepted, "DeploymentNumber")
            .as_i64()
            .unwrap_or_else(|| {
                panic!("case {case:?}: StartDeployment answered no DeploymentNumber")
            });

        // The criteria the deployment is paced by are the catalogue's own.
        assert_eq!(
            member(&accepted, "DeploymentDurationInMinutes").as_i64(),
            Some(i64::from(predefined.deployment_duration_in_minutes)),
            "case {case:?}: the published strategy declares a window of {} minute(s), got {}",
            predefined.deployment_duration_in_minutes,
            member(&accepted, "DeploymentDurationInMinutes")
        );
        assert_eq!(
            member(&accepted, "GrowthType").as_str(),
            Some(predefined.growth_type),
            "case {case:?}: the published strategy grows {}, got {}",
            predefined.growth_type,
            member(&accepted, "GrowthType")
        );
        let growth_factor = member(&accepted, "GrowthFactor").as_f64().unwrap_or_default();
        assert!(
            (growth_factor - f64::from(predefined.growth_factor)).abs() < SHARE_SLACK,
            "case {case:?}: the published strategy grows by {}% per interval, got \
             {growth_factor}",
            predefined.growth_factor
        );
        assert_eq!(
            member(&accepted, "FinalBakeTimeInMinutes").as_i64(),
            Some(i64::from(predefined.final_bake_time_in_minutes)),
            "case {case:?}: the published strategy bakes for {} minute(s), got {}",
            predefined.final_bake_time_in_minutes,
            member(&accepted, "FinalBakeTimeInMinutes")
        );

        // Nothing has rolled out at the instant the deployment was asked for, whatever the
        // strategy paces: the stages after that call are AppConfig's to perform.
        let at_the_start = share(case, "StartDeployment", &accepted);
        assert!(
            at_the_start.abs() < SHARE_SLACK,
            "case {case:?}: the call that asked for the deployment has reached no target, got \
             {at_the_start}"
        );
        assert_eq!(
            shares_logged(case, "StartDeployment", &accepted),
            0,
            "case {case:?}: a rollout that has reached no target has logged no share, got {}",
            member(&accepted, "EventLog")
        );

        let Some(interval) = row.interval else {
            // A strategy that declares no rollout window has no window to divide: its grid
            // reaches every target in the step AppConfig begins with, so no interval paces it
            // and `crate::rollout_with_no_growth_to_pace` holds what such a rollout does
            // instead.
            continue;
        };

        // Half an interval in, the first interval has not elapsed, so no share has received
        // the configuration yet — and reading the deployment is not what delivers one.
        let read = get_deployment(
            &router,
            &application,
            &environment,
            i32::try_from(number).unwrap_or_default(),
        )
        .await;
        let before = read.json();
        let before_any_interval = share(case, "GetDeployment", &before);
        assert!(
            before_any_interval.abs() < SHARE_SLACK,
            "case {case:?}: before the published interval of {interval:?} has elapsed the \
             rollout has reached no target, got {before_any_interval}"
        );

        bring_the_schedule_forward(
            &shared,
            case,
            &application,
            &environment,
            number,
            interval / 2,
        );
        let read = get_deployment(
            &router,
            &application,
            &environment,
            i32::try_from(number).unwrap_or_default(),
        )
        .await;
        let midway = read.json();
        let inside_the_interval = share(case, "GetDeployment", &midway);
        assert!(
            inside_the_interval.abs() < SHARE_SLACK,
            "case {case:?}: half of the published interval of {interval:?} in, the rollout has \
             still reached no target, got {inside_the_interval}"
        );
        assert_eq!(
            shares_logged(case, "GetDeployment", &midway),
            0,
            "case {case:?}: inside the first interval no share has been logged, got {}",
            member(&midway, "EventLog")
        );

        // And one interval in — half an interval short of the second step — exactly the share
        // that first interval receives is available.
        bring_the_schedule_forward(&shared, case, &application, &environment, number, interval);
        let read = get_deployment(
            &router,
            &application,
            &environment,
            i32::try_from(number).unwrap_or_default(),
        )
        .await;
        let after = read.json();
        let first_step = share(case, "GetDeployment", &after);
        assert!(
            (first_step - row.first_share).abs() < SHARE_SLACK,
            "case {case:?}: once the published interval of {interval:?} has elapsed the \
             rollout has reached the {}% its first interval receives, got {first_step}",
            row.first_share
        );
        assert_eq!(
            deployment_state(case, "GetDeployment", &after),
            DEPLOYING,
            "case {case:?}: a rollout serving the first share of its window is still under \
             way, got {}",
            member(&after, "State")
        );
        assert_eq!(
            shares_logged(case, "GetDeployment", &after),
            1,
            "case {case:?}: one interval in, exactly the one share the rollout has reached is \
             on its event log, got {}",
            member(&after, "EventLog")
        );
    }
}
