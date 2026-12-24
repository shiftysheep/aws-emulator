// SPDX-License-Identifier: CC0-1.0

//! What becomes of a task the worker application REFUSES, driven end to end over
//! the service's awsQuery surface with Amazon SQS and object storage mounted
//! beside it.
//!
//! RULE: the daemon of a worker environment offers a task to the application as
//! often as the daemon's own retry bound allows — `aws:elasticbeanstalk:sqsd` /
//! `MaxRetries`, "the number of times Elastic Beanstalk attempts to send the
//! message to the web application", which is the `maxReceiveCount` of the work
//! queue's redrive policy — releasing it after each refusal so Amazon SQS offers
//! it again, and after that many deliveries Amazon SQS moves it, and only it, to
//! the dead-letter queue that policy names. A task the application acknowledges is
//! delivered once and deleted, so the work queue then counts nothing in any of its
//! three approximate series and hands nothing over.
//!
//! The table's rows differ along what the rule generalises over: how many
//! deliveries the configuration allows — the published minimum of `MaxRetries`
//! (read off the option's own description, so a row cannot disagree with the range
//! `DescribeConfigurationOptions` reports) and two values above it — and along the
//! `ErrorVisibilityTimeout` the release states, none at all and a span the task
//! really waits out between deliveries.
//!
//! Nothing here is observed from the inside: the tasks are SENT through Amazon SQS,
//! every delivery the application was handed is read back off the queue the
//! application itself relays it to with the AWS SDK its own runtime supplies, and
//! where each task ended up is read from Amazon SQS. Every wait is for a
//! CONDITION, looked for again until a generous deadline passes.
//!
//! The environment, the application and the readers are the ones the daemon suite
//! beside this file drives its own rules with ([`crate::worker_tier_daemon`]), so
//! neither suite keeps a second copy of them.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Emulator, TEST_REGION};
use crate::worker_tier_daemon::{
    approximate_counts, created_queue, deployed_worker, launch, reported_queues, taken, DEADLINE,
    HTTP_PATH, LOOK_AGAIN, MIME_TYPE, PROPERTY_QUEUE, PROPERTY_REGION, SQSD, VERSION,
};
use crate::worker_tier_queues::{sqs, worker_solution_stack};

/// The published description of the sqsd option `option_name`, which is where the
/// bound one row is stated against comes from.
fn published_option(option_name: &str) -> &'static eb::state::ConfigurationOption {
    eb::state::WORKER_TIER_CONFIGURATION_OPTIONS
        .iter()
        .find(|option| option.key() == (SQSD, option_name))
        .unwrap_or_else(|| panic!("the catalog publishes {option_name} of {SQSD}"))
}

/// One row of the redrive table: an environment whose daemon allows `max_retries`
/// deliveries of a task and waits `error_visibility_timeout` seconds between them.
struct Redrive {
    case: &'static str,
    environment: &'static str,
    relay_queue: &'static str,
    max_retries: i32,
    error_visibility_timeout: i32,
}

/// The counts a queue holding nothing reports, in the order
/// [`approximate_counts`] hands them back: available, delayed, in flight.
fn nothing_counted() -> (String, String, String) {
    ("0".to_string(), "0".to_string(), "0".to_string())
}

