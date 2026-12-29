// SPDX-License-Identifier: CC0-1.0

//! A selector WIDENED on a logging trail after a run of publications the trail logged nothing
//! for: the next publication onto the bus the widened set added is delivered.
//!
//! RULE: the selectors that decide a data event are the ones the trail carries when THAT call
//! is served, and nothing a call leaves behind changes what a later one is decided by — so a
//! set widened after any number of publications no selector admitted decides the publications
//! that follow it.
//!
//! WHAT THIS SUITE ADDS over `data_event_selector_replacement` and
//! `data_event_selectors_read_per_call`, which both drive one publication per set: the
//! publications the trail logs NOTHING for come FIRST and come in a RUN, which is what a client
//! polling for the absence of a record does, and the widening happens after them. A delivery
//! path that works only for the first call it serves, or one a run of undelivered records
//! leaves unable to deliver the next one, passes both of those suites and fails here.

use std::io::Read;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::emulator::{cloudtrail_bucket_policy, TARGET_PREFIX};

/// The Region every call below is signed for, which is the Region the trail is homed in.
const REGION: &str = "us-east-1";

/// EventBridge's `X-Amz-Target` prefix and its `sigv4Name`.
const EVENTS_TARGET_PREFIX: &str = "AWSEvents";
const EVENTS_SIGNING_NAME: &str = "events";

/// The `eventCategory` a publication is one of, the type an event bus is named by, and the
/// `eventSource` EventBridge stamps on its own records.
const DATA_CATEGORY: &str = "Data";
const EVENT_BUS_TYPE: &str = "AWS::Events::EventBus";
const EVENTS_EVENT_SOURCE: &str = "events.amazonaws.com";

/// The operation a publication is recorded as.
const PUT_EVENTS: &str = "PutEvents";

/// The member a log file's document holds its records in, and the segments of its key.
const RECORDS_MEMBER: &str = "Records";
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";

/// The bucket the trail delivers into, and the two buses the publications name.
const LOG_BUCKET: &str = "widened-bus-selector-logs";
const SELECTED_BUS: &str = "widened-bus-selector-selected";
const ADDED_BUS: &str = "widened-bus-selector-added";

/// The three members an entry must carry for EventBridge to accept it.
const EVENT_SOURCE_NAME: &str = "com.example.orders";
const EVENT_DETAIL_TYPE: &str = "order placed";
const EVENT_DETAIL: &str = r#"{"orderId":"A-1"}"#;

/// How many publications onto the bus the selector OMITS are made before the widening: a run
/// rather than one call, because that is what a client polling for the absence of a record
/// does, and the defect this suite pins is a delivery that stops working after the calls
/// before it.
const UNLOGGED_PUBLICATIONS: usize = 12;

