// SPDX-License-Identifier: CC0-1.0

//! The standard Elastic Beanstalk deploy loop, driven through CloudFormation on the emulator a
//! client STARTS: the built binary, on its own port, with request authentication on, reached
//! over TLS with SigV4-signed calls.
//!
//! The RULE under test: **a stack whose resources the owning services accept reaches a TERMINAL
//! status, and an Elastic Beanstalk environment the clock has finished launching reports its
//! operational status `Ready` with a health status out of the running vocabulary** —
//! `DescribeEnvironmentHealthResult$Status` is "the environment's operational status. Ready,
//! Launching, Updating, Terminating, or Terminated", beside a `HealthStatus` out of
//! `EnvironmentHealthStatus` — so the two polls a client's deploy loop runs (the stack's status,
//! then the environment's health) each reach an answer rather than being polled for ever, however
//! the version the environment deploys was built.
//!
//! [`crate::elastic_beanstalk_source_bundle_deploy_settles`] pins that rule over a router
//! assembled inside the test process, with authentication off, over the table of platforms,
//! Regions, tiers and bundles the rule generalises over. The emulator a client RUNS is a
//! different configuration of the same code: CloudFormation's calls to Elastic Beanstalk, and
//! Elastic Beanstalk's own read of the source bundle out of Amazon S3, are made over that
//! process's in-process callback and signed with the credentials it vends, every service of the
//! assembled router is mounted in the one process, and the launch opens its sockets on that
//! process's own multi-thread runtime. This leg is the one that pins the loop THERE, so a deploy
//! that settles in process and not on the started emulator is a failure a test reports rather
//! than one only a client sees.
//!
//! This module carries NO test of its own: it is one LEG of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`], which calls it on the emulator that
//! suite has already started. Starting the binary costs what starting the emulator costs, so the
//! legs share one start rather than paying it twice. The estate it deploys, the bundle it uploads
//! and the archive writer are the in-process suite's, imported rather than copied, for the reason
//! that writer records.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};
use crate::elastic_beanstalk_source_bundle_deploy_settles::{
    estate_template, zip_archive, NODE_BUNDLE,
};
use crate::query_wire::{block_of, element, elements, opt_element};

/// Elastic Beanstalk's API version, as its model declares it (`version: 2010-12-01`).
const EB_API_VERSION: &str = "2010-12-01";

/// The operational status a settled environment reports, and the health statuses a RUNNING one
/// reports out of the `EnvironmentHealthStatus` vocabulary: `Ok` for an environment the health
/// agent reports no problem for, `Info` while a deployment is still in flight. Spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make this leg pass.
const ENVIRONMENT_READY: &str = "Ready";
/// See [`ENVIRONMENT_READY`].
const RUNNING_HEALTH_STATUSES: [&str; 2] = ["Ok", "Info"];

/// The label Elastic Beanstalk gives the sample application a version created with no source at
/// all deploys — never the label of a version a client's own bundle was created under.
const SAMPLE_APPLICATION: &str = "Sample Application";

/// How long this leg waits for the environment's health report to settle, and how often it looks
/// again. GENEROUS: nothing here asserts on elapsed time, and the wait is for the CONDITION the
/// report reaches — the deadline is only a backstop against a poll nothing ends.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// One Elastic Beanstalk call over its awsQuery wire that must answer 200: every call this leg
/// makes is one that service models no error for.
fn elasticbeanstalk(
    emulator: &Started,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = emulator.form_call("elasticbeanstalk", EB_API_VERSION, action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with {body}; the \
         log:\n{}",
        emulator.log()
    );
    body
}

/// A non-Docker Node.js platform of the catalog the service itself publishes, read the way a
/// client reads it: out of `ListAvailableSolutionStacks`.
fn published_node_solution_stack(emulator: &Started, case: &str) -> String {
    let published = elasticbeanstalk(emulator, case, "ListAvailableSolutionStacks", &[]);
    let listed = block_of(&published, "SolutionStacks")
        .map(|block| elements(block, "member"))
        .unwrap_or_default();
    listed
        .into_iter()
        .find(|name| name.contains("Node.js") && !name.contains("Docker"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the catalog must publish a Node.js platform, got {published}")
        })
}

/// The template this leg deploys: the estate the in-process suite's own builder writes
/// ([`crate::elastic_beanstalk_source_bundle_deploy_settles::estate_template`]) — the
/// application, the version built from the uploaded bundle, the service role and the instance
/// role plus profile the launch passes, and the environment that deploys that version — with the
/// option settings this leg's environment declares: the identities the launch passes, a single
/// instance, and enhanced health reporting on.
fn estate(application: &str, bucket: &str, key: &str, solution_stack: &str) -> String {
    estate_template(
        application,
        bucket,
        key,
        solution_stack,
        json!([
            {
                "Namespace": "aws:elasticbeanstalk:environment",
                "OptionName": "ServiceRole",
                "Value": { "Ref": "ServiceRole" }
            },
            {
                "Namespace": "aws:autoscaling:launchconfiguration",
                "OptionName": "IamInstanceProfile",
                "Value": { "Ref": "InstanceProfile" }
            },
            {
                "Namespace": "aws:elasticbeanstalk:environment",
                "OptionName": "EnvironmentType",
                "Value": "SingleInstance"
            },
            {
                "Namespace": "aws:elasticbeanstalk:healthreporting:system",
                "OptionName": "SystemType",
                "Value": "enhanced"
            }
        ]),
    )
}

