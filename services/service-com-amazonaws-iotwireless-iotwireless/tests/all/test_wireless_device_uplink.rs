// SPDX-License-Identifier: CC0-1.0

//! Where the uplink a TESTED wireless device sends goes, and what the device's own record
//! then reports about it.
//!
//! The rule under test: **`TestWirelessDevice` simulates the device by sending ONE uplink
//! carrying the payload `Hello`, and that uplink goes to the destination the device's own
//! record names — routed by that destination's `ExpressionType`: a `RuleName` destination
//! hands it to the AWS IoT topic rule its expression names and to no other rule, and an
//! `MqttTopic` destination publishes it on the topic its expression names, where the rules
//! whose statements cover that topic run for it. The message carries the device it came
//! from, its payload base64-encoded and the metadata of that device's own technology, and
//! the device's record carries the instant the uplink was received, which its readers report
//! as `LastUplinkReceivedAt`.**
//!
//! The question spans two services over ONE engine exactly as `core/router/src/lib.rs`
//! mounts them — this service for the device, its destination and the test, the AWS IoT
//! control plane for the topic rules a client created — plus Amazon S3, which is where a
//! rule's `s3` action puts the message it selected and therefore where this suite OBSERVES
//! what reached a rule. The object store is the one component here that can be read back,
//! so a rule that stored its object is a rule the uplink reached.
//!
//! The rows differ along what the rule generalises over: the destination's expression type,
//! the form of its expression (a rule name, an exact topic, a topic a wildcard filter
//! covers), and whether anything in the store is listening — a topic no rule's statement
//! covers and a rule name nothing was created under. Two rules are in the store for EVERY
//! row, one addressed by name and one covering a topic, so each row shows which of the two
//! the destination's own expression type selected.
//!
//! Nothing here waits on the clock: the delivery is complete when the test's own answer is,
//! and the object reads look again for the condition instead of sleeping a fixed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The bucket a rule's `s3` action writes the message it selected into.
const BUCKET: &str = "iotwireless-uplink-store";

/// The `awsIotSqlVersion` every rule here is stored with.
/// Source: `smithy_query(query="shape", shape="TopicRulePayload")` — `awsIotSqlVersion`,
/// "The version of the SQL rules engine to use when evaluating the rule".
const SQL_VERSION: &str = "2016-03-23";

/// The rule a `RuleName` destination addresses BY NAME, whose statement deliberately covers a
/// topic nothing here publishes to: a message that reaches it reached it by name alone.
const ADDRESSED_RULE: &str = "UplinkAddressedByName";

/// The object the addressed rule stores the message it ran for under.
const ADDRESSED_KEY: &str = "addressed.json";

/// The statement the addressed rule is stored with.
const ADDRESSED_SQL: &str = "SELECT * FROM 'nothing/publishes/here'";

/// The rule that covers a TOPIC, which an `MqttTopic` destination's publication reaches by
/// the statement's own filter.
const COVERING_RULE: &str = "UplinkCoveringTheTopic";

/// The object the covering rule stores the message it ran for under.
const COVERING_KEY: &str = "covering.json";

/// The payload `TestWirelessDevice` sends, base64-encoded, which is the form an uplink
/// message carries it in as `PayloadData`. Spelled out here as the encoding of `Hello` —
/// the payload the operation documents — rather than read from the implementation.
const PAYLOAD_DATA: &str = "SGVsbG8=";

/// The `Result` a served test answers — the acceptance sentence of a test that has been
/// started, written here as the sentence AWS answers rather than read from the
/// implementation, so a wording that drifts away from it fails this suite.
const TEST_RESULT: &str = "Testing in progress";

/// The sentence this service refuses a wireless device the account does not hold with.
const DEVICE_NOT_FOUND_MESSAGE: &str = "WirelessDevice record not found";

/// The sentence this service refuses a destination the account does not hold with.
const DESTINATION_NOT_FOUND_MESSAGE: &str = "Destination doesn't exist";

