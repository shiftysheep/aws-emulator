// SPDX-License-Identifier: CC0-1.0

//! The deploy loop a client runs through CloudFormation, driven at the cadence a client's own
//! waiter polls on.
//!
//! RULE: the progress of a declared estate is owed by the CLOCK and by the operation that
//! accepted the stack, not by how often a client asks — so the loop reaches a TERMINAL reading
//! (`CREATE_COMPLETE`, and then `Status` = `Ready` with a running `HealthStatus`) at EVERY
//! cadence a client reads on. What differs between a client that looks again as soon as it has
//! an answer and one whose waiter looks every two seconds is only how long each takes over it,
//! which is a per-run value; that both reach a terminal reading is the requirement.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_deploy_settles`], which
//! drives the same loop over a wider estate table: that suite polls in a TIGHT loop, so the
//! only cadence it reads the rule at is the one no client uses. The rows here are the cadence
//! itself, and nothing asserts on elapsed time. The other half of the rule — that the estate
//! comes up for a client that does not read the stack AT ALL — is
//! [`crate::unread_stack_progress`], which is what falsifies a walk that only moves when it is
//! asked.
//!
//! Four services have to agree for the loop to terminate: CloudFormation makes the calls,
//! Amazon S3 holds the source bundle, IAM holds the identities, and this service launches the
//! environment and settles it — all mounted on ONE engine here
//! ([`Emulator::with_every_service_and_orchestration`]), the assembled emulator's own
//! arrangement.
//!
//! The template, the terminal-status predicate, the archive entries and the status constants
//! are the ones [`crate::declared_estate_deploy_settles`] owns in this same test binary, so the
//! two suites cannot disagree about what a declared estate is or about when a create has
//! concluded.

use serde_json::json;

use crate::application_version_processing::zip_of;
use crate::declared_estate_deploy_settles::{
    terminal, BUNDLE_ENTRIES, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE,
    RUNNING_HEALTH,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One client's reading cadence.
struct Cadence {
    case: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
    /// How long the client waits between two reads. Zero is a client that reads again as soon
    /// as it has an answer.
    between_reads: std::time::Duration,
}

/// The cadences the rule is driven over, in the order they are deployed into the one store.
const CADENCES: &[Cadence] = &[
    Cadence {
        case: "a client that reads again as soon as it has an answer",
        slug: "tight",
        between_reads: std::time::Duration::from_millis(0),
    },
    Cadence {
        case: "a client that looks a few times a second",
        slug: "brisk",
        between_reads: std::time::Duration::from_millis(250),
    },
    Cadence {
        case: "a client whose waiter looks every two seconds",
        slug: "waiter",
        between_reads: std::time::Duration::from_secs(2),
    },
];

/// The template one estate is declared by: the application, the version built from the uploaded
/// bundle, the service role and the instance role plus its profile, and the single-instance
/// enhanced-health environment that deploys that version. Only the APPLICATION is named, so the
/// environment's own name is the physical id CloudFormation computes — the shape a client that
/// pins no environment name declares.
///
/// `pub(crate)` so [`crate::unread_stack_progress`] declares the SAME estate: the two suites
/// differ in what the client WATCHES, and an estate that differed beside it would make them
/// two rules instead of two halves of one.
pub(crate) fn single_instance_template(
    bucket: &str,
    key: &str,
    solution_stack: &str,
    application: &str,
) -> String {
    let service_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "elasticbeanstalk.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    });
    let instance_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ec2.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    });
    json!({
        "Resources": {
            "Application": {
                "Type": "AWS::ElasticBeanstalk::Application",
                "Properties": { "ApplicationName": application }
            },
            "AppVersion": {
                "Type": "AWS::ElasticBeanstalk::ApplicationVersion",
                "Properties": {
                    "ApplicationName": { "Ref": "Application" },
                    "SourceBundle": { "S3Bucket": bucket, "S3Key": key }
                }
            },
            "ServiceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": service_trust }
            },
            "InstanceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": instance_trust }
            },
            "InstanceProfile": {
                "Type": "AWS::IAM::InstanceProfile",
                "Properties": { "Roles": [{ "Ref": "InstanceRole" }] }
            },
            "Environment": {
                "Type": "AWS::ElasticBeanstalk::Environment",
                "Properties": {
                    "ApplicationName": { "Ref": "Application" },
                    "VersionLabel": { "Ref": "AppVersion" },
                    "SolutionStackName": solution_stack,
                    "OptionSettings": [
                        {
                            "Namespace": "aws:elasticbeanstalk:environment",
                            "OptionName": "EnvironmentType",
                            "Value": "SingleInstance"
                        },
                        {
                            "Namespace": "aws:elasticbeanstalk:healthreporting:system",
                            "OptionName": "SystemType",
                            "Value": "enhanced"
                        },
                        {
                            "Namespace": "aws:elasticbeanstalk:environment",
                            "OptionName": "ServiceRole",
                            "Value": { "Ref": "ServiceRole" }
                        },
                        {
                            "Namespace": "aws:autoscaling:launchconfiguration",
                            "OptionName": "IamInstanceProfile",
                            "Value": { "Ref": "InstanceProfile" }
                        }
                    ]
                }
            }
        }
    })
    .to_string()
}

