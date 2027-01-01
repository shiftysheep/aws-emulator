// SPDX-License-Identifier: CC0-1.0

//! The deploy loop a client runs through CloudFormation when the identities its
//! environment runs on carry the AWS-MANAGED policies Elastic Beanstalk's own
//! documentation tells a client to attach.
//!
//! RULE: a stack whose every declared resource the owning services accept reaches a
//! TERMINAL `StackStatus`, and the estate it declared is then readable through this
//! service's own API — whatever the identities it declares are GRANTED. Attaching a
//! policy to a role is a grant on an identity; it is not part of what makes an
//! application version processable or an environment launchable, so a stack whose
//! roles carry `ManagedPolicyArns` settles exactly as one whose roles carry none.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_deploy_settles`],
//! which drives the same loop over a wider estate table: every estate THERE declares
//! bare roles, so the one dimension this rule generalises over — what the stack's
//! roles are granted, which pulls IAM's managed-policy catalog and its
//! `AttachRolePolicy` into the walk — is not a row of that table. A client deploying
//! Elastic Beanstalk follows that documentation, so this is the estate it declares.
//!
//! The template, the terminal-status predicate, the archive and the status constants
//! are the ones [`crate::declared_estate_deploy_settles`] owns in this same test
//! binary, so the two suites cannot disagree about when a create has concluded.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed
//! sleep, and nothing asserts on elapsed time.

use serde_json::json;

use crate::application_version_processing::zip_of;
use crate::declared_estate_deploy_settles::{
    terminal, BUNDLE_ENTRIES, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE,
    RUNNING_HEALTH,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The AWS-managed policies Elastic Beanstalk's documentation has a client attach to
/// the SERVICE role of an environment that reports enhanced health and takes managed
/// platform updates, and to the INSTANCE role of a web-server environment.
///
/// SOURCE: the policy names Elastic Beanstalk publishes for those roles
/// (`AWSElasticBeanstalkEnhancedHealth` and
/// `AWSElasticBeanstalkManagedUpdatesCustomerRolePolicy` on the service role,
/// `AWSElasticBeanstalkWebTier` on the instance role), in the
/// `arn:aws:iam::aws:policy` namespace every account sees them under. The two
/// service-role entries span both halves of that namespace: one published under the
/// `/service-role/` path and one directly under `/`.
const SERVICE_ROLE_POLICIES: &[&str] = &[
    "arn:aws:iam::aws:policy/service-role/AWSElasticBeanstalkEnhancedHealth",
    "arn:aws:iam::aws:policy/AWSElasticBeanstalkManagedUpdatesCustomerRolePolicy",
];
/// See [`SERVICE_ROLE_POLICIES`].
const INSTANCE_ROLE_POLICIES: &[&str] = &["arn:aws:iam::aws:policy/AWSElasticBeanstalkWebTier"];

/// The template the estate is declared by: the application, the version built from
/// the uploaded bundle, the two GRANTED roles plus the instance profile, and the
/// single-instance enhanced-health environment that deploys that version.
fn granted_estate_template(
    bucket: &str,
    key: &str,
    solution_stack: &str,
    application: &str,
    environment: &str,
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
                "Properties": {
                    "AssumeRolePolicyDocument": service_trust,
                    "ManagedPolicyArns": SERVICE_ROLE_POLICIES
                }
            },
            "InstanceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": instance_trust,
                    "ManagedPolicyArns": INSTANCE_ROLE_POLICIES
                }
            },
            "InstanceProfile": {
                "Type": "AWS::IAM::InstanceProfile",
                "Properties": { "Roles": [{ "Ref": "InstanceRole" }] }
            },
            "Environment": {
                "Type": "AWS::ElasticBeanstalk::Environment",
                "Properties": {
                    "ApplicationName": { "Ref": "Application" },
                    "EnvironmentName": environment,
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
                            "Value": { "Fn::GetAtt": ["ServiceRole", "Arn"] }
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

/// RULE: the loop terminates for an estate whose roles carry managed policies.
#[tokio::test]
async fn a_granted_estate_reaches_a_terminal_reading() {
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
    // The platform the environment runs, taken from what this service PUBLISHES
    // rather than from a name written here.
    let solution_stack = solution_stack_of("Node.js");

    let stack = "granted-estate";
    let application = "granted-estate-app";
    let environment = "granted-estate-env";
    let key = "granted-estate/bundle.zip";
    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &zip_of(BUNDLE_ENTRIES))
        .await;
    assert_eq!(
        stored, 200,
        "fixture: expected 200 from PutObject at {key}, got {stored}"
    );

    let body = granted_estate_template(&bucket, key, &solution_stack, application, environment);
    let created = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "CreateStack",
            &[
                ("StackName", stack),
                ("TemplateBody", body.as_str()),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case \"granted estate\": CreateStack must be accepted, got {} with body {}",
        created.status, created.body
    );

    // The stack reaches a TERMINAL status — the reading a client's waiter waits for.
    let started = std::time::Instant::now();
    let mut reported = String::new();
    let mut described = String::new();
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .query_service(
                CLOUDFORMATION,
                CLOUDFORMATION_API_VERSION,
                TEST_REGION,
                "DescribeStacks",
                &[("StackName", stack)],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case \"granted estate\": DescribeStacks must answer 200, got {} with body {}",
            answered.status, answered.body
        );
        reported = answered.value("StackStatus").unwrap_or_default().to_string();
        described = answered.body;
        if terminal(&reported) {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let resources = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "DescribeStackResources",
            &[("StackName", stack)],
        )
        .await;
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case \"granted estate\": the stack must reach a terminal {CREATE_COMPLETE}, got \
         {reported:?} with {described} and resources {}",
        resources.body
    );

    // The version the stack built, under the label CloudFormation decided for it.
    let version_label = resources
        .elements_at("StackResources/member")
        .into_iter()
        .find(|resource| resource.value("LogicalResourceId") == Some("AppVersion"))
        .and_then(|resource| resource.value("PhysicalResourceId").map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case \"granted estate\": the stack must name its application version, got {}",
                resources.body
            )
        });
    let environments = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("ApplicationName", application),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        environments.values_at("Environments/member/VersionLabel"),
        vec![version_label.as_str()],
        "case \"granted estate\": the environment must deploy the version the stack built, got \
         body {}",
        environments.body
    );

    // The reading the deploy loop ends on.
    let started = std::time::Instant::now();
    let mut health = String::new();
    let mut settled = false;
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", environment),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case \"granted estate\": DescribeEnvironmentHealth must answer 200, got {} with body \
             {}",
            answered.status, answered.body
        );
        let status_of = answered.value("Status").unwrap_or_default().to_string();
        let health_of = answered.value("HealthStatus").unwrap_or_default().to_string();
        health = answered.body;
        if status_of == eb::state::STATUS_READY && RUNNING_HEALTH.contains(&health_of.as_str()) {
            settled = true;
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        settled,
        "case \"granted estate\": the environment must report {:?} with a health status in \
         {RUNNING_HEALTH:?}, got body {health}",
        eb::state::STATUS_READY
    );
}