/// CloudTrail, EventBridge and the object store over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here; the credential scope still names the Region.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudtrail_cloudtrail_20131101::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// One `X-Amz-Target` RPC call signed for `signing_name` — its status and parsed body.
    async fn rpc(&self, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("x-amz-target", target)
            .header("content-type", "application/x-amz-json-1.1")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/{signing_name}\
                     /aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One CloudTrail call that has to be served.
    async fn cloudtrail(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .rpc("cloudtrail", &format!("{TARGET_PREFIX}{operation}"), body)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CloudTrail {operation}, got {status} with \
             {answered}"
        );
        answered
    }

    /// One EventBridge call that has to be served.
    async fn events(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, answered) = self
            .rpc(
                EVENTS_SIGNING_NAME,
                &format!("{EVENTS_TARGET_PREFIX}.{operation}"),
                body,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from EventBridge {operation}, got {status} with \
             {answered}"
        );
        answered
    }

    /// The Amazon S3 client, over the same in-process callback the delivery uses.
    fn s3(&self) -> aws_sdk_s3::Client {
        service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// Create the log bucket and attach the policy that lets CloudTrail deliver into it.
    async fn log_bucket(&self, bucket: &str) {
        self.s3()
            .create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("creating {bucket} must succeed, got {error:?}"));
        self.s3()
            .put_bucket_policy()
            .bucket(bucket)
            .policy(cloudtrail_bucket_policy(bucket))
            .send()
            .await
            .unwrap_or_else(|error| panic!("policying {bucket} must succeed, got {error:?}"));
    }

    /// Create one custom event bus and answer the ARN EventBridge minted for it.
    async fn event_bus(&self, name: &str) -> String {
        self.events("setup", "CreateEventBus", &json!({"Name": name})).await["EventBusArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateEventBus({name:?}) answers an EventBusArn"))
            .to_string()
    }

    /// Apply `selectors` to the trail and read them back, which is what a client does to
    /// confirm the configuration it asked for is the one the trail now carries.
    async fn apply_selectors(&self, case: &str, trail_arn: &str, selectors: &Value) {
        self.cloudtrail(
            case,
            "PutEventSelectors",
            &json!({"TrailName": trail_arn, "AdvancedEventSelectors": selectors}),
        )
        .await;
        let read = self
            .cloudtrail(case, "GetEventSelectors", &json!({"TrailName": trail_arn}))
            .await;
        assert_eq!(
            read.get("AdvancedEventSelectors"),
            Some(selectors),
            "case {case:?}: expected the applied selectors read back verbatim, got {read}"
        );
    }

    /// Publish one event onto `bus`, as a client sending one entry does.
    async fn publish_onto(&self, case: &str, bus: &str) {
        self.events(case, PUT_EVENTS, &json!({"Entries": [entry(bus)]}))
            .await;
    }

    /// Publish ONE call carrying one entry per bus `buses` names, which is one data event per
    /// bus the call reached.
    async fn publish_batch(&self, case: &str, buses: &[&str]) {
        let entries: Vec<Value> = buses.iter().map(|bus| entry(bus)).collect();
        let answered = self
            .events(case, PUT_EVENTS, &json!({"Entries": entries}))
            .await;
        assert_eq!(
            answered.get("FailedEntryCount"),
            Some(&json!(0)),
            "case {case:?}: every entry of the batch must be ingested, got {answered}"
        );
    }

    /// Every object key the log bucket holds under `prefix`, as Amazon S3 lists them.
    async fn keys_under(&self, prefix: &str) -> Vec<String> {
        let listed = self
            .s3()
            .list_objects_v2()
            .bucket(LOG_BUCKET)
            .prefix(prefix)
            .send()
            .await
            .unwrap_or_else(|error| panic!("listing {prefix} must succeed, got {error:?}"));
        let mut keys: Vec<String> = listed
            .contents()
            .iter()
            .filter_map(|object| object.key().map(str::to_string))
            .collect();
        keys.sort();
        keys
    }

    /// The records one delivered log file holds, read through `GetObject` and gunzipped.
    async fn records(&self, key: &str) -> Vec<Value> {
        let object = self
            .s3()
            .get_object()
            .bucket(LOG_BUCKET)
            .key(key)
            .send()
            .await
            .unwrap_or_else(|error| panic!("reading {key} must succeed, got {error:?}"));
        let body = object
            .body
            .collect()
            .await
            .unwrap_or_else(|error| panic!("reading {key}'s body must succeed, got {error:?}"))
            .into_bytes();
        let mut document = String::new();
        flate2::read::GzDecoder::new(body.as_ref())
            .read_to_string(&mut document)
            .unwrap_or_else(|error| panic!("{key} must be a gzip stream, got {error}"));
        let parsed: Value = serde_json::from_str(&document)
            .unwrap_or_else(|error| panic!("{key} must gunzip to JSON, got {error}"));
        parsed
            .get(RECORDS_MEMBER)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("{key} must hold {RECORDS_MEMBER}, got {parsed}"))
    }

    /// Every publication record the trail delivered under `prefix`.
    async fn delivered_publications(&self, prefix: &str) -> Vec<Value> {
        let mut delivered = Vec::new();
        for key in self.keys_under(prefix).await {
            delivered.extend(self.records(&key).await);
        }
        delivered.retain(|record| record["eventName"] == json!(PUT_EVENTS));
        delivered
    }

    /// The buses the publications delivered under `prefix` were about, one entry per record,
    /// sorted — so an assertion states WHICH records arrived and HOW MANY of each.
    async fn delivered_buses(&self, prefix: &str) -> Vec<String> {
        let mut buses: Vec<String> = self
            .delivered_publications(prefix)
            .await
            .iter()
            .flat_map(buses_named_by)
            .collect();
        buses.sort();
        buses
    }
}

/// The account every trail, bucket, bus and record below belongs to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The trail's whole delivery area under the key prefix it was created with.
fn delivery_prefix(key_prefix: &str) -> String {
    format!(
        "{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/",
        account()
    )
}

/// One field selector stating `Equals` over `values`.
fn equals(field: &str, values: &[&str]) -> Value {
    json!({"Field": field, "Equals": values})
}

/// A data-event selector over the event-bus resource type, narrowed to the buses `bus_arns`
/// names.
fn bus_selector(bus_arns: &[&str]) -> Value {
    json!([{
        "Name": "named buses only",
        "FieldSelectors": [
            equals("eventCategory", &[DATA_CATEGORY]),
            equals("resources.type", &[EVENT_BUS_TYPE]),
            equals("resources.ARN", bus_arns),
        ],
    }])
}

/// One `PutEvents` entry onto `bus`.
fn entry(bus: &str) -> Value {
    json!({
        "Source": EVENT_SOURCE_NAME,
        "DetailType": EVENT_DETAIL_TYPE,
        "Detail": EVENT_DETAIL,
        "EventBusName": bus,
    })
}

