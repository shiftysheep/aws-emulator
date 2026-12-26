// SPDX-License-Identifier: CC0-1.0

//! What becomes of a worker environment's queues when the environment is
//! TERMINATED, driven end to end over the service's awsQuery surface with Amazon
//! SQS mounted beside it.
//!
//! RULE: `TerminateEnvironment` "terminates the specified environment", and the
//! Amazon Web Services resources Elastic Beanstalk created for that environment go
//! with it — so the work queue and the dead-letter queue it created for a worker
//! tier stop existing in Amazon SQS once the termination has completed, and a
//! client reading either of them there is answered that the queue does not exist.
//! A queue the environment's configuration NAMED is the CALLER's — "WorkerQueueURL:
//! the URL of the queue … If not specified, Elastic Beanstalk creates the queue" —
//! so it was there before the environment, it is there after it, and nothing of the
//! termination touches it.
//!
//! The rows differ along what the rule generalises over: WHOSE queue the
//! environment read — the pair Elastic Beanstalk generated for a configuration that
//! named none, and the queue a configuration named.
//!
//! Nothing here is observed from the inside: the queues are read from Amazon SQS
//! itself, through the same front door a client reads them through, and every wait
//! is for a CONDITION under a generous deadline.

use std::time::Instant;

use serde_json::json;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Emulator};
use crate::worker_tier_daemon::{
    created_queue, deployed_worker, launch, reported_queues, DEADLINE, LOOK_AGAIN, SQSD,
};
use crate::worker_tier_queues::{sqs, sqs_call, worker_solution_stack};

/// Whether Amazon SQS still holds the queue `queue_url` — read the way a client
/// reads it, by asking that service for the queue's own attributes.
async fn still_held(emulator: &Emulator, queue_url: &str) -> bool {
    let answered = sqs_call(
        emulator,
        "GetQueueAttributes",
        &json!({"QueueUrl": queue_url, "AttributeNames": ["QueueArn"]}),
    )
    .await;
    answered.status == 200
}

/// Look again until Amazon SQS no longer holds `queue_url`, and answer whether it
/// stopped holding it before the deadline passed.
async fn released(emulator: &Emulator, queue_url: &str) -> bool {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if !still_held(emulator, queue_url).await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Terminate `environment` and wait until it reports the terminal status.
async fn terminated(emulator: &Emulator, case: &str, environment: &str) {
    let answered = emulator
        .call("TerminateEnvironment", &[("EnvironmentName", environment)])
        .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected 200 from TerminateEnvironment, got {} and body {}",
        answered.status, answered.body
    );
    wait_for_status(emulator, case, environment, eb::state::STATUS_TERMINATED).await;
}

/// RULE: the queues Elastic Beanstalk created for a worker environment are deleted
/// in Amazon SQS when that environment is terminated, and a queue its configuration
/// named is left where it is. See the module documentation.
#[tokio::test]
async fn a_terminated_worker_environments_own_queues_are_deleted_and_the_callers_is_not() {
    let fixture = "a worker environment of each kind";
    let emulator = Emulator::with_object_storage_and_queues();
    deployed_worker(&emulator, fixture).await;
    let solution_stack = worker_solution_stack(&emulator);
    // The caller's OWN queue: created before any environment reads it, as a client
    // creates the queue it hands a worker tier.
    let callers_queue = created_queue(&emulator, fixture, "worker-release-callers-queue").await;

    // Both environments are launched before either is waited for, so the spans the
    // clock owes them run side by side.
    let generated_case = "a configuration that names no queue";
    let named_case = "a configuration that names the caller's queue";
    for (case, environment, options) in [
        (
            generated_case,
            "release-generated-env",
            Vec::<(&str, &str, &str)>::new(),
        ),
        (
            named_case,
            "release-named-env",
            vec![(SQSD, "WorkerQueueURL", callers_queue.as_str())],
        ),
    ] {
        let launched = launch(&emulator, &solution_stack, environment, None, &options).await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
    }
    for (case, environment) in [
        (generated_case, "release-generated-env"),
        (named_case, "release-named-env"),
    ] {
        wait_for_status(&emulator, case, environment, eb::state::STATUS_READY).await;
    }

    // What each environment READ: the generated pair, and the caller's own queue
    // under the work queue's role.
    let generated = reported_queues(&emulator, "release-generated-env", generated_case).await;
    let work_queue = generated
        .get(eb::state::QUEUE_ROLE_WORKER)
        .unwrap_or_else(|| {
            panic!("case {generated_case:?}: expected a WorkerQueue, got {generated:?}")
        })
        .clone();
    let dead_letter = generated
        .get(eb::state::QUEUE_ROLE_WORKER_DEAD_LETTER)
        .unwrap_or_else(|| {
            panic!("case {generated_case:?}: expected a WorkerDeadLetterQueue, got {generated:?}")
        })
        .clone();
    let named = reported_queues(&emulator, "release-named-env", named_case).await;
    assert_eq!(
        named.get(eb::state::QUEUE_ROLE_WORKER).map(String::as_str),
        Some(callers_queue.as_str()),
        "case {named_case:?}: the environment must read the caller's own queue, got {named:?}"
    );

    // The premise: every one of them is a queue Amazon SQS holds while the
    // environments are running.
    for (case, queue) in [
        (generated_case, &work_queue),
        (generated_case, &dead_letter),
        (named_case, &callers_queue),
    ] {
        assert!(
            still_held(&emulator, queue).await,
            "case {case:?}: Amazon SQS must hold {queue:?} while the environment runs"
        );
    }

    terminated(&emulator, generated_case, "release-generated-env").await;
    terminated(&emulator, named_case, "release-named-env").await;

    // The queues the service created for the environment go with it.
    for queue in [&work_queue, &dead_letter] {
        assert!(
            released(&emulator, queue).await,
            "case {generated_case:?}: Amazon SQS must stop holding {queue:?} once the \
             environment has been terminated"
        );
    }
    // And the caller's own queue is still there, answering for itself.
    assert!(
        still_held(&emulator, &callers_queue).await,
        "case {named_case:?}: the caller's own queue {callers_queue:?} must outlive the \
         environment that read it"
    );
    // It is still a queue a client can USE, not merely one that answers a read.
    sqs(
        &emulator,
        "SendMessage",
        &json!({"QueueUrl": callers_queue, "MessageBody": "a task for nobody"}),
        named_case,
    )
    .await;
}