/// How long a read looks again for an object a rule action stores before giving up. Generous:
/// the delivery is finished by the time the test's answer is, so this bound is never the
/// thing under test.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long a read waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

type IotWireless =
    service_com_amazonaws_iotwireless_iotwireless::EmulatedService<engine::InMemoryEngine>;
type Iot = service_com_amazonaws_iot_awsiotservice::EmulatedService<engine::InMemoryEngine>;
type S3 = service_com_amazonaws_s3_amazons3::EmulatedService<engine::InMemoryEngine>;

/// One answer: its status and its body, read as JSON or as text.
///
/// This is the crate's one AWS IoT Wireless wire harness: the sibling suite that drives the
/// same service over the same router (`test_wireless_device_result`) uses it rather than
/// carrying a second copy.
pub(crate) struct Answer {
    pub(crate) status: u16,
    body: Vec<u8>,
}

impl Answer {
    pub(crate) fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// AWS IoT Wireless, the AWS IoT control plane and Amazon S3 over ONE shared engine.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These rows exercise handler behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(IotWireless::new(Arc::clone(&engine)));
        router.register_service(Iot::new(Arc::clone(&engine)));
        router.register_service(S3::new(engine));
        Self { router }
    }

    /// One request to the service `signing_name` serves.
    async fn send(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Answer {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=not-verified"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("authorization", authorization)
            .header("content-type", content_type)
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }

    /// One AWS IoT Wireless call (`restJson1`).
    pub(crate) async fn iotwireless(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Answer {
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        self.send("iotwireless", method, path, "application/json", payload)
            .await
    }

    /// `CreateDestination` of a destination routing to `expression` of kind
    /// `expression_type`.
    pub(crate) async fn create_destination(
        &self,
        case: &str,
        name: &str,
        expression_type: &str,
        expression: &str,
    ) {
        let answer = self
            .iotwireless(
                "POST",
                "/destinations",
                Some(json!({
                    "Name": name,
                    "ExpressionType": expression_type,
                    "Expression": expression,
                    "RoleArn": role_arn("iotwireless-destination"),
                })),
            )
            .await;
        assert_eq!(
            answer.status,
            201,
            "case {case:?}: CreateDestination({name}) must succeed, got {} {}",
            answer.status,
            answer.text()
        );
    }

    /// `DeleteDestination`, so a device can name a destination the account no longer holds.
    async fn delete_destination(&self, case: &str, name: &str) {
        let answer = self
            .iotwireless("DELETE", &format!("/destinations/{name}"), None)
            .await;
        assert_eq!(
            answer.status,
            204,
            "case {case:?}: DeleteDestination({name}) must succeed, got {} {}",
            answer.status,
            answer.text()
        );
    }

    /// `CreateWirelessDevice` registered against `destination` and carrying `dev_eui`;
    /// answers the `Id` it minted.
    pub(crate) async fn create_device(
        &self,
        case: &str,
        destination: &str,
        dev_eui: &str,
    ) -> String {
        self.create_device_from(
            case,
            json!({
                "Type": "LoRaWAN",
                "DestinationName": destination,
                "LoRaWAN": { "DevEui": dev_eui },
            }),
        )
        .await
    }

    /// `CreateWirelessDevice` from the whole request `body`, for a suite that varies the
    /// device's technology or the members its record holds; answers the `Id` it minted.
    pub(crate) async fn create_device_from(&self, case: &str, body: Value) -> String {
        let answer = self.iotwireless("POST", "/wireless-devices", Some(body)).await;
        assert_eq!(
            answer.status,
            201,
            "case {case:?}: CreateWirelessDevice must succeed, got {} {}",
            answer.status,
            answer.text()
        );
        answer.json()["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create mints an Id, got {}", answer.text()))
            .to_string()
    }

    /// `TestWirelessDevice`: the `POST /wireless-devices/{Id}/test` under test.
    pub(crate) async fn test_device(&self, id: &str) -> Answer {
        self.iotwireless("POST", &format!("/wireless-devices/{id}/test"), None)
            .await
    }

    /// What `ListWirelessDevices` reports for the device `id`, or `Value::Null`.
    pub(crate) async fn listed_device(&self, case: &str, id: &str) -> Value {
        let answer = self.iotwireless("GET", "/wireless-devices", None).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: ListWirelessDevices must succeed, got {} {}",
            answer.status,
            answer.text()
        );
        answer.json()["WirelessDeviceList"]
            .as_array()
            .and_then(|devices| {
                devices
                    .iter()
                    .find(|device| device["Id"].as_str() == Some(id))
                    .cloned()
            })
            .unwrap_or(Value::Null)
    }

    /// `CreateTopicRule`: the `POST /rules/{ruleName}` whose body IS the `topicRulePayload`,
    /// storing a rule whose one action writes the message it selected into `BUCKET`.
    async fn create_topic_rule(&self, case: &str, rule_name: &str, sql: &str, key: &str) {
        let payload = json!({
            "sql": sql,
            "awsIotSqlVersion": SQL_VERSION,
            "ruleDisabled": false,
            "actions": [{
                "s3": {
                    "roleArn": role_arn("iot-rule-to-s3"),
                    "bucketName": BUCKET,
                    "key": key,
                },
            }],
        });
        let answer = self
            .send(
                "iot",
                "POST",
                &format!("/rules/{rule_name}"),
                "application/json",
                payload.to_string().into_bytes(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreateTopicRule({rule_name}) must succeed, got {} {}",
            answer.status,
            answer.text()
        );
    }

    /// `CreateBucket`, so a rule's `s3` action has somewhere to write.
    async fn create_bucket(&self, case: &str) {
        let answer = self
            .send("s3", "PUT", &format!("/{BUCKET}"), "application/xml", Vec::new())
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreateBucket({BUCKET}) must succeed, got {} {}",
            answer.status,
            answer.text()
        );
    }

    /// Every object key the bucket holds, as `ListObjectsV2` reports them, in key order.
    async fn keys(&self, case: &str) -> Vec<String> {
        let answer = self
            .send(
                "s3",
                "GET",
                &format!("/{BUCKET}?list-type=2"),
                "application/xml",
                Vec::new(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: ListObjectsV2({BUCKET}) must succeed, got {} {}",
            answer.status,
            answer.text()
        );
        let listing = answer.text();
        let mut keys: Vec<String> = listing
            .split("<Key>")
            .skip(1)
            .filter_map(|tail| tail.split("</Key>").next())
            .map(ToString::to_string)
            .collect();
        keys.sort();
        keys
    }

    /// The keys the bucket holds once they are `expected`, or whatever it still holds when
    /// [`DEADLINE`] passes: a rule action's write is made while the test is being served, so
    /// this looks again for the condition rather than waiting a fixed time.
    async fn keys_settled(&self, case: &str, expected: &[&str]) -> Vec<String> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let keys = self.keys(case).await;
            if keys == expected || Instant::now() >= deadline {
                return keys;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// The body of one stored object, read as JSON.
    async fn object(&self, case: &str, key: &str) -> Value {
        let answer = self
            .send(
                "s3",
                "GET",
                &format!("/{BUCKET}/{key}"),
                "application/octet-stream",
                Vec::new(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: GetObject({key}) must succeed, got {} {}",
            answer.status,
            answer.text()
        );
        serde_json::from_slice(&answer.body).unwrap_or(Value::Null)
    }
}

/// The ARN a destination or a rule action names the role `name` of this account by.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// One row: which destination the device is registered against, which statement the covering
/// rule is stored with, and which of the two rules the uplink must therefore reach.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// The destination's `ExpressionType`.
    expression_type: &'static str,
    /// The destination's `Expression` — a rule name or an MQTT topic.
    expression: &'static str,
    /// The statement the covering rule is stored with.
    covering_sql: &'static str,
    /// The object keys the bucket must hold once the test has been served, in key order.
    stored: &'static [&'static str],
}

