// SPDX-License-Identifier: CC0-1.0

//! A deployment CONVERGES on the service's own clock, whatever window its strategy declared and
//! whatever its environment's `Monitors` name.
//!
//! RULE: every stage AppConfig performs after the call that started a deployment — the rollout,
//! the final bake it watches the environment's monitors over, and the settlement those lead to —
//! is a transition the service's own clock owes, and each falls due a stage span after the one
//! before it, whatever minutes the strategy declared; those minutes are what the deployment's
//! record reports back rather than what a caller waits out. So a client that starts a deployment
//! and polls `GetDeployment` until `Deployment$State` is terminal always leaves that loop:
//! `COMPLETE` while every monitor of its environment reads the healthy state, `ROLLED_BACK` with
//! the rollback's own attribution as soon as one of them reads alarming or cannot be read at all
//! — and the environment it deployed into reports what that settlement left behind.
//!
//! The rows span what the rule generalises over: the declared bake minutes — the member's
//! default of none, the shortest window above it, a value between the bounds and the published
//! maximum of `MinutesBetween0And24Hours` (`range 0..1440`,
//! `smithy_query(query="shape",shape="DeploymentStrategy")`) — and what the environment's
//! monitors show: none declared at all, one reading healthy, one reading alarming, and one
//! naming an alarm the account holds none of.
//!
//! Nothing here touches the stored record and nothing re-dates a deployment: each row starts one
//! and then only READS it, so every stage between the start and the settlement is one the service
//! reached by itself. The wait is on the CONDITION a transition makes true, re-read until it
//! holds (`monitored_deployment_rollback::settled_with`), and no assertion is about how long
//! anything took.

use serde_json::{json, Value};

use crate::appconfig_workflow::{create_application, create_profile};
use crate::deployment_wire_fidelity::{create_strategy, member, Row as StrategyRow};
use crate::monitored_deployment_rollback::{
    emulator, environment_state, environment_with_monitors, event_of, event_types, given_alarm,
    given_role, host, settled_with, start, APPCONFIG_PRINCIPAL, STATE_ALARM, STATE_OK,
};

/// An alarm ARN of this account's CloudWatch that no alarm was ever put under, so AppConfig's
/// monitoring has nothing to read there. Spelled as CloudWatch spells an alarm ARN, with the
/// single account a generated emulator presents.
const UNHELD_ALARM: &str = "arn:aws:cloudwatch:us-east-1:000000000000:alarm:held-by-nobody";

/// The `DeploymentEventType` values these rows read off a deployment's log.
const DEPLOYMENT_COMPLETED: &str = "DEPLOYMENT_COMPLETED";
/// See [`DEPLOYMENT_COMPLETED`].
const ROLLBACK_STARTED: &str = "ROLLBACK_STARTED";
/// See [`DEPLOYMENT_COMPLETED`].
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";

/// What the environment of one row monitors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Monitor {
    /// No `Monitors` at all: nothing to watch.
    None,
    /// One monitor on an alarm CloudWatch holds in the state named here.
    Alarm(&'static str),
    /// One monitor on an ARN the account holds no alarm under.
    Unheld,
}

/// What a row's monitors leave behind: the `DeploymentState` the deployment settles on, and —
/// for a settlement AppConfig rolled back — the `TriggeredBy` both of the rollback's entries
/// carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settles {
    /// `COMPLETE`, which logs the completion and no rollback at all.
    Complete,
    /// `ROLLED_BACK`, attributed to the member named here.
    RolledBack(&'static str),
}

/// One row: the case, the final bake minutes its strategy declares, what its environment
/// monitors, what the deployment settles on and what its environment then reports.
struct Converges {
    case: &'static str,
    bake_minutes: i32,
    monitor: Monitor,
    settles: Settles,
    leaves_the_environment: &'static str,
}

/// The rows: every bake window the model lets a strategy declare, against every reading the
/// environment's monitors can give.
const ROWS: &[Converges] = &[
    Converges {
        case: "no bake declared at all, and no monitors",
        bake_minutes: 0,
        monitor: Monitor::None,
        settles: Settles::Complete,
        leaves_the_environment: "ReadyForDeployment",
    },
    Converges {
        case: "the shortest bake the model allows, under a healthy monitor",
        bake_minutes: 1,
        monitor: Monitor::Alarm(STATE_OK),
        settles: Settles::Complete,
        leaves_the_environment: "ReadyForDeployment",
    },
    Converges {
        case: "a bake of several minutes, under a healthy monitor",
        bake_minutes: 7,
        monitor: Monitor::Alarm(STATE_OK),
        settles: Settles::Complete,
        leaves_the_environment: "ReadyForDeployment",
    },
    Converges {
        case: "the longest bake the model allows, under a healthy monitor",
        bake_minutes: 1440,
        monitor: Monitor::Alarm(STATE_OK),
        settles: Settles::Complete,
        leaves_the_environment: "ReadyForDeployment",
    },
    Converges {
        case: "the longest bake the model allows, under an alarming monitor",
        bake_minutes: 1440,
        monitor: Monitor::Alarm(STATE_ALARM),
        settles: Settles::RolledBack("CLOUDWATCH_ALARM"),
        leaves_the_environment: "RolledBack",
    },
    Converges {
        case: "a bake of several minutes, under a monitor the account holds no alarm for",
        bake_minutes: 7,
        monitor: Monitor::Unheld,
        settles: Settles::RolledBack("APPCONFIG"),
        leaves_the_environment: "RolledBack",
    },
];

