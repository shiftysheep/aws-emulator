// SPDX-License-Identifier: CC0-1.0

//! The standard Elastic Beanstalk deploy loop driven through CloudFormation on the emulator a
//! client STARTS: a stack whose application version is built from a source bundle in object
//! storage and whose enhanced-health environment deploys it reaches a terminal stack status, and
//! `DescribeEnvironmentHealth` then reports that environment `Ready` with a health status out of
//! the running vocabulary.
//!
//! The in-process sibling [`crate::elastic_beanstalk_source_bundle_deploy_settles`] pins the same
//! rule over the wider table (platforms, Regions, tiers, bundles). What this leg adds is what no
//! in-process drive can reach, and what had no coverage at all while every Elastic Beanstalk
//! started-binary suite of this target was a husk:
//!
//! * the BUILT binary, with every service of the workspace mounted in one process, request
//!   authentication on and each call signed and verified — so the environment's launch really
//!   creates its Amazon EC2 launch template, its Auto Scaling group and, for a load-balanced one,
//!   its Elastic Load Balancing resources;
//! * CONCURRENCY: two estates deployed at the same time by two clients, with a third client
//!   reading this same service throughout — an in-process suite drives one request at a time on a
//!   current-thread runtime, so a stall that only appears when a shared emulator serves clients
//!   side by side is invisible to it;
//! * a store that is NOT empty: the later estates are deployed into an emulator that already
//!   holds the earlier applications, versions, stacks and environments.
//!
//! Why this leg is worth its reach, where the Elastic Beanstalk started-binary suites beside it
//! are husks: this one test target links every service crate of the workspace and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures, so a second driving of a rule a sibling already pins is bought cheaply by emptying
//! it. The three things above are not a second driving — no suite of this workspace reached any
//! of them — and what they cost is kept to the assertions themselves: the start, the call shapes,
//! the archive writer, the bundle and the template all come from modules this target already
//! carries ([`crate::started_emulator`],
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`], [`crate::query_wire`] and the
//! in-process sibling), and nothing is copied here.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::elastic_beanstalk_source_bundle_deploy_settles::{
    estate_template, zip_archive, NODE_BUNDLE,
};
use crate::query_wire::{element, elements, opt_element, outputs_of};

/// Elastic Beanstalk's API version, as its model declares it.
const EB_API_VERSION: &str = "2010-12-01";

/// How long this suite waits for one stack and for one environment to settle. Generous, and a
/// backstop only: nothing here asserts on elapsed time, and the spans the services themselves owe
/// are each service's own and far shorter (`eb::state::STATUS_TRANSITION_SPAN`).
const SETTLE_DEADLINE: Duration = Duration::from_secs(45);

/// How long it waits between two looks.
const LOOK_INTERVAL: Duration = Duration::from_millis(200);

/// How many estates this suite deploys on the one emulator: enough that the later ones are served
/// out of a store that already holds environments, versions and stacks.
const ESTATES: usize = 6;

/// How many times the reader beside the two concurrent estates looks. A FIXED count, so the
/// reader always ends and a failing estate reports its own assertion rather than leaving a join
/// waiting; enough looks that they outlast a launch, whose return to `Ready` is owed one
/// `eb::state::STATUS_TRANSITION_SPAN` after the call that starts it.
const PROBES: usize = 40;

/// The status a stack that has created everything its template declares reports. Spelled out here
/// rather than imported, so a wrong constant in the implementation cannot make this suite pass.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The operational status a settled environment reports, and the health statuses a RUNNING one
/// reports out of the `EnvironmentHealthStatus` vocabulary: `Ok` for an environment the health
/// agent reports no problem for, `Info` while a deployment is still in flight.
const ENVIRONMENT_READY: &str = "Ready";
const RUNNING_HEALTH_STATUSES: [&str; 2] = ["Ok", "Info"];

/// The label Elastic Beanstalk gives the sample application a version created with no source at
/// all deploys — never the label of a version a client's own bundle was created under.
const SAMPLE_APPLICATION: &str = "Sample Application";

/// A non-Docker Node.js platform of the service's OWN published catalog
/// (`eb::state::SOLUTION_STACKS`, what `ListAvailableSolutionStacks` reports).
fn node_solution_stack() -> String {
    eb::state::SOLUTION_STACKS
        .iter()
        .map(eb::state::SolutionStack::name)
        .find(|name| name.contains("Node.js") && !name.contains("Docker"))
        .expect("the catalog publishes a Node.js platform")
}

/// The option settings one estate's environment declares: the identities the launch passes,
/// enhanced health reporting, and — for `single_instance` — the single-instance environment type,
/// the other rows running behind the documented default load balancer.
fn option_settings(single_instance: bool) -> Value {
    let mut settings = vec![
        json!({
            "Namespace": "aws:elasticbeanstalk:environment",
            "OptionName": "ServiceRole",
            "Value": { "Ref": "ServiceRole" }
        }),
        json!({
            "Namespace": "aws:autoscaling:launchconfiguration",
            "OptionName": "IamInstanceProfile",
            "Value": { "Ref": "InstanceProfile" }
        }),
        json!({
            "Namespace": "aws:elasticbeanstalk:healthreporting:system",
            "OptionName": "SystemType",
            "Value": "enhanced"
        }),
    ];
    if single_instance {
        settings.push(json!({
            "Namespace": "aws:elasticbeanstalk:environment",
            "OptionName": "EnvironmentType",
            "Value": "SingleInstance"
        }));
    }
    Value::Array(settings)
}

/// One Elastic Beanstalk call over its awsQuery wire, failing the case unless it answered 200:
/// every call this scenario makes is one that service models no error for.
fn elasticbeanstalk(
    emulator: &Started,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = emulator.form_call("elasticbeanstalk", EB_API_VERSION, action, members);
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}; the \
         log:\n{}",
        emulator.log()
    );
    body
}

/// Deploy ONE estate — the application, the version built from the uploaded bundle, the service
/// role, the instance role and profile, and the environment that deploys that version — and hold
/// it to the rule: the stack reaches a terminal status, the version the stack created is the one
/// the environment reports, and the environment reports `Ready` with a running health status.
///
/// `index` names this estate's own resources, so several of them are deployed on one emulator.
fn estate(emulator: &Started, case: &str, bucket: &str, index: usize, single_instance: bool) {
    let application = format!("started-bundle-application-{index}");
    let key = format!("{application}/bundle.zip");
    let (status, answered) = emulator.call(
        "s3",
        "PUT",
        &format!("/{bucket}/{key}"),
        &[("content-type", "application/octet-stream")],
        zip_archive(NODE_BUNDLE),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: PutObject({key:?}) must be accepted, got {status} with {answered}"
    );

    let stack = format!("started-bundle-stack-{index}");
    let template = estate_template(
        &application,
        bucket,
        &key,
        &node_solution_stack(),
        option_settings(single_instance),
    );
    let (status, answered) = emulator.cloudformation(
        "CreateStack",
        &[
            ("StackName", &stack),
            ("TemplateBody", &template),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must be accepted, got {status} with {answered}; the log:\n{}",
        emulator.log()
    );

    // The poll a client's waiter makes: look again until the stack reports a status it can
    // branch on.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut described = String::new();
    let mut reported = String::new();
    while Instant::now() < giving_up_at {
        let body = emulator
            .cloudformation("DescribeStacks", &[("StackName", &stack)])
            .1;
        reported = opt_element(&body, "StackStatus").unwrap_or_default();
        described = body;
        if reported == CREATE_COMPLETE
            || reported.ends_with("_FAILED")
            || reported.contains("ROLLBACK")
        {
            break;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
    // Every resource with the status it is in, so a stack that did not settle says WHICH
    // resource it was waiting on.
    let resources = emulator
        .cloudformation("DescribeStackResources", &[("StackName", &stack)])
        .1;
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: expected stack {stack:?} to reach {CREATE_COMPLETE}, got {reported:?}; \
         the stack {described}; its resources {resources}; the log:\n{}",
        emulator.log()
    );

    let outputs = outputs_of(&described);
    let environment = outputs
        .get("EnvRef")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack must output EnvRef, got {outputs:?}"));

    // Exactly the one version the stack created, under the label it created rather than the
    // sample application's.
    let versions = elasticbeanstalk(
        emulator,
        case,
        "DescribeApplicationVersions",
        &[("ApplicationName", &application)],
    );
    let labels = elements(&versions, "VersionLabel");
    assert_eq!(
        labels.len(),
        1,
        "case {case:?}: expected exactly one application version of {application:?}, got \
         {labels:?}"
    );
    assert_ne!(
        labels[0], SAMPLE_APPLICATION,
        "case {case:?}: the version the stack created must carry its own label, got {labels:?}"
    );

    let environments = elasticbeanstalk(
        emulator,
        case,
        "DescribeEnvironments",
        &[("ApplicationName", &application)],
    );
    assert_eq!(
        opt_element(&environments, "VersionLabel").as_deref(),
        Some(labels[0].as_str()),
        "case {case:?}: the environment must report the version the stack deployed, got \
         {environments}"
    );

    // And the health report a client polls, which must reach a terminal reading.
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut health = String::new();
    while Instant::now() < giving_up_at {
        health = elasticbeanstalk(
            emulator,
            case,
            "DescribeEnvironmentHealth",
            &[
                ("EnvironmentName", &environment),
                ("AttributeNames.member.1", "All"),
            ],
        );
        let settled = opt_element(&health, "Status").as_deref() == Some(ENVIRONMENT_READY)
            && opt_element(&health, "HealthStatus")
                .is_some_and(|status| RUNNING_HEALTH_STATUSES.contains(&status.as_str()));
        if settled {
            break;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
    assert_eq!(
        opt_element(&health, "Status").as_deref(),
        Some(ENVIRONMENT_READY),
        "case {case:?}: expected environment {environment:?} to report {ENVIRONMENT_READY:?}, \
         got {health}; the log:\n{}",
        emulator.log()
    );
    let health_status = opt_element(&health, "HealthStatus").unwrap_or_default();
    assert!(
        RUNNING_HEALTH_STATUSES.contains(&health_status.as_str()),
        "case {case:?}: expected a running health status for {environment:?}, got \
         {health_status:?} in {health}"
    );
}

/// RULE: a stack whose resources the owning services accept reaches a TERMINAL status, and an
/// Elastic Beanstalk environment the clock has finished launching reports `Ready` with a health
/// status out of the running vocabulary — on the binary a client starts, whichever other clients
/// that emulator is serving and whatever it already holds.
#[test]
fn the_source_bundle_estate_settles_on_a_started_emulator() {
    let case = "the S3 source-bundle estate on a started emulator";
    let emulator = Started::start();

    // The account's own Elastic Beanstalk storage location, which is where a client puts the
    // bundle it deploys.
    let body = elasticbeanstalk(&emulator, case, "CreateStorageLocation", &[]);
    let bucket = element(&body, "S3Bucket");

    std::thread::scope(|scope| {
        // Two estates AT THE SAME TIME, one single-instance and one behind the documented
        // default load balancer.
        let first = scope.spawn(|| estate(&emulator, case, &bucket, 1, true));
        let second = scope.spawn(|| estate(&emulator, case, &bucket, 2, false));
        // And a third client reading this same service beside them, a FIXED number of times —
        // so this reader always ends, whatever happens to the estates, and an estate that
        // fails reports its own assertion instead of leaving a join waiting. The read needs no
        // resource at all — a well-formed call naming an environment this account does not
        // hold, which the service refuses — so what it reports is whether this service goes on
        // ANSWERING while two estates are provisioned. Each of its looks is a case, and the
        // looks outlast a launch, whose return to `Ready` no call of this service's can be
        // answered before (`eb::state::STATUS_TRANSITION_SPAN`).
        let reader = scope.spawn(|| {
            for probe in 1..=PROBES {
                let (status, body) = emulator.form_call(
                    "elasticbeanstalk",
                    EB_API_VERSION,
                    "DescribeInstancesHealth",
                    &[("EnvironmentName", "no-such-environment")],
                );
                assert_eq!(
                    status, 400,
                    "case {case:?}: look {probe} of {PROBES}: a read naming an environment this \
                     account does not hold must be refused while the estates are provisioned, \
                     got {status} with {body}; the log:\n{}",
                    emulator.log()
                );
                std::thread::sleep(LOOK_INTERVAL);
            }
        });
        reader.join().expect("the concurrent reader");
        first.join().expect("the single-instance estate");
        second.join().expect("the load-balanced estate");
        // The same rule again on the store those two left behind: an estate deployed into an
        // emulator that already holds environments, versions and stacks settles exactly as the
        // first ones did.
        for index in 3..=ESTATES {
            estate(&emulator, case, &bucket, index, index % 2 == 1);
        }
    });
}
