// SPDX-License-Identifier: CC0-1.0

//! What `TestWirelessDevice` ANSWERS for the test it has just started.
//!
//! The rule under test: **a call that only starts the service's connectivity test answers
//! with the service's acceptance text for a test that is running — the same fixed sentence
//! for every device, every destination route and every repetition, carrying nothing of the
//! request or of the store — and never an assertion that the test finished or that a message
//! was delivered. What the test did is read off the state it leaves (the device's own
//! `LastUplinkReceivedAt`), which later reads project, not off this answer.**
//!
//! Source for the member: `smithy_query(query="operation", operation="TestWirelessDevice")`
//! — `TestWirelessDeviceResponse` carries `Result` (`@length 0..2048`), "the result returned
//! by the test"; the model enumerates no values for it.
//!
//! The rows differ along what the rule generalises over: the destination's expression type
//! and the form of its expression (a rule name, a single-segment MQTT topic, an exact topic,
//! a deeper one), the device's technology and whether its record holds a radio block or a
//! name, and — within one row — how many times the same device has been tested. One row's
//! destination deliberately names a rule the account does not hold, so a test whose uplink
//! reaches nothing answers exactly what a test whose uplink reaches a listener does.
//!
//! The wire harness is the sibling [`crate::test_wireless_device_uplink`]'s, which mounts
//! this service over the one router both suites drive: where the uplink GOES is that suite's
//! question, and this one asks only what the call reports about a test it has started.

use serde_json::{json, Value};

use crate::test_wireless_device_uplink::Emulator;

/// The `Result` a served `TestWirelessDevice` answers: the sentence AWS reports for a test it
/// has accepted and is running. Written out here rather than read from the implementation,
/// so a wording that drifts away from it fails this suite.
const ACCEPTED_RESULT: &str = "Testing in progress";

/// One row: the destination the device is registered against and the device's own record.
struct Row {
    case: &'static str,
    /// The destination's `ExpressionType`.
    expression_type: &'static str,
    /// The destination's `Expression` — a rule name or an MQTT topic.
    expression: &'static str,
    /// The device's `Type`, which decides which radio block its record holds.
    device_type: &'static str,
    /// The radio block the create sends, and `None` for a record that holds none.
    radio: Option<fn() -> Value>,
    /// The `Name` the create sends, and `None` for a device created without one.
    name: Option<&'static str>,
}

/// The rows: each expression type the shipped model admits a destination under
/// (`smithy_query(query="shape", shape="ExpressionType")` — `RuleName` and `MqttTopic`),
/// each form of expression those types take, and each technology a device is created of —
/// including a record holding no radio block and a destination naming a rule nothing was
/// created under.
const ROWS: &[Row] = &[
    Row {
        case: "a LoRaWAN device whose destination names a topic rule",
        expression_type: "RuleName",
        expression: "UplinkRuleTheAccountDoesNotHold",
        device_type: "LoRaWAN",
        radio: Some(|| json!({ "DevEui": "8000000000000300" })),
        name: Some("tested-by-rule"),
    },
    Row {
        case: "a LoRaWAN device whose destination publishes on an MQTT topic",
        expression_type: "MqttTopic",
        expression: "devices/result/uplink",
        device_type: "LoRaWAN",
        radio: Some(|| json!({ "DevEui": "8000000000000301" })),
        name: None,
    },
    Row {
        case: "a LoRaWAN device on a deeper MQTT topic and holding no radio block",
        expression_type: "MqttTopic",
        expression: "devices/result/deep/levels/uplink",
        device_type: "LoRaWAN",
        radio: None,
        name: Some("tested-without-a-radio-block"),
    },
    Row {
        case: "a Sidewalk device whose destination publishes on a single-segment topic",
        expression_type: "MqttTopic",
        expression: "uplinks",
        device_type: "Sidewalk",
        radio: Some(|| {
            json!({
                "DeviceProfileId": "dp-result-sidewalk",
                "SidewalkManufacturingSn": "SMSN0000000000000302",
            })
        }),
        name: Some("tested-sidewalk"),
    },
];

/// RULE: the call only STARTS the test, so its `Result` is the service's acceptance text for
/// a running test — the same fixed sentence whatever the device, the destination's route and
/// the number of times the device has already been tested, with nothing of the request
/// interpolated into it — while the test's effect is read off the device's own record.
#[tokio::test]
async fn a_started_test_answers_the_services_acceptance_result() {
    for row in ROWS {
        // One emulator per row, so each row's store is its own.
        let emulator = Emulator::new();
        let case = row.case;
        let destination = "ResultDestination";
        emulator
            .create_destination(case, destination, row.expression_type, row.expression)
            .await;

        let mut body = json!({ "Type": row.device_type, "DestinationName": destination });
        if let Some(radio) = row.radio {
            body[row.device_type] = radio();
        }
        if let Some(name) = row.name {
            body["Name"] = json!(name);
        }
        let device_id = emulator.create_device_from(case, body).await;

        // Testing the device twice: the SECOND answer is the same acceptance text as the
        // first, so the answer never turns into a report of the uplink the first test
        // already left on the record.
        for attempt in 1..=2 {
            let tested = emulator.test_device(&device_id).await;
            let result = tested.json()["Result"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                (tested.status, result.as_str()),
                (200, ACCEPTED_RESULT),
                "case {case:?} (test {attempt}): expected 200 with Result {ACCEPTED_RESULT:?}, \
                 got {} {}",
                tested.status,
                tested.text()
            );

            // Fixed text: no value the request or the store carries is interpolated into it.
            for carried in [
                device_id.as_str(),
                destination,
                row.expression,
                row.device_type,
            ]
            .into_iter()
            .chain(row.name)
            {
                assert!(
                    !result.contains(carried),
                    "case {case:?} (test {attempt}): the Result must carry no value of the \
                     request, but {result:?} contains {carried:?}"
                );
            }
        }

        // The answer asserts nothing about the outcome; the outcome is on the device's own
        // record, which a later read projects.
        let listed = emulator.listed_device(case, &device_id).await;
        assert!(
            listed["LastUplinkReceivedAt"].as_str().is_some(),
            "case {case:?}: a tested device must report the instant its uplink was received, \
             got {listed}"
        );
    }
}