/// The rows: each expression type, each form of expression the type admits, and the two ways
/// an uplink reaches nothing — a topic no statement covers and a rule name nothing holds.
const ROWS: &[Row] = &[
    Row {
        case: "a RuleName destination hands the uplink to that rule",
        expression_type: "RuleName",
        expression: ADDRESSED_RULE,
        covering_sql: "SELECT * FROM 'devices/uplink/mqtt'",
        stored: &[ADDRESSED_KEY],
    },
    Row {
        case: "an MqttTopic destination publishes the uplink on its topic",
        expression_type: "MqttTopic",
        expression: "devices/uplink/mqtt",
        covering_sql: "SELECT * FROM 'devices/uplink/mqtt'",
        stored: &[COVERING_KEY],
    },
    Row {
        case: "an MqttTopic destination whose topic a wildcard filter covers",
        expression_type: "MqttTopic",
        expression: "devices/uplink/deep/levels",
        covering_sql: "SELECT * FROM 'devices/uplink/#'",
        stored: &[COVERING_KEY],
    },
    Row {
        case: "an MqttTopic destination on a topic no statement covers",
        expression_type: "MqttTopic",
        expression: "devices/uplink/unwatched",
        covering_sql: "SELECT * FROM 'devices/uplink/mqtt'",
        stored: &[],
    },
    Row {
        case: "a RuleName destination naming a rule the account does not hold",
        expression_type: "RuleName",
        expression: "NoSuchUplinkRule",
        covering_sql: "SELECT * FROM 'devices/uplink/mqtt'",
        stored: &[],
    },
];

