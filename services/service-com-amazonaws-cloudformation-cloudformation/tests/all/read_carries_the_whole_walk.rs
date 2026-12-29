// SPDX-License-Identifier: CC0-1.0

//! What ONE read of a stack carries, when the task this service would otherwise carry the
//! deployment with is not there.
//!
//! RULE under test: **a read of a stack in flight materialises EVERY step the clock has already
//! made due at that instant, not the first of them — so the number of reads a client needs to see
//! a deployment reach its terminal status does not grow with the length of the chain the template
//! declares.**
//!
//! Why it matters: how far a deployment has got is never its reader's doing. This service carries a
//! started operation in a task of its own
//! ([`service_com_amazonaws_cloudformation_cloudformation::state::stack_progress`]), but that task
//! is not guaranteed: the service holds a bounded number of them at once, so a call that found none
//! free starts none, and a DETACHED task dies with the runtime the request that started it ran on —
//! which is exactly what a host driving this emulator in process does. A read that carried one step
//! would then leave a client polling on an interval of its own once per link of the chain, so a
//! template whose resources come up one after another would report `CREATE_IN_PROGRESS` for as many
//! of that client's intervals as it has links, and a client with a long interval and a budget of
//! its own would never see the stack settle at all.
//!
//! The rows differ along what the rule generalises over: the LENGTH of the declared chain — one
//! link, three, and more links than the reads this suite allows — since the whole point is that
//! the reads needed do not grow with it. The chain is declared in `AWS::RDS::DBInstance`s, each
//! reading the ENDPOINT the link before it publishes: that is a value the owning service publishes
//! only once it reports the instance ready, so each link really is a step the deployment can take
//! only after the step before it answered.
//!
//! The carrier task is removed the way a host removes it: the create is driven on a runtime of its
//! own, which is then DROPPED, so the detached task the create spawned is cancelled before it has
//! done anything. What is left is a stack in flight and a client that reads it.
//!
//! The ONE bound this suite states tightly is the one it is about — how many READS the deployment
//! needs — and the reads are spaced far wider than every span this emulator gives these
//! transitions, so a loaded host cannot decide the outcome.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, create_stack, member, reported_failures, router_with_engine, xml_text};
use crate::stack_lifecycle::{rds, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// How far apart the reads of the stack are, and how many of them the rule allows.
///
/// The interval is far wider than every span this emulator puts between a stack's statuses and
/// between an instance's, so a read that found the stack still in flight did so because the
/// deployment had not got there and not because it raced the clock. The allowance is the tight
/// bound this suite tests: a client needs one read to find the operation in flight, one for the
/// conclusion the clock owes it once the walk is through, and one of slack — and never one per
/// link.
const READ_INTERVAL: Duration = Duration::from_secs(3);
const READS_ALLOWED: usize = 4;

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "walkadmin";
const MASTER_PASSWORD: &str = "walk-Secret-99";

/// `DBInstance$DBInstanceStatus` — what an instance reports once it is up.
const AVAILABLE: &str = "available";

/// One row: the stack it deploys and how many links its declared chain has.
struct Row {
    case: &'static str,
    stack: &'static str,
    links: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a chain of one link",
        stack: "cfn-read-walk-single",
        links: 1,
    },
    Row {
        case: "a chain of three links",
        stack: "cfn-read-walk-three",
        links: 3,
    },
    Row {
        case: "a chain of more links than the reads allowed",
        stack: "cfn-read-walk-long",
        links: 6,
    },
];

/// The logical id of link `index` of a chain.
fn link_id(index: usize) -> String {
    format!("Link{index}")
}

/// The identifier a deployment of `stack` declares for link `index` of its chain — a DB instance
/// identifier, so letters, digits and single hyphens only.
fn link_name(stack: &str, index: usize) -> String {
    format!("{stack}-link-{index}")
}

