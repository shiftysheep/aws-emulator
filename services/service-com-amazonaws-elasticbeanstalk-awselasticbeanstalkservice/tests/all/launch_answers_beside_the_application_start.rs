// SPDX-License-Identifier: CC0-1.0

//! What an accepted launch PUBLISHES beside itself, for every environment whose
//! configuration streams its instance logs — including the ones that run no
//! application at all.
//!
//! RULE: the CloudWatch Logs groups an environment's
//! `aws:elasticbeanstalk:cloudwatch:logs` configuration calls for — one per
//! on-instance file the environment's platform streams — are published by the call
//! that accepts that configuration, whether or not the environment runs an
//! application this emulator starts, and an environment that streams nothing
//! publishes none of them. "StreamLogs: whether to create groups in CloudWatch
//! Logs for proxy and deployment logs, and stream logs from each instance in your
//! environment" is a property of the environment's own configuration, so what it
//! publishes follows from that configuration and not from what is deployed on top
//! of it; a group published only once some application had run would leave a
//! client that turned streaming on reading nothing from a group that is not there.
//!
//! WHEN a lifecycle call answers relative to the application it starts, and the
//! delivery of what that application wrote while starting, are the sibling rule,
//! pinned by `lifecycle_calls_answer_beside_the_application`. What is driven HERE
//! is the other half of the same arm: the configurations under which there is no
//! application to wait for in the first place — a launch that names no version, a
//! bundle carrying no entry point — and the configuration that asks for no
//! streaming at all, so the publishing cannot be mistaken for something the
//! application's own start brings about.
//!
//! The rows span what the rule generalises over: whether the configuration streams
//! the instance logs, and what the launch deploys (nothing at all, a bundle with no
//! entry point, a bundle whose application writes while starting). Every wait is a
//! poll for the CONDITION under a generous deadline, never a fixed sleep, and
//! nothing asserts on elapsed time.

use crate::deployed_application::solution_stack_of;
use crate::harness::{wait_for_status, Answer, Emulator};
use crate::procfile_started_application::{log_groups, once_carrying};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The platform family every row launches on, which decides WHICH on-instance
/// files the environment streams.
const PLATFORM_CATEGORY: &str = "Node.js";

/// The application the rows are launched under, the bucket their source bundle is
/// uploaded into and the key under it.
const APPLICATION: &str = "published-groups-app";
const BUNDLE_BUCKET: &str = "eb-published-groups";
const BUNDLE_KEY: &str = "bundles/published.zip";

/// The line the deployed application writes while STARTING, which the group of the
/// file its standard output goes to then carries.
const START_MARKER: &str = "published-groups application started";

/// A Node.js application that writes [`START_MARKER`] while starting and then
/// serves the address the environment publishes.
const APP_JS: &[u8] = br#"
const http = require('http');
console.log('published-groups application started');
http.createServer(function (req, res) {
  res.writeHead(200, { 'Content-Type': 'text/plain; charset=utf-8' });
  res.end('served');
}).listen(process.env.PORT);
"#;

/// A bundle carrying no entry point at all, which starts no application.
const INDEX_HTML: &[u8] = b"<!doctype html><title>published</title><p>static\n";

/// One launch: what it deploys and what it streams.
struct Row {
    case: &'static str,
    /// Its `EnvironmentName`, unique per row so each row reads its own groups.
    environment: &'static str,
    /// Whether the configuration turns `StreamLogs` on.
    streams: bool,
    /// The bundle the launch deploys, or `None` for a launch that names no
    /// version at all and so starts no application.
    bundle: Option<&'static [(&'static str, &'static [u8])]>,
    /// Whether that bundle's application writes [`START_MARKER`] while starting,
    /// which must then reach the group of the file its output goes to.
    writes_on_start: bool,
}

