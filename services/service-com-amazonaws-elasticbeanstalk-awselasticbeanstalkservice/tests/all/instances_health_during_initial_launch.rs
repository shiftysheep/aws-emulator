// SPDX-License-Identifier: CC0-1.0

//! WHEN the per-instance enhanced-health report of an environment becomes
//! available, over this service's awsQuery surface.
//!
//! RULE: `DescribeInstancesHealth` "requires enhanced health reporting", which is
//! reported by the health agent the environment's instances run — and that agent
//! reports once the environment's initial deployment has finished. So an
//! environment whose initial launch has not got past its first phase has no
//! per-instance report to serve: the call is refused for the state the
//! environment is in (HTTP 400, `InvalidParameterValue`, `Environment named
//! <name> is in an invalid state for this operation. Must be Ready.`) and carries
//! no instance at all, and from the moment the clock has completed that launch the
//! identical call is served with one entry per instance the environment's own
//! inventory holds.
//!
//! That is the SAME phase the service refuses to act on — `TerminateEnvironment`
//! answers `Cannot terminate environment named <name>. It is currently <phase>.`
//! while a launch is still in it (`launch_phase_guard`) — so the two clear
//! together: a client that polls this read until it is served can then terminate
//! the environment it polled, which is the sequence an enhanced-health client
//! performs.
//!
//! The rows span what the rule generalises over: the SHAPE of the environment
//! (the default group, a single instance, a group of three, a worker tier), HOW
//! the request addresses it (by name and by id) and WHICH attributes it asks for
//! (none, every one, a single one). Every wait is a poll for the CONDITION under a
//! generous deadline, never a fixed sleep.

use crate::harness::{wait_for_status, Answer, Emulator, POLL_INTERVAL, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application the rows launch under.
const APPLICATION: &str = "launch-health-app";

/// How long a client of this suite polls for a condition before giving up —
/// generous beside the one status-transition span a launch owes, so a loaded host
/// changes no outcome.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// One row: the environment it launches, the options that give it its shape, how
/// the health read addresses it and which attributes it asks for.
struct Row {
    case: &'static str,
    environment: &'static str,
    options: &'static [(&'static str, &'static str)],
    /// Address the environment by its `EnvironmentId` rather than its name.
    by_id: bool,
    /// The `AttributeNames` members the read asks for, if any.
    attributes: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "the default group, addressed by name, asking for nothing",
        environment: "launch-health-default",
        options: &[],
        by_id: false,
        attributes: &[],
    },
    Row {
        case: "a single instance, addressed by id, asking for every attribute",
        environment: "launch-health-single",
        options: &[
            (
                "OptionSettings.member.1.Namespace",
                "aws:elasticbeanstalk:environment",
            ),
            ("OptionSettings.member.1.OptionName", "EnvironmentType"),
            ("OptionSettings.member.1.Value", "SingleInstance"),
        ],
        by_id: true,
        attributes: &["All"],
    },
    Row {
        case: "a group of three, addressed by name, asking for one attribute",
        environment: "launch-health-group",
        options: &[
            ("OptionSettings.member.1.Namespace", "aws:autoscaling:asg"),
            ("OptionSettings.member.1.OptionName", "MinSize"),
            ("OptionSettings.member.1.Value", "3"),
        ],
        by_id: false,
        attributes: &["HealthStatus"],
    },
    Row {
        case: "a worker tier, addressed by id, asking for every attribute",
        environment: "launch-health-worker",
        options: &[("Tier.Name", "Worker"), ("Tier.Type", "SQS/HTTP")],
        by_id: true,
        attributes: &["All"],
    },
];

/// Create [`APPLICATION`] in `emulator`.
async fn given_application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateApplication answered {} with body {}",
        created.status, created.body
    );
}

/// Launch the row's environment and answer the `EnvironmentId` the launch minted.
async fn launched(emulator: &Emulator, row: &Row) -> String {
    let case = row.case;
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", row.environment),
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    ];
    params.extend_from_slice(row.options);
    let launch = emulator.call("CreateEnvironment", &params).await;
    assert_eq!(
        launch.status, 200,
        "case {case:?}: CreateEnvironment answered {} with body {}",
        launch.status, launch.body
    );
    assert_eq!(
        launch.value("Status"),
        Some(eb::state::STATUS_LAUNCHING),
        "case {case:?}: a new environment starts Launching, got body {}",
        launch.body
    );
    launch.expect("EnvironmentId", case).to_string()
}

