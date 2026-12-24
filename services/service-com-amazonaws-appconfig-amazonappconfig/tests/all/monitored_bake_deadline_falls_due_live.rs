// SPDX-License-Identifier: CC0-1.0

//! The end of a monitored deployment's declared bake window falls due on the SERVICE's own
//! clock, while the caller only looks.
//!
//! RULE: `FinalBakeTimeInMinutes` is "the amount of time that AppConfig monitors for Amazon
//! CloudWatch alarms before considering the deployment to be complete and no longer eligible
//! for automatic rollback" (`smithy_query(query="shape",shape="DeploymentStrategy")`), so the
//! window a deployment is held `BAKING` in ENDS at an instant of its own, and the service
//! settles the deployment at that instant — `COMPLETE` while the environment's `Monitors`
//! report the deployment well, `ROLLED_BACK` as soon as one of them does not — whatever those
//! monitors name and whether the environment declares any at all. Crossing that instant is the
//! service's OWN work: a client that starts a deployment and then only READS it, taking no
//! action of its own, finds the window still running and then finds the deployment settled, so
//! a poll loop written against `GetDeployment` terminates.
//!
//! That last part is what this suite adds to the sibling suites that settle monitored
//! deployments (`crate::monitored_deployment_settles_on_its_monitors`,
//! `crate::monitor_role_permissions`): there the window's end is already in the past by the
//! time the deployment is read, so a read is what may apply it. Here the instant is still
//! AHEAD of the first read, so nothing but the service itself can put the deployment on the
//! other side of it.
//!
//! The rows span what the rule generalises over: how many monitors the environment declares —
//! none, one, and several of AppConfig's published bound of five — and what they show, every
//! one of them reporting the deployment well or one of several alarming inside the window.
//!
//! The declared window keeps the minutes the caller asked for (`state::bake_duration`), so a
//! row shortens it by re-dating the deployment
//! (`appconfig_workflow::bring_the_schedule_forward`) rather than waiting those minutes out,
//! and leaves the last span of it running. Every wait here is on the CONDITION a transition
//! makes true, re-read until it holds; no assertion is about how long anything took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state;

use crate::appconfig_workflow::{
    bring_the_schedule_forward, create_application, create_profile, json_call,
    TERMINAL_DEPLOYMENT_STATES,
};
use crate::deployment_wire_fidelity::member;
use crate::monitored_deployment_rollback::{
    emulator, environment_state, environment_with_monitors, event_types, given_alarm, given_role,
    given_strategy, hold_alarms, host, start, APPCONFIG_PRINCIPAL, BAKE_IN_MINUTES, STATE_ALARM,
    STATE_OK,
};

/// How much of the declared window a row leaves RUNNING: the span still ahead of the
/// deployment once the row has stopped touching its record.
///
/// Generous enough that the read which finds the window still running is not racing the host —
/// the end of the window is this whole span away from that read however slowly the host got to
/// it — and short enough that the row does not wait the declared minute out. The rollout stage
/// the deployment's own schedule owes before the window (`state::STAGE_DURATION`) is left ahead
/// of it too, so the span actually left running is this one plus that stage.
const LEFT_RUNNING: Duration = Duration::from_secs(6);

/// A generous ceiling on the WAIT for a deployment to settle, not a statement about the span
/// any stage takes: one that has not settled by here is one nothing is moving.
const SETTLES_BY: Duration = Duration::from_secs(120);

/// How often the wait below re-reads the deployment, and re-applies the state its alarms are
/// held in.
const LOOK: Duration = Duration::from_millis(100);

/// The `DeploymentEventType` values these rows read off a deployment's log.
const DEPLOYMENT_COMPLETED: &str = "DEPLOYMENT_COMPLETED";
/// See [`DEPLOYMENT_COMPLETED`].
const BAKE_TIME_STARTED: &str = "BAKE_TIME_STARTED";
/// See [`DEPLOYMENT_COMPLETED`].
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";

/// One row: what its environment monitors, and what the window's end leaves behind.
struct Row {
    case: &'static str,
    /// How many monitors the environment declares, each naming an alarm of its own.
    monitors: usize,
    /// Whether the FIRST of those alarms is held in its alarming state — the one monitor that
    /// condemns the deployment from inside the window.
    alarming: bool,
    /// The `DeploymentState` the deployment has to settle on.
    settles_on: &'static str,
    /// The `State` its environment then reports.
    leaves_the_environment: &'static str,
}

/// The rows: the monitor counts a deployment can be watched by, and both readings those
/// monitors can give.
const ROWS: &[Row] = &[
    Row {
        case: "an environment that declares no monitors at all",
        monitors: 0,
        alarming: false,
        settles_on: "COMPLETE",
        leaves_the_environment: "ReadyForDeployment",
    },
    Row {
        case: "one monitor reporting the deployment well",
        monitors: 1,
        alarming: false,
        settles_on: "COMPLETE",
        leaves_the_environment: "ReadyForDeployment",
    },
    Row {
        case: "three monitors, every one reporting the deployment well",
        monitors: 3,
        alarming: false,
        settles_on: "COMPLETE",
        leaves_the_environment: "ReadyForDeployment",
    },
    Row {
        case: "three monitors, the first of them alarming",
        monitors: 3,
        alarming: true,
        settles_on: "ROLLED_BACK",
        leaves_the_environment: "RolledBack",
    },
];