/// The bodies `queue_url` delivers once it delivers anything, taken off it;
/// empty once the deadline has passed with none.
async fn delivered(emulator: &Emulator, case: &str, queue_url: &str) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let bodies = taken(emulator, case, queue_url).await;
        if !bodies.is_empty() || Instant::now() >= deadline {
            return bodies;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until `queue_url` counts nothing in any of its three approximate
/// series, and answer the counts it last reported.
async fn drained(emulator: &Emulator, case: &str, queue_url: &str) -> (String, String, String) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let counted = approximate_counts(emulator, case, queue_url).await;
        if counted == nothing_counted() || Instant::now() >= deadline {
            return counted;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Every delivery the application relayed to `relay_queue`, looked for until there
/// are at least `at_least` of them or the deadline passes.
async fn relayed_deliveries(
    emulator: &Emulator,
    case: &str,
    relay_queue: &str,
    at_least: usize,
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    let mut relayed: Vec<Value> = Vec::new();
    while relayed.len() < at_least && Instant::now() < deadline {
        for body in taken(emulator, case, relay_queue).await {
            if let Ok(document) = serde_json::from_str::<Value>(&body) {
                relayed.push(document);
            }
        }
        if relayed.len() < at_least {
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
    relayed
}

/// The deliveries of each body the application was handed, as the receive count
/// each of them carried, in the order the counts run.
fn deliveries_by_body(relayed: &[Value]) -> BTreeMap<String, Vec<u32>> {
    let mut deliveries: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for delivery in relayed {
        let body = delivery["body"].as_str().unwrap_or_default().to_string();
        let count = delivery["receiveCount"]
            .as_str()
            .and_then(|count| count.parse::<u32>().ok())
            .unwrap_or_default();
        deliveries.entry(body).or_default().push(count);
    }
    for counts in deliveries.values_mut() {
        counts.sort_unstable();
    }
    deliveries
}

/// The `maxReceiveCount` the work queue `queue_url` carries, as Amazon SQS reports
/// its redrive policy.
async fn max_receive_count(emulator: &Emulator, case: &str, queue_url: &str) -> String {
    let attributes = sqs(
        emulator,
        "GetQueueAttributes",
        &json!({"QueueUrl": queue_url, "AttributeNames": ["RedrivePolicy"]}),
        case,
    )
    .await;
    let policy: Value = attributes["Attributes"]["RedrivePolicy"]
        .as_str()
        .and_then(|policy| serde_json::from_str(policy).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the work queue carries a redrive policy, got {attributes:?}")
        });
    policy["maxReceiveCount"].to_string().trim_matches('"').to_string()
}

/// RULE: a refused task is offered again until it has had every delivery
/// `MaxRetries` allows and is then redriven to the dead-letter queue — and only it,
/// the acknowledged task beside it being delivered once and deleted. See the
/// module documentation.
#[tokio::test]
async fn a_refused_task_is_redriven_once_it_has_had_every_delivery_max_retries_allows() {
    let fixture = "a worker environment with an autogenerated queue";
    let emulator = Emulator::with_object_storage_and_queues();
    deployed_worker(&emulator, fixture).await;
    let solution_stack = worker_solution_stack(&emulator);

    // "Valid values: 1 to 100" — the fewest deliveries the option admits, read off
    // the published description rather than stated here a second time.
    let minimum = published_option("MaxRetries")
        .min_value
        .expect("MaxRetries publishes a minimum");
    let rows: &[Redrive] = &[
        Redrive {
            case: "the fewest deliveries the option admits",
            environment: "redrive-minimum-env",
            relay_queue: "worker-redrive-minimum-relay",
            max_retries: minimum,
            error_visibility_timeout: 0,
        },
        Redrive {
            case: "two deliveries, waited out between them",
            environment: "redrive-twice-env",
            relay_queue: "worker-redrive-twice-relay",
            max_retries: 2,
            // The span the refused task waits before it is offered again, which
            // is also the option's own published default.
            error_visibility_timeout: 2,
        },
        Redrive {
            case: "three deliveries",
            environment: "redrive-thrice-env",
            relay_queue: "worker-redrive-thrice-relay",
            max_retries: 3,
            error_visibility_timeout: 0,
        },
    ];

    // Every environment is launched before any of them is waited for, so the
    // launches settle beside one another rather than one after the next.
    let mut relays: Vec<String> = Vec::new();
    for row in rows {
        let relay = created_queue(&emulator, row.case, row.relay_queue).await;
        let launched = launch(
            &emulator,
            &solution_stack,
            row.environment,
            Some(VERSION),
            &[
                (SQSD, "HttpPath", HTTP_PATH),
                (SQSD, "MimeType", MIME_TYPE),
                (SQSD, "MaxRetries", &row.max_retries.to_string()),
                (
                    SQSD,
                    "ErrorVisibilityTimeout",
                    &row.error_visibility_timeout.to_string(),
                ),
                (
                    eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                    PROPERTY_QUEUE,
                    &relay,
                ),
                (
                    eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                    PROPERTY_REGION,
                    TEST_REGION,
                ),
            ],
        )
        .await;
        assert_eq!(
            launched.status, 200,
            "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
            row.case, launched.status, launched.body
        );
        relays.push(relay);
    }

    for (row, relay) in rows.iter().zip(&relays) {
        let case = row.case;
        // The daemon runs on the instances the launch provisioned, so the
        // environment is waited into the status its launch settles in.
        wait_for_status(&emulator, case, row.environment, eb::state::STATUS_READY).await;
        let queues = reported_queues(&emulator, row.environment, case).await;
        let work_queue = queues
            .get(eb::state::QUEUE_ROLE_WORKER)
            .unwrap_or_else(|| panic!("case {case:?}: expected a WorkerQueue, got {queues:?}"))
            .clone();
        let dead_letter = queues
            .get(eb::state::QUEUE_ROLE_WORKER_DEAD_LETTER)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a WorkerDeadLetterQueue, got {queues:?}")
            })
            .clone();
        // The premise the whole rule rests on: how many deliveries the daemon
        // allows is the `maxReceiveCount` Amazon SQS holds for the work queue.
        let counted_by_sqs = max_receive_count(&emulator, case, &work_queue).await;
        assert_eq!(
            counted_by_sqs,
            row.max_retries.to_string(),
            "case {case:?}: expected maxReceiveCount {}, got {counted_by_sqs:?}",
            row.max_retries
        );

        // The application acknowledges a body that asks it to and refuses one
        // that does not, so the two tasks sent here part ways on the daemon's
        // answer alone.
        let acknowledged = format!("carry out: {case}");
        let refused = format!("refuse: {case}");
        for body in [&acknowledged, &refused] {
            sqs(
                &emulator,
                "SendMessage",
                &json!({"QueueUrl": work_queue, "MessageBody": body}),
                case,
            )
            .await;
        }

        // The refused task is carried to the dead-letter queue, and it is the
        // only task that reaches it.
        let dead_lettered = delivered(&emulator, case, &dead_letter).await;
        assert_eq!(
            dead_lettered,
            vec![refused.clone()],
            "case {case:?}: expected the refused task alone in the dead-letter queue, got \
             {dead_lettered:?}"
        );

        // With the acknowledged task deleted and the refused one moved, the work
        // queue counts nothing in any of its three series and hands nothing over.
        let counted = drained(&emulator, case, &work_queue).await;
        assert_eq!(
            counted,
            nothing_counted(),
            "case {case:?}: expected the work queue to count nothing, got (available, delayed, \
             in flight) {counted:?}"
        );
        let left = taken(&emulator, case, &work_queue).await;
        assert!(
            left.is_empty(),
            "case {case:?}: the drained work queue must hand nothing over, got {left:?}"
        );

        // Nothing more can be delivered once the work queue holds nothing, so
        // what the relay queue holds now is every delivery the application was
        // handed: the acknowledged task once, and the refused one as often as the
        // configuration allows, counted from its first delivery.
        let allowed = usize::try_from(row.max_retries).expect("a positive retry bound");
        let relayed = relayed_deliveries(&emulator, case, relay, allowed + 1).await;
        for delivery in &relayed {
            for (member, value) in [
                ("path", HTTP_PATH),
                ("method", "POST"),
                ("contentType", MIME_TYPE),
                ("userAgent", eb::state::SQSD_USER_AGENT),
            ] {
                let actual = delivery[member].as_str();
                assert_eq!(
                    actual,
                    Some(value),
                    "case {case:?}: expected {member} {value:?} in what the daemon posted, got \
                     {delivery:?}"
                );
            }
        }
        let deliveries = deliveries_by_body(&relayed);
        let expected_refusals: Vec<u32> = (1..=allowed as u32).collect();
        assert_eq!(
            deliveries.get(&refused),
            Some(&expected_refusals),
            "case {case:?}: expected the refused task delivered {allowed} times, got \
             {deliveries:?}"
        );
        assert_eq!(
            deliveries.get(&acknowledged),
            Some(&vec![1]),
            "case {case:?}: expected the acknowledged task delivered once, got {deliveries:?}"
        );
    }
}
