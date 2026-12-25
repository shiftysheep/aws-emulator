// SPDX-License-Identifier: CC0-1.0

//! What a LIFECYCLE CALL answers, for an environment whose configuration streams its
//! instance logs and whose version carries an application this emulator runs.
//!
//! RULE: a control-plane call of this service reports the work it STARTED and never the
//! outcome of running that application. `CreateEnvironment` answers "Launching: Environment
//! is in the process of initial deployment" and `UpdateEnvironment` answers "Updating:
//! Environment is in the process of updating its configuration settings or application
//! version" — the transient status a client reads while the instances are coming up — so the
//! caller is not held while the application starts on them, whatever the environment's
//! `aws:elasticbeanstalk:cloudwatch:logs` configuration asks for: that configuration decides
//! WHERE the application's output goes, never WHEN the call is answered.
//!
//! What follows from the same rule, and is what this suite reads the answer against: when the
//! call is answered the application has NOT yet run — its start-up line is not in the group yet
//! — and the groups the configuration calls for are published BY the call, so they are readable
//! from the moment it answers; what the application wrote while starting is delivered after it,
//! by the work that started it beside the call. Under a call that waited for that run, the line
//! would already be there when the answer arrived, and the answer itself would arrive only after
//! the run the engine bounds ([`BOUNDED_START`]).
//!
//! The rows span the two operations the rule covers — the LAUNCH that starts an application on
//! a fresh environment and the UPDATE that starts one on an environment already running — and
//! the two configurations the arm is chosen by: one that streams its instance logs and one that
//! streams nothing (`ComposeEnvironments` starts its environments' applications through the
//! same one helper, which is why no row pays for a second manifest here).
//!
//! The one limit asserted here is the one the rule is about: that an accepted lifecycle call
//! answers well inside what running the application costs. Every other wait is a poll for the
//! CONDITION under a generous deadline.

use crate::application_version_processing::zip_of;
use crate::deployed_application::solution_stack_of;
use crate::lifecycle::{wait_for_status, Answer, Emulator};
use crate::procfile_started_application::{log_groups, once_carrying};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// How long an accepted lifecycle call may take before this suite calls it one that WAITED for
/// the application to start.
///
/// Well above what answering from stored state costs on a loaded machine, and well below what
/// one run of a deployed application costs: a run waits for a slot and is then given the
/// engine's own wall clock ([`eb::state::APPLICATION_START_GRACE`], the span a deployment waits
/// for a release to come up before it completes regardless), so a call that waits for one
/// cannot answer inside this.
const BOUNDED_START: std::time::Duration = std::time::Duration::from_secs(20);

/// The application and the version the environments of this suite run.
const APPLICATION: &str = "beside-the-call-app";
const VERSION: &str = "v1";

/// Where the source bundle is uploaded, the way a client uploads one.
const BUNDLE_BUCKET: &str = "beside-the-call-bundles";
const BUNDLE_KEY: &str = "application.zip";

/// The line the deployed application writes to its own standard output while it is being
/// started, which is what the standard-output group then carries.
const STARTUP_MARKER: &str = "beside-the-call: the application started";

/// The `RetentionInDays` the streaming configuration states for the groups it publishes.
const RETENTION: &str = "14";

/// The application the bundle carries: a WSGI entry point that writes [`STARTUP_MARKER`]
/// while it is being imported — which is what STARTING it produces — and answers a request
/// with a body of its own.
fn application_source() -> Vec<u8> {
    format!(
        "print('{STARTUP_MARKER}')\n\
         \n\
         \n\
         def application(environ, start_response):\n\
         \x20   start_response('200 OK', [('Content-Type', 'text/plain')])\n\
         \x20   return [b'served']\n"
    )
    .into_bytes()
}

/// The `aws:elasticbeanstalk:cloudwatch:logs` settings that turn instance log streaming on,
/// as the awsQuery `OptionSettings` members a client sends.
fn streaming_members(first: usize) -> Vec<(String, String)> {
    let settings: &[(&str, &str)] = &[
        (eb::state::OPTION_STREAM_LOGS, "true"),
        (eb::state::OPTION_RETENTION_IN_DAYS, RETENTION),
    ];
    settings
        .iter()
        .enumerate()
        .flat_map(|(index, (option_name, value))| {
            let member = first + index;
            [
                (
                    format!("OptionSettings.member.{member}.Namespace"),
                    eb::state::NAMESPACE_CLOUDWATCH_LOGS.to_string(),
                ),
                (
                    format!("OptionSettings.member.{member}.OptionName"),
                    (*option_name).to_string(),
                ),
                (
                    format!("OptionSettings.member.{member}.Value"),
                    (*value).to_string(),
                ),
            ]
        })
        .collect()
}

