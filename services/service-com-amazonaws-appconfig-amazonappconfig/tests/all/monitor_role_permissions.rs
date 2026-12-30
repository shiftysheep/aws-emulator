// SPDX-License-Identifier: CC0-1.0

//! The PERMISSIONS in force on an environment monitor's `AlarmRoleArn`, driven end to end with
//! CloudWatch and IAM mounted beside AppConfig on one engine.
//!
//! The rule under test: `AlarmRoleArn` is the "ARN of an Identity and Access Management (IAM)
//! role for AppConfig to monitor `AlarmArn`"
//! (`smithy_query(query="doc",shape="Monitor",member="AlarmRoleArn")`), so AppConfig READS the
//! monitored alarm through that role — a `cloudwatch:DescribeAlarms` call made under the role's
//! own permissions. A monitor whose role is not permitted the read AppConfig makes of its alarm
//! is therefore one the monitoring finds no alarm at: the deployment is rolled back as a monitor
//! that does not exist (`TriggeredBy` `APPCONFIG`), exactly like a monitor naming an alarm the
//! account holds none of, rather than being left running unmonitored.
//!
//! Which read the grant has to cover depends on what the alarm derives its state FROM: an alarm
//! reporting a state of its own is read at its own ARN, so a grant scoped to that ARN carries
//! it, while a COMPOSITE alarm — whose state is the rule it holds over the alarms it names —
//! is read across the account's alarms, so only a grant written over every resource carries
//! that one.
//!
//! The table spans what the rule generalises over: the alarm KIND behind the monitor (a metric
//! alarm and a composite one), what the role's permissions state about the read (nothing at all,
//! a grant over every resource, a grant scoped to the watched alarm, a grant scoped to another
//! alarm, an explicit deny), and — as the control — the state a permitted role then reads off
//! the alarm itself.
//!
//! Every alarm here is written with `PutMetricAlarm` and `PutCompositeAlarm`, driven with
//! `SetAlarmState`, and every role created with IAM's own `CreateRole` and `PutRolePolicy`: the
//! operations a client uses, so nothing reaches into either service's store.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_appconfig_amazonappconfig::state;

use crate::appconfig_workflow::{create_application, create_profile};
use crate::deployment_wire_fidelity::member;
use crate::monitored_deployment_rollback::{
    bring_the_window_forward, cloudwatch_ok, emulator, environment_with_monitors, event_of,
    event_types, given_alarm, given_strategy, host, iam_query, settled_with, start, xml_field,
    APPCONFIG_PRINCIPAL, STATE_ALARM, STATE_OK,
};

/// The `DeploymentEventType` values this suite reads off a deployment's log
/// (`smithy_query(query="shape",shape="DeploymentEventType")`).
const ROLLBACK_STARTED: &str = "ROLLBACK_STARTED";
/// See [`ROLLBACK_STARTED`].
const ROLLBACK_COMPLETED: &str = "ROLLBACK_COMPLETED";
/// See [`ROLLBACK_STARTED`].
const DEPLOYMENT_COMPLETED: &str = "DEPLOYMENT_COMPLETED";

/// The IAM action the read AppConfig makes of a monitored alarm performs, as the crate under
/// test spells it.
const DESCRIBE_ALARMS: &str = state::alarm_monitors::role_grant::DESCRIBE_ALARMS_ACTION;

/// What the row's monitor watches, which is what decides the read AppConfig has to be
/// permitted to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Watched {
    /// A metric alarm, which reports a state of its own.
    MetricAlarm,
    /// A composite alarm over that metric alarm, whose state is the rule it holds over it.
    CompositeAlarm,
}

/// What the monitor role's own permissions state about that read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Granted {
    /// No permissions policy at all: the account stated nothing about what the role may read.
    Nothing,
    /// `cloudwatch:DescribeAlarms` over every resource.
    EveryAlarm,
    /// `cloudwatch:DescribeAlarms` on the ARNs of the alarms this account holds — the watched
    /// alarm among them.
    TheHeldAlarms,
    /// `cloudwatch:DescribeAlarms` on the ARN of one alarm that is not the watched one.
    AnotherAlarm,
    /// `cloudwatch:DescribeAlarms` over every resource, and an explicit `Deny` of it.
    DeniedOutright,
}

/// What the row expects of the deployment once it settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The deployment completes: the role carries the read, and the alarm it read reports the
    /// healthy state.
    Completes,
    /// AppConfig rolls it back because the monitoring found no alarm to read — the role is not
    /// permitted the read — attributed to AppConfig and described by its "do not exist"
    /// sentence.
    RolledBackAsUnreadable,
    /// AppConfig rolls it back because the alarm the role DID read is alarming, attributed to
    /// that alarm and described by the "are in alarm" sentence.
    RolledBackByTheAlarm,
}

/// One row: the case, the alarm kind behind its monitor, the state that alarm is held in, what
/// its monitor role's permissions state, and what must become of the deployment.
struct Row {
    case: &'static str,
    watched: Watched,
    alarm_state: &'static str,
    granted: Granted,
    outcome: Outcome,
}

