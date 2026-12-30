// SPDX-License-Identifier: CC0-1.0

//! The estate a stack declares comes up whether or not the client asks CloudFormation about
//! the stack again.
//!
//! RULE: the resources a stack declares are created in the services that OWN them by the
//! operation that accepted the stack, and the clock settles them — so a client that creates the
//! stack and then watches only Elastic Beanstalk sees the application, the version built from
//! the source bundle and the environment appear and the environment reach `Ready`, with no
//! further read of CloudFormation. Progress a client has to ASK for is not progress: a waiter
//! that polls the owning service, an orchestrator that watches the estate rather than the
//! stack, and a client whose stack read fails once all have to find the estate coming up
//! anyway.
//!
//! This is the half [`crate::declared_estate_settles_on_a_client_poll_cadence`] cannot read: a
//! client polling the stack drives anything that only a stack read would drive, so only a
//! client that NEVER reads the stack can tell the two apart. The estate, the archive and the
//! terminal-status readings are that suite's and
//! [`crate::declared_estate_deploy_settles`]'s, so the three cannot disagree about what is
//! being deployed.
//!
//! Four services are mounted on one engine for it
//! ([`Emulator::with_every_service_and_orchestration`]): CloudFormation makes the calls, Amazon
//! S3 holds the source bundle, IAM holds the identities and this service launches the
//! environment. Every wait is a poll for the CONDITION under a generous deadline; nothing
//! asserts on elapsed time.

use crate::declared_estate_deploy_settles::{CLOUDFORMATION, CLOUDFORMATION_API_VERSION};
use crate::declared_estate_settles_on_a_client_poll_cadence::{
    estate_bundle, single_instance_template,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// One row: what the client watches while the estate comes up.
struct Watcher {
    case: &'static str,
    /// The names this row's own records take, so both rows share one store.
    slug: &'static str,
    /// Whether the client reads the STACK at all while it waits. The row that does is the
    /// control: it reads the same estate the same way, so a difference between the two rows is
    /// the stack read being load-bearing and nothing else.
    reads_the_stack: bool,
}

/// The rows the rule is driven over.
const WATCHERS: &[Watcher] = &[
    Watcher {
        case: "a client that watches only Elastic Beanstalk",
        slug: "unread",
        reads_the_stack: false,
    },
    Watcher {
        case: "a client that also reads the stack",
        slug: "read",
        reads_the_stack: true,
    },
];

/// RULE: the estate comes up for both watchers.
#[tokio::test]
async fn a_declared_estate_comes_up_without_a_further_stack_read() {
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
    let solution_stack = solution_stack_of("Node.js");

    for watcher in WATCHERS {
        watched(&emulator, watcher, &bucket, &solution_stack).await;
    }
}

/// Deploy one row's estate and watch it come up the way that row's client does.
async fn watched(emulator: &Emulator, watcher: &Watcher, bucket: &str, solution_stack: &str) {
    let case = watcher.case;
    let stack = format!("unread-estate-{}", watcher.slug);
    let application = format!("unread-estate-{}-app", watcher.slug);
    let key = format!("unread-estate-{}/bundle.zip", watcher.slug);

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

    // From here on this row's client watches what it watches. The environment is read off the
    // LIVE set of the application the stack created, which is how a client that holds no stack
    // report at all addresses the estate.
    let started = std::time::Instant::now();
    let mut listed = String::new();
    let mut deployed = Vec::new();
    let mut settled = false;
    while started.elapsed() < STATUS_DEADLINE {
        if watcher.reads_the_stack {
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
        }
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
        settled =
            environments.values_at("Environments/member/Status") == vec![eb::state::STATUS_READY];
        deployed = environments
            .values_at("Environments/member/VersionLabel")
            .into_iter()
            .map(str::to_string)
            .collect();
        listed = environments.body;
        if settled {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        settled,
        "case {case:?}: the application the stack declared must run exactly one environment \
         reporting {:?}, got body {listed}",
        eb::state::STATUS_READY
    );

    // ...and it deploys the version the stack built from the uploaded bundle, read off the
    // member that reports it.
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
    let built = versions.values_at("ApplicationVersions/member/VersionLabel");
    assert_eq!(
        built.len(),
        1,
        "case {case:?}: the application must hold exactly the version the stack created, got \
         body {}",
        versions.body
    );
    assert_eq!(
        deployed,
        vec![built[0].to_string()],
        "case {case:?}: the settled environment must report the version the stack built, got \
         body {listed}"
    );
}
