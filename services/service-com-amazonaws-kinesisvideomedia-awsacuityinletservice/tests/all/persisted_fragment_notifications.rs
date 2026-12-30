// SPDX-License-Identifier: CC0-1.0

//! The NOTIFICATION a persisted fragment owes the destination its stream's
//! `NotificationConfiguration` names, driven end to end with the Kinesis Video Streams
//! control plane and Amazon SNS mounted beside this ingest plane on ONE engine — the shape
//! `core/router/src/lib.rs` mounts them in — so each notification is asserted where a
//! consumer really sees it: on the topic the configuration named.
//!
//! THE RULE UNDER TEST: a stream whose stored `NotificationConfiguration` is `ENABLED` and
//! whose `DestinationConfig.Uri` names an Amazon SNS topic has every fragment it PERSISTS
//! announced on that topic — one notification per persisted fragment, naming the stream's
//! `StreamArn`, that fragment's own number and its two instants — while a stream that holds
//! no configuration, holds a `DISABLED` one, or had its configuration deleted again
//! announces nothing. Grounded in the member the control plane stores: "[u]se this API to
//! configure Amazon Simple Notification Service (Amazon SNS) notifications for when
//! fragments become available in a stream[; i]f this parameter is null, the configuration
//! will be deleted from the stream", whose `Status` "indicates if a notification
//! configuration is enabled or disabled"
//! (`smithy_query(query="shape", shape="NotificationConfiguration")`).
//!
//! The table spans what the rule generalises over: the configuration's `Status`, whether
//! the stream carries one at all, whether it was written and then deleted again, and how
//! many Clusters one session persists. The recorded chain — a stream created at zero
//! retention, whose configuration write is refused until the retention is raised, then
//! producing one single-fragment session — is the last test.
//!
//! Nothing here waits on the wall clock: a notification is published before the ingest
//! session is answered, so the deliveries are read straight after the `POST /putMedia` that
//! owed them, and the one span the suite does wait on (a stream reaching `ACTIVE`) is
//! waited for by looking again until the status holds.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as control_plane;
use service_com_amazonaws_kinesisvideomedia_awsacuityinletservice as media;
use service_com_amazonaws_sns_amazonsimplenotificationservice as sns;

use crate::put_media_ingest::{cluster, ingest_headers, Container};

/// The Region every request in this suite is signed for, and the Region the topic lives in.
const REGION: &str = "us-east-1";

/// The address every request in this suite arrives on.
const HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The producer start timestamp every `RELATIVE` session in this suite declares: a whole
/// second well in the past, as a producer's own capture instants are.
const PRODUCER_START_MILLIS: u64 = 1_761_000_000_000;

/// The frames every submitted Cluster carries.
const FRAMES_PER_CLUSTER: usize = 2;

/// The milliseconds between the frames of one Cluster.
const FRAME_SPACING_MILLIS: i16 = 30;

/// How far apart the Clusters of one session are captured, in milliseconds.
const CLUSTER_SPACING_MILLIS: u64 = 1_000;