/// The rows. Each one deploys the same configuration under the same strategy into its own
/// environment, so the only things that differ are the alarm its monitor names and what its
/// role is permitted to read.
const ROWS: &[Row] = &[
    Row {
        case: "a metric alarm read through a role granted DescribeAlarms on every resource",
        watched: Watched::MetricAlarm,
        alarm_state: STATE_OK,
        granted: Granted::EveryAlarm,
        outcome: Outcome::Completes,
    },
    Row {
        case: "a metric alarm read through a role granted DescribeAlarms on the held alarms",
        watched: Watched::MetricAlarm,
        alarm_state: STATE_OK,
        // An alarm that reports a state of its own is read at its own ARN, so a grant scoped
        // to that ARN carries the read.
        granted: Granted::TheHeldAlarms,
        outcome: Outcome::Completes,
    },
    Row {
        case: "a metric alarm read through a role granted DescribeAlarms on another alarm only",
        watched: Watched::MetricAlarm,
        alarm_state: STATE_OK,
        granted: Granted::AnotherAlarm,
        outcome: Outcome::RolledBackAsUnreadable,
    },
    Row {
        case: "a metric alarm read through a role that states no permissions at all",
        watched: Watched::MetricAlarm,
        alarm_state: STATE_OK,
        // A role carrying no statement about the read is not a role the account said may not
        // make it: a monitor role's permissions are routinely provisioned out of band, so
        // nothing is withheld for silence.
        granted: Granted::Nothing,
        outcome: Outcome::Completes,
    },
    Row {
        case: "a metric alarm read through a role that denies DescribeAlarms outright",
        watched: Watched::MetricAlarm,
        alarm_state: STATE_OK,
        granted: Granted::DeniedOutright,
        outcome: Outcome::RolledBackAsUnreadable,
    },
    Row {
        case: "a composite alarm read through a role granted DescribeAlarms on the held alarms",
        watched: Watched::CompositeAlarm,
        alarm_state: STATE_OK,
        // A composite alarm's state is the rule it holds over the alarms it names, so the read
        // is not scoped to one ARN and a grant that names ARNs does not carry it.
        granted: Granted::TheHeldAlarms,
        outcome: Outcome::RolledBackAsUnreadable,
    },
    Row {
        case: "a composite alarm read through a role granted DescribeAlarms on every resource",
        watched: Watched::CompositeAlarm,
        alarm_state: STATE_OK,
        granted: Granted::EveryAlarm,
        outcome: Outcome::Completes,
    },
    Row {
        case: "an alarming metric alarm read through a role granted the read",
        watched: Watched::MetricAlarm,
        alarm_state: STATE_ALARM,
        // The control: a role that carries the read reads the alarm's OWN state, so the
        // rollback is the alarm's rather than a monitor that does not exist.
        granted: Granted::EveryAlarm,
        outcome: Outcome::RolledBackByTheAlarm,
    },
];

/// Create one composite alarm over `child` and answer the ARN CloudWatch persisted for it.
///
/// "If any of the alarms in the rule are in ALARM state, the composite alarm goes into ALARM
/// state" (`PutCompositeAlarmInput$AlarmRule`), so a composite over a child held in OK reports
/// OK — which is what this asserts before the row monitors it, so a row that rolls back does so
/// for the role and not for the state of the alarm.
async fn given_composite_alarm(router: &MultiServiceRouter, name: &str, child: &str) -> String {
    cloudwatch_ok(
        router,
        "PutCompositeAlarm",
        &json!({ "AlarmName": name, "AlarmRule": format!("ALARM(\"{child}\")") }),
    )
    .await;
    let described = cloudwatch_ok(
        router,
        "DescribeAlarms",
        &json!({ "AlarmNames": [name], "AlarmTypes": ["CompositeAlarm"] }),
    )
    .await;
    assert_eq!(
        described["CompositeAlarms"][0]["StateValue"].as_str(),
        Some(STATE_OK),
        "the composite alarm {name:?} over a healthy child must report the healthy state, got \
         {described}"
    );
    described["CompositeAlarms"][0]["AlarmArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("DescribeAlarms must report the composite alarm {name:?}'s ARN, got {described}")
        })
        .to_string()
}

/// Create one IAM role AppConfig may assume, carrying the inline permissions policy `granted`
/// states over the alarms `held` — and no policy at all for a role that states none. Answer the
/// ARN IAM persisted for it.
async fn given_monitor_role(
    router: &MultiServiceRouter,
    name: &str,
    granted: Granted,
    held: &[String],
    elsewhere: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": APPCONFIG_PRINCIPAL},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam_query(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    let arn = xml_field(&created, "Arn")
        .unwrap_or_else(|| panic!("CreateRole {name:?} answered no Arn: {created}"));
    let statements: Vec<Value> = match granted {
        Granted::Nothing => Vec::new(),
        Granted::EveryAlarm => vec![json!({
            "Effect": "Allow",
            "Action": DESCRIBE_ALARMS,
            "Resource": "*",
        })],
        Granted::TheHeldAlarms => vec![json!({
            "Effect": "Allow",
            "Action": DESCRIBE_ALARMS,
            "Resource": held,
        })],
        Granted::AnotherAlarm => vec![json!({
            "Effect": "Allow",
            "Action": DESCRIBE_ALARMS,
            "Resource": elsewhere,
        })],
        Granted::DeniedOutright => vec![
            json!({ "Effect": "Allow", "Action": DESCRIBE_ALARMS, "Resource": "*" }),
            json!({ "Effect": "Deny", "Action": DESCRIBE_ALARMS, "Resource": "*" }),
        ],
    };
    if !statements.is_empty() {
        let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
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
    }
    arn
}

