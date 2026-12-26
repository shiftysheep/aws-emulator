// SPDX-License-Identifier: CC0-1.0

//! What answers at the address of an environment whose deployment names NO source of the
//! client's own.
//!
//! RULE under test: **an Elastic Beanstalk environment whose deployment carries no source of the
//! client's own runs the platform's SAMPLE APPLICATION, so the address it publishes is answered
//! BY an application rather than by nothing.** This service's model documents that default
//! twice: `CreateEnvironmentMessage$VersionLabel` is "the name of the application version to
//! deploy", with "Default: If not specified, Elastic Beanstalk attempts to deploy the sample
//! application", and `CreateApplicationVersionMessage$SourceBundle` says "If neither
//! `SourceBundle` nor `SourceBuildInformation` are provided, Elastic Beanstalk uses a sample
//! application". So a client that launches an environment without naming a version — the launch
//! a CloudFormation `AWS::ElasticBeanstalk::Environment` with no `VersionLabel` makes — and
//! then polls the address that environment publishes until it serves, reaches an answer: the
//! environment reports itself `Ready` and healthy, and what answers there is the application the
//! platform deployed.
//!
//! The rows differ along what the rule generalises over: WHERE the absent source comes from
//! (the launch naming no version at all, and a version created with neither member), the
//! PLATFORM the environment runs (one platform per language this emulator embeds an engine for,
//! so the sample is started by each), and whether the environment runs as a single instance or
//! behind the documented default load balancer. The last row is the other side of the rule: a
//! version built from the client's OWN bundle is answered by that client's application, never by
//! the sample.
//!
//! The sample application is RUN, not rendered: its source is this service's own
//! (`src/state/sample_application.rs`) and it is started by the same engine a client's bundle is
//! started by, so what a dial is answered with is what that application computed.
//!
//! The HTTP harness is the one `lifecycle.rs` owns in this same test binary, the dial is
//! `dialled_published_address.rs`'s, and the archive writer is
//! `application_version_processing.rs`'s.

use crate::application_version_processing::zip_of;
use crate::deployed_application::solution_stack_of;
use crate::harness::{wait_for_status, Answer, Emulator};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "sample-served-app";

/// The status a client dialling the published address is answered with once an application
/// answers there, and a fragment of the page the SAMPLE application serves — enough to tell it
/// from a client's own application, which is what the last row asserts instead.
const ANSWERED: u16 = 200;
/// See [`ANSWERED`].
const SAMPLE_PAGE_FRAGMENT: &str = "Elastic Beanstalk";

/// What the CLIENT's own application answers with, for the row that deploys one: a file the
/// platform starts, serving a body of the client's own.
const CLIENT_ENTRY: &str = "app.js";
/// See [`CLIENT_ENTRY`].
const CLIENT_BODY: &str = "the client's own application answered";

/// The bucket the client's own source bundle is uploaded into, which the harness stands up in
/// object storage before storing the archive.
const CLIENT_BUCKET: &str = "sample-served-client-bundles";

/// The configuration-option namespace and option that say whether an environment sits behind a
/// load balancer ("EnvironmentType: Set to SingleInstance to launch one EC2 instance with no
/// load balancer"), whose documented default is `LoadBalanced`.
const NAMESPACE_ENVIRONMENT: &str = "aws:elasticbeanstalk:environment";
/// See [`NAMESPACE_ENVIRONMENT`].
const OPTION_ENVIRONMENT_TYPE: &str = "EnvironmentType";

/// The namespace and option a configuration-only update below writes — "Application Healthcheck
/// URL: the path the load balancer checks" — chosen because it changes nothing about WHICH
/// release the environment runs.
const NAMESPACE_APPLICATION: &str = "aws:elasticbeanstalk:application";
/// See [`NAMESPACE_APPLICATION`].
const OPTION_HEALTHCHECK_URL: &str = "Application Healthcheck URL";