/// RULE: a client that starts a deployment and polls `GetDeployment` until the state is terminal
/// leaves that loop whatever window the strategy declared — with the completion its healthy
/// monitors earned it, or the rollback and the attribution a breached one earned it — while the
/// record still reports the minutes that were declared.
#[tokio::test]
async fn a_deployment_settles_whatever_window_its_strategy_declares() {
    let (router, _engine) = emulator();
    let role = given_role(&router, "convergence-monitor", APPCONFIG_PRINCIPAL).await;
    let application = create_application(&router, "bake-convergence").await;
    let profile = create_profile(&router, &application, "converges").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // The alarm the row's monitor names, and the state the row needs it held in while the
        // deployment runs.
        let (monitors, held) = match row.monitor {
            Monitor::None => (Vec::new(), Vec::new()),
            Monitor::Alarm(state_value) => {
                let name = format!("convergence-{index}");
                let arn = given_alarm(&router, &name, state_value).await;
                (
                    vec![json!({ "AlarmArn": arn, "AlarmRoleArn": role })],
                    vec![(name, state_value)],
                )
            }
            Monitor::Unheld => (
                vec![json!({ "AlarmArn": UNHELD_ALARM, "AlarmRoleArn": role })],
                Vec::new(),
            ),
        };
        // Its own environment per row: an environment takes one deployment at a time. The
        // strategy reaches every target in one step, so the window the rows differ along is the
        // bake that follows that rollout.
        let strategy_row: StrategyRow = (case, 0, 100.0, "LINEAR", row.bake_minutes);
        let strategy = create_strategy(&router, 400 + index, &strategy_row).await;
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("convergence-{index}"),
            &monitors,
        )
        .await;
        let number = start(
            &router, case, &application, &environment, &profile, &strategy, &version,
        )
        .await;

        // From here the row only looks: every stage between the start and the state below is
        // one the service's own clock reached.
        let settled = settled_with(&router, case, &application, &environment, number, &held).await;
        let state = member(&settled, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let log = event_types(case, &settled);
        assert_eq!(
            member(&settled, "FinalBakeTimeInMinutes").as_i64(),
            Some(i64::from(row.bake_minutes)),
            "case {case:?}: the deployment reports the window its strategy declared, got {settled}"
        );

        match row.settles {
            Settles::Complete => {
                assert_eq!(
                    state, "COMPLETE",
                    "case {case:?}: nothing its monitors show condemns this deployment, so it \
                     completes, got {state:?} with log {log:?}"
                );
                assert_eq!(
                    member(&settled, "PercentageComplete").as_f64(),
                    Some(100.0),
                    "case {case:?}: a completed deployment reached every target, got {settled}"
                );
                assert!(
                    log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
                    "case {case:?}: a completed deployment logs its completion, got {log:?}"
                );
                assert!(
                    !log.iter()
                        .any(|event| event == ROLLBACK_STARTED || event == ROLLBACK_COMPLETED),
                    "case {case:?}: nothing rolled this deployment back, got {log:?}"
                );
            }
            Settles::RolledBack(triggered_by) => {
                assert_eq!(
                    state, "ROLLED_BACK",
                    "case {case:?}: AppConfig withdraws a deployment its monitors condemn, got \
                     {state:?} with log {log:?}"
                );
                assert!(
                    !log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
                    "case {case:?}: a deployment AppConfig rolled back never completed, got \
                     {log:?}"
                );
                assert_eq!(
                    member(&settled, "PercentageComplete").as_f64(),
                    Some(0.0),
                    "case {case:?}: a rolled-back deployment is available to no target, got \
                     {settled}"
                );
                // Both entries of the rollback name what asked for it, so a client reading
                // either end of the log can tell an alarm's rollback from an unreadable
                // monitor's.
                for event_type in [ROLLBACK_STARTED, ROLLBACK_COMPLETED] {
                    let event = event_of(case, &settled, event_type);
                    assert_eq!(
                        event["TriggeredBy"].as_str(),
                        Some(triggered_by),
                        "case {case:?}: the {event_type} entry is attributed to what asked for \
                         the rollback, got {event}"
                    );
                    assert_eq!(
                        event["Description"].as_str(),
                        Some(expected_description(row, &monitors).as_str()),
                        "case {case:?}: the {event_type} Description names what the monitors \
                         showed, got {event}"
                    );
                }
            }
        }

        let left = environment_state(&router, case, &application, &environment).await;
        assert_eq!(
            left, row.leaves_the_environment,
            "case {case:?}: the settled deployment leaves its environment {:?}, got {left:?}",
            row.leaves_the_environment
        );
    }
}

/// The sentence AppConfig's rollback states about what the monitors showed, with the monitored
/// alarm ARNs taken from the `Monitors` the row's environment declares.
fn expected_description(row: &Converges, monitors: &[Value]) -> String {
    let arns: Vec<String> = monitors
        .iter()
        .filter_map(|monitor| monitor["AlarmArn"].as_str().map(str::to_string))
        .collect();
    let listed = arns.join(", ");
    match row.monitor {
        Monitor::Unheld => format!("The following CloudWatch monitors do not exist: [{listed}]"),
        _ => format!("The following CloudWatch monitors are in alarm: [{listed}]"),
    }
}
