// SPDX-License-Identifier: CC0-1.0

//! WHICH publications a trail logs when its advanced event selector names the event-bus
//! resource type: the ones its `resources.ARN` condition admits, and no others.
//!
//! RULE: a trail delivers a DATA event into its bucket only while one of its advanced event
//! selectors admits the rendered record, and a selector admits a record when EVERY one of its
//! field selectors does ("Contains all selector statements in an advanced event selector",
//! `AdvancedEventSelector$FieldSelectors`; "if the event matches any event selector, the trail
//! processes and logs the event", `PutEventSelectors`). So a selector that pins the `Data`
//! category and the event-bus resource type logs the publications onto the buses its
//! `resources.ARN` condition admits — under whichever of that field's operators the client
//! wrote it — and the publications onto every other bus are delivered nowhere.
//!
//! WHAT THIS SUITE ADDS over `trail_log_file_delivery_of_event_bus_data_events` (which pins
//! what one delivered record says) and over `data_event_selector_replacement` /
//! `data_event_selectors_read_per_call` / `widened_bus_selector_after_unlogged_publications`
//! (which pin WHEN a replaced set takes effect): the OPERATOR the ARN condition is written
//! under. The rows span `Equals` over one bus and over two, `StartsWith` over a prefix only
//! one bus's ARN carries, `NotEquals` excluding a bus, and a selector that states no ARN
//! condition at all — beside the two ways a publication addresses its bus (by name and by
//! ARN). One operator working and another admitting everything, or nothing, passes every
//! suite above and fails here.
//!
//! Three services are mounted on ONE engine, because the behaviour spans them: CloudTrail holds
//! the trail and decides the delivery, EventBridge serves the publications, and the object store
//! is where the log files land. Every call goes over the wire the way a client makes it, and the
//! delivered files are listed and READ through Amazon S3's own API, so a record counts only if
//! the object store answers with it.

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

/// The bucket every trail below delivers into.
const LOG_BUCKET: &str = "event-bus-arn-condition-logs";

/// The two buses the rows publish onto. They share a prefix, so a `StartsWith` condition over
/// a prefix of the FIRST one's ARN is a condition the second one's ARN does not satisfy.
const FIRST_BUS: &str = "arn-condition-alpha";
const SECOND_BUS: &str = "arn-condition-beta";

