// SPDX-License-Identifier: CC0-1.0

//! A deployment AppConfig monitors SETTLES on its own, and both entries its rollback logs name
//! the cause that asked for it.
//!
//! RULE, two parts, both over a deployment into an environment that declares `Monitors`:
//!
//! * `FinalBakeTimeInMinutes` is "the amount of time that AppConfig monitors for Amazon
//!   CloudWatch alarms before considering the deployment to be complete and no longer eligible
//!   for automatic rollback" (`smithy_query(query="shape",shape="DeploymentStrategy")`): the
//!   bake is a WINDOW the service monitors the deployment over, so a deployment whose strategy
//!   declares one is answered `BAKING` and then settles on its own — `COMPLETE` once those
//!   minutes have elapsed with its monitors reporting the deployment well, `ROLLED_BACK` as
//!   soon as one of them does not — rather than parking there. The minutes the caller declared
//!   are the length of that window, and are reported back exactly as declared.
//! * "Events can be triggered by a user, AppConfig, an Amazon CloudWatch alarm, or an internal
//!   error" (`smithy_query(query="shape",shape="DeploymentEvent")`): a rollback is ONE act of
//!   the service, so the entry that records its COMPLETION carries the same `TriggeredBy` as
//!   the entry that recorded its START. A client auditing why a rollout was withdrawn reads
//!   either end of the log and gets the same cause. A rollback an alarm initiated is the
//!   ALARM's; one AppConfig performed because it could not read a monitor at all is
//!   AppConfig's own.
//! * The bake deadline falls due whether or not the environment declares `Monitors`: watching
//!   those alarms is what the window is FOR, so a deployment whose monitors report it well
//!   leaves `BAKING` for `COMPLETE` at that instant exactly as an unmonitored one does.
//!
//! The rows span what the rules generalise over: the cause the monitors give — an alarm that
//! is alarming, an alarm with no data to judge on, an alarm the account holds none of, and a
//! monitor role whose trust policy withholds the grant from AppConfig — plus the two cases
//! that condemn nothing, a healthy alarm and an alarming alarm whose actions are turned off,
//! and declared bake times from the shortest the model's `MinutesBetween0And24Hours` (`@range
//! 0..1440`) allows to its published maximum.
//!
//! Every wait here is on the CONDITION a transition makes true, re-read until it holds: no
//! assertion is about how long anything took. The window itself is not raced — a row whose
//! deployment has to get PAST it drives the clock that completion is owed by
//! (`appconfig_workflow::bring_the_schedule_forward`), because the window ends at an instant of
//! its own (`state::bake_duration`).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state;

use crate::appconfig_workflow::{
    bring_the_schedule_forward, create_application, create_profile, json_call,
};
use crate::deployment_wire_fidelity::member;
use crate::monitored_deployment_rollback::{
    cloudwatch_ok, emulator, environment_state, environment_with_monitors, event_of, event_types,
    given_alarm, given_role, given_strategy, host, settled_with, start, APPCONFIG_PRINCIPAL,
    BAKE_IN_MINUTES, OTHER_PRINCIPAL, STATE_ALARM, STATE_OK,
};

/// CloudWatch's `StateValue` for an alarm with no data to judge on, from that service's own
/// model (`smithy_query(query="shape",shape="StateValue")`: OK | ALARM | INSUFFICIENT_DATA).
const STATE_INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// An ARN shaped like an alarm ARN of this account that no alarm carries, for the row whose
/// monitor names an alarm CloudWatch holds none of.
const UNHELD_ALARM: &str = "arn:aws:cloudwatch:us-east-1:000000000000:alarm:no-such-alarm";

/// The `DeploymentEventType` values this suite reads off a deployment's log.
const ROLLBACK_STARTED: &str = "ROLLBACK_STARTED";
/// See [`ROLLBACK_STARTED`].
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";
/// See [`ROLLBACK_STARTED`].
const BAKE_TIME_STARTED: &str = "BAKE_TIME_STARTED";
/// See [`ROLLBACK_STARTED`].
const DEPLOYMENT_COMPLETED: &str = "DEPLOYMENT_COMPLETED";

/// What the monitors of one row show, and what must become of its deployment.
struct Row {
    case: &'static str,
    /// The `StateValue` the row's own alarm is held in, and `None` for a row whose monitor
    /// names an alarm the account holds none of.
    alarm_state: Option<&'static str>,
    /// Whether that alarm's actions are enabled.
    actions_enabled: bool,
    /// Whether the monitor names a role AppConfig cannot assume.
    unassumable_role: bool,
    /// The `TriggeredBy` both entries of the rollback must carry, and `None` for a row whose
    /// deployment must complete instead.
    rolled_back_by: Option<&'static str>,
}