/// RULE: a monitored deployment goes on only while AppConfig can READ the alarms the
/// environment names through the role it named them under — the permissions in force on that
/// role have to carry the `cloudwatch:DescribeAlarms` the read makes, at the alarm's own ARN for
/// an alarm reporting its own state and over every resource for a composite one — and a monitor
/// whose role does not carry that read is rolled back as a monitor that does not exist.
#[tokio::test]
async fn a_monitor_is_read_only_where_its_role_is_permitted_to_read_it() {
    let (router, engine) = emulator();
    let application = create_application(&router, "monitor-role-permissions").await;
    let profile = create_profile(&router, &application, "monitored").await;
    let version = host(&router, &application, &profile, br#"{"enabled":true}"#).await;
    let strategy = given_strategy(&router, "monitor-role-bake").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // The metric alarm every row holds, and the composite one a row that watches a
        // composite holds over it.
        let child_name = format!("permission-child-{index}");
        let child = given_alarm(&router, &child_name, row.alarm_state).await;
        let mut held = vec![child.clone()];
        let watched = match row.watched {
            Watched::MetricAlarm => child.clone(),
            Watched::CompositeAlarm => {
                let composite =
                    given_composite_alarm(&router, &format!("permission-{index}"), &child_name)
                        .await;
                held.push(composite.clone());
                composite
            }
        };
        let elsewhere = format!("arn:aws:cloudwatch:us-east-1:000000000000:alarm:elsewhere-{index}");
        let role = given_monitor_role(
            &router,
            &format!("monitor-role-{index}"),
            row.granted,
            &held,
            &elsewhere,
        )
        .await;

        // Its own environment per row: an environment takes one deployment at a time.
        let environment = environment_with_monitors(
            &router,
            &application,
            &format!("permission-{index}"),
            &[json!({ "AlarmArn": watched, "AlarmRoleArn": role })],
        )
        .await;
        let number = start(
            &router, case, &application, &environment, &profile, &strategy, &version,
        )
        .await;

        // A row that must COMPLETE has to get past the bake window AppConfig monitors it over,
        // and that window ends at an instant of its own: the row drives the clock it is owed by.
        // A row
        // that must roll back is owed its rollback INSIDE that window, so it waits for the
        // condition instead.
        if row.outcome == Outcome::Completes {
            bring_the_window_forward(&engine, &application, &environment);
        }
        let holding = [(child_name.clone(), row.alarm_state)];
        let settled = settled_with(
            &router,
            case,
            &application,
            &environment,
            number,
            &holding,
        )
        .await;
        let state = member(&settled, "State")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let log = event_types(case, &settled);

        if row.outcome == Outcome::Completes {
            assert_eq!(
                state, "COMPLETE",
                "case {case:?}: the monitor role carries the read, so the deployment completes, \
                 got {state:?} with log {log:?}"
            );
            assert!(
                log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
                "case {case:?}: a completed deployment logs its completion, got {log:?}"
            );
            assert!(
                !log.iter().any(|event| event == ROLLBACK_STARTED),
                "case {case:?}: nothing rolled this deployment back, got {log:?}"
            );
            continue;
        }

        assert_eq!(
            state, "ROLLED_BACK",
            "case {case:?}: AppConfig rolls back a deployment whose monitors it cannot read, got \
             {state:?} with log {log:?}"
        );
        assert!(
            !log.iter().any(|event| event == DEPLOYMENT_COMPLETED),
            "case {case:?}: a deployment AppConfig rolled back never completed, got {log:?}"
        );
        let (expected_triggered_by, expected_description) = match row.outcome {
            Outcome::RolledBackByTheAlarm => (
                "CLOUDWATCH_ALARM",
                format!("The following CloudWatch monitors are in alarm: [{watched}]"),
            ),
            _ => (
                "APPCONFIG",
                format!("The following CloudWatch monitors do not exist: [{watched}]"),
            ),
        };
        for event_type in [ROLLBACK_STARTED, ROLLBACK_COMPLETED] {
            let event = event_of(case, &settled, event_type);
            assert_eq!(
                event["TriggeredBy"].as_str(),
                Some(expected_triggered_by),
                "case {case:?}: the {event_type} must be attributed to what ended the rollout, \
                 got {event}"
            );
            assert_eq!(
                event["Description"].as_str(),
                Some(expected_description.as_str()),
                "case {case:?}: the {event_type} Description must name what ended the rollout, \
                 got {event}"
            );
        }
    }
}