/// Look again until the environment's own health report says it has settled, and answer that
/// report — the second poll a client's deploy loop runs, waiting for the CONDITION it waits on.
fn settled_health(emulator: &Started, case: &str, environment: &str) -> String {
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let health = elasticbeanstalk(
            emulator,
            case,
            "DescribeEnvironmentHealth",
            &[
                ("EnvironmentName", environment),
                ("AttributeNames.member.1", "All"),
            ],
        );
        let status = opt_element(&health, "Status").unwrap_or_default();
        let health_status = opt_element(&health, "HealthStatus").unwrap_or_default();
        if status == ENVIRONMENT_READY && RUNNING_HEALTH_STATUSES.contains(&health_status.as_str())
        {
            return health;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the environment never reported {ENVIRONMENT_READY:?} with a running \
             health status, last body {health}; the log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// RULE: on the emulator a client starts, the stack reaches the terminal status
/// `CREATE_COMPLETE`, the application then holds exactly the ONE application version the stack
/// created from the uploaded source bundle (never the sample application's label), the
/// environment reports that same `VersionLabel` with the status that service documents as
/// available to be acted on, and its own enhanced-health report settles on `Status` = `Ready`
/// with a `HealthStatus` out of the running vocabulary — so the deploy loop a client runs over
/// those reports terminates.
pub(crate) fn a_source_bundle_deploy_settles_on_the_started_emulator(emulator: &Started) {
    let case = "a source-bundle deploy on a started emulator";
    let application = "started-bundle-deploy-app";

    // The bucket the client uploads its bundle into is the account's own Elastic Beanstalk
    // storage location, which that service stands up in object storage.
    let located = elasticbeanstalk(emulator, case, "CreateStorageLocation", &[]);
    let bucket = element(&located, "S3Bucket");
    let key = format!("{application}/bundle.zip");
    let (status, body) = emulator.call(
        "s3",
        "PUT",
        &format!("/{bucket}/{key}"),
        &[("content-type", "application/octet-stream")],
        zip_archive(NODE_BUNDLE),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: PutObject({key:?}) must succeed, got {status} with {body}; the \
         log:\n{}",
        emulator.log()
    );

    let solution_stack = published_node_solution_stack(emulator, case);
    let template = estate(application, &bucket, &key, &solution_stack);
    // THE defect this leg is about: the stack reaches a terminal status a client can branch on,
    // rather than being polled for ever.
    let outputs = deployed(emulator, case, "started-bundle-deploy-stack", &template);
    let version = output(&outputs, case, "VersionRef");
    let environment = output(&outputs, case, "EnvRef");
    assert_eq!(
        output(&outputs, case, "AppRef"),
        application,
        "case {case:?}: the stack must create the application its template declares, got \
         {outputs:?}"
    );

    // The application holds exactly the one version the stack created, carrying the bundle the
    // template named.
    let versions = elasticbeanstalk(
        emulator,
        case,
        "DescribeApplicationVersions",
        &[("ApplicationName", application)],
    );
    assert_eq!(
        elements(&versions, "VersionLabel"),
        vec![version.clone()],
        "case {case:?}: the application must hold exactly the version the stack created, got \
         {versions}"
    );
    assert_ne!(
        version, SAMPLE_APPLICATION,
        "case {case:?}: the version the stack created is the client's own, never the sample \
         application, got {versions}"
    );
    assert_eq!(
        opt_element(&versions, "S3Key").as_deref(),
        Some(key.as_str()),
        "case {case:?}: the version must carry the source bundle the template declared, got \
         {versions}"
    );

    // The environment runs that version, and reports the status that service documents as
    // available to be acted on.
    let environments = elasticbeanstalk(
        emulator,
        case,
        "DescribeEnvironments",
        &[("ApplicationName", application)],
    );
    for (member, expected) in [
        ("EnvironmentName", environment.clone()),
        ("VersionLabel", version.clone()),
        ("SolutionStackName", solution_stack.clone()),
        ("Status", ENVIRONMENT_READY.to_string()),
    ] {
        assert_eq!(
            opt_element(&environments, member),
            Some(expected.clone()),
            "case {case:?}: expected the environment's {member} to be {expected:?}, got \
             {environments}"
        );
    }

    // And its enhanced-health report settles on an answer the deploy loop accepts, about the
    // environment the loop asked for.
    let health = settled_health(emulator, case, &environment);
    assert_eq!(
        opt_element(&health, "EnvironmentName").as_deref(),
        Some(environment.as_str()),
        "case {case:?}: the health report must be about the environment asked for, got {health}"
    );
    // The per-instance report covers the instances the environment really runs, so a client
    // reading either report sees the environment the stack created running.
    let instances = elasticbeanstalk(
        emulator,
        case,
        "DescribeInstancesHealth",
        &[
            ("EnvironmentName", &environment),
            ("AttributeNames.member.1", "All"),
        ],
    );
    assert!(
        !elements(&instances, "InstanceId").is_empty(),
        "case {case:?}: a settled environment runs the instances its health report counts, got \
         {instances}"
    );
}
