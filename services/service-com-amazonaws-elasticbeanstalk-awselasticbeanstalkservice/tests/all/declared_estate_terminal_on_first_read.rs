// SPDX-License-Identifier: CC0-1.0

//! What a client reads about a declared Elastic Beanstalk estate the MOMENT the stack that
//! declared it reports a terminal status.
//!
//! RULE: CloudFormation holds an environment resource's creation open until Elastic Beanstalk
//! reports that environment available to be acted on, so a stack a client reads as terminal is
//! a stack whose Elastic Beanstalk reads are terminal too — the FIRST
//! `DescribeEnvironmentHealth` after that status answers a settled reading, the FIRST
//! `DescribeApplicationVersions` lists the one release the stack built from the archive (never
//! the label a launch that names no release deploys), and the FIRST `DescribeEnvironments`
//! reports that release on the one environment the stack launched. Nothing about the estate is
//! owed to a SECOND look.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_deploy_settles`] and
//! [`crate::declared_estate_settles_on_a_client_poll_cadence`], which drive the same estate:
//! both of those POLL the environment's health until it settles, so neither can tell a reading
//! that was terminal at the first look from one that only became terminal several looks later.
//! A client whose waiter looks once per long interval depends on the first look, and that is
//! what the rows here read — exactly one read of each report, with no loop around it. The
//! loops in those suites and the unread-stack half in [`crate::unread_stack_progress`] cover
//! the rest of the relation.
//!
//! The template, the archive, the terminal-status predicate and the running-health vocabulary
//! are the ones those suites own in this same test binary, so no two of them can disagree about
//! what a declared estate is or about when a create has concluded.

