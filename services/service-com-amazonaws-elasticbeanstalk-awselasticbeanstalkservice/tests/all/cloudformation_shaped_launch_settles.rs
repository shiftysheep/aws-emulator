// SPDX-License-Identifier: CC0-1.0

//! A launch stated the way a CloudFormation estate states one settles on a running reading,
//! WHATEVER PLATFORM it runs.
//!
//! RULE: an environment launched on a version built from a source bundle in object storage,
//! with the option settings a CloudFormation `AWS::ElasticBeanstalk::Environment` of a
//! single-instance enhanced-health estate carries — `aws:elasticbeanstalk:environment` /
//! `EnvironmentType` = `SingleInstance`, `aws:elasticbeanstalk:healthreporting:system` /
//! `SystemType` = `enhanced`, the `ServiceRole` the estate passes and the
//! `aws:autoscaling:launchconfiguration` / `IamInstanceProfile` its instances run as — answers
//! `Launching` ("Environment is in the process of initial deployment") and then settles on
//! `Ready` ("Environment is available to have an action performed on it, such as update or
//! terminate") reporting the green `Ok`, with `DescribeEnvironments` reporting the version
//! label it deploys. So the wait a deploying client runs terminates.
//!
//! The rows span what the rule generalises over: the PLATFORM FAMILY the environment runs,
//! taken from this service's own published catalogue. The family decides what the launch does
//! with the bundle — a Node.js platform STARTS the entry point the bundle's `package.json`
//! names, every other family starts no process of this emulator's for it — so a settling that
//! depended on the deployed application coming up would answer one family differently from the
//! next, which is the failure this rule is about. The deployed release is the same uploaded
//! archive in every row.
//!
//! `health_reporting_system_settles.rs` holds the health-reporting-system dimension of the
//! same reading and `launched_environment_settles_by_tier.rs` the tier dimension; what this
//! suite adds is the platform family beside the identities a stack passes. Every wait is a
//! poll for the CONDITION under a generous deadline, never a fixed sleep.

use crate::application_version_processing::zip_of;
use crate::deployed_application::solution_stack_of;
use crate::harness::{wait_for_status, Emulator};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The entries the uploaded archive carries: the manifest a Node.js platform names its entry
/// point in, and that entry point.
const BUNDLE_ENTRIES: &[(&str, &[u8])] = &[
    (
        "package.json",
        br#"{"name":"cfn-shaped","version":"1.0.0","main":"app.js"}"#,
    ),
    (
        "app.js",
        br#"const http = require('http');
http.createServer((request, response) => response.end('deployed')).listen(process.env.PORT);
"#,
    ),
];

/// The version label every row's application publishes its one version under.
const VERSION_LABEL: &str = "v1";

/// The identities a CloudFormation estate passes its environment. They are NAMES rather than
/// records of this account's IAM: an estate's profile is the one its own stack created, and a
/// launch naming a profile this emulator holds no record of is the normal case.
const SERVICE_ROLE: &str = "cfn-shaped-service-role";
const INSTANCE_PROFILE: &str = "cfn-shaped-instance-profile";

/// One row: the platform family the environment runs.
struct Row {
    case: &'static str,
    /// A `platform_category` of this service's published catalogue
    /// (`eb::state::SOLUTION_STACKS`), which [`solution_stack_of`] resolves to a
    /// `SolutionStackName`.
    category: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
}

/// One row per platform family the rule is driven over: the one whose bundle this emulator
/// starts a process for, the two container families, and two more that start none.
const ROWS: &[Row] = &[
    Row {
        case: "a Node.js platform, whose bundle carries the entry point it starts",
        category: "Node.js",
        slug: "node",
    },
    Row {
        case: "a Docker platform",
        category: "Docker",
        slug: "docker",
    },
    Row {
        case: "a .NET Core platform",
        category: ".NET Core",
        slug: "dotnet",
    },
    Row {
        case: "a Python platform",
        category: "Python",
        slug: "python",
    },
    Row {
        case: "a Tomcat platform",
        category: "Tomcat",
        slug: "tomcat",
    },
];

