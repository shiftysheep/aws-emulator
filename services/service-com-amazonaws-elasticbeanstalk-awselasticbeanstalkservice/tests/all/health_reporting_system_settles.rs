// SPDX-License-Identifier: CC0-1.0

//! What the HEALTH REPORTING SYSTEM an environment's configuration asks for changes about
//! the readings a client waits on: nothing — the environment still settles on an
//! operational status it can be acted on in, and reports a health status out of the
//! running vocabulary.
//!
//! RULE: `DescribeEnvironmentHealth` answers 200 for a well-formed read of an existing
//! environment, reporting the environment's own operational `Status` — "Ready, Launching,
//! Updating, Terminating, or Terminated" — and a `HealthStatus` from the
//! `EnvironmentHealthStatus` vocabulary. An environment whose initial deployment has
//! finished reports `Ready` with the green `Ok`, WHATEVER
//! `aws:elasticbeanstalk:healthreporting:system` / `SystemType` the configuration asks for
//! and whatever release it deploys — so the deploy loop a client runs (upload a bundle to
//! the storage location, create the version from it, launch an environment on that
//! `VersionLabel`, then poll for healthy) terminates.
//!
//! The rows span what the rule generalises over: the health reporting system (`enhanced`,
//! `basic`, and a configuration that asks for none), whether the environment runs as a
//! single instance or behind the documented default balancer, and whether the create asked
//! for the source bundle to be pre-processed — the version's own terminal
//! `ApplicationVersionStatus` differing with it.
//!
//! Each row's bundle is a real object of Amazon S3's own store, in the bucket
//! `CreateStorageLocation` reports, uploaded through the S3 front door — so the version
//! every environment here deploys was built from an archive object storage really holds.
//! Every wait looks again for the CONDITION it is about, never for a fixed time.

use crate::application_version_processing::zip_of;
use crate::harness::{wait_for_status, wait_for_version_status, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The entries the uploaded archive carries: the manifest a Node.js platform names its
/// entry point in, and that entry point.
const BUNDLE_ENTRIES: &[(&str, &[u8])] = &[
    (
        "package.json",
        br#"{"name":"health-system","version":"1.0.0","main":"app.js"}"#,
    ),
    (
        "app.js",
        br#"const http = require('http');
http.createServer((request, response) => response.end('deployed')).listen(8080);
"#,
    ),
];

/// One environment the loop is driven over.
struct Row {
    case: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
    /// `aws:elasticbeanstalk:healthreporting:system` / `SystemType`, and `None` for a
    /// configuration that asks for none.
    health_system: Option<&'static str>,
    /// `aws:elasticbeanstalk:environment` / `EnvironmentType`, `None` for a request that
    /// states none and so takes the documented default (a load-balanced environment).
    environment_type: Option<&'static str>,
    /// Whether the create asks for the bundle to be pre-processed
    /// (`CreateApplicationVersion$Process`).
    process: bool,
    /// The terminal `ApplicationVersionStatus` that create's verdict settles the version
    /// in, taken from the service's own constants so the expectation cannot drift from
    /// what it reports: a bundle whose manifest and configuration files were validated is
    /// `Processed`, and a create that asked for nothing leaves the version `Unprocessed`.
    version_status: &'static str,
}

/// One row per thing the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "enhanced health on a single instance, pre-processed",
            slug: "health-enhanced",
            health_system: Some("enhanced"),
            environment_type: Some("SingleInstance"),
            process: true,
            version_status: eb::state::VERSION_STATUS_PROCESSED,
        },
        Row {
            case: "basic health behind the default balancer, not pre-processed",
            slug: "health-basic",
            health_system: Some("basic"),
            environment_type: None,
            process: false,
            version_status: eb::state::VERSION_STATUS_UNPROCESSED,
        },
        Row {
            case: "a configuration that asks for no health reporting system",
            slug: "health-unstated",
            health_system: None,
            environment_type: Some("SingleInstance"),
            process: false,
            version_status: eb::state::VERSION_STATUS_UNPROCESSED,
        },
    ]
}

impl Row {
    fn application(&self) -> String {
        format!("{}-app", self.slug)
    }

    fn version_label(&self) -> String {
        format!("{}-v1", self.slug)
    }

    fn environment(&self) -> String {
        format!("{}-env", self.slug)
    }

    fn key(&self) -> String {
        format!("{}/bundle.zip", self.application())
    }

    /// The `OptionSettings` members this row's launch states, as awsQuery spells a list of
    /// structures.
    fn option_members(&self) -> Vec<(String, String)> {
        let mut settings: Vec<(&str, &str, &str)> = Vec::new();
        if let Some(system) = self.health_system {
            settings.push((
                "aws:elasticbeanstalk:healthreporting:system",
                "SystemType",
                system,
            ));
        }
        if let Some(environment_type) = self.environment_type {
            settings.push((
                "aws:elasticbeanstalk:environment",
                "EnvironmentType",
                environment_type,
            ));
        }
        settings
            .into_iter()
            .enumerate()
            .flat_map(|(index, (namespace, option, value))| {
                let member = index + 1;
                [
                    (
                        format!("OptionSettings.member.{member}.Namespace"),
                        namespace.to_string(),
                    ),
                    (
                        format!("OptionSettings.member.{member}.OptionName"),
                        option.to_string(),
                    ),
                    (
                        format!("OptionSettings.member.{member}.Value"),
                        value.to_string(),
                    ),
                ]
            })
            .collect()
    }
}

