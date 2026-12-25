// SPDX-License-Identifier: CC0-1.0

//! A deployment into an environment that declares `Monitors` SETTLES on the state CloudWatch's
//! own evaluation gives the alarms those monitors name — with nothing forcing a state on any
//! alarm.
//!
//! RULE: `Environment$Monitors` are "Amazon CloudWatch alarms to monitor during the deployment
//! process" (`smithy_query(query="shape",shape="Monitor")`) and `FinalBakeTimeInMinutes` is "the
//! amount of time that AppConfig monitors for Amazon CloudWatch alarms before considering the
//! deployment to be complete and no longer eligible for automatic rollback"
//! (`smithy_query(query="shape",shape="DeploymentStrategy")`), so a monitored deployment reaches a
//! TERMINAL `Deployment$State` out of that window in every case: `COMPLETE`, with `CompletedAt`
//! and a `DEPLOYMENT_COMPLETED` entry, once the declared window has elapsed with every monitored
//! alarm reporting the healthy state, and `ROLLED_BACK`, with a `ROLLBACK_COMPLETED` entry whose
//! `TriggeredBy` is `CLOUDWATCH_ALARM`, as soon as one of them reports the alarming state. A
//! deployment whose environment declares monitors is therefore never left in `BAKING`: a client
//! polling `GetDeployment` until the state is terminal terminates.
//!
//! What this suite adds to the sibling suites that settle monitored deployments
//! (`crate::monitored_deployment_rollback`, `crate::monitored_deployment_settles_on_its_monitors`,
//! `crate::monitored_bake_deadline_falls_due_live`, `crate::monitor_role_permissions`) is WHERE
//! the alarm state comes from: those suites force each alarm into its state with `SetAlarmState`
//! and hold it there, while here no alarm is ever forced. Each one is created with `PutMetricAlarm`
//! over a metric nothing publishes into, and the state AppConfig reads is the one CloudWatch's own
//! evaluation of that alarm's `TreatMissingData` treatment settled it on — `breaching` for an
//! alarm whose silence counts against it and `notBreaching` for one whose silence does not
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`) — read
//! through a monitor role carrying the `cloudwatch:DescribeAlarms` grant AppConfig's read of the
//! alarm needs. The second test adds the other half a client does: once such a deployment has been
//! rolled back, SWAPPING the breaching monitor for a calm one and redeploying completes.
//!
//! The rows span what the rule generalises over: the missing-data treatment behind the monitored
//! alarm (both treatments that substitute a datapoint, so both of the states an evaluation settles
//! on), how many monitors the environment declares (one, and several of AppConfig's published
//! bound of five), and which of several monitors is the breached one.
//!
//! Every wait here is on the CONDITION a transition makes true, re-read until it holds; the
//! declared window keeps the minutes the caller asked for (`state::bake_duration`), so a row that
//! has to get PAST it drives the clock that completion is owed by
//! (`appconfig_workflow::bring_the_schedule_forward`) instead of waiting those minutes out. No
//! assertion is about how long anything took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state;

use crate::appconfig_workflow::{
    bring_the_schedule_forward, create_application, create_profile, json_call,
};
use crate::deployment_wire_fidelity::member;
use crate::monitored_deployment_rollback::{
    cloudwatch_ok, emulator, environment_state, environment_with_monitors, event_of, event_types,
    given_role, given_strategy, host, iam_query, settled_with, start, APPCONFIG_PRINCIPAL,
    BAKE_IN_MINUTES, STATE_ALARM, STATE_OK,
};

/// The `TreatMissingData` treatment of an alarm whose silence counts AGAINST it, which
/// CloudWatch's evaluation therefore settles on the alarming state: "breaching — Missing data
/// points are treated as breaching the threshold"
/// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`).
const TREAT_MISSING_BREACHING: &str = "breaching";