/// One Elastic Beanstalk call that must be served.
async fn served(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answered = emulator.call(action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// RULE: every environment that streams its instance logs has the groups its
/// platform calls for, whatever it runs; one that streams nothing has none.
#[tokio::test]
async fn the_groups_a_streaming_configuration_calls_for_are_published_whatever_runs() {
    let rows: &[Row] = &[
        Row {
            case: "no version at all, with its instance logs streamed",
            environment: "published-bare",
            streams: true,
            bundle: None,
            writes_on_start: false,
        },
        Row {
            case: "a bundle with no entry point, with its instance logs streamed",
            environment: "published-static",
            streams: true,
            bundle: Some(&[("index.html", INDEX_HTML)]),
            writes_on_start: false,
        },
        Row {
            case: "a deployed application, with its instance logs streamed",
            environment: "published-streamed",
            streams: true,
            bundle: Some(&[("app.js", APP_JS)]),
            writes_on_start: true,
        },
        Row {
            case: "a deployed application, streaming nothing",
            environment: "published-unstreamed",
            streams: false,
            bundle: Some(&[("app.js", APP_JS)]),
            writes_on_start: false,
        },
        Row {
            case: "no version at all, streaming nothing",
            environment: "published-nothing",
            streams: false,
            bundle: None,
            writes_on_start: false,
        },
    ];

    let solution_stack = solution_stack_of(PLATFORM_CATEGORY);
    for row in rows {
        let case = row.case;
        // Object storage holds the source bundle and CloudWatch Logs holds the
        // groups, both mounted beside this service on the SAME engine — so what
        // this suite reads is the store the publishing really wrote into.
        let emulator = Emulator::with_object_storage_and_logs();
        served(
            &emulator,
            case,
            "CreateApplication",
            &[("ApplicationName", APPLICATION)],
        )
        .await;
        if let Some(bundle) = row.bundle {
            emulator
                .put_object(
                    BUNDLE_BUCKET,
                    BUNDLE_KEY,
                    &crate::application_version_processing::zip_of(bundle),
                )
                .await;
            served(
                &emulator,
                case,
                "CreateApplicationVersion",
                &[
                    ("ApplicationName", APPLICATION),
                    ("VersionLabel", "v1"),
                    ("SourceBundle.S3Bucket", BUNDLE_BUCKET),
                    ("SourceBundle.S3Key", BUNDLE_KEY),
                ],
            )
            .await;
        }
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment),
            ("SolutionStackName", solution_stack.as_str()),
        ];
        if row.bundle.is_some() {
            params.push(("VersionLabel", "v1"));
        }
        if row.streams {
            params.push((
                "OptionSettings.member.1.Namespace",
                eb::state::NAMESPACE_CLOUDWATCH_LOGS,
            ));
            params.push((
                "OptionSettings.member.1.OptionName",
                eb::state::OPTION_STREAM_LOGS,
            ));
            params.push(("OptionSettings.member.1.Value", "true"));
        }

        let launched = served(&emulator, case, "CreateEnvironment", &params).await;
        assert_eq!(
            launched.value("Status"),
            Some(eb::state::STATUS_LAUNCHING),
            "case {case:?}: expected the launch to answer {:?}, got {}",
            eb::state::STATUS_LAUNCHING,
            launched.body
        );

        // The groups are the CALL's own, read straight after it answered: every
        // file this platform streams has one, whatever the environment runs.
        let prefix = format!("/aws/elasticbeanstalk/{}", row.environment);
        let held = log_groups(&emulator, case, &prefix).await;
        let names: Vec<&str> = held.iter().map(|(name, _)| name.as_str()).collect();
        if row.streams {
            for path in eb::state::streamed_log_paths(Some(PLATFORM_CATEGORY)) {
                let group = eb::state::log_group_name(row.environment, path);
                assert!(
                    names.contains(&group.as_str()),
                    "case {case:?}: expected a group {group:?} published by the launch, got \
                     {names:?}"
                );
            }
        } else {
            // A configuration that streams nothing publishes nothing, whether or
            // not it deployed an application.
            assert!(
                held.is_empty(),
                "case {case:?}: expected no group under {prefix:?}, got {names:?}"
            );
        }
        if row.writes_on_start {
            // And the line the application wrote while starting arrives in the
            // group of the file its own output goes to — delivered by the work
            // that started it beside the call.
            let group =
                eb::state::log_group_name(row.environment, eb::state::APPLICATION_STDOUT_LOG);
            let carried = once_carrying(&emulator, case, &group, START_MARKER).await;
            assert!(
                carried.iter().any(|message| message == START_MARKER),
                "case {case:?}: expected {START_MARKER:?} among the events of {group:?}, got \
                 {carried:?}"
            );
        }

        // The launch the clock owes still completes: the environment is available
        // to have an action performed on it.
        wait_for_status(&emulator, case, row.environment, eb::state::STATUS_READY).await;

        if !row.streams {
            // And the environment that streams nothing has published nothing over
            // the WHOLE launch, not only at the instant it was accepted: read
            // again now that the launch has completed, so work performed beside
            // the call cannot have published a group a moment later.
            let after = log_groups(&emulator, case, &prefix).await;
            let names: Vec<&str> = after.iter().map(|(name, _)| name.as_str()).collect();
            assert!(
                after.is_empty(),
                "case {case:?}: expected no group under {prefix:?} once the launch had \
                 completed, got {names:?}"
            );
        }
    }
}

