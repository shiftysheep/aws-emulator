// SPDX-License-Identifier: CC0-1.0

//! The standard deploy loop a client runs through CloudFormation, driven end to end
//! against this service with that service mounted beside it on one engine.
//!
//! RULE: a stack whose every declared resource the owning services accept reaches a
//! TERMINAL `StackStatus`, and the Elastic Beanstalk estate it declared is then
//! readable through THIS service's own API — `DescribeApplicationVersions` lists
//! exactly the version the stack created, under the label CloudFormation decided for
//! it and never the sample release; `DescribeEnvironments` reports exactly that one
//! live environment carrying that `VersionLabel`; and
//! `DescribeEnvironmentHealth(AttributeNames=["All"])` answers `200` and settles on
//! `Status` = `Ready` with a `HealthStatus` out of the running part of the
//! `EnvironmentHealthStatus` vocabulary. So the loop a deploying client runs — put the
//! bundle in the storage location, declare the version and the enhanced-health
//! environment in one stack, wait for the stack and then for the environment to report
//! healthy — TERMINATES, with a reading rather than with a waiter that never returns.
//!
//! Four services have to agree for that to hold: CloudFormation makes the calls,
//! Amazon S3 holds the source bundle, IAM holds the identities the environment runs
//! on, and this service launches the environment and settles it. All four are mounted
//! on ONE engine here ([`Emulator::with_every_service_and_orchestration`]), which is
//! the assembled emulator's own arrangement, so the loop is driven where the
//! environment it is about lives rather than in the router's one test target, which
//! links every service crate of the workspace.
//!
//! The rows span what the rule generalises over: who DECIDES the environment's and the
//! application's names (the template states them, or CloudFormation computes the
//! physical id itself), how the environment's `ServiceRole` option READS the identity
//! the same stack created (`Ref` to the role's name, `Fn::GetAtt` to its ARN — which
//! WITHHOLDS the environment until that attribute is published), and whether the
//! uploaded archive carries the manifest and entry point the platform starts an
//! application from. Each of those moves the stack through a different part of the
//! walk, so a loop that terminated for one estate and not for the next is exactly this
//! rule failing. Every estate is deployed into the SAME long-lived emulator, so each
//! one meets the records the ones before it left behind.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed
//! sleep, and nothing asserts on elapsed time: how long each step takes is per-run, and
//! that each one reaches a terminal reading is the requirement.

use serde_json::json;

use crate::application_version_processing::zip_of;
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// CloudFormation's own awsQuery surface, as a client's SDK addresses it.
///
/// `pub(crate)` so the other suites of this one binary that DECLARE an estate address the
/// same front door rather than spelling a second signing name of their own.
pub(crate) const CLOUDFORMATION: &str = "cloudformation";
/// See [`CLOUDFORMATION`].
pub(crate) const CLOUDFORMATION_API_VERSION: &str = "2010-05-15";

/// The `StackStatus` a clean create concludes in, and the statuses that say the create
/// concluded some other way — all of them TERMINAL, which is what a client's waiter is
/// waiting for.
pub(crate) const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
/// The suffix every failed stack status ends in, and the fragment every rolled-back one
/// carries: a reading in either is terminal too, so the poll below stops on it and the
/// assertion names what was reached.
const FAILED_SUFFIX: &str = "_FAILED";
/// See [`FAILED_SUFFIX`].
const ROLLBACK: &str = "ROLLBACK";

/// The release a launch that names NO version deploys — "If not specified, Elastic
/// Beanstalk attempts to deploy the sample application"
/// (`CreateEnvironment$VersionLabel`) — which is never the label of a version a stack
/// built from an uploaded bundle.
const SAMPLE_APPLICATION: &str = "Sample Application";

/// The `EnvironmentHealthStatus` values an environment running its application is
/// reported under, which is where the deploy loop's last read settles.
pub(crate) const RUNNING_HEALTH: &[&str] = &[eb::state::HEALTH_STATUS_OK, "Info"];

/// The entries the uploaded archive carries for the platform the estates run: the
/// manifest a Node.js platform names its entry point in, and that entry point.
pub(crate) const BUNDLE_ENTRIES: &[(&str, &[u8])] = &[
    (
        "package.json",
        br#"{"name":"declared-estate","version":"1.0.0","main":"app.js"}"#,
    ),
    (
        "app.js",
        br#"const http = require('http');
http.createServer((request, response) => response.end('deployed')).listen(process.env.PORT);
"#,
    ),
];

