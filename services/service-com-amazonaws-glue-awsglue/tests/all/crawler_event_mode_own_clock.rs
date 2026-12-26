// SPDX-License-Identifier: CC0-1.0

//! What an EVENT-MODE crawl comes to rest BY: the clock the crawl itself put on the crawler, with
//! nothing nudging it and nothing outside the service making it happen.
//!
//! RULE: a crawl of a crawler whose `RecrawlPolicy$RecrawlBehavior` is `CRAWL_EVENT_MODE` leaves
//! the crawler in the state with a run in it and is OWED its way back: once the span the crawl
//! recorded has passed, a read of the crawler reports it in `READY` with that crawl's
//! `LastCrawlInfo$Status` `SUCCEEDED` — no further start, no stop and no write to the store is
//! needed to get there. The same crawl receives and DELETES every message waiting on each Amazon S3
//! target's `EventQueueArn`, whether a body names an object change or nothing at all, so the event
//! queue is left with nothing waiting and nothing in flight; it publishes nothing to the
//! `DlqEventQueueArn` queue beside it, which is left holding nothing; and the folders the readable
//! notifications named are the slices of the data it describes.
//!
//! Sources: `S3Target$EventQueueArn` ("a valid Amazon SQS ARN"), `S3Target$DlqEventQueueArn` ("a
//! valid Amazon dead-letter SQS ARN"), `RecrawlPolicy$RecrawlBehavior` `CRAWL_EVENT_MODE`
//! ("crawling only the changes identified by Amazon S3 events"), `CrawlerState`
//! (`READY | RUNNING | STOPPING`) and `LastCrawlStatus` (`SUCCEEDED | CANCELLED | FAILED`) — the
//! runtime itself is recorded behaviour, which this suite drives rather than quotes.
//!
//! This suite differs from the event-mode suites beside it
//! ([`crate::crawler_event_mode_dead_letter_queue`],
//! [`crate::crawler_event_mode_incremental_crawl`]) in the two axes those cannot reach:
//!
//! * the crawl's owed finish is NOT moved through the store here. Every other suite pulls the due
//!   instant into the past ([`crate::crawler_runs::set_due_instant`]) so its transitions are
//!   deterministic, which cannot tell a crawl that comes to rest on its own clock from one that
//!   comes to rest only because a test wrote to the store. Here the crawl's own recorded instant
//!   is what the crawler's state is polled for.
//! * the readable notifications are published by the BUCKET's own `NotificationConfiguration` —
//!   the object store really delivers them to the queue that configuration names — rather than
//!   queued by the test, so what the crawl consumes is an Amazon S3 event notification of this
//!   emulator's own making.
//!
//! Nothing here waits for a span or asserts on elapsed time: each stage polls for the CONDITION
//! the rule states ([`poll_until`]) under a deadline far above what it takes, so the suite reports
//! the same thing on a loaded host as on an idle one.

use std::time::{Duration, Instant};

use aws_sdk_sqs::types::QueueAttributeName;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_event_mode_incremental_crawl::{
    emulator_with_s3_and_sqs, event_mode_policies, given_queue, pending_messages, sqs_client,
    INCLUDE_PATH, TABLE_A_DATA,
};
use crate::crawler_runs::{given_crawler_over, given_database, stage, DATABASE};
use crate::wire::{ok, s3_client};

/// The crawler this suite starts.
const CRAWLER: &str = "own-clock-event-mode-crawler";

/// The bucket whose data it crawls, and whose own notification configuration publishes the changes.
const BUCKET: &str = "own-clock-event-mode-lake";

/// The table the include path's data is catalogued as: the objects sit directly under the
/// partition folders of the include path, so the include path is the dataset.
const TABLE: &str = "data";

/// The partition the first (full listing) crawl finds.
const FIRST_PARTITION: &str = "2024-01-01";

/// The event class the bucket's notification configuration subscribes to: `s3:ObjectCreated:*`
/// covers every way an object is created.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The principal the event queue's policy admits the publication from, and the call it admits —
/// what `PutBucketNotificationConfiguration` validates a queue destination against.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
/// See [`S3_PRINCIPAL`].
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// `VisibilityTimeout` of the event queue, and the `maxReceiveCount` of the `RedrivePolicy` that
/// names the dead-letter queue: the shape the recorded flow configures, so a message the crawl did
/// NOT delete would be redriven to the dead-letter queue by the next delivery of it.
const VISIBILITY_TIMEOUT: &str = "5";
/// See [`VISIBILITY_TIMEOUT`].
const MAX_RECEIVE_COUNT: u32 = 1;