/// The `OptionSettings` a CloudFormation estate's environment carries, as awsQuery spells a
/// list of structures.
fn estate_option_members() -> Vec<(String, String)> {
    let settings: &[(&str, &str, &str)] = &[
        (
            "aws:elasticbeanstalk:environment",
            "EnvironmentType",
            "SingleInstance",
        ),
        (
            "aws:elasticbeanstalk:healthreporting:system",
            "SystemType",
            "enhanced",
        ),
        (
            "aws:elasticbeanstalk:environment",
            "ServiceRole",
            SERVICE_ROLE,
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "IamInstanceProfile",
            INSTANCE_PROFILE,
        ),
    ];
    settings
        .iter()
        .enumerate()
        .flat_map(|(index, (namespace, option, value))| {
            let member = index + 1;
            [
                (
                    format!("OptionSettings.member.{member}.Namespace"),
                    (*namespace).to_string(),
                ),
                (
                    format!("OptionSettings.member.{member}.OptionName"),
                    (*option).to_string(),
                ),
                (
                    format!("OptionSettings.member.{member}.Value"),
                    (*value).to_string(),
                ),
            ]
        })
        .collect()
}

/// RULE: every row's launch settles on `Ready` with the green `Ok`, deploying the version
/// built from the uploaded source bundle.
#[tokio::test]
async fn a_stack_shaped_launch_settles_on_every_published_platform() {
    let emulator = Emulator::with_object_storage();

    // The bucket a client uploads its bundles to is the account's own storage location rather
    // than a bucket this suite invented.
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

    let options = estate_option_members();
    for row in ROWS {
        let case = row.case;
        let application = format!("cfn-shaped-{}-app", row.slug);
        let environment = format!("cfn-shaped-{}-env", row.slug);
        let key = format!("{application}/bundle.zip");

        // The bucket already exists — `CreateStorageLocation` created it — so the object goes
        // straight in, through the S3 front door.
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
        let version = emulator
            .call(
                "CreateApplicationVersion",
                &[
                    ("ApplicationName", &application),
                    ("VersionLabel", VERSION_LABEL),
                    ("SourceBundle.S3Bucket", &bucket),
                    ("SourceBundle.S3Key", &key),
                ],
            )
            .await;
        assert_eq!(
            version.status, 200,
            "case {case:?}: CreateApplicationVersion answered {} with body {}",
            version.status, version.body
        );

        let solution_stack = solution_stack_of(row.category);
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", &application),
            ("EnvironmentName", &environment),
            ("VersionLabel", VERSION_LABEL),
            ("SolutionStackName", solution_stack.as_str()),
        ];
        params.extend(
            options
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let launched = emulator.call("CreateEnvironment", &params).await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: CreateEnvironment answered {} with body {}",
            launched.status, launched.body
        );
        // "Launching: Environment is in the process of initial deployment" is what the
        // accepting call answers; the move to `Ready` is what the clock then owes.
        assert_eq!(
            launched.value("Status"),
            Some(eb::state::STATUS_LAUNCHING),
            "case {case:?}: expected the launch to answer {:?}, got body {}",
            eb::state::STATUS_LAUNCHING,
            launched.body
        );

        wait_for_status(&emulator, case, &environment, eb::state::STATUS_READY).await;

        // The reading a deploy loop ends on.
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

        // And the environment really deploys the version built from the uploaded bundle.
        let described = emulator
            .call("DescribeEnvironments", &[("ApplicationName", &application)])
            .await;
        assert_eq!(
            described.values_at("Environments/member/VersionLabel"),
            vec![VERSION_LABEL],
            "case {case:?}: the environment must deploy the uploaded version, got body {}",
            described.body
        );
    }
}