/// The members an environment publishes an address in: the name it carries and the host of what
/// answers its own traffic.
const MEMBERS: &[&str] = &["CNAME", "EndpointURL"];

/// Where the source an environment deploys came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The launch named no `VersionLabel` at all.
    NoVersion,
    /// The launch deploys a version created with neither `SourceBundle` nor
    /// `SourceBuildInformation`.
    VersionNamingNeither,
    /// The launch deploys a version built from the client's own uploaded bundle.
    ClientsOwnBundle,
}

/// One launch, and what must then answer at the address it publishes.
struct Row {
    case: &'static str,
    environment_name: &'static str,
    /// The platform category whose published solution stack the environment runs, so each
    /// language this emulator embeds an engine for starts the sample.
    platform_category: &'static str,
    source: Source,
    /// The `EnvironmentType` the launch sets, or `None` to leave the documented default in
    /// force.
    environment_type: Option<&'static str>,
}

/// One row per form the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a launch that named no version, behind the default load balancer",
            environment_name: "sample-served-none",
            platform_category: eb::state::PLATFORM_CATEGORY_NODEJS,
            source: Source::NoVersion,
            environment_type: None,
        },
        Row {
            case: "a launch that named no version, on a single instance",
            environment_name: "sample-served-single",
            platform_category: eb::state::PLATFORM_CATEGORY_NODEJS,
            source: Source::NoVersion,
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
        },
        Row {
            case: "a launch that named no version, on a Python platform",
            environment_name: "sample-served-python",
            platform_category: eb::state::PLATFORM_CATEGORY_PYTHON,
            source: Source::NoVersion,
            environment_type: None,
        },
        Row {
            case: "a version created with neither a source bundle nor a commit",
            environment_name: "sample-served-version",
            platform_category: eb::state::PLATFORM_CATEGORY_NODEJS,
            source: Source::VersionNamingNeither,
            environment_type: None,
        },
        Row {
            case: "a version built from the client's own bundle",
            environment_name: "sample-served-clients",
            platform_category: eb::state::PLATFORM_CATEGORY_NODEJS,
            source: Source::ClientsOwnBundle,
            environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
        },
    ]
}

/// The version label one row's launch deploys, or `None` for the launch that names none.
fn version_label(row: &Row) -> Option<String> {
    match row.source {
        Source::NoVersion => None,
        Source::VersionNamingNeither | Source::ClientsOwnBundle => {
            Some(format!("{}-version", row.environment_name))
        }
    }
}