/// An archive holding no entry at all, written by the same archive writer every other
/// bundle of this crate's suites is ([`zip_of`]): a complete archive an archive reader
/// opens and finds empty. What the STACK settles over is a source bundle that is a real
/// object of the storage-location bucket, so an estate whose archive carries no entry
/// point is a row of this rule like any other.
fn empty_bundle() -> Vec<u8> {
    zip_of(&[])
}

/// One estate: who names its resources, how its environment reads the service role the
/// same stack created, and what the archive it deploys carries.
struct Estate {
    case: &'static str,
    /// The names this estate's own records take, so every estate shares one store.
    slug: &'static str,
    /// Whether the template STATES the environment's name. A template that does not
    /// leaves the name to CloudFormation, which computes the physical id itself — the
    /// normal case for a resource whose name a client does not pin.
    names_the_environment: bool,
    /// Whether the template STATES the application's name, which is the property
    /// `AWS::ElasticBeanstalk::Application` is named by — so the application's physical
    /// id is the name a client reads the estate back by.
    names_the_application: bool,
    /// Whether the environment's `ServiceRole` option reads the role's ARN
    /// (`Fn::GetAtt ... Arn`, which WITHHOLDS the environment until that attribute is
    /// published) rather than the name a `Ref` resolves to.
    reads_the_role_arn: bool,
    /// Whether the uploaded archive carries the entry point the platform starts.
    bundle_carries_an_entry_point: bool,
}

/// The estates the rule is driven over, in the order they are deployed into the one
/// store.
const ESTATES: &[Estate] = &[
    Estate {
        case: "an estate naming both resources, reading its service role by name, \
               deploying an archive with an entry point",
        slug: "one",
        names_the_environment: true,
        names_the_application: true,
        reads_the_role_arn: false,
        bundle_carries_an_entry_point: true,
    },
    Estate {
        case: "an estate naming its environment, reading its service role by ARN, \
               deploying an archive with no entry at all",
        slug: "two",
        names_the_environment: true,
        names_the_application: false,
        reads_the_role_arn: true,
        bundle_carries_an_entry_point: false,
    },
    Estate {
        case: "an estate leaving both names to CloudFormation and reading its service \
               role by ARN",
        slug: "three",
        names_the_environment: false,
        names_the_application: false,
        reads_the_role_arn: true,
        bundle_carries_an_entry_point: true,
    },
];

/// The template an estate is declared by: the application, the version built from the
/// uploaded bundle, the service role and the instance role plus its profile, and the
/// single-instance enhanced-health environment that deploys that version.
fn template(
    estate: &Estate,
    bucket: &str,
    key: &str,
    solution_stack: &str,
    environment: &str,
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
    let service_role = if estate.reads_the_role_arn {
        json!({ "Fn::GetAtt": ["ServiceRole", "Arn"] })
    } else {
        json!({ "Ref": "ServiceRole" })
    };
    let mut environment_properties = json!({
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
                "Value": service_role
            },
            {
                "Namespace": "aws:autoscaling:launchconfiguration",
                "OptionName": "IamInstanceProfile",
                "Value": { "Ref": "InstanceProfile" }
            }
        ]
    });
    if estate.names_the_environment {
        environment_properties["EnvironmentName"] = json!(environment);
    }
    let mut application_properties = json!({ "Description": "the deploy loop's application" });
    if estate.names_the_application {
        application_properties["ApplicationName"] = json!(application);
    }
    json!({
        "Resources": {
            "Application": {
                "Type": "AWS::ElasticBeanstalk::Application",
                "Properties": application_properties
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
                "Properties": environment_properties
            }
        }
    })
    .to_string()
}

/// Whether `status` is a reading a client's waiter STOPS on.
///
/// `pub(crate)` so every suite of this one binary that waits for a stack stops on the same
/// readings: a second copy of this predicate is a second answer to "has the create
/// concluded".
pub(crate) fn terminal(status: &str) -> bool {
    status == CREATE_COMPLETE || status.ends_with(FAILED_SUFFIX) || status.contains(ROLLBACK)
}

/// How many times the client that reads while two launches are in flight looks.
const READS_WHILE_LAUNCHING: usize = 20;