/// The rows: every reading a monitor can give, and both readings that condemn nothing.
const ROWS: &[Row] = &[
    Row {
        case: "an alarm that is alarming",
        alarm_state: Some(STATE_ALARM),
        actions_enabled: true,
        unassumable_role: false,
        rolled_back_by: Some("CLOUDWATCH_ALARM"),
    },
    Row {
        case: "an alarm with no data to judge on",
        alarm_state: Some(STATE_INSUFFICIENT_DATA),
        actions_enabled: true,
        unassumable_role: false,
        rolled_back_by: Some("CLOUDWATCH_ALARM"),
    },
    Row {
        case: "an alarm the account holds none of",
        alarm_state: None,
        actions_enabled: true,
        unassumable_role: false,
        // AppConfig has no alarm to read at all, so the rollback is its own rather than an
        // alarm's.
        rolled_back_by: Some("APPCONFIG"),
    },
    Row {
        case: "a monitor role AppConfig cannot assume",
        alarm_state: Some(STATE_OK),
        actions_enabled: true,
        unassumable_role: true,
        // The alarm is there and the ROLE is what AppConfig could not use, so the rollback
        // states that rather than a monitor that does not exist.
        rolled_back_by: Some("INTERNAL_ERROR"),
    },
    Row {
        case: "an alarming alarm whose actions are turned off",
        alarm_state: Some(STATE_ALARM),
        actions_enabled: false,
        unassumable_role: false,
        rolled_back_by: None,
    },
    Row {
        case: "an alarm reporting the deployment well",
        alarm_state: Some(STATE_OK),
        actions_enabled: true,
        unassumable_role: false,
        rolled_back_by: None,
    },
];

/// Create one metric alarm whose actions are TURNED OFF and force it into `state_value`,
/// answering the ARN CloudWatch persisted for it.
///
/// `ActionsEnabled` is "indicates whether actions should be executed during any changes to the
/// alarm state" (`smithy_query(query="shape",shape="MetricAlarm")`), and this row's point is
/// an alarm that reports trouble and executes nothing for it.
async fn given_muted_alarm(router: &MultiServiceRouter, name: &str, state_value: &str) -> String {
    cloudwatch_ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": "Sim/AppConfigMonitors",
            "MetricName": "Errors",
            "Statistic": "Sum",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanOrEqualToThreshold",
            "TreatMissingData": "notBreaching",
            "ActionsEnabled": false,
        }),
    )
    .await;
    cloudwatch_ok(
        router,
        "SetAlarmState",
        &json!({
            "AlarmName": name,
            "StateValue": state_value,
            "StateReason": "driven by the suite",
        }),
    )
    .await;
    let described = cloudwatch_ok(
        router,
        "DescribeAlarms",
        &json!({ "AlarmNames": [name], "AlarmTypes": ["MetricAlarm"] }),
    )
    .await;
    described["MetricAlarms"][0]["AlarmArn"]
        .as_str()
        .unwrap_or_else(|| panic!("DescribeAlarms must report the alarm {name:?}: {described}"))
        .to_string()
}