/// RULE: whatever health reporting system the configuration asks for, the environment
/// settles on `Ready` with the green `Ok`, deploying the version built from the uploaded
/// source bundle — which is the reading a deploy loop waits for.
#[tokio::test]
async fn every_health_reporting_system_settles_on_a_running_reading() {
    let emulator = Emulator::with_object_storage();

    // The bucket a client uploads its bundles to, which is the account's own storage
    // location rather than a bucket this suite invented.
    let location = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        location.status, 200,
        "fixture: CreateStorageLocation answered {} with body {}",
        location.status, location.body
    );
    let bucket = location
        .value("S3Bucket")
        .unwrap_or_else(|| {
            panic!(
                "fixture: CreateStorageLocation must report its bucket, got {}",
                location.body
            )
        })
        .to_string();

    for row in rows() {
        let case = row.case;
        let application = row.application();
        let version_label = row.version_label();
        let environment = row.environment();
        let key = row.key();

        // The bucket already exists — `CreateStorageLocation` created it — so the object
        // goes straight in, through the S3 front door.
        let stored = emulator
            .s3("PUT", &format!("/{bucket}/{key}"), &zip_of(BUNDLE_ENTRIES))
            .await;
        assert_eq!(
            stored, 200,
            "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
        );

        let created = emulator
            .call("CreateApplication", &[("ApplicationName", &application)])
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateApplication answered {} with body {}",
            created.status, created.body
        );

        let mut version_params: Vec<(&str, &str)> = vec![
            ("ApplicationName", &application),
            ("VersionLabel", &version_label),
            ("SourceBundle.S3Bucket", &bucket),
            ("SourceBundle.S3Key", &key),
        ];
        if row.process {
            version_params.push(("Process", "true"));
        }
        let version = emulator
            .call("CreateApplicationVersion", &version_params)
            .await;
        assert_eq!(
            version.status, 200,
            "case {case:?}: CreateApplicationVersion answered {} with body {}",
            version.status, version.body
        );
        // The version reaches the terminal status its create's verdict owes it, so a
        // client waiting for a deployable version is answered.
        wait_for_version_status(
            &emulator,
            case,
            &application,
            &version_label,
            row.version_status,
        )
        .await;

        let options = row.option_members();
        let mut launch_params: Vec<(&str, &str)> = vec![
            ("ApplicationName", &application),
            ("EnvironmentName", &environment),
            ("VersionLabel", &version_label),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        launch_params.extend(
            options
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let launched = emulator.call("CreateEnvironment", &launch_params).await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: CreateEnvironment answered {} with body {}",
            launched.status, launched.body
        );
        // "Launching: Environment is in the process of initial deployment" is what the
        // accepting call answers, and the move to `Ready` is what the clock then owes.
        assert_eq!(
            launched.value("Status"),
            Some(eb::state::STATUS_LAUNCHING),
            "case {case:?}: expected the launch to answer {:?}, got body {}",
            eb::state::STATUS_LAUNCHING,
            launched.body
        );
        wait_for_status(&emulator, case, &environment, eb::state::STATUS_READY).await;

        // The reading the deploy loop waits on.
        let health = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", &environment),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        assert_eq!(
            health.status, 200,
            "case {case:?}: DescribeEnvironmentHealth answered {} with body {}",
            health.status, health.body
        );
        assert_eq!(
            health.value("Status"),
            Some(eb::state::STATUS_READY),
            "case {case:?}: expected the environment to report {:?}, got body {}",
            eb::state::STATUS_READY,
            health.body
        );
        assert_eq!(
            health.value("HealthStatus"),
            Some(eb::state::HEALTH_STATUS_OK),
            "case {case:?}: expected {:?}, got body {}",
            eb::state::HEALTH_STATUS_OK,
            health.body
        );
        assert_eq!(
            health.value("Color"),
            Some(eb::state::HEALTH_GREEN),
            "case {case:?}: expected the colour of a settled environment, got body {}",
            health.body
        );
        assert_eq!(
            health.value("EnvironmentName"),
            Some(environment.as_str()),
            "case {case:?}: the report names the environment it is about, got body {}",
            health.body
        );

        // And the environment really deploys the version built from the uploaded bundle,
        // read back through the describe a client uses: the whole point of the loop.
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[("ApplicationName", &application)],
            )
            .await;
        assert_eq!(
            described.values_at("Environments/member/VersionLabel"),
            vec![version_label.as_str()],
            "case {case:?}: the environment must deploy the uploaded version, got body {}",
            described.body
        );

        // A read changes nothing a later caller sees.
        let again = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", &environment),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        assert_eq!(
            again.value("Status"),
            health.value("Status"),
            "case {case:?}: two reads report the same status, got {} then {}",
            health.body,
            again.body
        );
    }
}