/// RULE: the destination the device names decides where its uplink goes — the rule its
/// expression names for `RuleName`, the topic its expression names for `MqttTopic` — so with
/// one rule addressable by name and one covering a topic in the store, the destination's own
/// expression type decides which of them runs.
#[tokio::test]
async fn the_destination_decides_where_a_tested_devices_uplink_goes() {
    for (index, row) in ROWS.iter().enumerate() {
        // One emulator per row, so the objects a row asserts on are its own.
        let emulator = Emulator::new();
        let case = row.case;
        emulator.create_bucket(case).await;
        emulator
            .create_topic_rule(case, ADDRESSED_RULE, ADDRESSED_SQL, ADDRESSED_KEY)
            .await;
        emulator
            .create_topic_rule(case, COVERING_RULE, row.covering_sql, COVERING_KEY)
            .await;

        let destination = "UplinkDestination";
        emulator
            .create_destination(case, destination, row.expression_type, row.expression)
            .await;
        let dev_eui = format!("800000000000000{index}");
        let device_id = emulator.create_device(case, destination, &dev_eui).await;

        let tested = emulator.test_device(&device_id).await;
        assert_eq!(
            (tested.status, tested.json()["Result"].as_str().unwrap_or_default()),
            (200, TEST_RESULT),
            "case {case:?}: the test must be served with its result, got {} {}",
            tested.status,
            tested.text()
        );

        let keys = emulator.keys_settled(case, row.stored).await;
        assert_eq!(
            keys, row.stored,
            "case {case:?}: expected the uplink to reach {:?}, got the objects {keys:?}",
            row.stored
        );

        // What a rule that ran stored is the uplink MESSAGE: the device it came from, the
        // payload base64-encoded, and the metadata of that device's own technology.
        for key in row.stored {
            let message = emulator.object(case, key).await;
            assert_eq!(
                (
                    message["WirelessDeviceId"].as_str().unwrap_or_default(),
                    message["PayloadData"].as_str().unwrap_or_default(),
                    message["WirelessMetadata"]["LoRaWAN"]["DevEui"]
                        .as_str()
                        .unwrap_or_default(),
                ),
                (device_id.as_str(), PAYLOAD_DATA, dev_eui.as_str()),
                "case {case:?}: expected the uplink of {device_id} carrying {PAYLOAD_DATA}, \
                 got {message}"
            );
            // The instant the message reports is the instant the device's own record carries.
            let listed = emulator.listed_device(case, &device_id).await;
            assert_eq!(
                message["WirelessMetadata"]["LoRaWAN"]["Timestamp"],
                listed["LastUplinkReceivedAt"],
                "case {case:?}: the message's instant must be the one the device reports, \
                 got {message} against {listed}"
            );
        }
    }
}