use crate::application_version_processing::zip_of;
use crate::declared_estate_deploy_settles::{
    terminal, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE, RUNNING_HEALTH,
};
use crate::declared_estate_settles_on_a_client_poll_cadence::{
    estate_bundle, single_instance_template,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Answer, Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One declared estate: the platform it runs and what the archive it deploys carries.
struct Estate {
    case: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
    /// The platform category the estate's solution stack is taken from, resolved against the
    /// catalogue this service PUBLISHES rather than a name written here
    /// ([`solution_stack_of`]).
    platform: &'static str,
    /// Whether the uploaded archive carries the entry point the platform starts. A complete
    /// archive carrying none is a source bundle like any other, and the estate still has to
    /// reach a terminal reading over it.
    carries_an_entry_point: bool,
}

/// The estates the rule is driven over, in the order they are deployed into the one store.
const ESTATES: &[Estate] = &[
    Estate {
        case: "a Node.js estate deploying an archive with the entry point its platform starts",
        slug: "first-read-node",
        platform: "Node.js",
        carries_an_entry_point: true,
    },
    Estate {
        case: "a Python estate deploying an archive with no entry at all",
        slug: "first-read-python",
        platform: "Python",
        carries_an_entry_point: false,
    },
    Estate {
        case: "a Node.js estate deploying an archive with no entry at all",
        slug: "first-read-bare",
        platform: "Node.js",
        carries_an_entry_point: false,
    },
];

/// RULE: every read of a declared estate is terminal at the FIRST look once its stack is.
#[tokio::test]
async fn every_estate_read_is_terminal_at_the_first_look_once_the_stack_is() {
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

    for estate in ESTATES {
        read_at_the_first_look(&emulator, estate, &bucket).await;
    }
}

/// Deploy one row's estate, wait only for the STACK to conclude, and then read each Elastic
/// Beanstalk report exactly once.
async fn read_at_the_first_look(emulator: &Emulator, estate: &Estate, bucket: &str) {
    let case = estate.case;
    let stack = estate.slug.to_string();
    let application = format!("{}-app", estate.slug);
    let key = format!("{}/bundle.zip", estate.slug);

    let bundle = match estate.carries_an_entry_point {
        true => estate_bundle(),
        // A complete archive an archive reader opens and finds empty, written by the same
        // archive writer every other bundle of this binary's suites is.
        false => zip_of(&[]),
    };
    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &bundle)
        .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
    );

    let solution_stack = solution_stack_of(estate.platform);
    let body = single_instance_template(bucket, &key, &solution_stack, &application);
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

    // The ONE loop of this suite: the stack's own status, which is what a client's waiter is
    // waiting for. The deadline is the binary's generous one, so a loaded host is given room.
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
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: the stack must reach a terminal {CREATE_COMPLETE}, got {reported:?} with \
         {described}"
    );

    // What the stack NAMED each resource, read off its own report.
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
    let environment = physical_id(&resources, case, "Environment");
    let version_label = physical_id(&resources, case, "AppVersion");

    // FIRST read, no loop: the one release the stack built from the archive.
    let versions = emulator
        .call(
            "DescribeApplicationVersions",
            &[("ApplicationName", application.as_str())],
        )
        .await;
    assert_eq!(
        versions.status, 200,
        "case {case:?}: DescribeApplicationVersions must answer 200, got {} with body {}",
        versions.status, versions.body
    );
    let labels = versions.values_at("ApplicationVersions/member/VersionLabel");
    assert_eq!(
        labels,
        vec![version_label.as_str()],
        "case {case:?}: expected the one release the stack built, got {labels:?} in body {}",
        versions.body
    );
    assert_ne!(
        version_label, eb::state::SAMPLE_APPLICATION_VERSION_LABEL,
        "case {case:?}: a release built from an archive is never the label a launch that names \
         no release deploys"
    );

    // FIRST read, no loop: the one environment the stack launched, reporting that release and
    // available to be acted on.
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
        "case {case:?}: DescribeEnvironments must answer 200, got {} with body {}",
        environments.status, environments.body
    );
    let named = environments.values_at("Environments/member/EnvironmentName");
    assert_eq!(
        named,
        vec![environment.as_str()],
        "case {case:?}: expected the one environment the stack launched, got {named:?} in body {}",
        environments.body
    );
    let deployed = environments.values_at("Environments/member/VersionLabel");
    assert_eq!(
        deployed,
        vec![version_label.as_str()],
        "case {case:?}: expected the environment to report the release the stack pinned, got \
         {deployed:?} in body {}",
        environments.body
    );
    let status = environments
        .values_at("Environments/member/Status")
        .first()
        .copied()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        status,
        eb::state::STATUS_READY,
        "case {case:?}: expected {:?} at the first read after the stack concluded, got \
         {status:?} in body {}",
        eb::state::STATUS_READY,
        environments.body
    );

    // FIRST read, no loop: the reading a client's health waiter looks for.
    let health = emulator
        .call(
            "DescribeEnvironmentHealth",
            &[
                ("EnvironmentName", environment.as_str()),
                ("AttributeNames.member.1", "All"),
            ],
        )
        .await;
    assert_eq!(
        health.status, 200,
        "case {case:?}: DescribeEnvironmentHealth must answer 200, got {} with body {}",
        health.status, health.body
    );
    let health_state = health.value("Status").unwrap_or_default().to_string();
    assert_eq!(
        health_state,
        eb::state::STATUS_READY,
        "case {case:?}: expected {:?} at the first health read, got {health_state:?} in body {}",
        eb::state::STATUS_READY,
        health.body
    );
    let health_status = health.value("HealthStatus").unwrap_or_default().to_string();
    assert!(
        RUNNING_HEALTH.contains(&health_status.as_str()),
        "case {case:?}: expected a health status in {RUNNING_HEALTH:?} at the first health read, \
         got {health_status:?} in body {}",
        health.body
    );
}

/// The physical id the stack gave the resource it declared under `logical_id`.
fn physical_id(resources: &Answer, case: &str, logical_id: &str) -> String {
    resources
        .elements_at("StackResources/member")
        .into_iter()
        .find(|resource| resource.value("LogicalResourceId") == Some(logical_id))
        .and_then(|resource| resource.value("PhysicalResourceId").map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the stack must name its {logical_id}, got {}",
                resources.body
            )
        })
}