/// The three members an entry must carry for EventBridge to accept it.
const EVENT_SOURCE_NAME: &str = "com.example.orders";
const EVENT_DETAIL_TYPE: &str = "order placed";
const EVENT_DETAIL: &str = r#"{"orderId":"A-1"}"#;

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
        self.events("setup", "CreateEventBus", &json!({"Name": name}))
            .await["EventBusArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateEventBus({name:?}) answers an EventBusArn"))
            .to_string()
    }

    /// Point a trail at the log bucket under `key_prefix`, apply `selectors`, read them back and
    /// start it logging — the calls a client installs such a configuration with — and answer the
    /// trail's ARN.
    async fn logging_trail(
        &self,
        case: &str,
        trail: &str,
        key_prefix: &str,
        selectors: &Value,
    ) -> String {
        let created = self
            .cloudtrail(
                case,
                "CreateTrail",
                &json!({
                    "Name": trail,
                    "S3BucketName": LOG_BUCKET,
                    "S3KeyPrefix": key_prefix,
                    "IsMultiRegionTrail": false,
                    "IncludeGlobalServiceEvents": false,
                }),
            )
            .await;
        let trail_arn = created["TrailARN"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateTrail answers a TrailARN, got {created}")
            })
            .to_string();
        let applied = self
            .cloudtrail(
                case,
                "PutEventSelectors",
                &json!({"TrailName": trail_arn, "AdvancedEventSelectors": selectors}),
            )
            .await;
        assert_eq!(
            applied.get("AdvancedEventSelectors"),
            Some(selectors),
            "case {case:?}: expected the applied selectors echoed back, got {applied}"
        );
        let read = self
            .cloudtrail(case, "GetEventSelectors", &json!({"TrailName": trail_arn}))
            .await;
        assert_eq!(
            read.get("AdvancedEventSelectors"),
            Some(selectors),
            "case {case:?}: expected the applied selectors read back verbatim, got {read}"
        );
        self.cloudtrail(case, "StartLogging", &json!({"Name": trail_arn}))
            .await;
        let status = self
            .cloudtrail(case, "GetTrailStatus", &json!({"Name": trail_arn}))
            .await;
        assert_eq!(
            status.get("IsLogging"),
            Some(&json!(true)),
            "case {case:?}: expected the trail to report itself logging, got {status}"
        );
        trail_arn
    }

    /// Publish one event onto the bus `addressed` names, as a client sending one entry does.
    async fn publish_onto(&self, case: &str, addressed: &str) {
        let answered = self
            .events(
                case,
                PUT_EVENTS,
                &json!({"Entries": [{
                    "Source": EVENT_SOURCE_NAME,
                    "DetailType": EVENT_DETAIL_TYPE,
                    "Detail": EVENT_DETAIL,
                    "EventBusName": addressed,
                }]}),
            )
            .await;
        assert_eq!(
            answered.get("FailedEntryCount"),
            Some(&json!(0)),
            "case {case:?}: the publication onto {addressed:?} must be ingested, got {answered}"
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

    /// The buses those records were about, one entry per record, sorted — so an assertion states
    /// WHICH records arrived and HOW MANY of each.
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

/// How a row's selector states its condition about `resources.ARN`.
///
/// The operators are the model's own for that field (`AdvancedFieldSelector`: `Equals`,
/// `StartsWith`, `EndsWith`, `NotEquals`, `NotStartsWith`, `NotEndsWith`); a selector that
/// states none narrows by no ARN at all.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ArnCondition {
    /// `Equals` over the first bus's ARN alone.
    EqualsFirst,
    /// `Equals` over both buses' ARNs.
    EqualsBoth,
    /// `StartsWith` over a prefix only the first bus's ARN carries.
    StartsWithFirst,
    /// `NotEquals` over the second bus's ARN.
    NotEqualsSecond,
    /// No condition about the ARN at all, which admits every bus of the type.
    None,
}

/// How a publication addresses the bus it reaches.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Addressed {
    /// By the bus's name, as `PutEventsRequestEntry$EventBusName` takes it.
    ByName,
    /// By the bus's ARN, which the same member also takes.
    ByArn,
}

/// One row: the condition the trail's selector states, the publications made under it, and the
/// records the trail must have delivered.
struct Row {
    case: &'static str,
    condition: ArnCondition,
    /// The buses published onto, by index into the row's bus list, and how each is addressed.
    published: &'static [(usize, Addressed)],
    /// The buses the delivered records must be about, by the same index.
    delivered: &'static [usize],
}