/// RULE: a caller that starts a deployment and then only reads it finds the declared window
/// still running and then finds the service's own clock has settled the deployment — COMPLETE
/// while its monitors report it well, ROLLED_BACK as soon as one of them does not.
#[tokio::test]
async fn the_service_crosses_the_bake_deadline_while_the_caller_only_reads() {
    let (router, engine) = emulator();
    let role = given_role(&router, "deadline-live-monitor", APPCONFIG_PRINCIPAL).await;
    let application = create_application(&router, "bake-deadline-live").await;
    let profile = create_profile(&router, &application, "deadline-live").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let strategy = given_strategy(&router, "deadline-live-bake").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let mut monitors = Vec::new();
        let mut held = Vec::new();
        for ordinal in 0..row.monitors {
            let name = format!("deadline-live-{index}-{ordinal}");
            // Only the first alarm of the condemning row is alarming: the rest of its monitors
            // report the deployment well, so the row is about ONE breached monitor among
            // several.
            let state_value = if row.alarming && ordinal == 0 {
                STATE_ALARM
            } else {
                STATE_OK
            };
            let alarm = given_alarm(&router, &name, state_value).await;
            monitors.push(json!({ "AlarmArn": alarm, "AlarmRoleArn": role }));
            held.push((name, state_value));
        }
        // Its own environment per row: an environment takes one deployment at a time.
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("deadline-live-{index}"),
            &monitors,
        )
        .await;
        let number = start(
            &router, case, &application, &environment, &profile, &strategy, &version,
        )
        .await;
        // The declared minutes are not waited out: every span of the window but the last is
        // brought forward, and that last span is left for the service's clock to reach. A
        // deployment its monitors condemn is owed its rollback from INSIDE the window anyway,
        // so the row that is rolled back is not re-dated at all.
        if !row.alarming {
            bring_the_schedule_forward(
                &engine,
                case,
                &application,
                &environment,
                number,
                state::bake_duration(BAKE_IN_MINUTES).saturating_sub(LEFT_RUNNING),
            );
        }

        // Nothing is settled yet, and nothing below drives the clock: from here the reads only
        // look, and the service is what takes the deployment past the end of the window.
        let in_flight = read(&router, case, &application, &environment, number).await;
        let reported = member(&in_flight, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !TERMINAL_DEPLOYMENT_STATES.contains(&reported.as_str()),
            "case {case:?}: the window the strategy declared is still running, so the \
             deployment is not settled yet, got {reported:?} in {in_flight}"
        );
        assert!(
            member(&in_flight, "CompletedAt").is_null(),
            "case {case:?}: a deployment still inside its window has not completed, got \
             {in_flight}"
        );
        if !row.alarming {
            // Its rollout is over and the window it is monitored over is not.
            assert_eq!(
                reported, "BAKING",
                "case {case:?}: a deployment whose rollout is over and whose declared window \
                 is still running reports the bake stage, got {in_flight}"
            );
            assert_eq!(
                member(&in_flight, "PercentageComplete").as_f64(),
                Some(100.0),
                "case {case:?}: a baking deployment has reached every target, got {in_flight}"
            );
            assert!(
                event_types(case, &in_flight)
                    .iter()
                    .any(|event| event == BAKE_TIME_STARTED),
                "case {case:?}: the deployment logs the bake stage it entered, got {in_flight}"
            );
        }

        let settled = settled(&router, case, &application, &environment, number, &held).await;
        let state = member(&settled, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let log = event_types(case, &settled);
        assert_eq!(
            state, row.settles_on,
            "case {case:?}: the service settles the deployment on its own, got {state:?} with \
             log {log:?}"
        );
        let expected_entry = if row.alarming {
            ROLLBACK_COMPLETED
        } else {
            DEPLOYMENT_COMPLETED
        };
        assert!(
            log.iter().any(|event| event == expected_entry),
            "case {case:?}: a deployment that settled {state:?} logs its {expected_entry} \
             entry, got {log:?}"
        );
        assert_eq!(
            member(&settled, "CompletedAt").is_null(),
            row.alarming,
            "case {case:?}: only a deployment that COMPLETED reports when it completed, got \
             {settled}"
        );
        let left = environment_state(&router, case, &application, &environment).await;
        assert_eq!(
            left, row.leaves_the_environment,
            "case {case:?}: the settled deployment leaves its environment {:?}, got {left:?}",
            row.leaves_the_environment
        );
    }
}

/// `GetDeployment`, requiring the modelled 200, and answering the document it reported.
async fn read(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    environment: &str,
    number: i64,
) -> Value {
    let answer = json_call(
        router,
        "GET",
        &format!("/applications/{application}/environments/{environment}/deployments/{number}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: GetDeployment must answer 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer.json()
}

/// Re-read the deployment until it reports a terminal state, holding each alarm of `held` in
/// the state its row needs it in while the wait runs, and answer the document that reported
/// it.
///
/// A wait on the CONDITION, never on a span: everything after the instant `StartDeployment`
/// answered is owed by the service's clock, so this looks again until the deployment has
/// settled.
async fn settled(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    environment: &str,
    number: i64,
    held: &[(String, &str)],
) -> Value {
    let deadline = Instant::now() + SETTLES_BY;
    loop {
        // The force `SetAlarmState` applies stands only for its own span, and a row is about
        // what its alarms ARE while the deployment runs, so it is re-applied at every look.
        hold_alarms(router, held).await;
        let document = read(router, case, application, environment, number).await;
        let state = member(&document, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if TERMINAL_DEPLOYMENT_STATES.contains(&state.as_str()) {
            return document;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: deployment {number} did not settle within {}s; last state {state:?}",
            SETTLES_BY.as_secs()
        );
        tokio::time::sleep(LOOK).await;
    }
}