/// The buses a record names, by the ARN of each resource it carries of the event-bus type.
fn buses_named_by(record: &Value) -> Vec<String> {
    record["resources"]
        .as_array()
        .map(|resources| {
            resources
                .iter()
                .filter(|resource| resource["type"] == json!(EVENT_BUS_TYPE))
                .filter_map(|resource| resource["ARN"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The buses `expected` names, sorted the way [`Emulator::delivered_buses`] answers.
fn sorted(expected: &[&str]) -> Vec<String> {
    let mut expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
    expected.sort();
    expected
}

/// The whole delivery area of a trail created with NO key prefix, which is where a trail that
/// carries none delivers: the bucket's own root.
fn root_delivery_prefix() -> String {
    format!(
        "{LOG_FILE_ROOT_SEGMENT}/{}/{LOG_FILE_SERVICE_SEGMENT}/",
        account()
    )
}

/// RULE: a trail's delivery is made WHILE the call that caused it is being served, so the
/// FIRST read a client makes after that call's response observes the log file — before a
/// selector is widened and after it alike; and the records a trail's bucket holds for a bus it
/// does not name are none, so an absence read at such a moment is the selector withholding the
/// record rather than a write that has not landed yet.
///
/// WHAT THIS ADDS over the suite above, which waits on the condition with a generous deadline:
/// the WHEN. Every read below is a SINGLE look taken straight after the response, with no
/// polling anywhere, so a delivery that only arrived on a later look fails it — and the trail
/// carries no `S3KeyPrefix`, so its files land under the bucket's own root.
#[tokio::test]
async fn the_first_read_after_a_publication_observes_its_log_file() {
    let emulator = Emulator::new();
    emulator.log_bucket(LOG_BUCKET).await;
    let selected = emulator.event_bus(SELECTED_BUS).await;
    let added = emulator.event_bus(ADDED_BUS).await;
    let case = "a trail delivering a publication onto the one bus its selector names";
    let prefix = root_delivery_prefix();

    let created = emulator
        .cloudtrail(
            case,
            "CreateTrail",
            &json!({
                "Name": "prompt-bus-delivery-trail",
                "S3BucketName": LOG_BUCKET,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        )
        .await;
    let trail_arn = created["TrailARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateTrail answers a TrailARN, got {created}"))
        .to_string();
    emulator
        .apply_selectors(case, &trail_arn, &bus_selector(&[&selected]))
        .await;
    emulator
        .cloudtrail(case, "StartLogging", &json!({"Name": trail_arn}))
        .await;

    // ONE call carrying an entry for each bus, and ONE read straight after its response: the
    // bus the selector names is already there, and the bus it omits is nowhere.
    emulator.publish_batch(case, &[SELECTED_BUS, ADDED_BUS]).await;
    let delivered = emulator.delivered_buses(&prefix).await;
    assert_eq!(
        delivered,
        sorted(&[&selected]),
        "case {case:?}: expected the publication onto the named bus to be in the bucket on the \
         first read, got {delivered:?}"
    );
    // A trail that has delivered says so, at the instant of the object the bucket holds.
    let status = emulator
        .cloudtrail(case, "GetTrailStatus", &json!({"Name": trail_arn}))
        .await;
    assert!(
        status.get("LatestDeliveryTime").is_some(),
        "case {case:?}: expected a LatestDeliveryTime once the trail has delivered, got {status}"
    );

    // The selector now names both buses; the next publication onto the bus it added is in the
    // bucket on the first read after that call, too.
    let case = "a publication onto the bus a widened selector added";
    emulator
        .apply_selectors(case, &trail_arn, &bus_selector(&[&selected, &added]))
        .await;
    emulator.publish_onto(case, ADDED_BUS).await;
    let delivered = emulator.delivered_buses(&prefix).await;
    assert_eq!(
        delivered,
        sorted(&[&selected, &added]),
        "case {case:?}: expected the publication onto the newly named bus to be in the bucket \
         on the first read, got {delivered:?}"
    );

    // Each record carries what a publication's data event reports, and every file it arrived
    // in sits under the documented layout for a trail that carries no key prefix.
    for record in emulator.delivered_publications(&prefix).await {
        for (member, want) in [
            ("eventSource", json!(EVENTS_EVENT_SOURCE)),
            ("eventCategory", json!(DATA_CATEGORY)),
            ("managementEvent", json!(false)),
            ("recipientAccountId", json!(account())),
        ] {
            assert_eq!(
                record.get(member),
                Some(&want),
                "case {case:?}: expected {member} == {want} on the delivered record, got {record}"
            );
        }
    }
    for key in emulator.keys_under(&prefix).await {
        assert!(
            key.starts_with(&prefix) && key.ends_with(".json.gz"),
            "case {case:?}: expected the file under {prefix:?}, got {key:?}"
        );
    }
}

/// RULE: a set widened while the trail is logging decides every publication after it, whatever
/// the calls before it were — so the publications onto a bus no selector named deliver nothing
/// and leave the next publication onto a bus the widened set names delivered in full.
#[tokio::test]
async fn a_widened_selector_decides_the_publications_that_follow_a_run_of_unlogged_ones() {
    let emulator = Emulator::new();
    emulator.log_bucket(LOG_BUCKET).await;
    let selected = emulator.event_bus(SELECTED_BUS).await;
    let added = emulator.event_bus(ADDED_BUS).await;
    let case = "a selector widened after a run of publications it admitted none of";
    let key_prefix = "widened-after-a-run";
    let prefix = delivery_prefix(key_prefix);

    let created = emulator
        .cloudtrail(
            case,
            "CreateTrail",
            &json!({
                "Name": "widened-after-a-run-trail",
                "S3BucketName": LOG_BUCKET,
                "S3KeyPrefix": key_prefix,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        )
        .await;
    let trail_arn = created["TrailARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateTrail answers a TrailARN, got {created}"))
        .to_string();
    emulator
        .apply_selectors(case, &trail_arn, &bus_selector(&[&selected]))
        .await;
    emulator
        .cloudtrail(case, "StartLogging", &json!({"Name": trail_arn}))
        .await;
    let status = emulator
        .cloudtrail(case, "GetTrailStatus", &json!({"Name": trail_arn}))
        .await;
    assert_eq!(
        status.get("IsLogging"),
        Some(&json!(true)),
        "case {case:?}: expected the trail to report itself logging, got {status}"
    );

    // Before the widening: the bus the selector names is logged on EVERY call, and the bus it
    // omits on none — however many calls are made, and whether a call names one bus or both.
    emulator.publish_batch(case, &[SELECTED_BUS, ADDED_BUS]).await;
    for _ in 0..UNLOGGED_PUBLICATIONS {
        emulator.publish_onto(case, ADDED_BUS).await;
    }
    emulator.publish_batch(case, &[SELECTED_BUS, ADDED_BUS]).await;
    let delivered = emulator.delivered_buses(&prefix).await;
    assert_eq!(
        delivered,
        sorted(&[&selected, &selected]),
        "case {case:?}: before the widening every call onto the bus the selector names is \
         logged and no call onto the bus it omits is, got {delivered:?}"
    );
    // What a consumer of the trail has read by now, in the one order Amazon S3 lists keys in.
    let read_so_far = emulator.keys_under(&prefix).await;

    // The set now names BOTH buses, on the very trail that is already logging.
    emulator
        .apply_selectors(case, &trail_arn, &bus_selector(&[&selected, &added]))
        .await;

    // Every publication after it is decided by it: the bus the widening added, the bus the set
    // already named, and one call that reaches both — which is one record per bus it reached.
    // The bus the widening added is published onto BOTH ways a request may address it, by name
    // and by ARN, since the record names the one bus the event reached either way.
    emulator.publish_onto(case, ADDED_BUS).await;
    emulator.publish_onto(case, &added).await;
    emulator.publish_onto(case, SELECTED_BUS).await;
    emulator.publish_batch(case, &[SELECTED_BUS, ADDED_BUS]).await;
    let delivered = emulator.delivered_buses(&prefix).await;
    assert_eq!(
        delivered,
        sorted(&[
            &selected, &selected, &selected, &selected, &added, &added, &added
        ]),
        "case {case:?}: after the widening the trail logs the publications onto both buses, got \
         {delivered:?}"
    );

    // And every file delivered after the widening sorts AFTER every file the consumer had
    // already read, so a reader that walks the trail's prefix in key order — resuming after the
    // last key it read — reaches the new ones rather than stepping over them.
    let read_now = emulator.keys_under(&prefix).await;
    assert!(
        read_now.starts_with(&read_so_far),
        "case {case:?}: expected the files delivered after the widening to sort after the \
         {} already read, got {read_now:?} over {read_so_far:?}",
        read_so_far.len()
    );
    assert_eq!(
        read_now.len(),
        read_so_far.len() + 5,
        "case {case:?}: expected one more file per record the widened set admits, got \
         {read_now:?}"
    );

    // Each record carries what a publication's data event reports: the serving service, the
    // category, that it is no management event, and the account it was served for.
    for record in emulator.delivered_publications(&prefix).await {
        for (member, want) in [
            ("eventSource", json!(EVENTS_EVENT_SOURCE)),
            ("eventCategory", json!(DATA_CATEGORY)),
            ("managementEvent", json!(false)),
            ("recipientAccountId", json!(account())),
        ] {
            assert_eq!(
                record.get(member),
                Some(&want),
                "case {case:?}: expected {member} == {want} on the delivered record, got {record}"
            );
        }
    }
}