/// The client that reads this service THROUGHOUT two deploys: every read it makes is
/// ANSWERED — the listing of the environments the account runs, a report asked for an
/// environment that does not exist, which is refused `400` rather than left hanging, and
/// a report whose `AttributeNames` carries a value outside the modelled
/// `InstancesHealthAttribute` set, which is refused at the boundary. The two refusals'
/// own WORDING is pinned by `instances_health_validation_message.rs` and
/// `not_found_messages.rs`; what is asserted here is that each is answered WHILE two
/// launches are in flight.
async fn reads_while_the_launches_run(emulator: &Emulator) {
    let case = "a client reading while two launches run";
    for _ in 0..READS_WHILE_LAUNCHING {
        let listed = emulator.call("DescribeEnvironments", &[]).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: DescribeEnvironments must answer 200, got {} with body {}",
            listed.status, listed.body
        );
        let refused = emulator
            .call(
                "DescribeInstancesHealth",
                &[("EnvironmentName", "no-such-environment")],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a report asked for an environment this service does not \
             hold must be refused 400, got {} with body {}",
            refused.status, refused.body
        );
        let malformed = emulator
            .call(
                "DescribeInstancesHealth",
                &[
                    ("EnvironmentName", "no-such-environment"),
                    ("AttributeNames.member.1", "NotARealAttribute"),
                ],
            )
            .await;
        assert_eq!(
            malformed.status, 400,
            "case {case:?}: a report whose attribute names carry a value outside the \
             modelled set must be refused 400, got {} with body {}",
            malformed.status, malformed.body
        );
        assert_eq!(
            malformed.error_code(),
            "ValidationError",
            "case {case:?}: that refusal is the boundary's own validation error, got \
             body {}",
            malformed.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the whole loop terminates, for every estate above, into one long-lived store —
/// for two estates deployed AT THE SAME TIME with a third client reading throughout, and
/// then for one more deployed into the store those two left behind.
#[tokio::test]
async fn a_declared_source_bundle_estate_reaches_a_terminal_reading() {
    let emulator = Emulator::with_every_service_and_orchestration();

    // The bucket a client uploads its bundle into is the account's own storage
    // location, which is what `CreateStorageLocation` reports and stands up.
    let location = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        location.status, 200,
        "fixture: CreateStorageLocation answered {} with body {}",
        location.status, location.body
    );
    let bucket = location
        .expect("S3Bucket", "the storage location")
        .to_string();
    // The platform the environments run, taken from what this service PUBLISHES rather
    // than from a name written here: a Node.js stack, the family the uploaded bundle
    // carries an entry point for.
    let solution_stack = solution_stack_of("Node.js");

    let (at_once, afterwards) = ESTATES.split_at(ESTATES.len() - 1);
    // The two estates together, with the reading client beside them: a read of this
    // service is answered while two launches are in flight. The rows are named here
    // rather than iterated, because what this drives is two deploys IN FLIGHT AT ONCE.
    assert_eq!(
        at_once.len(),
        2,
        "fixture: this suite drives exactly two estates at once, the table has {}",
        at_once.len()
    );
    tokio::join!(
        deployed(&emulator, &at_once[0], &bucket, &solution_stack),
        deployed(&emulator, &at_once[1], &bucket, &solution_stack),
        reads_while_the_launches_run(&emulator),
    );
    // ...and one more estate, into the store they left behind.
    for estate in afterwards {
        deployed(&emulator, estate, &bucket, &solution_stack).await;
    }
}

/// Deploy one estate and read the whole rule back off it.
async fn deployed(emulator: &Emulator, estate: &Estate, bucket: &str, solution_stack: &str) {
    let case = estate.case;
    let stack = format!("declared-estate-{}", estate.slug);
    let environment_name = format!("declared-estate-{}-env", estate.slug);
    let application_name = format!("declared-estate-{}-app", estate.slug);
    let key = format!("declared-estate-{}/bundle.zip", estate.slug);

    // The bucket already exists — `CreateStorageLocation` created it — so the object
    // goes straight in, through the S3 front door.
    let archive = if estate.bundle_carries_an_entry_point {
        zip_of(BUNDLE_ENTRIES)
    } else {
        empty_bundle()
    };
    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &archive)
        .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
    );

    let body = template(
        estate,
        bucket,
        &key,
        solution_stack,
        &environment_name,
        &application_name,
    );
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

        // The stack reaches a TERMINAL status — the reading a client's waiter is
        // waiting for.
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
                    &[("StackName", stack.as_str())],
                )
                .await;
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
            tokio::time::sleep(POLL_INTERVAL).await;
        }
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
            reported, CREATE_COMPLETE,
            "case {case:?}: the stack must reach a terminal {CREATE_COMPLETE}, got \
             {reported:?} with {described} and resources {}",
            resources.body
        );

        // What the stack NAMED each resource, read off its own report.
        let physical = |logical: &str| -> String {
            resources
                .elements_at("StackResources/member")
                .into_iter()
                .find(|resource| resource.value("LogicalResourceId") == Some(logical))
                .and_then(|resource| {
                    resource.value("PhysicalResourceId").map(str::to_string)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the stack must name its {logical}, got {}",
                        resources.body
                    )
                })
        };
        let application = physical("Application");
        let version_label = physical("AppVersion");
        let environment = physical("Environment");
        if estate.names_the_environment {
            assert_eq!(
                environment, environment_name,
                "case {case:?}: the environment's physical id is the name the template \
                 stated, got {}",
                resources.body
            );
        } else {
            // A name CloudFormation computed itself still has to be a name a client can
            // ADDRESS the environment by: `DescribeEnvironmentHealth$EnvironmentName`
            // and `DescribeEnvironments` take `EnvironmentName`, whose model fixes
            // `@length min 4 max 40`
            // (smithy_query(query="shape", shape="EnvironmentName")), and the health
            // read below addresses the environment by exactly this name.
            let length = environment.chars().count();
            assert!(
                (4..=40).contains(&length),
                "case {case:?}: expected the computed environment name to be 4..40 \
                 characters, got {environment:?} of {length}"
            );
        }
        if estate.names_the_application {
            assert_eq!(
                application, application_name,
                "case {case:?}: the application's physical id is the name the template \
                 stated, got {}",
                resources.body
            );
        }

        // Exactly the one version the stack created, under the label CloudFormation
        // decided — never the sample release beside it.
        let versions = emulator
            .call(
                "DescribeApplicationVersions",
                &[("ApplicationName", application.as_str())],
            )
            .await;
        assert_eq!(
            versions.status, 200,
            "case {case:?}: DescribeApplicationVersions answered {} with body {}",
            versions.status, versions.body
        );
        assert_eq!(
            versions.values_at("ApplicationVersions/member/VersionLabel"),
            vec![version_label.as_str()],
            "case {case:?}: the application must hold exactly the version the stack \
             created, got body {}",
            versions.body
        );
        assert_ne!(
            version_label, SAMPLE_APPLICATION,
            "case {case:?}: the version the stack created must not be the sample \
             release, got body {}",
            versions.body
        );

        // And the environment deploys it: exactly one environment of that application,
        // read off the LIVE set.
        let environments = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("ApplicationName", application.as_str()),
                    ("IncludeDeleted", "false"),
                ],
            )
            .await;
    assert_eq!(
        environments.status, 200,
        "case {case:?}: DescribeEnvironments answered {} with body {}",
        environments.status, environments.body
    );
    assert_eq!(
            environments.values_at("Environments/member/EnvironmentName"),
            vec![environment.as_str()],
            "case {case:?}: the application must run exactly the environment the stack \
             created, got body {}",
            environments.body
        );
        assert_eq!(
            environments.values_at("Environments/member/VersionLabel"),
            vec![version_label.as_str()],
            "case {case:?}: the environment must report the version it deploys, got \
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
                        ("EnvironmentName", environment.as_str()),
                        ("AttributeNames.member.1", "All"),
                    ],
                )
                .await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: DescribeEnvironmentHealth must answer 200, got {} with \
                 body {}",
                answered.status, answered.body
            );
            let status_of = answered.value("Status").unwrap_or_default().to_string();
            let health_of = answered.value("HealthStatus").unwrap_or_default().to_string();
            health = answered.body;
            if status_of == eb::state::STATUS_READY && RUNNING_HEALTH.contains(&health_of.as_str())
            {
                settled = true;
                break;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert!(
            settled,
            "case {case:?}: the environment must report {:?} with a health status in \
             {RUNNING_HEALTH:?}, got body {health}",
            eb::state::STATUS_READY
        );

        // ...and the release it reports is still the one the stack built once it has
        // settled: the reading a client ends the loop on is about the resource it
        // started the loop on.
        let closing = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("ApplicationName", application.as_str()),
                    ("IncludeDeleted", "false"),
                ],
            )
            .await;
    assert_eq!(
        closing.status, 200,
        "case {case:?}: the closing DescribeEnvironments answered {} with body {}",
        closing.status, closing.body
    );
    assert_eq!(
        closing.values_at("Environments/member/VersionLabel"),
        vec![version_label.as_str()],
        "case {case:?}: the settled environment must still report the version it \
         deploys, got body {}",
        closing.body
    );
}