/// The treatment of an alarm whose silence does NOT count against it, which the same evaluation
/// settles on the healthy state: "notBreaching — Missing data points are treated as being within
/// the threshold" (same member).
const TREAT_MISSING_NOT_BREACHING: &str = "notBreaching";

/// The `DeploymentEventType` values this suite reads off a deployment's log.
const ROLLBACK_STARTED: &str = "ROLLBACK_STARTED";
/// See [`ROLLBACK_STARTED`].
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";
/// See [`ROLLBACK_STARTED`].
const BAKE_TIME_STARTED: &str = "BAKE_TIME_STARTED";
/// See [`ROLLBACK_STARTED`].
const DEPLOYMENT_COMPLETED: &str = "DEPLOYMENT_COMPLETED";

/// The `TriggeredBy` a rollback a monitored alarm initiated carries
/// (`smithy_query(query="shape",shape="TriggeredBy")`).
const TRIGGERED_BY_CLOUDWATCH_ALARM: &str = "CLOUDWATCH_ALARM";

/// The terminal `DeploymentState` a deployment nothing condemns reaches, and the one a deployment
/// its monitors condemn reaches (`smithy_query(query="shape",shape="DeploymentState")`).
const DEPLOYMENT_COMPLETE: &str = "COMPLETE";
/// See [`DEPLOYMENT_COMPLETE`].
const DEPLOYMENT_ROLLED_BACK: &str = "ROLLED_BACK";

/// A generous ceiling on the WAIT for CloudWatch's own evaluation to settle a freshly created
/// alarm, not a statement about how long that evaluation takes: an alarm still reporting something
/// else here is one nothing is moving.
const EVALUATION_SETTLES_BY: Duration = Duration::from_secs(60);

/// How often that wait looks again.
const LOOK: Duration = Duration::from_millis(100);

/// One row: the treatment behind the monitored alarm, how many monitors the environment declares,
/// which of them carries that treatment, and what must become of the deployment.
struct Row {
    case: &'static str,
    /// The `TreatMissingData` treatment the row's own monitored alarm is created with.
    treatment: &'static str,
    /// The `StateValue` CloudWatch's own evaluation has to settle that alarm on, asserted before
    /// the deployment is started so the row grades what the alarm really reports.
    settles_on: &'static str,
    /// How many monitors the environment declares, each naming an alarm of its own.
    monitors: usize,
    /// Which of those monitors names that alarm; every other one names a calm alarm.
    watched_at: usize,
    /// The terminal `DeploymentState` the deployment has to reach.
    settles_deployment_on: &'static str,
    /// The `State` its environment then reports.
    leaves_the_environment: &'static str,
}

/// The rows: both evaluated states, over one monitor and over several.
const ROWS: &[Row] = &[
    Row {
        case: "one monitor whose alarm evaluates healthy",
        treatment: TREAT_MISSING_NOT_BREACHING,
        settles_on: STATE_OK,
        monitors: 1,
        watched_at: 0,
        settles_deployment_on: DEPLOYMENT_COMPLETE,
        leaves_the_environment: "ReadyForDeployment",
    },
    Row {
        case: "three monitors, every one of them evaluating healthy",
        treatment: TREAT_MISSING_NOT_BREACHING,
        settles_on: STATE_OK,
        monitors: 3,
        watched_at: 1,
        settles_deployment_on: DEPLOYMENT_COMPLETE,
        leaves_the_environment: "ReadyForDeployment",
    },
    Row {
        case: "one monitor whose alarm evaluates alarming",
        treatment: TREAT_MISSING_BREACHING,
        settles_on: STATE_ALARM,
        monitors: 1,
        watched_at: 0,
        settles_deployment_on: DEPLOYMENT_ROLLED_BACK,
        leaves_the_environment: "RolledBack",
    },
    Row {
        case: "three monitors, the last of them evaluating alarming",
        treatment: TREAT_MISSING_BREACHING,
        settles_on: STATE_ALARM,
        monitors: 3,
        watched_at: 2,
        settles_deployment_on: DEPLOYMENT_ROLLED_BACK,
        leaves_the_environment: "RolledBack",
    },
];