/// The on-instance files a Node.js environment streams, written out rather than
/// derived, and the group each of them is published under.
///
/// Source: AWS's Elastic Beanstalk CloudWatch Logs documentation — the instance log
/// files an environment with log streaming turned on streams (its deployment
/// engine's two logs and the file the platform captures the application's standard
/// output into) plus the Node.js platform's own rows (the nginx proxy's two logs).
/// The model carries no log catalogue, so this is the published option reference
/// rather than `smithy_query`. Stated here so the rows above are not checked only
/// against the same table the handler derives them from.
const NODE_STREAMED_FILES: &[&str] = &[
    "/var/log/eb-engine.log",
    "/var/log/eb-hooks.log",
    "/var/log/web.stdout.log",
    "/var/log/nginx/access.log",
    "/var/log/nginx/error.log",
];

/// RULE, with nothing derived from this crate's own catalogue: a Node.js
/// environment that streams its instance logs publishes the group of every file
/// that platform streams, under the documented name.
#[tokio::test]
async fn the_published_group_names_are_the_documented_ones() {
    let case = "a Node.js environment, with its instance logs streamed";
    let environment = "published-named";
    let emulator = Emulator::with_object_storage_and_logs();
    served(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let solution_stack = solution_stack_of(PLATFORM_CATEGORY);
    served(
        &emulator,
        case,
        "CreateEnvironment",
        &[
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", environment),
            ("SolutionStackName", solution_stack.as_str()),
            (
                "OptionSettings.member.1.Namespace",
                eb::state::NAMESPACE_CLOUDWATCH_LOGS,
            ),
            (
                "OptionSettings.member.1.OptionName",
                eb::state::OPTION_STREAM_LOGS,
            ),
            ("OptionSettings.member.1.Value", "true"),
        ],
    )
    .await;

    let prefix = format!("/aws/elasticbeanstalk/{environment}");
    let held = log_groups(&emulator, case, &prefix).await;
    let names: Vec<&str> = held.iter().map(|(name, _)| name.as_str()).collect();
    for file in NODE_STREAMED_FILES {
        let group = format!("{prefix}{file}");
        assert!(
            names.contains(&group.as_str()),
            "case {case:?}: expected the group {group:?}, got {names:?}"
        );
    }
    assert_eq!(
        held.len(),
        NODE_STREAMED_FILES.len(),
        "case {case:?}: expected exactly the groups of the files this platform streams, got \
         {names:?}"
    );
}