/// The archive every estate of these two suites deploys, written by the archive writer the rest
/// of this binary uses.
pub(crate) fn estate_bundle() -> Vec<u8> {
    zip_of(BUNDLE_ENTRIES)
}

/// RULE: the loop reaches a terminal reading at every cadence above, into one long-lived store.
#[tokio::test]
async fn the_declared_estate_settles_at_every_client_reading_cadence() {
    let emulator = Emulator::with_every_service_and_orchestration();
    let location = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        location.status, 200,
        "fixture: CreateStorageLocation answered {} with body {}",
        location.status, location.body
    );
    let bucket = location
        .expect("S3Bucket", "the storage location")
        .to_string();
    // The platform the environments run, taken from what this service PUBLISHES rather than
    // from a name written here.
    let solution_stack = solution_stack_of("Node.js");

    for cadence in CADENCES {
        deployed(&emulator, cadence, &bucket, &solution_stack).await;
    }
}

/// Deploy one row's estate and read the whole rule back off it, counting the reads.
async fn deployed(emulator: &Emulator, cadence: &Cadence, bucket: &str, solution_stack: &str) {
    let case = cadence.case;
    let stack = format!("read-cadence-{}", cadence.slug);
    let application = format!("read-cadence-{}-app", cadence.slug);
    let key = format!("read-cadence-{}/bundle.zip", cadence.slug);

    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &estate_bundle())
        .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
    );

    let body = single_instance_template(bucket, &key, solution_stack, &application);
    let created = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "CreateStack",
            &[
                ("StackName", stack.as_str()),
                ("TemplateBody", body.as_str()),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateStack must be accepted, got {} with body {}",
        created.status, created.body
    );

    // The stack reaches a TERMINAL status. The deadline is the suite's generous one, so a
    // loaded host is given room; how many reads it took is reported, never asserted on.
    let started = std::time::Instant::now();
    let mut reads = 0usize;
    let mut reported = String::new();
    let mut described = String::new();
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .query_service(
                CLOUDFORMATION,
                CLOUDFORMATION_API_VERSION,
                TEST_REGION,
                "DescribeStacks",
                &[("StackName", stack.as_str())],
            )
            .await;
        reads += 1;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {} with body {}",
            answered.status, answered.body
        );
        reported = answered.value("StackStatus").unwrap_or_default().to_string();
        described = answered.body;
        if terminal(&reported) {
            break;
        }
        tokio::time::sleep(cadence.between_reads).await;
    }
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: the stack must reach a terminal {CREATE_COMPLETE}, got {reported:?} \
         after {reads} reads with {described}"
    );

    // What the stack NAMED the environment, read off its own report.
    let resources = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "DescribeStackResources",
            &[("StackName", stack.as_str())],
        )
        .await;
    assert_eq!(
        resources.status, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {} with body {}",
        resources.status, resources.body
    );
    let environment = resources
        .elements_at("StackResources/member")
        .into_iter()
        .find(|resource| resource.value("LogicalResourceId") == Some("Environment"))
        .and_then(|resource| resource.value("PhysicalResourceId").map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the stack must name its environment, got {}",
                resources.body
            )
        });

    // ...and the reading the deploy loop ends on, at the same cadence.
    let started = std::time::Instant::now();
    let mut reads = 0usize;
    let mut health = String::new();
    let mut settled = false;
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", environment.as_str()),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        reads += 1;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeEnvironmentHealth must answer 200, got {} with body {}",
            answered.status, answered.body
        );
        let status_of = answered.value("Status").unwrap_or_default().to_string();
        let health_of = answered.value("HealthStatus").unwrap_or_default().to_string();
        health = answered.body;
        if status_of == eb::state::STATUS_READY && RUNNING_HEALTH.contains(&health_of.as_str()) {
            settled = true;
            break;
        }
        tokio::time::sleep(cadence.between_reads).await;
    }
    assert!(
        settled,
        "case {case:?}: the environment must report {:?} with a health status in \
         {RUNNING_HEALTH:?}, got body {health} after {reads} reads",
        eb::state::STATUS_READY
    );
}