/// One alarm a row monitors: the name it was created under, the treatment it carries and the
/// state CloudWatch's evaluation of that treatment has to settle it on.
struct Alarm {
    name: String,
    treatment: &'static str,
    evaluates: &'static str,
}

/// RULE: a monitored deployment reaches a terminal state out of its declared bake window — and
/// the state AppConfig settles it on is the one CloudWatch's own evaluation of the monitored
/// alarms reports, with nothing forcing a state on any of them.
#[tokio::test]
async fn a_monitored_deployment_settles_on_the_state_cloudwatch_evaluated() {
    let (router, engine) = emulator();
    let role = given_monitor_role(&router, "evaluated-monitor").await;
    let application = create_application(&router, "evaluated-monitors").await;
    let profile = create_profile(&router, &application, "evaluated").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let strategy = given_strategy(&router, "evaluated-bake").await;

    // Every row's alarms are written FIRST, so the evaluations CloudWatch owes them run alongside
    // one another rather than one after the next; each one is read below once it reports what its
    // treatment made of its silence.
    let mut by_row: Vec<Vec<Alarm>> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let mut alarms = Vec::new();
        for ordinal in 0..row.monitors {
            // Only the monitor the row watches carries its treatment; every other alarm of the row
            // treats its silence as healthy, so the row is about ONE reading among several.
            let (treatment, evaluates) = if ordinal == row.watched_at {
                (row.treatment, row.settles_on)
            } else {
                (TREAT_MISSING_NOT_BREACHING, STATE_OK)
            };
            let name = format!("evaluated-{index}-{ordinal}");
            put_alarm(&router, &name, treatment).await;
            alarms.push(Alarm {
                name,
                treatment,
                evaluates,
            });
        }
        by_row.push(alarms);
    }

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let mut monitors: Vec<Value> = Vec::new();
        let mut watched = String::new();
        for (ordinal, alarm) in by_row[index].iter().enumerate() {
            let arn = alarm_once_evaluated(&router, case, alarm).await;
            if ordinal == row.watched_at {
                watched.clone_from(&arn);
            }
            monitors.push(json!({ "AlarmArn": arn, "AlarmRoleArn": role }));
        }
        // Its own environment per row: an environment takes one deployment at a time.
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("evaluated-{index}"),
            &monitors,
        )
        .await;
        let number = start(
            &router, case, &application, &environment, &profile, &strategy, &version,
        )
        .await;

        // A deployment nothing condemns has to get PAST the window the caller declared, and that
        // window keeps its declared minutes, so the row drives the clock its end is owed by. A
        // deployment a monitor condemns is owed its rollback from INSIDE the window, so that row
        // waits for the condition instead.
        if row.settles_deployment_on == DEPLOYMENT_COMPLETE {
            bring_the_schedule_forward(
                &engine,
                case,
                &application,
                &environment,
                number,
                state::bake_duration(BAKE_IN_MINUTES),
            );
        }

        let settled = settled_with(&router, case, &application, &environment, number, &[]).await;
        let state = member(&settled, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let log = event_types(case, &settled);
        assert_eq!(
            state, row.settles_deployment_on,
            "case {case:?}: expected the deployment to settle {:?}, got {state:?} with log {log:?}",
            row.settles_deployment_on
        );

        if row.settles_deployment_on == DEPLOYMENT_COMPLETE {
            assert!(
                log.iter().any(|event| event == BAKE_TIME_STARTED),
                "case {case:?}: expected the bake stage on the log, got {log:?}"
            );
            assert!(
                log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
                "case {case:?}: expected the completion on the log, got {log:?}"
            );
            assert!(
                !member(&settled, "CompletedAt").is_null(),
                "case {case:?}: expected a completed deployment to report when it completed, got \
                 {settled}"
            );
            assert!(
                !log.iter().any(|event| event.starts_with("ROLLBACK_")),
                "case {case:?}: expected no rollback of a deployment its monitors report well, got \
                 {log:?}"
            );
        } else {
            assert!(
                !log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
                "case {case:?}: expected no completion of a withdrawn deployment, got {log:?}"
            );
            assert!(
                member(&settled, "CompletedAt").is_null(),
                "case {case:?}: expected a withdrawn deployment to report no completion instant, \
                 got {settled}"
            );
            // The alarm CloudWatch evaluated as alarming is the one the rollback names, at both
            // ends of the one act it is.
            let described = format!("The following CloudWatch monitors are in alarm: [{watched}]");
            for event_type in [ROLLBACK_STARTED, ROLLBACK_COMPLETED] {
                let event = event_of(case, &settled, event_type);
                assert_eq!(
                    event["TriggeredBy"].as_str(),
                    Some(TRIGGERED_BY_CLOUDWATCH_ALARM),
                    "case {case:?}: expected the {event_type} entry attributed to the alarm, got \
                     {event}"
                );
                assert_eq!(
                    event["Description"].as_str(),
                    Some(described.as_str()),
                    "case {case:?}: expected the {event_type} entry to name the alarming monitor, \
                     got {event}"
                );
            }
        }

        let left = environment_state(&router, case, &application, &environment).await;
        assert_eq!(
            left, row.leaves_the_environment,
            "case {case:?}: expected the settled deployment to leave its environment {:?}, got \
             {left:?}",
            row.leaves_the_environment
        );
    }
}