/// The row's health read, addressed and attributed as the row states.
async fn instances_health(emulator: &Emulator, row: &Row, environment_id: &str) -> Answer {
    let mut params: Vec<(String, String)> = Vec::new();
    if row.by_id {
        params.push(("EnvironmentId".to_string(), environment_id.to_string()));
    } else {
        params.push(("EnvironmentName".to_string(), row.environment.to_string()));
    }
    for (at, attribute) in row.attributes.iter().enumerate() {
        params.push((
            format!("AttributeNames.member.{}", at + 1),
            (*attribute).to_string(),
        ));
    }
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("DescribeInstancesHealth", &borrowed).await
}

/// The instance ids the environment's own inventory holds.
async fn inventory(emulator: &Emulator, case: &str, environment: &str) -> Vec<String> {
    let resources = emulator
        .call(
            "DescribeEnvironmentResources",
            &[("EnvironmentName", environment)],
        )
        .await;
    assert_eq!(
        resources.status, 200,
        "case {case:?}: DescribeEnvironmentResources answered {} with body {}",
        resources.status, resources.body
    );
    resources
        .values_at("EnvironmentResources/Instances/member/Id")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// The refusal a launch still in its first phase earns the health read.
fn withheld_message(environment: &str) -> String {
    eb::state::environment_invalid_state_message(environment, eb::state::STATUS_READY)
}

/// RULE, over every row: withheld while the launch is in its first phase, served
/// once the clock has completed it.
#[tokio::test]
async fn the_per_instance_report_is_withheld_until_the_launch_has_completed() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row, so the launch under test is the only one the
        // clock owes anything to and nothing else can have moved it on.
        let emulator = Emulator::new();
        given_application(&emulator, case).await;
        let environment_id = launched(&emulator, row).await;

        let withheld = instances_health(&emulator, row, &environment_id).await;
        assert_eq!(
            withheld.status, 400,
            "case {case:?}: expected the report withheld while the launch is in its first phase, \
             got {} and body {}",
            withheld.status, withheld.body
        );
        assert_eq!(
            withheld.error_code(),
            "InvalidParameterValue",
            "case {case:?}: unexpected error code in {}",
            withheld.body
        );
        let expected = withheld_message(row.environment);
        assert_eq!(
            withheld.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            withheld.error_message()
        );
        assert!(
            withheld
                .values_at("InstanceHealthList/member/InstanceId")
                .is_empty(),
            "case {case:?}: a withheld report carries no instance, got {}",
            withheld.body
        );

        // The launch the clock owes, waited for as the CONDITION it is.
        wait_for_status(&emulator, case, row.environment, eb::state::STATUS_READY).await;

        let served = instances_health(&emulator, row, &environment_id).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the report served once the launch is done, got {} and body {}",
            served.status, served.body
        );
        let reported = served.values_at("InstanceHealthList/member/InstanceId");
        let held = inventory(&emulator, case, row.environment).await;
        assert_eq!(
            reported, held,
            "case {case:?}: the served report covers the environment's own instances {held:?}, got \
             {}",
            served.body
        );
        assert!(
            !reported.is_empty(),
            "case {case:?}: a launched environment is made of instances, got {}",
            served.body
        );
    }
}

/// RULE (the two guards clear together): a client that polls the per-instance
/// report until it is served can then terminate the environment it polled, over
/// the ways that client addresses it.
#[tokio::test]
async fn a_client_that_polls_the_report_can_then_terminate_the_environment() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        given_application(&emulator, case).await;
        let environment_id = launched(&emulator, row).await;

        // The client's own loop: look again until the read is served, under a
        // generous deadline, with no assertion on how long it took.
        let started = std::time::Instant::now();
        loop {
            let answered = instances_health(&emulator, row, &environment_id).await;
            if answered.status == 200 {
                break;
            }
            assert_eq!(
                answered.error_message(),
                withheld_message(row.environment),
                "case {case:?}: while it is withheld the read is refused for the environment's \
                 state, got {}",
                answered.body
            );
            assert!(
                started.elapsed() < DEADLINE,
                "case {case:?}: expected the report to become available, its last answer is {}",
                answered.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // And the termination that same phase refuses is served from here.
        let identifier: Vec<(&str, &str)> = if row.by_id {
            vec![("EnvironmentId", environment_id.as_str())]
        } else {
            vec![("EnvironmentName", row.environment)]
        };
        let terminated = emulator.call("TerminateEnvironment", &identifier).await;
        assert_eq!(
            terminated.status, 200,
            "case {case:?}: expected the termination served once the report is, got {} and body {}",
            terminated.status, terminated.body
        );
        assert_eq!(
            terminated.value("Status"),
            Some(eb::state::STATUS_TERMINATING),
            "case {case:?}: the served termination reports Terminating, got body {}",
            terminated.body
        );
    }
}