/// RULE: a data-event selector over the event-bus resource type logs the publications onto the
/// buses its `resources.ARN` condition admits — whichever operator states that condition — and
/// the publications onto every other bus reach no trail at all.
#[tokio::test]
async fn an_arn_condition_scopes_a_bus_selector_to_the_buses_it_admits() {
    let emulator = Emulator::new();
    emulator.log_bucket(LOG_BUCKET).await;
    let first = emulator.event_bus(FIRST_BUS).await;
    let second = emulator.event_bus(SECOND_BUS).await;
    let buses = [(FIRST_BUS, first.clone()), (SECOND_BUS, second.clone())];
    // A prefix the FIRST bus's ARN carries and the second one's does not: the two names share
    // their leading characters, so the prefix has to reach past them.
    let first_prefix = first
        .strip_suffix(FIRST_BUS)
        .map(|stem| format!("{stem}{}", &FIRST_BUS[..FIRST_BUS.len() - 1]))
        .unwrap_or_else(|| panic!("setup: the bus ARN ends with the bus name, got {first}"));
    assert!(
        !second.starts_with(&first_prefix),
        "setup: expected a prefix only the first bus carries, got {first_prefix:?} against \
         {second:?}"
    );

    let rows: &[Row] = &[
        Row {
            case: "Equals over the first bus alone",
            condition: ArnCondition::EqualsFirst,
            published: &[(0, Addressed::ByName), (1, Addressed::ByName)],
            delivered: &[0],
        },
        Row {
            case: "Equals over both buses, one addressed by ARN",
            condition: ArnCondition::EqualsBoth,
            published: &[(0, Addressed::ByArn), (1, Addressed::ByName)],
            delivered: &[0, 1],
        },
        Row {
            case: "a prefix only the first bus's ARN carries",
            condition: ArnCondition::StartsWithFirst,
            published: &[(0, Addressed::ByName), (1, Addressed::ByArn)],
            delivered: &[0],
        },
        Row {
            case: "the second bus excluded by NotEquals",
            condition: ArnCondition::NotEqualsSecond,
            published: &[(0, Addressed::ByArn), (1, Addressed::ByArn)],
            delivered: &[0],
        },
        Row {
            case: "no ARN condition at all",
            condition: ArnCondition::None,
            published: &[(0, Addressed::ByName), (1, Addressed::ByArn)],
            delivered: &[0, 1],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // One trail per row, under a key prefix of its own and removed once the row has been
        // read, so what one row delivered is never read as another's.
        let key_prefix = format!("condition-{index}");
        let prefix = delivery_prefix(&key_prefix);
        let mut field_selectors = vec![
            equals("eventCategory", &[DATA_CATEGORY]),
            equals("resources.type", &[EVENT_BUS_TYPE]),
        ];
        match row.condition {
            ArnCondition::EqualsFirst => {
                field_selectors.push(equals("resources.ARN", &[&first]));
            }
            ArnCondition::EqualsBoth => {
                field_selectors.push(equals("resources.ARN", &[&first, &second]));
            }
            ArnCondition::StartsWithFirst => field_selectors.push(json!({
                "Field": "resources.ARN",
                "StartsWith": [first_prefix.clone()],
            })),
            ArnCondition::NotEqualsSecond => field_selectors.push(json!({
                "Field": "resources.ARN",
                "NotEquals": [second.clone()],
            })),
            ArnCondition::None => {}
        }
        let selectors = json!([{
            "Name": "the row's bus selector",
            "FieldSelectors": field_selectors,
        }]);
        let trail_arn = emulator
            .logging_trail(
                row.case,
                &format!("condition-{index}-trail"),
                &key_prefix,
                &selectors,
            )
            .await;

        for (bus, addressed) in row.published {
            let named = match addressed {
                Addressed::ByName => buses[*bus].0.to_string(),
                Addressed::ByArn => buses[*bus].1.clone(),
            };
            emulator.publish_onto(row.case, &named).await;
        }

        let delivered = emulator.delivered_buses(&prefix).await;
        let wanted = sorted(
            &row.delivered
                .iter()
                .map(|bus| buses[*bus].1.as_str())
                .collect::<Vec<&str>>(),
        );
        assert_eq!(
            delivered, wanted,
            "case {:?}: expected the records the ARN condition admits ({wanted:?}), got \
             {delivered:?}",
            row.case
        );

        // Each delivered record reports the publication as a DATA event of the one bus it
        // reached: the serving service, the category, that it is no management event, the write
        // class of a publication, the account it was served for, and the bus by type and ARN
        // with the account that owns it.
        for record in emulator.delivered_publications(&prefix).await {
            for (member, want) in [
                ("eventSource", json!(EVENTS_EVENT_SOURCE)),
                ("eventName", json!(PUT_EVENTS)),
                ("eventCategory", json!(DATA_CATEGORY)),
                ("managementEvent", json!(false)),
                ("readOnly", json!(false)),
                ("awsRegion", json!(REGION)),
                ("recipientAccountId", json!(account())),
            ] {
                assert_eq!(
                    record.get(member),
                    Some(&want),
                    "case {:?}: expected {member} == {want} on the delivered record, got {record}",
                    row.case
                );
            }
            let named = buses_named_by(&record);
            assert_eq!(
                named.len(),
                1,
                "case {:?}: expected a record about exactly one bus, got {record}",
                row.case
            );
            assert_eq!(
                record["resources"][0],
                json!({
                    "accountId": account(),
                    "type": EVENT_BUS_TYPE,
                    "ARN": named[0],
                }),
                "case {:?}: expected the bus named by type, ARN and owning account, got {record}",
                row.case
            );
        }

        emulator
            .cloudtrail(row.case, "StopLogging", &json!({"Name": trail_arn}))
            .await;
        emulator
            .cloudtrail(row.case, "DeleteTrail", &json!({"Name": trail_arn}))
            .await;
    }
}