/// RULE: the monitors are read at the instant AppConfig watches them, so an environment whose
/// breaching monitor has been SWAPPED for a calm one takes another deployment and that deployment
/// completes — the rollback the first one earned is not a property of the environment.
#[tokio::test]
async fn a_redeploy_after_the_breaching_monitor_is_swapped_completes() {
    let (router, engine) = emulator();
    let role = given_monitor_role(&router, "swapped-monitor").await;
    let application = create_application(&router, "swapped-monitors").await;
    let profile = create_profile(&router, &application, "swapped").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let strategy = given_strategy(&router, "swapped-bake").await;
    let case = "a breaching monitor swapped for a calm one";

    // Both alarms are written before either is read, for the reason the sibling test states.
    let breaching = Alarm {
        name: "swapped-breaching".to_string(),
        treatment: TREAT_MISSING_BREACHING,
        evaluates: STATE_ALARM,
    };
    let calm = Alarm {
        name: "swapped-calm".to_string(),
        treatment: TREAT_MISSING_NOT_BREACHING,
        evaluates: STATE_OK,
    };
    put_alarm(&router, &breaching.name, breaching.treatment).await;
    put_alarm(&router, &calm.name, calm.treatment).await;
    let breaching = alarm_once_evaluated(&router, case, &breaching).await;
    let calm = alarm_once_evaluated(&router, case, &calm).await;

    let environment = environment_with_monitors(
        &router,
        &application,
        "swapped",
        &[json!({ "AlarmArn": breaching, "AlarmRoleArn": role })],
    )
    .await;
    let first = start(
        &router, case, &application, &environment, &profile, &strategy, &version,
    )
    .await;
    let withdrawn = settled_with(&router, case, &application, &environment, first, &[]).await;
    assert_eq!(
        member(&withdrawn, "State").as_str(),
        Some(DEPLOYMENT_ROLLED_BACK),
        "case {case:?}: expected the deployment the breaching monitor condemned to be withdrawn, \
         got {withdrawn}"
    );

    // The swap itself, through the operation a client uses.
    let swapped = json_call(
        &router,
        "PATCH",
        &format!("/applications/{application}/environments/{environment}"),
        &json!({ "Monitors": [{ "AlarmArn": calm, "AlarmRoleArn": role }] }),
    )
    .await;
    assert_eq!(
        swapped.status,
        200,
        "case {case:?}: UpdateEnvironment must answer 200, got {} / {}",
        swapped.status,
        String::from_utf8_lossy(&swapped.body)
    );
    let reported = swapped.json();
    assert_eq!(
        reported["Monitors"][0]["AlarmArn"].as_str(),
        Some(calm.as_str()),
        "case {case:?}: expected the environment to report the monitor it now declares, got \
         {reported}"
    );

    let second = start(
        &router, case, &application, &environment, &profile, &strategy, &version,
    )
    .await;
    assert_ne!(
        second, first,
        "case {case:?}: expected a redeploy to be a deployment of its own, got {second}"
    );
    // The declared window keeps its minutes, so its end is driven rather than waited out.
    bring_the_schedule_forward(
        &engine,
        case,
        &application,
        &environment,
        second,
        state::bake_duration(BAKE_IN_MINUTES),
    );
    let completed = settled_with(&router, case, &application, &environment, second, &[]).await;
    let log = event_types(case, &completed);
    assert_eq!(
        member(&completed, "State").as_str(),
        Some(DEPLOYMENT_COMPLETE),
        "case {case:?}: expected the redeploy under the calm monitor to complete, got {completed} \
         with log {log:?}"
    );
    assert!(
        !log.iter().any(|event| event.starts_with("ROLLBACK_")),
        "case {case:?}: expected nothing to withdraw the redeploy, got {log:?}"
    );
    let left = environment_state(&router, case, &application, &environment).await;
    assert_eq!(
        left, "ReadyForDeployment",
        "case {case:?}: expected the completed redeploy to leave the environment ready, got \
         {left:?}"
    );
}