/// RULE: a monitored deployment settles on its own, and when its monitors condemn it both
/// entries of the rollback carry the cause that asked for it.
#[tokio::test]
async fn a_monitored_deployment_settles_and_both_rollback_entries_name_its_cause() {
    let (router, engine) = emulator();
    let assumable = given_role(&router, "settles-monitor", APPCONFIG_PRINCIPAL).await;
    let unassumable = given_role(&router, "settles-not-monitor", OTHER_PRINCIPAL).await;
    let application = create_application(&router, "settling-deployments").await;
    let profile = create_profile(&router, &application, "settling").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let strategy = given_strategy(&router, "settling-bake").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("settles-alarm-{index}");
        let (alarm_arn, held) = match (row.alarm_state, row.actions_enabled) {
            (None, _) => (UNHELD_ALARM.to_string(), Vec::new()),
            (Some(state_value), true) => (
                given_alarm(&router, &name, state_value).await,
                vec![(name.clone(), state_value)],
            ),
            (Some(state_value), false) => (
                given_muted_alarm(&router, &name, state_value).await,
                vec![(name.clone(), state_value)],
            ),
        };
        let role = if row.unassumable_role {
            unassumable.as_str()
        } else {
            assumable.as_str()
        };
        // Its own environment per row: an environment takes one deployment at a time.
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("settling-{index}"),
            &[json!({ "AlarmArn": alarm_arn, "AlarmRoleArn": role })],
        )
        .await;
        let number = start(
            &router, case, &application, &environment, &profile, &strategy, &version,
        )
        .await;

        // A row nothing condemns has to get PAST the window AppConfig monitors it over, and
        // that window ends at an instant of its own, so the row drives the clock the completion
        // is owed by rather than racing it. A row its monitors condemn is owed
        // its rollback INSIDE the window, so it waits for that condition instead.
        if row.rolled_back_by.is_none() {
            bring_the_schedule_forward(
                &engine,
                case,
                &application,
                &environment,
                number,
                state::bake_duration(BAKE_IN_MINUTES),
            );
        }
        let settled = settled_with(&router, case, &application, &environment, number, &held).await;
        let state = member(&settled, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let log = event_types(case, &settled);

        let Some(triggered_by) = row.rolled_back_by else {
            assert_eq!(
                state, "COMPLETE",
                "case {case:?}: nothing its monitors show condemns this deployment, so the \
                 bake stage completes it, got {state:?} with log {log:?}"
            );
            assert!(
                log.iter().any(|event| event == BAKE_TIME_STARTED),
                "case {case:?}: a strategy declaring a bake time logs the bake it went \
                 through, got {log:?}"
            );
            assert!(
                log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
                "case {case:?}: a completed deployment logs its completion, got {log:?}"
            );
            continue;
        };

        assert_eq!(
            state, "ROLLED_BACK",
            "case {case:?}: AppConfig withdraws a deployment its monitors condemn, got \
             {state:?} with log {log:?}"
        );
        // BOTH entries of the one rollback report the same cause.
        for event_type in [ROLLBACK_STARTED, ROLLBACK_COMPLETED] {
            let event = event_of(case, &settled, event_type);
            assert_eq!(
                event["TriggeredBy"].as_str(),
                Some(triggered_by),
                "case {case:?}: the {event_type} entry must be attributed to what asked for \
                 the rollback, got {event}"
            );
        }
        assert!(
            !log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
            "case {case:?}: a deployment AppConfig withdrew never completed, got {log:?}"
        );
    }
}

/// The declared bake times this suite settles a deployment through: the shortest the model's
/// `MinutesBetween0And24Hours` (`@range 0..1440`) allows above zero, a value between the
/// bounds, and the published maximum.
const DECLARED_BAKE_MINUTES: [i32; 3] = [1, 30, 1440];

/// RULE: however many minutes of final bake time the caller declared, the bake is a stage the
/// deployment goes through and settles out of on its own — and the deployment reports those
/// minutes back exactly as declared.
#[tokio::test]
async fn a_declared_bake_is_a_stage_the_deployment_settles_out_of() {
    let (router, engine) = emulator();
    let assumable = given_role(&router, "baking-monitor", APPCONFIG_PRINCIPAL).await;
    let application = create_application(&router, "baking-deployments").await;
    let profile = create_profile(&router, &application, "baking").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let alarm = given_alarm(&router, "baking-alarm", STATE_OK).await;
    let held = [("baking-alarm".to_string(), STATE_OK)];

    for (index, bake) in DECLARED_BAKE_MINUTES.into_iter().enumerate() {
        let case = format!("a declared bake of {bake} minutes");
        let strategy = baking_strategy(&router, &case, bake).await;
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("baking-{index}"),
            &[json!({ "AlarmArn": alarm, "AlarmRoleArn": assumable })],
        )
        .await;
        let number = start(
            &router, &case, &application, &environment, &profile, &strategy, &version,
        )
        .await;
        // The window this row declared is driven rather than waited out, whichever number of
        // minutes it names: the end of it is a transition the clock owes the deployment.
        bring_the_schedule_forward(
            &engine,
            &case,
            &application,
            &environment,
            number,
            state::bake_duration(bake),
        );
        let settled =
            settled_with(&router, &case, &application, &environment, number, &held).await;
        let log = event_types(&case, &settled);
        assert_eq!(
            member(&settled, "State").as_str(),
            Some("COMPLETE"),
            "case {case:?}: a monitored deployment nothing condemns settles COMPLETE, got \
             {settled}"
        );
        assert!(
            log.iter().any(|event| event == BAKE_TIME_STARTED),
            "case {case:?}: the deployment went through the bake stage its strategy declared, \
             got {log:?}"
        );
        assert_eq!(
            member(&settled, "FinalBakeTimeInMinutes").as_i64(),
            Some(i64::from(bake)),
            "case {case:?}: the deployment reports the bake time its strategy declared, got \
             {settled}"
        );
        assert!(
            !member(&settled, "CompletedAt").is_null(),
            "case {case:?}: a completed deployment reports when it completed, got {settled}"
        );
    }
}