/// Call `action`, failing the named case unless it answered 200.
async fn ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answer = emulator.call(action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// The JavaScript a client's own application is started from: a server answering every path with
/// [`CLIENT_BODY`], so an answer from it cannot be mistaken for the sample's.
fn clients_application() -> Vec<u8> {
    format!(
        "var http = require('http');\n\
         http.createServer(function (request, response) {{\n\
         \x20 response.writeHead(200, {{ 'Content-Type': 'text/plain' }});\n\
         \x20 response.end({CLIENT_BODY:?});\n\
         }}).listen(process.env.PORT || 8080);\n"
    )
    .into_bytes()
}

/// Create the version one row deploys, if it deploys one: with no source at all, or built from
/// an archive the client really uploaded to the Elastic Beanstalk storage location.
async fn created_version(emulator: &Emulator, row: &Row) {
    let Some(label) = version_label(row) else {
        return;
    };
    match row.source {
        Source::VersionNamingNeither => {
            ok(
                emulator,
                row.case,
                "CreateApplicationVersion",
                &[("ApplicationName", APPLICATION), ("VersionLabel", &label)],
            )
            .await;
        }
        Source::ClientsOwnBundle => {
            let key = format!("{APPLICATION}/{label}.zip");
            emulator
                .put_object(
                    CLIENT_BUCKET,
                    &key,
                    &zip_of(&[(CLIENT_ENTRY, clients_application().as_slice())]),
                )
                .await;
            ok(
                emulator,
                row.case,
                "CreateApplicationVersion",
                &[
                    ("ApplicationName", APPLICATION),
                    ("VersionLabel", &label),
                    ("SourceBundle.S3Bucket", CLIENT_BUCKET),
                    ("SourceBundle.S3Key", &key),
                ],
            )
            .await;
        }
        Source::NoVersion => {}
    }
}

/// Launch one row's environment and wait until it reports itself available to be acted on.
async fn launched(emulator: &Emulator, row: &Row) {
    let solution_stack = solution_stack_of(row.platform_category);
    let label = version_label(row);
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", APPLICATION),
        ("EnvironmentName", row.environment_name),
        ("SolutionStackName", solution_stack.as_str()),
    ];
    if let Some(label) = label.as_deref() {
        params.push(("VersionLabel", label));
    }
    if let Some(environment_type) = row.environment_type {
        params.push(("OptionSettings.member.1.Namespace", NAMESPACE_ENVIRONMENT));
        params.push(("OptionSettings.member.1.OptionName", OPTION_ENVIRONMENT_TYPE));
        params.push(("OptionSettings.member.1.Value", environment_type));
    }
    ok(emulator, row.case, "CreateEnvironment", &params).await;
    // The CONDITION a client's deploy loop waits for, never a span: the environment reports
    // itself "available to have an action performed on it".
    wait_for_status(
        emulator,
        row.case,
        row.environment_name,
        eb::state::STATUS_READY,
    )
    .await;
}