/// The template a row deploys: `links` DB instances, each reading the endpoint address the link
/// before it publishes, so each link is a step of the walk the one before it has to answer first.
fn template(row: &Row) -> String {
    let mut resources = Map::new();
    for index in 0..row.links {
        let mut properties = json!({
            "DBInstanceIdentifier": link_name(row.stack, index),
            "Engine": "postgres",
            "DBInstanceClass": "db.t3.micro",
            "AllocatedStorage": "20",
            "MasterUsername": MASTER_USER,
            "MasterUserPassword": MASTER_PASSWORD,
            "BackupRetentionPeriod": 0,
            "PubliclyAccessible": false,
        });
        if index > 0 {
            // A value only the PREVIOUS link publishes, and only once Amazon RDS reports it ready
            // — which is what makes this link a step of its own rather than one the first pass of
            // the walk could already have sent.
            properties["Tags"] = json!([{
                "Key": "Previous",
                "Value": {"Fn::GetAtt": [link_id(index - 1), "Endpoint.Address"]},
            }]);
        }
        resources.insert(
            link_id(index),
            json!({"Type": "AWS::RDS::DBInstance", "Properties": properties}),
        );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a chain of DB instances, one level per link",
        "Resources": Value::Object(resources),
    })
    .to_string()
}

/// A runtime of its own for one leg of a row, so dropping it takes the detached tasks the calls on
/// it spawned with it — which is what a host that drives this emulator in process does.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime")
}

/// RULE: the reads a client needs to see a deployment settle do not grow with the chain the
/// template declares, even with no carrier task of this service's own behind it.
#[test]
fn a_read_carries_every_step_the_clock_has_made_due() {
    for row in ROWS {
        let case = row.case;

        // ---- the create, on a runtime that is then DROPPED: the task this service spawned to
        // carry the operation is cancelled before it has done anything ----
        let starting = runtime();
        let (router, engine): (MultiServiceRouter, Arc<engine::InMemoryEngine>) = starting
            .block_on(async {
                let (router, engine) = router_with_engine();
                let (code, created) = create_stack(&router, row.stack, &template(row), &[]).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: CreateStack must answer 200, got {code} {created}"
                );
                assert!(
                    xml_text(&created, "StackId").is_some_and(|id| !id.is_empty()),
                    "case {case:?}: CreateStack answers the stack's own id, got {created}"
                );
                (router, engine)
            });
        drop(starting);

        // ---- and the client's own reads, on a runtime of its own ----
        let reading = runtime();
        let (reads, described) = reading.block_on(async {
            let mut reads = 0usize;
            loop {
                let (code, body) =
                    call(&router, "DescribeStacks", &[member("StackName", row.stack)]).await;
                reads += 1;
                assert_eq!(
                    code, 200,
                    "case {case:?}: DescribeStacks must be served, got {code} {body}"
                );
                let reported = xml_text(&body, "StackStatus").unwrap_or_default();
                if !reported.ends_with("_IN_PROGRESS") {
                    break (reads, body);
                }
                assert!(
                    reads < READS_ALLOWED,
                    "case {case:?}: expected the deployment to settle within {READS_ALLOWED} \
                     reads of a client that polls it, it is still {reported:?} after {reads}"
                );
                tokio::time::sleep(READ_INTERVAL).await;
            }
        });
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        let failures = reading.block_on(reported_failures(&router, REGION, row.stack));
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deployment to complete within {reads} reads, got \
             {reached:?} with the failures {failures:?}"
        );

        // ...and every link of the chain really is held, and available, in the service that owns
        // it — so what the stack reports is backed by that service's own answer.
        for index in 0..row.links {
            let name = link_name(row.stack, index);
            let (code, instance) = reading.block_on(rds(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", &name)],
            ));
            assert_eq!(
                code, 200,
                "case {case:?}: expected Amazon RDS to hold link {index} of the chain, got {code} \
                 {instance}"
            );
            assert_eq!(
                xml_text(&instance, "DBInstanceStatus").as_deref(),
                Some(AVAILABLE),
                "case {case:?}: expected link {index} to be available once the stack reports it \
                 created, got {instance}"
            );
        }
        drop(engine);
    }
}