/// How long the suite keeps looking for a status the clock owes — far longer than any span
/// this emulator uses, so a loaded host slows the test down rather than failing it.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long it waits between two looks.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// The control plane, this ingest plane and Amazon SNS on one engine.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(control_plane::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(media::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(sns::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// The in-process callback into this same emulator — the seam the ingest plane
    /// publishes a notification through, so the suite's setup reaches Amazon SNS exactly
    /// the way the handler does.
    fn callback(&self) -> EmbeddedEmulator {
        EmbeddedEmulator::from_router(self.router.clone())
    }

    /// The SigV4 credential scope every request carries: its service field is the routing
    /// key the Kinesis Video services share.
    fn authorization() -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261124/{REGION}/kinesisvideo/\
             aws4_request, SignedHeaders=host, Signature=0000"
        )
    }

    /// POST one restJson1 call to the control plane.
    async fn call(&self, path: &str, body: &Value) -> http::Response<Bytes> {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{HOST}{path}"))
            .header("host", HOST)
            .header("content-type", "application/json")
            .header("authorization", Self::authorization())
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        self.router.dispatch(request).await
    }

    /// POST one ingest session: the headers a producer sends and the container as its body.
    async fn put_media(
        &self,
        headers: &[(&'static str, String)],
        body: Vec<u8>,
    ) -> http::Response<Bytes> {
        let mut request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{HOST}/putMedia"))
            .header("host", HOST)
            .header("authorization", Self::authorization());
        for (name, value) in headers {
            request = request.header(*name, value.clone());
        }
        self.router
            .dispatch(
                request
                    .body(Bytes::from(body))
                    .expect("a well-formed request"),
            )
            .await
    }

    /// Create `name` with `retention` hours of data retention, wait until the control plane
    /// reports it `ACTIVE`, and answer the `StreamARN` it minted.
    async fn create_stream(&self, case: &str, name: &str, retention: i64) -> String {
        let response = self
            .call(
                "/createStream",
                &json!({
                    "StreamName": name,
                    "MediaType": "video/h264",
                    "DataRetentionInHours": retention,
                }),
            )
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: CreateStream({name}) expected HTTP 200, got {} {}",
            status(&response),
            text(&response)
        );
        let arn = json(&response)["StreamARN"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateStream({name}) answered no StreamARN"))
            .to_string();
        self.await_active(case, name).await;
        arn
    }

    /// Wait until the control plane reports `name` as `ACTIVE`, as a client does before
    /// writing a configuration onto it ("CreateStream is an asynchronous operation").
    ///
    /// Waits for the CONDITION, not for a span: it looks again until the status holds,
    /// under a deadline far longer than the transition needs.
    async fn await_active(&self, case: &str, name: &str) {
        let deadline = std::time::Instant::now() + DEADLINE;
        let mut last = String::new();
        while std::time::Instant::now() < deadline {
            last = self.described(case, name).await["Status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if last == "ACTIVE" {
                return;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
        panic!("case {case:?}: {name} never reached ACTIVE, last read {last:?}");
    }

    /// The `StreamInfo` the control plane reports for `name`.
    async fn described(&self, case: &str, name: &str) -> Value {
        let response = self
            .call("/describeStream", &json!({ "StreamName": name }))
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: DescribeStream({name}) expected HTTP 200, got {} {}",
            status(&response),
            text(&response)
        );
        json(&response)["StreamInfo"].clone()
    }

    /// Write `configuration` onto `name` — a request carrying no structure DELETES the
    /// stored one — and answer what the control plane said.
    async fn update_notification_configuration(
        &self,
        name: &str,
        configuration: Option<Value>,
    ) -> http::Response<Bytes> {
        let mut body = serde_json::Map::new();
        body.insert("StreamName".to_string(), Value::from(name));
        if let Some(configuration) = configuration {
            body.insert("NotificationConfiguration".to_string(), configuration);
        }
        self.call(
            "/updateNotificationConfiguration",
            &Value::Object(body),
        )
        .await
    }

    /// The topic `name`, with one subscription on it so a publish onto it is observable:
    /// Amazon SNS "delivers the message to each endpoint that is subscribed to the topic",
    /// and a topic with no subscription holds no delivery to read back. Answers its ARN.
    async fn given_subscribed_topic(&self, case: &str, name: &str) -> String {
        let topics = ::service_common::sns_client::sns_client(&self.callback(), REGION);
        let created = topics
            .create_topic()
            .name(name)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: CreateTopic({name}) failed: {error:?}"));
        let topic_arn = created
            .topic_arn()
            .unwrap_or_else(|| panic!("case {case:?}: CreateTopic({name}) answered no TopicArn"))
            .to_string();
        topics
            .subscribe()
            .topic_arn(&topic_arn)
            .protocol("sqs")
            .endpoint(format!(
                "arn:aws:sqs:{REGION}:{}:{name}-inbox",
                ::engine::emulator_account_id()
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: Subscribe({name}) failed: {error:?}"));
        topic_arn
    }

    /// Every message Amazon SNS delivered, as `(topic ARN, the message parsed)`, in the
    /// order it delivered them.
    fn delivered(&self, case: &str) -> Vec<(String, Value)> {
        let state = self
            .engine
            .state::<sns::ComAmazonawsSnsAmazonsimplenotificationserviceState>();
        let store = state.lock();
        store
            .delivered
            .values()
            .flatten()
            .map(|published| {
                let parsed =
                    serde_json::from_str::<Value>(&published.message).unwrap_or_else(|error| {
                        panic!(
                            "case {case:?}: a published notification is not JSON ({error}): {:?}",
                            published.message
                        )
                    });
                (published.topic_arn.clone(), parsed)
            })
            .collect()
    }
}

fn status(response: &http::Response<Bytes>) -> u16 {
    response.status().as_u16()
}

fn text(response: &http::Response<Bytes>) -> String {
    String::from_utf8_lossy(response.body()).to_string()
}

fn json(response: &http::Response<Bytes>) -> Value {
    serde_json::from_slice(response.body()).unwrap_or(Value::Null)
}

/// The error code an answer's envelope names.
fn error_code(response: &http::Response<Bytes>) -> String {
    response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The fragment numbers the `PERSISTED` acknowledgements of one ingest answer carry, in
/// order — what the producer itself was told the session persisted.
fn persisted_fragment_numbers(case: &str, response: &http::Response<Bytes>) -> Vec<String> {
    text(response)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str::<Value>(line).unwrap_or_else(|error| {
                panic!("case {case:?}: an acknowledgement is not JSON ({error}): {line:?}")
            })
        })
        .filter(|ack| ack["EventType"].as_str() == Some("PERSISTED"))
        .map(|ack| ack["FragmentNumber"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// An `ENABLED`/`DISABLED` configuration delivering to `topic_arn`.
fn configuration(status: &str, topic_arn: &str) -> Value {
    json!({ "Status": status, "DestinationConfig": { "Uri": topic_arn } })
}

/// The container one session submits: `clusters` Clusters, [`CLUSTER_SPACING_MILLIS`]
/// apart.
fn container(clusters: usize) -> Container {
    Container::of(
        (0..clusters)
            .map(|index| {
                cluster(
                    index as u64 * CLUSTER_SPACING_MILLIS,
                    FRAMES_PER_CLUSTER,
                    FRAME_SPACING_MILLIS,
                    0x61 + index as u8,
                )
            })
            .collect(),
    )
}

/// One row of the table: what the stream's configuration is, and what its session owes.
struct Row {
    case: &'static str,
    /// The `Status` the configuration is written with, or `None` for a stream left
    /// unconfigured.
    status: Option<&'static str>,
    /// Whether the configuration is then DELETED again, by a request carrying no
    /// structure.
    cleared: bool,
    /// How many Clusters the session submits, each of which is persisted as one fragment.
    clusters: usize,
    /// How many notifications the topic must have received afterwards.
    expected: usize,
}

/// RULE: every fragment a stream persists is announced on the destination its `ENABLED`
/// notification configuration names, and a stream that holds no such configuration
/// announces nothing.
#[tokio::test]
async fn a_stream_announces_its_persisted_fragments_on_its_configured_destination() {
    let rows: Vec<Row> = vec![
        Row {
            case: "enabled, one fragment",
            status: Some("ENABLED"),
            cleared: false,
            clusters: 1,
            expected: 1,
        },
        Row {
            case: "enabled, three fragments",
            status: Some("ENABLED"),
            cleared: false,
            clusters: 3,
            expected: 3,
        },
        Row {
            case: "disabled",
            status: Some("DISABLED"),
            cleared: false,
            clusters: 2,
            expected: 0,
        },
        Row {
            case: "no configuration at all",
            status: None,
            cleared: false,
            clusters: 2,
            expected: 0,
        },
        Row {
            case: "enabled and then deleted again",
            status: Some("ENABLED"),
            cleared: true,
            clusters: 2,
            expected: 0,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let harness = Harness::new();
        let name = format!("notified-stream-{index}");
        let topic_arn = harness
            .given_subscribed_topic(case, &format!("fragments-{index}"))
            .await;
        let arn = harness.create_stream(case, &name, 1).await;

        if let Some(status_value) = row.status {
            let written = harness
                .update_notification_configuration(
                    &name,
                    Some(configuration(status_value, &topic_arn)),
                )
                .await;
            assert_eq!(
                status(&written),
                200,
                "case {case:?}: UpdateNotificationConfiguration expected HTTP 200, got {} {}",
                status(&written),
                text(&written)
            );
        }
        if row.cleared {
            let cleared = harness.update_notification_configuration(&name, None).await;
            assert_eq!(
                status(&cleared),
                200,
                "case {case:?}: the clearing UpdateNotificationConfiguration expected HTTP \
                 200, got {} {}",
                status(&cleared),
                text(&cleared)
            );
        }

        let response = harness
            .put_media(
                &ingest_headers(
                    ("x-amzn-stream-name", name.clone()),
                    "RELATIVE",
                    SystemTime::UNIX_EPOCH + Duration::from_millis(PRODUCER_START_MILLIS),
                ),
                container(row.clusters).bytes(),
            )
            .await;
        assert_eq!(
            status(&response),
            200,
            "case {case:?}: PutMedia expected HTTP 200, got {} {}",
            status(&response),
            text(&response)
        );
        let numbers = persisted_fragment_numbers(case, &response);
        assert_eq!(
            numbers.len(),
            row.clusters,
            "case {case:?}: expected {} persisted fragment(s), got {numbers:?}",
            row.clusters
        );

        let delivered = harness.delivered(case);
        assert_eq!(
            delivered.len(),
            row.expected,
            "case {case:?}: expected {} notification(s) on the topic, got {delivered:?}",
            row.expected
        );
        for (position, (delivered_topic, document)) in delivered.iter().enumerate() {
            assert_eq!(
                delivered_topic, &topic_arn,
                "case {case:?}: expected the configured topic, got {delivered_topic:?}"
            );
            assert_eq!(
                document["StreamArn"].as_str(),
                Some(arn.as_str()),
                "case {case:?}: notification {position} must name the stream, got {document:?}"
            );
            assert_eq!(
                document["FragmentNumber"].as_str(),
                Some(numbers[position].as_str()),
                "case {case:?}: notification {position} must name the fragment the producer \
                 was acknowledged, got {document:?}"
            );
            assert_eq!(
                document["NotificationType"].as_str(),
                Some("PERSISTED_FRAGMENT"),
                "case {case:?}: notification {position} must say what it announces, got \
                 {document:?}"
            );
            // The fragment's own capture instant, which the session's RELATIVE timecodes
            // name: the producer start plus this Cluster's offset, in epoch milliseconds.
            let captured_at = PRODUCER_START_MILLIS + position as u64 * CLUSTER_SPACING_MILLIS;
            assert_eq!(
                document["FragmentStartProducerTimestamp"].as_u64(),
                Some(captured_at),
                "case {case:?}: notification {position} must carry the fragment's capture \
                 instant {captured_at}, got {document:?}"
            );
            assert!(
                document["FragmentStartServerTimestamp"]
                    .as_u64()
                    .is_some_and(|server| server >= captured_at),
                "case {case:?}: notification {position} must carry the instant the service \
                 took the fragment, got {document:?}"
            );
        }
    }
}

/// RULE: the chain a consumer builds — a stream created with no retention, whose
/// configuration write is refused until the retention is raised, then configured and
/// produced to — ends with the notification on the topic. The refusal is the control
/// plane's `NoDataRetentionException` ("The Stream data retention in hours is equal to
/// zero"), and a stream that retains nothing persists no fragment to announce.
#[tokio::test]
async fn a_retention_raise_is_what_lets_a_stream_announce_its_fragments() {
    let case = "the configured chain";
    let harness = Harness::new();
    let name = "notified-after-a-retention-raise";
    let topic_arn = harness.given_subscribed_topic(case, "fragments-raised").await;
    let arn = harness.create_stream(case, name, 0).await;

    // A stream at zero retention persists nothing, so there is nothing to notify about.
    let refused = harness
        .update_notification_configuration(name, Some(configuration("ENABLED", &topic_arn)))
        .await;
    assert_eq!(
        status(&refused),
        400,
        "case {case:?}: a zero-retention stream refuses the configuration with HTTP 400, got \
         {} {}",
        status(&refused),
        text(&refused)
    );
    assert_eq!(
        error_code(&refused),
        "NoDataRetentionException",
        "case {case:?}: expected NoDataRetentionException, got {} {}",
        error_code(&refused),
        text(&refused)
    );
    assert!(
        harness.delivered(case).is_empty(),
        "case {case:?}: a refused configuration announces nothing"
    );

    let version = harness.described(case, name).await["Version"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a described stream states its Version"))
        .to_string();
    let raised = harness
        .call(
            "/updateDataRetention",
            &json!({
                "StreamName": name,
                "CurrentVersion": version,
                "Operation": "INCREASE_DATA_RETENTION",
                "DataRetentionChangeInHours": 1,
            }),
        )
        .await;
    assert_eq!(
        status(&raised),
        200,
        "case {case:?}: UpdateDataRetention expected HTTP 200, got {} {}",
        status(&raised),
        text(&raised)
    );
    harness.await_active(case, name).await;

    let written = harness
        .update_notification_configuration(name, Some(configuration("ENABLED", &topic_arn)))
        .await;
    assert_eq!(
        status(&written),
        200,
        "case {case:?}: UpdateNotificationConfiguration expected HTTP 200 once the stream \
         retains data, got {} {}",
        status(&written),
        text(&written)
    );
    // The configuration is reported back before anything is produced: the write is what the
    // announcement is read from.
    let described = harness
        .call(
            "/describeNotificationConfiguration",
            &json!({ "StreamName": name }),
        )
        .await;
    assert_eq!(
        json(&described)["NotificationConfiguration"],
        configuration("ENABLED", &topic_arn),
        "case {case:?}: expected the stored configuration to be reported, got {}",
        text(&described)
    );

    let response = harness
        .put_media(
            &ingest_headers(
                ("x-amzn-stream-name", name.to_string()),
                "RELATIVE",
                SystemTime::UNIX_EPOCH + Duration::from_millis(PRODUCER_START_MILLIS),
            ),
            container(1).bytes(),
        )
        .await;
    assert_eq!(
        status(&response),
        200,
        "case {case:?}: PutMedia expected HTTP 200, got {} {}",
        status(&response),
        text(&response)
    );
    let numbers = persisted_fragment_numbers(case, &response);

    let delivered = harness.delivered(case);
    assert_eq!(
        delivered.len(),
        1,
        "case {case:?}: expected one notification on the topic, got {delivered:?}"
    );
    let (delivered_topic, document) = &delivered[0];
    assert_eq!(
        delivered_topic, &topic_arn,
        "case {case:?}: expected the configured topic, got {delivered_topic:?}"
    );
    assert_eq!(
        document["StreamArn"].as_str(),
        Some(arn.as_str()),
        "case {case:?}: the notification must name the stream, got {document:?}"
    );
    assert_eq!(
        document["FragmentNumber"].as_str(),
        numbers.first().map(String::as_str),
        "case {case:?}: the notification must name the persisted fragment, got {document:?}"
    );
}