/// How long a stage polls for the condition it waits on, and how often it looks.
///
/// Generous on purpose: the condition is a state this service reports, never an elapsed time, so
/// the deadline is far above the span a crawl is owed and the suite cannot be decided by how fast
/// the host runs.
const POLL_DEADLINE: Duration = Duration::from_secs(120);
/// See [`POLL_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long the dead-letter probe LONG-POLLS for a message to appear on it, which is the shape a
/// client asserting a queue stays empty uses (`ReceiveMessage$WaitTimeSeconds`, "the duration for
/// which the call waits for a message to arrive in the queue before returning").
///
/// The absence itself is asserted on that queue's own reported depth beside this probe, which is
/// state rather than timing; the window only adds that a long poll hands nothing over either.
const DEAD_LETTER_POLL_SECONDS: i32 = 1;

/// How many unreadable bodies the batch row queues beside the change the bucket publishes: more,
/// with that change, than the most one `ReceiveMessage` serves ("valid values: 1 to 10",
/// `ReceiveMessageRequest$MaxNumberOfMessages`), so the drain takes several receives.
const UNREADABLE_BODIES_PER_BATCH: usize = 12;

/// What one row puts on the event queue before it crawls.
#[derive(Debug, Clone, Copy)]
enum Waiting {
    /// Nothing at all: the queue is empty when the crawl consumes it.
    Nothing,
    /// A new object, announced by the BUCKET's own notification configuration.
    AnObjectChange(&'static str),
    /// A body the crawl can read no object change out of, queued by the client.
    AnUnreadableBody,
    /// Both: the bucket's own announcement of a new object, with an unreadable body beside it.
    BothOfThem(&'static str),
    /// MORE messages than one `ReceiveMessage` serves ("valid values: 1 to 10",
    /// `ReceiveMessageRequest$MaxNumberOfMessages`), with the bucket's own announcement of a new
    /// object among them — the shape that makes the crawl's drain take several receives rather
    /// than one.
    ABatchOfThem(&'static str),
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// What is waiting on the event queue when the row's crawl runs.
    waiting: Waiting,
    /// The partition values the table holds after that crawl, in value order.
    partitions: &'static [&'static str],
}

/// The rows: what is waiting on the event queue is what the rule generalises over — nothing, a
/// change the object store itself published, a body nothing can be read out of, and both at once —
/// and each row's crawl has to come to rest the same way.
const ROWS: &[Row] = &[
    Row {
        case: "nothing waiting on the event queue",
        waiting: Waiting::Nothing,
        partitions: &[FIRST_PARTITION],
    },
    Row {
        case: "one object change the bucket's own notification configuration published",
        waiting: Waiting::AnObjectChange("2024-01-02"),
        partitions: &[FIRST_PARTITION, "2024-01-02"],
    },
    Row {
        case: "a body no object change can be read out of",
        waiting: Waiting::AnUnreadableBody,
        partitions: &[FIRST_PARTITION, "2024-01-02"],
    },
    Row {
        case: "a published object change beside an unreadable body",
        waiting: Waiting::BothOfThem("2024-01-03"),
        partitions: &[FIRST_PARTITION, "2024-01-02", "2024-01-03"],
    },
    Row {
        case: "more messages than one receive serves, with a published change among them",
        waiting: Waiting::ABatchOfThem("2024-01-04"),
        partitions: &[FIRST_PARTITION, "2024-01-02", "2024-01-03", "2024-01-04"],
    },
];

/// The key, relative to the bucket, of the object one partition's data sits in.
fn object_key(partition: &str) -> String {
    format!("{INCLUDE_PATH}dt={partition}/data.csv")
}

/// Poll `look` until it answers `true`, or the deadline passes — the CONDITION, never a span.
///
/// Answers whether the condition held, so a caller reports what it last saw together with the case
/// it was in rather than panicking here.
async fn poll_until<F, Fut>(mut look: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        if look().await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `Crawler` structure `GetCrawler` reports.
async fn crawler_of(router: &MultiServiceRouter) -> Value {
    let body = ok(router, "GetCrawler", &json!({ "Name": CRAWLER })).await;
    body.get("Crawler")
        .cloned()
        .unwrap_or_else(|| panic!("GetCrawler must report a Crawler, got {body}"))
}

/// Whether a read of the crawler reports it back in the state with no run in it.
async fn is_ready(router: &MultiServiceRouter) -> bool {
    crawler_of(router)
        .await
        .get("State")
        .and_then(Value::as_str)
        == Some("READY")
}

/// The id of the crawl a read of the crawler reports — `LastCrawlInfo$MessagePrefix`, which names
/// the crawl its `LastCrawl` belongs to — or `None` for a crawler no crawl has finished on yet.
async fn last_crawl_id(router: &MultiServiceRouter) -> Option<String> {
    crawler_of(router)
        .await
        .pointer("/LastCrawl/MessagePrefix")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Start the crawl and wait for the crawler to be back where a crawl leaves it — polling the
/// crawler's OWN reported state, with nothing moving the instant the crawl recorded.
async fn crawl_and_settle(router: &MultiServiceRouter, case: &str) {
    // WHICH crawl the read below has to be about: `LastCrawlInfo$MessagePrefix` names the crawl
    // the report belongs to, so a crawler that is already `READY` carrying the PREVIOUS crawl
    // cannot satisfy the wait.
    let before = last_crawl_id(router).await;
    let before = before.as_deref();
    let started = ok(router, "StartCrawler", &json!({ "Name": CRAWLER })).await;
    assert_eq!(
        started,
        json!({}),
        "case {case:?}: StartCrawler reports no member of its own, got {started}"
    );
    let settled = poll_until(|| async move {
        is_ready(router).await && last_crawl_id(router).await.as_deref() != before
    })
    .await;
    let crawler = crawler_of(router).await;
    assert!(
        settled,
        "case {case:?}: expected the crawl to come to rest on its own clock, the crawler reports \
         {crawler}"
    );
    assert_eq!(
        crawler.pointer("/LastCrawl/Status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the finished crawl to report SUCCEEDED, got {crawler}"
    );
}

/// Assert the queue at `url` holds nothing: nothing waiting and nothing in flight, polled for
/// because what a crawl took off a queue is reported by the queue's own bookkeeping.
async fn assert_queue_holds_nothing(
    client: &aws_sdk_sqs::Client,
    case: &str,
    what: &str,
    url: &str,
) {
    let emptied = poll_until(|| async move {
        pending_messages(client, url).await == ("0".to_string(), "0".to_string())
    })
    .await;
    let (waiting, in_flight) = pending_messages(client, url).await;
    assert!(
        emptied,
        "case {case:?}: expected the {what} to hold nothing, it reports {waiting} waiting and \
         {in_flight} in flight"
    );
}

/// Assert the dead-letter queue holds nothing AND hands nothing over to a long poll of it.
async fn assert_dead_letter_empty(client: &aws_sdk_sqs::Client, case: &str, url: &str) {
    assert_queue_holds_nothing(client, case, "dead-letter queue", url).await;
    let bodies: Vec<String> = client
        .receive_message()
        .queue_url(url)
        .max_number_of_messages(1)
        .wait_time_seconds(DEAD_LETTER_POLL_SECONDS)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the dead-letter queue must serve a receive, got {error:?}")
        })
        .messages
        .unwrap_or_default()
        .into_iter()
        .filter_map(|message| message.body)
        .collect();
    assert!(
        bodies.is_empty(),
        "case {case:?}: expected the dead-letter queue to serve nothing, it served {bodies:?}"
    );
}

/// The partition values the crawl's table holds, each as its single partition-key value, in value
/// order so the comparison is about membership.
async fn partitions_of(router: &MultiServiceRouter) -> Vec<String> {
    let body = ok(
        router,
        "GetPartitions",
        &json!({ "DatabaseName": DATABASE, "TableName": TABLE }),
    )
    .await;
    let mut values: Vec<String> = body
        .get("Partitions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("GetPartitions must report a Partitions list, got {body}"))
        .iter()
        .filter_map(|partition| {
            partition
                .get("Values")
                .and_then(Value::as_array)?
                .first()?
                .as_str()
                .map(str::to_string)
        })
        .collect();
    values.sort();
    values
}

/// Put the object one partition's data sits in, through the object store's own `PutObject` — which
/// is what makes the bucket publish the change to the queue its notification configuration names.
async fn put_object(router: &MultiServiceRouter, case: &str, partition: &str) {
    s3_client(router)
        .put_object()
        .bucket(BUCKET)
        .key(object_key(partition))
        .body(aws_sdk_s3::primitives::ByteStream::from(
            TABLE_A_DATA.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the object of {partition} must be stored, got {error:?}")
        });
}

/// Queue a body the crawl can read no object change out of — the shape the recorded flow sends.
async fn queue_unreadable_body(client: &aws_sdk_sqs::Client, case: &str, url: &str) {
    client
        .send_message()
        .queue_url(url)
        .message_body(json!({ "not_an_s3_event": true, "marker": "own-clock-probe" }).to_string())
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the unreadable body must be queued, got {error:?}")
        });
}

/// How many messages are waiting on the queue at `url`.
async fn waiting_on(client: &aws_sdk_sqs::Client, url: &str) -> usize {
    pending_messages(client, url)
        .await
        .0
        .parse::<usize>()
        .unwrap_or_default()
}

/// RULE: an event-mode crawl comes to rest on the clock the crawl itself recorded — the crawler
/// back in `READY` with that crawl `SUCCEEDED`, with nothing moving the owed instant — and it
/// drains the event queue its target names whatever is waiting on it, leaves the dead-letter queue
/// holding nothing, and catalogues the folders the readable notifications named.
#[tokio::test]
async fn an_event_mode_crawl_settles_on_its_own_clock_and_drains_its_event_queue() {
    let (router, _engine) = emulator_with_s3_and_sqs();
    let queues = sqs_client(&router);
    let (dead_letter_url, dead_letter_arn) = given_queue(&router, "own-clock-dead-letters").await;
    let (queue_url, queue_arn) = given_queue(&router, "own-clock-events").await;
    // The queue as the recorded flow configures it: a short visibility timeout, a redrive policy
    // onto the dead-letter queue, and the grant the object store's own publication needs.
    queues
        .set_queue_attributes()
        .queue_url(&queue_url)
        .attributes(QueueAttributeName::VisibilityTimeout, VISIBILITY_TIMEOUT)
        .attributes(
            QueueAttributeName::RedrivePolicy,
            json!({
                "deadLetterTargetArn": dead_letter_arn,
                "maxReceiveCount": MAX_RECEIVE_COUNT,
            })
            .to_string(),
        )
        .attributes(
            QueueAttributeName::Policy,
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": S3_PRINCIPAL },
                    "Action": SEND_MESSAGE,
                    "Resource": queue_arn,
                }],
            })
            .to_string(),
        )
        .send()
        .await
        .expect("the event queue must take the attributes the recorded flow sets");

    stage(
        &router,
        BUCKET,
        &[(&object_key(FIRST_PARTITION), TABLE_A_DATA)],
    )
    .await;
    s3_client(&router)
        .put_bucket_notification_configuration()
        .bucket(BUCKET)
        .notification_configuration(
            aws_sdk_s3::types::NotificationConfiguration::builder()
                .queue_configurations(
                    aws_sdk_s3::types::QueueConfiguration::builder()
                        .queue_arn(&queue_arn)
                        .events(aws_sdk_s3::types::Event::from(OBJECT_CREATED))
                        .build()
                        .expect("the queue configuration names a destination and an event"),
                )
                .build(),
        )
        .send()
        .await
        .expect("the bucket must take the notification configuration");

    given_database(&router, DATABASE).await;
    given_crawler_over(
        &router,
        CRAWLER,
        json!([{
            "Path": format!("s3://{BUCKET}/{INCLUDE_PATH}"),
            "EventQueueArn": queue_arn,
            "DlqEventQueueArn": dead_letter_arn,
        }]),
        event_mode_policies(),
    )
    .await;

    // The FIRST crawl of such a crawler lists its whole target, and comes to rest the same way.
    let first = "the first crawl of the crawler";
    crawl_and_settle(&router, first).await;
    assert_queue_holds_nothing(&queues, first, "event queue", &queue_url).await;
    assert_dead_letter_empty(&queues, first, &dead_letter_url).await;
    let found = partitions_of(&router).await;
    assert_eq!(
        found,
        vec![FIRST_PARTITION.to_string()],
        "case {first:?}: expected the full listing to catalogue the partition its data holds, got \
         {found:?}"
    );

    for row in ROWS {
        let case = row.case;
        // What this row leaves waiting on the event queue. A change the BUCKET announces is
        // published by the object store after the write that produced it was answered, so the
        // depth it reaches is polled for rather than read once.
        let published = match row.waiting {
            Waiting::Nothing => 0,
            Waiting::AnObjectChange(partition) => {
                put_object(&router, case, partition).await;
                1
            }
            Waiting::AnUnreadableBody => {
                queue_unreadable_body(&queues, case, &queue_url).await;
                1
            }
            Waiting::BothOfThem(partition) => {
                put_object(&router, case, partition).await;
                queue_unreadable_body(&queues, case, &queue_url).await;
                2
            }
            Waiting::ABatchOfThem(partition) => {
                put_object(&router, case, partition).await;
                for _ in 0..UNREADABLE_BODIES_PER_BATCH {
                    queue_unreadable_body(&queues, case, &queue_url).await;
                }
                UNREADABLE_BODIES_PER_BATCH + 1
            }
        };
        if published > 0 {
            // References, so the poll's closure may be called again: a client and a url are
            // borrowed by each look rather than moved into the first one.
            let client = &queues;
            let url = queue_url.as_str();
            let queued =
                poll_until(|| async move { waiting_on(client, url).await >= published }).await;
            let waiting = waiting_on(&queues, &queue_url).await;
            assert!(
                queued,
                "case {case:?}: expected {published} message(s) waiting on the event queue before \
                 the crawl, it reports {waiting}"
            );
        }

        crawl_and_settle(&router, case).await;
        assert_queue_holds_nothing(&queues, case, "event queue", &queue_url).await;
        assert_dead_letter_empty(&queues, case, &dead_letter_url).await;
        let expected: Vec<String> = row
            .partitions
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let actual = partitions_of(&router).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the table to hold {expected:?}, got {actual:?}"
        );
    }
}