/// RULE: the uplink is received BY THE DEVICE, so the device's record carries the instant it
/// was received — nothing before the first test, an instant afterwards, and the instant of
/// the LATEST test after a second one — and a refused test records nothing.
#[tokio::test]
async fn a_tested_device_reports_when_its_uplink_was_received() {
    let case = "the device's own record";
    let emulator = Emulator::new();
    let destination = "UplinkRecordDestination";
    emulator
        .create_destination(case, destination, "MqttTopic", "devices/record/uplink")
        .await;
    let device_id = emulator
        .create_device(case, destination, "8000000000000100")
        .await;
    // A second device of the same destination, which is tested by nothing: an uplink is one
    // device's, so the test must leave every other device's record alone.
    let untested_id = emulator
        .create_device(case, destination, "8000000000000101")
        .await;

    let before = emulator.listed_device(case, &device_id).await;
    assert_eq!(
        before["LastUplinkReceivedAt"],
        Value::Null,
        "case {case:?}: a device nothing has tested must report no uplink instant, got {before}"
    );

    let tested = emulator.test_device(&device_id).await;
    assert_eq!(
        tested.status,
        200,
        "case {case:?}: the test must be served, got {} {}",
        tested.status,
        tested.text()
    );
    let after = emulator.listed_device(case, &device_id).await;
    let first = after["LastUplinkReceivedAt"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !first.is_empty(),
        "case {case:?}: a tested device must report the instant its uplink was received, \
         got {after}"
    );

    let other = emulator.listed_device(case, &untested_id).await;
    assert_eq!(
        other["LastUplinkReceivedAt"],
        Value::Null,
        "case {case:?}: testing one device must leave another's record alone, got {other}"
    );

    // Reading the device does not move the instant: only another uplink does.
    let read_again = emulator.listed_device(case, &device_id).await;
    assert_eq!(
        read_again["LastUplinkReceivedAt"].as_str().unwrap_or_default(),
        first,
        "case {case:?}: reading the device must not move the instant, got {read_again}"
    );
}

/// RULE: a test is refused where there is nothing to test — an `Id` the account holds no
/// device under is the modelled 404, and so is a device whose destination the account no
/// longer holds — and a refused test records no uplink on the device.
#[tokio::test]
async fn a_test_with_nothing_to_send_to_is_refused() {
    let case = "nothing to test";
    let emulator = Emulator::new();

    // An id in the minted form that names no device of this account.
    let unknown = "11aa5eae-2f56-4b8e-a023-b28d98494e49";
    let refused = emulator.test_device(unknown).await;
    assert_eq!(
        (
            refused.status,
            refused.json()["Message"].as_str().unwrap_or_default()
        ),
        (404, DEVICE_NOT_FOUND_MESSAGE),
        "case {case:?}: an unknown device must be refused 404, got {} {}",
        refused.status,
        refused.text()
    );

    let destination = "UplinkGoneDestination";
    emulator
        .create_destination(case, destination, "MqttTopic", "devices/gone/uplink")
        .await;
    let device_id = emulator
        .create_device(case, destination, "8000000000000200")
        .await;
    emulator.delete_destination(case, destination).await;

    let refused = emulator.test_device(&device_id).await;
    assert_eq!(
        (
            refused.status,
            refused.json()["Message"].as_str().unwrap_or_default()
        ),
        (404, DESTINATION_NOT_FOUND_MESSAGE),
        "case {case:?}: a device whose destination is gone must be refused 404, got {} {}",
        refused.status,
        refused.text()
    );
    let listed = emulator.listed_device(case, &device_id).await;
    assert_eq!(
        listed["LastUplinkReceivedAt"],
        Value::Null,
        "case {case:?}: a refused test must record no uplink, got {listed}"
    );
}
