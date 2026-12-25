// SPDX-License-Identifier: CC0-1.0

//! What a consumer READS from a log group includes the records another service's clock had
//! already made DUE.
//!
//! THE RULE: a log group is where the output of work ANOTHER service performs is read from — the
//! line a container Amazon ECS brought up wrote through its `awslogs` driver, a run's own records
//! — and that work falls due to the CLOCK rather than to a call. The client waiting for those
//! records calls THIS service and nothing else: watching the group is the whole point. So every
//! owner the shared engine holds is asked for what its clock has already made due before a read of
//! a group's EVENTS decides what there is to report
//! ([`service_common::due_queue_deliveries`], the register Amazon SQS's own `ReceiveMessage` asks
//! where a consumer reads a queue) — otherwise what a consumer sees would stop wherever the OWNING
//! service's own traffic stopped, and a transition nobody calls that service about again would
//! never be reported at all.
//!
//! The rows span what the rule generalises over: WHICH read of a group's events the consumer
//! waits on (`FilterLogEvents` over the group, `GetLogEvents` over one stream) and whether an
//! owner is recorded at all — the negative row being an engine with none, which must read exactly
//! as it did before any register existed.
//!
//! Nothing here plants an event in the store: the owed record is written by an owner recorded the
//! way a mounted service records its own, over the same in-process hop a real one takes
//! ([`service_common::cloudwatch_logs::delivered_over`]), and asserted where a consumer reads it.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;
use service_common::due_queue_deliveries::{DueQueueDeliveries, OwedDeliveries};

use crate::harness::{messages, Logs, REGION};

/// The owner the hand-over below is recorded under, as a mounted service records its own.
const OWNER: &str = "the owed records of this suite";

/// The group and stream the owed record lands in, and the record itself — distinctive, so no
/// other write could answer for it.
const GROUP: &str = "/owed/records";
const STREAM: &str = "owed/stream";
const OWED_RECORD: &str = "the line the clock already owed this group";

/// An owner that owes ONE record: the first time it is asked it writes that line, and every later
/// ask writes nothing — what an owner driven by its own stored due instants does once the
/// transition it owed has been carried out.
struct OwesOneRecord {
    /// How many times this owner has been ASKED, which is what tells the suite the read asked at
    /// all.
    asked: Arc<AtomicUsize>,
}

impl OwedDeliveries for OwesOneRecord {
    fn hand_over<'a>(
        &'a self,
        callback: &'a smithy_server_runtime::EmbeddedEmulator,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            if self.asked.fetch_add(1, Ordering::SeqCst) > 0 {
                return;
            }
            // The same in-process hop a service delivering into a group takes: CloudWatch Logs'
            // own ingest path over the emulator's transport, through the callback the reader
            // handed over.
            service_common::cloudwatch_logs::delivered_over(
                callback,
                REGION,
                GROUP,
                STREAM,
                &[OWED_RECORD.to_string()],
            )
            .await;
        })
    }
}

/// Record an owner that owes this suite's one record, and answer the counter of asks.
fn given_owner(logs: &Logs) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    DueQueueDeliveries::of(&**logs.engine())
        .expect("the shared engine vends the register")
        .owing(
            OWNER,
            Arc::new(OwesOneRecord {
                asked: Arc::clone(&asked),
            }),
        );
    asked
}

/// RULE: the search over a group's events asks the register, so what it answers carries the record
/// the owner's clock had already made due — the consumer calls nothing else.
#[tokio::test]
async fn a_filter_serves_the_record_the_clock_owed() {
    let case = "an owner that owes this group one record";
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({ "logGroupName": GROUP }))
        .await;
    let asked = given_owner(&logs);

    let page = logs
        .ok("FilterLogEvents", &json!({ "logGroupName": GROUP }))
        .await;
    assert_eq!(
        messages(&page),
        vec![OWED_RECORD.to_string()],
        "case {case:?}: expected the owed record on the read that asked for it, got {page}"
    );
    assert!(
        asked.load(Ordering::SeqCst) >= 1,
        "case {case:?}: expected the read to ask the register, got {} asks",
        asked.load(Ordering::SeqCst)
    );
}

/// RULE: the same holds for the read of ONE stream's events — a consumer that waits on
/// `GetLogEvents` is in the same position as one that waits on a search.
#[tokio::test]
async fn a_stream_read_serves_the_record_the_clock_owed() {
    let case = "an owner that owes one record, read through its stream";
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({ "logGroupName": GROUP }))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({ "logGroupName": GROUP, "logStreamName": STREAM }),
    )
    .await;
    let asked = given_owner(&logs);

    let page = logs
        .ok(
            "GetLogEvents",
            &json!({ "logGroupName": GROUP, "logStreamName": STREAM }),
        )
        .await;
    assert_eq!(
        messages(&page),
        vec![OWED_RECORD.to_string()],
        "case {case:?}: expected the owed record on the read that asked for it, got {page}"
    );
    assert!(
        asked.load(Ordering::SeqCst) >= 1,
        "case {case:?}: expected the read to ask the register, got {} asks",
        asked.load(Ordering::SeqCst)
    );
}

/// RULE: asking the owners adds only what they owe — a second read of the same group, with the one
/// record already written, answers that one record and no more, so a consumer polling a group does
/// not watch it fill.
#[tokio::test]
async fn polling_a_group_does_not_multiply_the_owed_record() {
    let case = "two reads of one owed record";
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({ "logGroupName": GROUP }))
        .await;
    let asked = given_owner(&logs);

    logs.ok("FilterLogEvents", &json!({ "logGroupName": GROUP }))
        .await;
    let second = logs
        .ok("FilterLogEvents", &json!({ "logGroupName": GROUP }))
        .await;
    assert_eq!(
        messages(&second),
        vec![OWED_RECORD.to_string()],
        "case {case:?}: expected the owner to owe nothing further, got {second}"
    );
    assert!(
        asked.load(Ordering::SeqCst) >= 2,
        "case {case:?}: expected every read to ask the register, got {} asks",
        asked.load(Ordering::SeqCst)
    );
}

/// RULE: an engine with no owner recorded is read exactly as it was before any register existed —
/// nothing is materialised and nothing is invented.
#[tokio::test]
async fn a_read_on_an_engine_with_no_owner_answers_from_what_was_written() {
    let case = "no owner recorded";
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({ "logGroupName": GROUP }))
        .await;
    let page = logs
        .ok("FilterLogEvents", &json!({ "logGroupName": GROUP }))
        .await;
    assert!(
        messages(&page).is_empty(),
        "case {case:?}: expected an empty group, got {page}"
    );
}