/// Create one IAM role AppConfig may assume that carries the `cloudwatch:DescribeAlarms` grant
/// AppConfig's read of a monitored alarm makes, through IAM's own operations; answer its ARN.
async fn given_monitor_role(router: &MultiServiceRouter, name: &str) -> String {
    let arn = given_role(router, name, APPCONFIG_PRINCIPAL).await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": state::alarm_monitors::role_grant::DESCRIBE_ALARMS_ACTION,
            "Resource": "*",
        }],
    })
    .to_string();
    iam_query(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "monitor"),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    arn
}

/// Write one metric alarm over a metric nothing publishes into, carrying `treatment`.
///
/// Nothing forces a state on it: the alarm watches a series that stays silent, so what it ends up
/// reporting is what its missing-data treatment made of that silence.
async fn put_alarm(router: &MultiServiceRouter, name: &str, treatment: &str) {
    cloudwatch_ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": "Sim/EvaluatedAppConfigMonitors",
            "MetricName": "Errors",
            "Statistic": "Sum",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanOrEqualToThreshold",
            "TreatMissingData": treatment,
        }),
    )
    .await;
}

/// Read `alarm` until CloudWatch's own evaluation of it reports the state its treatment makes of a
/// silent series, and answer the ARN CloudWatch persisted for it.
///
/// A wait on that CONDITION, looked for again until it holds, so nothing here depends on how fast
/// the host runs.
async fn alarm_once_evaluated(router: &MultiServiceRouter, case: &str, alarm: &Alarm) -> String {
    let name = alarm.name.as_str();
    let (treatment, evaluates) = (alarm.treatment, alarm.evaluates);
    let deadline = Instant::now() + EVALUATION_SETTLES_BY;
    loop {
        let described = cloudwatch_ok(
            router,
            "DescribeAlarms",
            &json!({ "AlarmNames": [name], "AlarmTypes": ["MetricAlarm"] }),
        )
        .await;
        let reported = described["MetricAlarms"][0]["StateValue"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if reported == evaluates {
            return described["MetricAlarms"][0]["AlarmArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: DescribeAlarms must report {name:?}'s ARN: {described}")
                })
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the {treatment:?} alarm {name:?} to evaluate {evaluates:?}, \
             got {reported:?} in {described}"
        );
        tokio::time::sleep(LOOK).await;
    }
}