/// Upload the bundle and create the application and the version every environment of this
/// suite is launched from.
async fn given_a_version(emulator: &Emulator, case: &str) {
    emulator
        .put_object(
            BUNDLE_BUCKET,
            BUNDLE_KEY,
            &zip_of(&[("application.py", &application_source())]),
        )
        .await;
    served(
        emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    served(
        emulator,
        case,
        "CreateApplicationVersion",
        &[
            ("ApplicationName", APPLICATION),
            ("VersionLabel", VERSION),
            ("SourceBundle.S3Bucket", BUNDLE_BUCKET),
            ("SourceBundle.S3Key", BUNDLE_KEY),
        ],
    )
    .await;
}

/// One call of this service that must be served.
async fn served(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answered = emulator.call(action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// Launch an environment on the version above, streaming its instance logs when `streaming`
/// asks for it, and answer what the launching call answered.
async fn launch(emulator: &Emulator, case: &str, environment: &str, streaming: bool) -> Answer {
    let solution_stack = solution_stack_of(eb::state::PLATFORM_CATEGORY_PYTHON);
    let members = if streaming {
        streaming_members(1)
    } else {
        Vec::new()
    };
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", environment),
        ("CNAMEPrefix", environment),
        ("SolutionStackName", &solution_stack),
        ("VersionLabel", VERSION),
    ];
    params.extend(
        members
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    served(emulator, case, "CreateEnvironment", &params).await
}

/// The group of the file the application's own standard output goes to on the instance.
fn standard_output_group(environment: &str) -> String {
    eb::state::log_group_name(environment, eb::state::APPLICATION_STDOUT_LOG)
}

/// Every message the log group `log_group` carries RIGHT NOW, read through CloudWatch Logs' own
/// reader of a group: what a group expected to carry nothing yet is read with, where looking
/// again would only wait out the delivery this asserts has not been made.
async fn carried_now(emulator: &Emulator, case: &str, log_group: &str) -> Vec<String> {
    let answered = crate::deployed_application::logs(
        emulator,
        case,
        "FilterLogEvents",
        serde_json::json!({ "logGroupName": log_group }),
    )
    .await;
    answered
        .get("events")
        .and_then(serde_json::Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| Some(event.get("message")?.as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: the LAUNCH of an environment that streams its instance logs answers `Launching` — the
/// status of the launch it started — without waiting for the application to run, publishes the
/// group of every file its platform streams with the stated retention, and has the
/// application's own start-up line delivered into the standard-output group afterwards.
#[tokio::test]
async fn a_launch_answers_launching_and_the_application_starts_beside_it() {
    let case = "a launch that streams its instance logs";
    let environment = "beside-the-call-launch";
    let emulator = Emulator::with_object_storage_and_logs();
    given_a_version(&emulator, case).await;

    let started = std::time::Instant::now();
    let launched = launch(&emulator, case, environment, true).await;
    let elapsed = started.elapsed();
    assert_eq!(
        launched.value("Status"),
        Some(eb::state::STATUS_LAUNCHING),
        "case {case:?}: expected the launch to answer {:?}, got {}",
        eb::state::STATUS_LAUNCHING,
        launched.body
    );
    // The launch reports the launch it STARTED: it is answered from stored state, not after
    // the run of the application it deploys.
    assert!(
        elapsed < BOUNDED_START,
        "case {case:?}: the launch must be answered without waiting for the application to \
         start, took {elapsed:?}"
    );

    // The groups are the CALL's own: every file this platform streams has one, kept for the
    // retention the configuration stated, read straight after the call answered.
    let prefix = format!("/aws/elasticbeanstalk/{environment}");
    let held = log_groups(&emulator, case, &prefix).await;
    let kept_for = RETENTION.parse::<i64>().expect("a count of days");
    for path in eb::state::streamed_log_paths(Some(eb::state::PLATFORM_CATEGORY_PYTHON)) {
        let group = eb::state::log_group_name(environment, path);
        let retention = held
            .iter()
            .find(|(name, _)| *name == group)
            .map(|(_, days)| *days);
        assert_eq!(
            retention,
            Some(Some(kept_for)),
            "case {case:?}: expected {group:?} published by the launch and kept for \
             {kept_for} days, got {retention:?} among {held:?}"
        );
    }

    // And the application had NOT run when the launch was answered: the line it writes while
    // starting is not in the group yet, which is what a call that waited for that run would
    // have delivered before answering.
    let group = standard_output_group(environment);
    let at_once = carried_now(&emulator, case, &group).await;
    assert!(
        !at_once.iter().any(|message| message == STARTUP_MARKER),
        "case {case:?}: the launch must answer before the application has started, yet \
         {STARTUP_MARKER:?} was already among the events of {group:?}: {at_once:?}"
    );

    // What the application wrote while STARTING then reaches the group of the file its output
    // goes to — delivered by the work that started it beside the call, which a client reading
    // streamed logs waits for by looking again.
    let carried = once_carrying(&emulator, case, &group, STARTUP_MARKER).await;
    assert!(
        carried.iter().any(|message| message == STARTUP_MARKER),
        "case {case:?}: expected {STARTUP_MARKER:?} among the events of {group:?}, got \
         {carried:?}"
    );
}

/// RULE: the same for an UPDATE of an environment that is already running — it answers
/// `Updating`, the status of the update it started, without waiting for the application the
/// deployment puts on the instances to run, and that application's output then reaches the
/// group the configuration the update accepted publishes.
#[tokio::test]
async fn an_update_answers_updating_and_the_application_starts_beside_it() {
    let case = "an update that turns instance log streaming on";
    let environment = "beside-the-call-update";
    let emulator = Emulator::with_object_storage_and_logs();
    given_a_version(&emulator, case).await;

    // Launched streaming NOTHING, the way an environment a client later decides to look
    // inside was: no group of this environment's exists before the update.
    launch(&emulator, case, environment, false).await;
    wait_for_status(&emulator, case, environment, eb::state::STATUS_READY).await;
    let prefix = format!("/aws/elasticbeanstalk/{environment}");
    let before = log_groups(&emulator, case, &prefix).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected no group under {prefix:?} before streaming was turned on, \
         got {before:?}"
    );

    let members = streaming_members(1);
    let mut params: Vec<(&str, &str)> = vec![("EnvironmentName", environment)];
    params.extend(
        members
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    let started = std::time::Instant::now();
    let updated = served(&emulator, case, "UpdateEnvironment", &params).await;
    let elapsed = started.elapsed();
    assert_eq!(
        updated.value("Status"),
        Some(eb::state::STATUS_UPDATING),
        "case {case:?}: expected the update to answer {:?}, got {}",
        eb::state::STATUS_UPDATING,
        updated.body
    );
    assert!(
        elapsed < BOUNDED_START,
        "case {case:?}: the update must be answered without waiting for the application to \
         start, took {elapsed:?}"
    );

    let held = log_groups(&emulator, case, &prefix).await;
    let group = standard_output_group(environment);
    let kept_for = RETENTION.parse::<i64>().expect("a count of days");
    let retention = held
        .iter()
        .find(|(name, _)| *name == group)
        .map(|(_, days)| *days);
    assert_eq!(
        retention,
        Some(Some(kept_for)),
        "case {case:?}: expected {group:?} published by the update and kept for {kept_for} \
         days, got {retention:?} among {held:?}"
    );

    let at_once = carried_now(&emulator, case, &group).await;
    assert!(
        !at_once.iter().any(|message| message == STARTUP_MARKER),
        "case {case:?}: the update must answer before the application has started, yet \
         {STARTUP_MARKER:?} was already among the events of {group:?}: {at_once:?}"
    );

    let carried = once_carrying(&emulator, case, &group, STARTUP_MARKER).await;
    assert!(
        carried.iter().any(|message| message == STARTUP_MARKER),
        "case {case:?}: expected {STARTUP_MARKER:?} among the events of {group:?}, got \
         {carried:?}"
    );
}