/// The addresses the environment `environment_name` publishes, as `DescribeEnvironments` reports
/// them.
async fn published(emulator: &Emulator, case: &str, environment_name: &str) -> Vec<(String, String)> {
    let described = ok(
        emulator,
        case,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await;
    MEMBERS
        .iter()
        .map(|member| {
            (
                (*member).to_string(),
                described
                    .expect(&format!("Environments/member/{member}"), case)
                    .to_string(),
            )
        })
        .collect()
}

/// RULE: an environment whose deployment names no source of the client's own runs the sample
/// application, so every address it publishes is answered by that application — and an
/// environment deploying the client's own bundle is answered by the client's application
/// instead.
#[tokio::test]
async fn an_environment_with_no_source_of_its_own_serves_the_sample_application() {
    let emulator = Emulator::with_object_storage();
    ok(
        &emulator,
        "setup",
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for row in rows() {
        created_version(&emulator, &row).await;
        launched(&emulator, &row).await;
        let expected_fragment = match row.source {
            Source::ClientsOwnBundle => CLIENT_BODY,
            _ => SAMPLE_PAGE_FRAGMENT,
        };
        for (member, value) in published(&emulator, row.case, row.environment_name).await {
            let (status, body) = emulator
                .dialled_published(row.case, &member, &value, "/")
                .await;
            assert_eq!(
                status, ANSWERED,
                "case {:?}: dialling the published {member} {value:?} must be answered by the \
                 application the environment deploys, got {status} and body {body:?}",
                row.case
            );
            assert!(
                body.contains(expected_fragment),
                "case {:?}: expected the answer at the published {member} to carry \
                 {expected_fragment:?}, got {body:?}",
                row.case
            );
        }
        // The version a client reads back off the environment is the one it deployed: the
        // launch that named none reports none, and nothing of the sample is written into the
        // client's own records.
        let described = ok(
            &emulator,
            row.case,
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", row.environment_name)],
        )
        .await;
        let reported = described
            .value("Environments/member/VersionLabel")
            .map(ToString::to_string);
        assert_eq!(
            reported,
            version_label(&row),
            "case {:?}: expected the environment to report the version it deploys, got \
             {reported:?} in body {}",
            row.case,
            described.body
        );
    }

    // And the application's own records are untouched by the sample: only the versions the
    // client created are described.
    let versions = ok(
        &emulator,
        "the application's versions",
        "DescribeApplicationVersions",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let mut labels = versions.values_at("ApplicationVersions/member/VersionLabel");
    labels.sort_unstable();
    let mut expected: Vec<String> = rows().iter().filter_map(version_label).collect();
    expected.sort();
    assert_eq!(
        labels,
        expected.iter().map(String::as_str).collect::<Vec<&str>>(),
        "case \"the application's versions\": expected only the versions the client created, got \
         body {}",
        versions.body
    );
}

/// RULE (the other side of the same one): an environment that IS running a release of the
/// client's own goes on being answered by the CLIENT's application while a deployment that
/// carries no release of its own is in flight over it — the deployment a
/// configuration-only `UpdateEnvironment` starts, which "deploys only a configuration change"
/// and so redeploys the release the environment already runs. The sample application is reached
/// only where the ENVIRONMENT names no version at all.
#[tokio::test]
async fn a_configuration_only_update_keeps_the_clients_application_answering() {
    let case = "a configuration-only update over a client's own release";
    let environment_name = "sample-served-updated";
    // Every service a launch reaches, so the environment this update runs over is made of the
    // instances Amazon EC2 and Auto Scaling really launched for it: a deployment reaches
    // INSTANCES, so an environment holding none would have no batch to reach.
    let emulator = Emulator::with_every_service();
    ok(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let row = Row {
        case,
        environment_name,
        platform_category: eb::state::PLATFORM_CATEGORY_NODEJS,
        source: Source::ClientsOwnBundle,
        environment_type: Some(eb::state::ENVIRONMENT_TYPE_SINGLE_INSTANCE),
    };
    created_version(&emulator, &row).await;
    launched(&emulator, &row).await;
    // The instances the environment is MADE of, read before the update: a deployment reaches
    // instances a batch at a time, so what the update's batches are counted over is the
    // inventory this read reports.
    let health = ok(
        &emulator,
        case,
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", environment_name),
            ("AttributeNames.member.1", "All"),
        ],
    )
    .await;
    assert!(
        !health
            .values_at("InstanceHealthList/member/InstanceId")
            .is_empty(),
        "case {case:?}: the environment must be made of at least one instance for a deployment \
         to reach, got body {}",
        health.body
    );

    // An update that names NO version: only an option setting changes, so the deployment it
    // starts carries no release of its own.
    let updated = ok(
        &emulator,
        case,
        "UpdateEnvironment",
        &[
            ("EnvironmentName", environment_name),
            ("OptionSettings.member.1.Namespace", NAMESPACE_APPLICATION),
            ("OptionSettings.member.1.OptionName", OPTION_HEALTHCHECK_URL),
            ("OptionSettings.member.1.Value", "/"),
        ],
    )
    .await;
    assert_eq!(
        updated.value("Status"),
        Some(eb::state::STATUS_UPDATING),
        "case {case:?}: the update must put the environment in the status it runs under, got \
         body {}",
        updated.body
    );

    // While that deployment is in flight, and again once it has landed, every address the
    // environment publishes is answered by the client's own application.
    for stage in ["while the update is in flight", "once the update has landed"] {
        for (member, value) in published(&emulator, case, environment_name).await {
            let (status, body) = emulator
                .dialled_published(case, &member, &value, "/")
                .await;
            assert_eq!(
                status, ANSWERED,
                "case {case:?} {stage}: dialling the published {member} {value:?} must be \
                 answered by the client's application, got {status} and body {body:?}"
            );
            assert!(
                body.contains(CLIENT_BODY),
                "case {case:?} {stage}: expected the client's own application to answer at the \
                 published {member}, got {body:?}"
            );
        }
        // The CONDITION the second stage reads is the environment's own report that it is
        // available again, never a span.
        wait_for_status(&emulator, case, environment_name, eb::state::STATUS_READY).await;
    }
}