/// How many monitors, all reporting the deployment well, each row of
/// [`a_bake_deadline_falls_due_whether_or_not_the_environment_is_monitored`] declares.
///
/// AppConfig's published bound is five monitors per environment, so the rows span none, one
/// and several of them.
const WATCHING_MONITORS: [usize; 3] = [0, 1, 3];

/// RULE: the bake deadline a strategy's `FinalBakeTimeInMinutes` declares falls due for every
/// deployment, whether or not the environment declares `Monitors` — watching alarms is what
/// the window is FOR, not something that suspends it — so a deployment whose monitors report
/// the deployment well leaves `BAKING` for `COMPLETE` at that instant, logs its completion,
/// reports when it completed, and leaves its environment ready for the next deployment.
#[tokio::test]
async fn a_bake_deadline_falls_due_whether_or_not_the_environment_is_monitored() {
    let (router, engine) = emulator();
    let assumable = given_role(&router, "deadline-monitor", APPCONFIG_PRINCIPAL).await;
    let application = create_application(&router, "bake-deadlines").await;
    let profile = create_profile(&router, &application, "deadlines").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let strategy = given_strategy(&router, "deadline-bake").await;

    for watching in WATCHING_MONITORS {
        let case = format!("an environment declaring {watching} monitor(s) reporting it well");
        let mut monitors = Vec::new();
        let mut held = Vec::new();
        for index in 0..watching {
            let name = format!("deadline-alarm-{watching}-{index}");
            let alarm = given_alarm(&router, &name, STATE_OK).await;
            monitors.push(json!({ "AlarmArn": alarm, "AlarmRoleArn": assumable }));
            held.push((name, STATE_OK));
        }
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("deadline-{watching}"),
            &monitors,
        )
        .await;
        let number = start(
            &router, &case, &application, &environment, &profile, &strategy, &version,
        )
        .await;
        // The window ends at an instant of its own (`state::bake_duration`), so the row
        // drives the clock its end is owed by rather than waiting those minutes out; the
        // transition itself stays the service's.
        bring_the_schedule_forward(
            &engine,
            &case,
            &application,
            &environment,
            number,
            state::bake_duration(BAKE_IN_MINUTES),
        );
        let settled = settled_with(&router, &case, &application, &environment, number, &held).await;
        let log = event_types(&case, &settled);
        let state = member(&settled, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            state, "COMPLETE",
            "case {case:?}: the bake deadline completes a deployment nothing condemns, got \
             {state:?} with log {log:?}"
        );
        assert!(
            log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
            "case {case:?}: a completed deployment logs its completion, got {log:?}"
        );
        assert!(
            !log.iter().any(|event| event.starts_with("ROLLBACK_")),
            "case {case:?}: nothing its monitors showed rolled this deployment back, got {log:?}"
        );
        assert!(
            !member(&settled, "CompletedAt").is_null(),
            "case {case:?}: a completed deployment reports when it completed, got {settled}"
        );
        let environment_now = environment_state(&router, &case, &application, &environment).await;
        assert_eq!(
            environment_now, "ReadyForDeployment",
            "case {case:?}: an environment whose deployment completed takes another, got \
             {environment_now:?}"
        );
    }
}

/// `CreateDeploymentStrategy` with no rollout window, every target at once and `bake` minutes
/// of final bake time, answering the minted id.
async fn baking_strategy(router: &MultiServiceRouter, case: &str, bake: i32) -> String {
    let answer = json_call(
        router,
        "POST",
        "/deploymentstrategies",
        &json!({
            "Name": format!("baking-{bake}"),
            "DeploymentDurationInMinutes": 0,
            "GrowthFactor": 100.0,
            "GrowthType": "LINEAR",
            "FinalBakeTimeInMinutes": bake,
            "ReplicateTo": "NONE",
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case {case:?}: CreateDeploymentStrategy must answer 201, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: CreateDeploymentStrategy answered no Id"))
}
