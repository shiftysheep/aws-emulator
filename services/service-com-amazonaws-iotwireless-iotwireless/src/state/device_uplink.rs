// SPDX-License-Identifier: CC0-1.0

//! The UPLINK a provisioned device sends: the message this service hands on for one, and
//! where the DESTINATION the device names sends it.
//!
//! # The rule
//!
//! A wireless device is registered against a destination, and a destination is "the rule or
//! MQTT topic a device's uplinks are routed to": its `Expression` names the target and its
//! `ExpressionType` says what kind of target that is. So an uplink from a device goes to
//! exactly one place, decided by the destination the device's own record names and by that
//! destination's expression type ([`uplink_route`]) — never by the device, the request or
//! the uplink's content.
//!
//! The three kinds this service accepts a destination under
//! ([`crate::service::refusal_wording::PUBLISHED_EXPRESSION_TYPES`]) are the three routes:
//!
//! * `RuleName` — the expression names an AWS IoT topic rule, and the message is handed to
//!   THAT rule alone, which is AWS IoT's Basic Ingest path
//!   ([`::service_common::iot_mqtt_broker::basic_ingest`]): no subscriber of any topic is
//!   delivered it, and no other rule runs for it.
//! * `MqttTopic` — the expression names an MQTT topic, and the message is PUBLISHED on it:
//!   every session subscribed to a filter covering that topic is handed it, and the rules
//!   whose statements cover it run, exactly as for any other publication the broker takes.
//! * `SnsTopic` — the expression names an Amazon SNS topic, and the message is published to
//!   it as one notification.
//!
//! # What establishes what
//!
//! Nothing here holds a second copy of the message broker, the account's topic rules or an
//! SNS topic: the publication goes to the broker's own store, the evaluation to the service
//! that OWNS the rules a client created, and the notification to Amazon SNS — each over the
//! emulator's in-process transport, which opens no socket. An assembly that mounts neither
//! the rules nor a subscriber delivers the message nowhere, which is what a publication
//! nobody listens for is.

use super::*;

/// The application payload a SIMULATED uplink carries.
///
/// `TestWirelessDevice` "simulates a provisioned device by sending an uplink data payload of
/// Hello" (`smithy_query(query="operation", operation="TestWirelessDevice")`), so the frame
/// those words name is this one — the device's own payload bytes, which the uplink message
/// carries base64-encoded as `PayloadData`.
pub const SIMULATED_UPLINK_PAYLOAD: &[u8] = b"Hello";

/// The `Result` a served `TestWirelessDevice` answers: "the result returned by the test",
/// which is the sentence AWS answers for a test it has ACCEPTED and started.
///
/// The call only starts the test, so what it reports is that the test is running — never
/// that it finished, and never that a message was delivered: whether the uplink was received
/// is the device's own record (`LastUplinkReceivedAt`) and what reached the destination's
/// target, which later reads project, not this answer.
///
/// Fixed text: the answer says the same thing whatever the device, the destination and the
/// frame are, so nothing of the request or of the store is interpolated into it.
pub const UPLINK_TEST_ACCEPTED_RESULT: &str = "Testing in progress";

/// `ExpressionType` `RuleName`: the destination's `Expression` names an AWS IoT topic rule.
pub const EXPRESSION_TYPE_RULE_NAME: &str = "RuleName";

/// `ExpressionType` `MqttTopic`: the destination's `Expression` names an MQTT topic.
pub const EXPRESSION_TYPE_MQTT_TOPIC: &str = "MqttTopic";

/// `ExpressionType` `SnsTopic`: the destination's `Expression` names an Amazon SNS topic.
pub const EXPRESSION_TYPE_SNS_TOPIC: &str = "SnsTopic";

/// The `WirelessDeviceType` of a Sidewalk device, one of the two values
/// [`WIRELESS_DEVICE_TYPES`] lists — the technology whose metadata section an uplink from
/// such a device reports.
const SIDEWALK_DEVICE_TYPE: &str = "Sidewalk";

/// The member of the uplink message carrying the device the uplink came from.
const WIRELESS_DEVICE_ID_MEMBER: &str = "WirelessDeviceId";

/// The member of the uplink message carrying the application payload, base64-encoded — the
/// form every payload of this service's wire is carried in (`PayloadData`, "the binary to be
/// sent to the end device, encoded in base64").
const PAYLOAD_DATA_MEMBER: &str = "PayloadData";

/// The member of the uplink message carrying the radio metadata of the technology the device
/// is of, as the modelled `WirelessMetadata` names it.
const WIRELESS_METADATA_MEMBER: &str = "WirelessMetadata";

/// The `DevEui` of the LoRaWAN device an uplink came from, as its own record holds it.
const DEV_EUI_MEMBER: &str = "DevEui";

/// The `SidewalkId` of the Sidewalk device an uplink came from, as its own record holds it.
const SIDEWALK_ID_MEMBER: &str = "SidewalkId";

/// The instant the uplink was received, in the form this service renders an instant in
/// ([`iso_date_time`]).
const TIMESTAMP_MEMBER: &str = "Timestamp";

/// Where ONE uplink goes — one variant per `ExpressionType` a destination is accepted under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UplinkRoute {
    /// Handed to the AWS IoT topic rule of this name, and to nothing else.
    Rule(String),
    /// Published on this MQTT topic: its subscribers, and the rules whose statements cover
    /// it.
    Topic(String),
    /// Published to the Amazon SNS topic this ARN names, as one notification.
    Notification(String),
}

/// Where an uplink routed through `destination` goes, and `None` for a destination whose
/// expression type names no route at all.
///
/// The decision is the destination's `ExpressionType` and nothing else: the expression is
/// carried through as the target it names, whatever it spells.
#[must_use]
pub fn uplink_route(destination: &Destination) -> Option<UplinkRoute> {
    match destination.expression_type.as_str() {
        EXPRESSION_TYPE_RULE_NAME => Some(UplinkRoute::Rule(destination.expression.clone())),
        EXPRESSION_TYPE_MQTT_TOPIC => Some(UplinkRoute::Topic(destination.expression.clone())),
        EXPRESSION_TYPE_SNS_TOPIC => {
            Some(UplinkRoute::Notification(destination.expression.clone()))
        }
        _ => None,
    }
}

/// The uplink MESSAGE one device's payload is carried to its destination as: the device it
/// came from, the payload base64-encoded, and the radio metadata of that device's own
/// technology.
///
/// Every value in it is read from the device's stored record or from `at` — the encoding is
/// the `base64` crate's, so nothing here hand-writes one — and a member the record does not
/// hold is left out rather than filled with a value this emulator would have to invent: a
/// device whose record carries no `DevEui` reports none.
#[must_use]
pub fn uplink_document(device: &WirelessDevice, payload: &[u8], at: SystemTime) -> String {
    use ::base64::Engine as _;

    let mut radio = ::serde_json::Map::new();
    if device.device_type == SIDEWALK_DEVICE_TYPE {
        if let Some(sidewalk_id) = device
            .sidewalk
            .as_ref()
            .and_then(|sidewalk| sidewalk.sidewalk_id.clone())
        {
            radio.insert(SIDEWALK_ID_MEMBER.to_string(), sidewalk_id.into());
        }
    } else if let Some(dev_eui) = device
        .lorawan
        .as_ref()
        .and_then(|lorawan| lorawan.dev_eui.clone())
    {
        radio.insert(DEV_EUI_MEMBER.to_string(), dev_eui.into());
    }
    if let Some(timestamp) = iso_date_time(at) {
        radio.insert(TIMESTAMP_MEMBER.to_string(), timestamp.into());
    }

    // The metadata block is keyed by the device's TECHNOLOGY, which is how `WirelessMetadata`
    // names its two sections (`LoRaWAN`, `Sidewalk`) and what a stored device's `Type` is.
    let mut metadata = ::serde_json::Map::new();
    metadata.insert(device.device_type.clone(), radio.into());

    let mut message = ::serde_json::Map::new();
    message.insert(WIRELESS_DEVICE_ID_MEMBER.to_string(), device.id.clone().into());
    message.insert(
        PAYLOAD_DATA_MEMBER.to_string(),
        ::base64::engine::general_purpose::STANDARD
            .encode(payload)
            .into(),
    );
    message.insert(WIRELESS_METADATA_MEMBER.to_string(), metadata.into());
    ::serde_json::Value::Object(message).to_string()
}

/// Hand `message` to the target `route` names.
///
/// Call it with NO store guard held — it awaits. Nothing of the delivery is reported back:
/// where an uplink goes is the destination's business, and a target nobody is listening at
/// receives it exactly as a publication to a topic with no subscriber does.
pub async fn deliver_uplink<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    route: &UplinkRoute,
    message: &str,
) {
    let region = request_region(ctx.parts());
    match route {
        UplinkRoute::Rule(rule_name) => {
            // Addressed to ONE rule by name: the Basic Ingest path, which publishes to no
            // subscriber and runs no other rule.
            evaluated(
                engine,
                ctx,
                &region,
                ::service_common::iot_mqtt_broker::Publication {
                    topic: String::new(),
                    payload: message.as_bytes().to_vec(),
                    addressed_rule: Some(rule_name.clone()),
                },
            )
            .await;
        }
        UplinkRoute::Topic(topic) => {
            // An ordinary publication: the subscribers of the topic, and then the rules whose
            // statements cover it — the two halves the message broker's own publications have.
            if let Some(broker) = ::service_common::iot_mqtt_broker::broker_state(engine) {
                let delivered = ::service_common::iot_mqtt_broker::DirectMessage {
                    topic: topic.clone(),
                    payload: message.as_bytes().to_vec(),
                    delivered_at_millis: ::service_common::iot_mqtt_broker::now_millis(),
                    ..::std::default::Default::default()
                };
                ::service_common::iot_mqtt_broker::publish_to_subscribers(&broker, &delivered);
            }
            evaluated(
                engine,
                ctx,
                &region,
                ::service_common::iot_mqtt_broker::Publication {
                    topic: topic.clone(),
                    payload: message.as_bytes().to_vec(),
                    addressed_rule: None,
                },
            )
            .await;
        }
        UplinkRoute::Notification(topic_arn) => {
            // One notification to the Amazon SNS topic the expression names, over this tree's
            // one construction of the in-process SNS client.
            let published = ::service_common::sns_client::sns_client(ctx.callback(), &region)
                .publish()
                .topic_arn(topic_arn)
                .message(message)
                .send()
                .await;
            if let Err(refusal) = published {
                ::tracing::debug!(
                    %topic_arn,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&refusal),
                    "the uplink could not be published to the destination's SNS topic"
                );
            }
        }
    }
}

/// Hand `publication` to the account's TOPIC RULES, which belong to the AWS IoT control plane
/// rather than to this service, so the rules a client created with `CreateTopicRule` are the
/// ones it is evaluated against.
async fn evaluated<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    publication: ::service_common::iot_mqtt_broker::Publication,
) {
    ::service_com_amazonaws_iot_awsiotservice::state::rules_engine::dispatch_broker_publication(
        engine,
        ctx,
        region,
        publication,
    )
    .await;
}

impl ComAmazonawsIotwirelessIotwirelessState {
    /// Record that `id` sent an uplink at `at`, and report whether the account holds such a
    /// device to record it on.
    ///
    /// `false` writes nothing, so the caller answers the modelled 404 from one lookup. What
    /// is recorded is the instant itself, which is what the device's readers report as
    /// `LastUplinkReceivedAt`.
    #[must_use]
    pub fn record_device_uplink(&mut self, id: &str, at: SystemTime) -> bool {
        let Some(device) = self.wireless_devices.get_mut(id) else {
            return false;
        };
        device.last_uplink_received_at = iso_date_time(at);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A destination carrying `expression_type`/`expression`, with the members an uplink's
    /// route does not read left as a create would leave them.
    fn destination(expression_type: &str, expression: &str) -> Destination {
        Destination {
            name: "Routed".to_string(),
            arn: destination_arn(DEFAULT_REGION, "Routed"),
            expression: expression.to_string(),
            expression_type: expression_type.to_string(),
            description: None,
            role_arn: String::new(),
            tags: Vec::new(),
        }
    }

    /// RULE: an uplink's route is decided by the destination's `ExpressionType` alone, and
    /// the expression is carried through as the target it names.
    ///
    /// The rows span the three types this service accepts a destination under
    /// (`crate::service::refusal_wording::PUBLISHED_EXPRESSION_TYPES`), each with an
    /// expression of its own kind, plus the forms that name no route: a type outside the set,
    /// one differing from a routed type in case alone, and an empty type.
    #[test]
    fn the_expression_type_decides_where_an_uplink_goes() {
        let rows: &[(&str, &str, Option<UplinkRoute>)] = &[
            (
                EXPRESSION_TYPE_RULE_NAME,
                "UplinkToTheQueue",
                Some(UplinkRoute::Rule("UplinkToTheQueue".to_string())),
            ),
            (
                EXPRESSION_TYPE_MQTT_TOPIC,
                "devices/sensor-1/uplink",
                Some(UplinkRoute::Topic("devices/sensor-1/uplink".to_string())),
            ),
            (
                EXPRESSION_TYPE_SNS_TOPIC,
                "arn:aws:sns:us-east-1:000000000000:uplinks",
                Some(UplinkRoute::Notification(
                    "arn:aws:sns:us-east-1:000000000000:uplinks".to_string(),
                )),
            ),
            ("KinesisStream", "uplinks", None),
            ("mqtttopic", "devices/sensor-1/uplink", None),
            ("", "devices/sensor-1/uplink", None),
        ];
        for (expression_type, expression, expected) in rows {
            let routed = uplink_route(&destination(expression_type, expression));
            assert_eq!(
                routed.as_ref(),
                expected.as_ref(),
                "case {expression_type:?}/{expression:?}: expected {expected:?}, got {routed:?}"
            );
        }
    }

    /// One row of the message table: the device the uplink came from, the payload it
    /// carries, and the metadata section that device's technology reports.
    #[derive(Debug, Clone, Copy)]
    struct MessageRow {
        case: &'static str,
        /// The device's `WirelessDeviceType`, which keys the metadata section.
        device_type: &'static str,
        /// The identifier that technology's section reports, and `None` for a record that
        /// holds none.
        identifier: Option<&'static str>,
        /// The payload bytes the uplink carries.
        payload: &'static [u8],
        /// Those bytes as the message's base64 `PayloadData`.
        encoded: &'static str,
        /// The metadata section the message must carry, built where the row is read so the
        /// table itself stays a plain description of the case.
        metadata: fn() -> ::serde_json::Value,
    }

    /// RULE: the uplink message carries the device it came from, the payload base64-encoded,
    /// and the metadata section of that device's own technology — every value read from the
    /// device's record, and a member the record does not hold left out.
    ///
    /// The rows differ along the technology, along whether the record holds the identifier
    /// that technology's section reports, and along the payload — the simulated `Hello`, an
    /// empty frame, and bytes no text spells.
    #[test]
    fn the_uplink_message_reports_the_device_and_its_payload() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let rows: &[MessageRow] = &[
            MessageRow {
                case: "a LoRaWAN device carrying its DevEui",
                device_type: "LoRaWAN",
                identifier: Some("8000000000000001"),
                payload: SIMULATED_UPLINK_PAYLOAD,
                encoded: "SGVsbG8=",
                metadata: || {
                    ::serde_json::json!({
                        "DevEui": "8000000000000001",
                        "Timestamp": "2023-11-14T22:13:20Z",
                    })
                },
            },
            MessageRow {
                case: "a LoRaWAN device whose record holds no DevEui",
                device_type: "LoRaWAN",
                identifier: None,
                payload: SIMULATED_UPLINK_PAYLOAD,
                encoded: "SGVsbG8=",
                metadata: || ::serde_json::json!({ "Timestamp": "2023-11-14T22:13:20Z" }),
            },
            MessageRow {
                case: "a Sidewalk device carrying its SidewalkId",
                device_type: "Sidewalk",
                identifier: Some("4CB1A8C7D2"),
                payload: &[0x00, 0xff, 0x10],
                encoded: "AP8Q",
                metadata: || {
                    ::serde_json::json!({
                        "SidewalkId": "4CB1A8C7D2",
                        "Timestamp": "2023-11-14T22:13:20Z",
                    })
                },
            },
            MessageRow {
                case: "an empty frame",
                device_type: "LoRaWAN",
                identifier: Some("8000000000000002"),
                payload: &[],
                encoded: "",
                metadata: || {
                    ::serde_json::json!({
                        "DevEui": "8000000000000002",
                        "Timestamp": "2023-11-14T22:13:20Z",
                    })
                },
            },
        ];
        for &MessageRow {
            case,
            device_type,
            identifier,
            payload,
            encoded,
            metadata,
        } in rows
        {
            let mut device = WirelessDevice {
                id: "11aa5eae-2f56-4b8e-a023-b28d98494e49".to_string(),
                arn: wireless_device_arn(DEFAULT_REGION, "11aa5eae-2f56-4b8e-a023-b28d98494e49"),
                device_type: device_type.to_string(),
                name: None,
                description: None,
                destination_name: "Routed".to_string(),
                lorawan: None,
                sidewalk: None,
                positioning: DEFAULT_POSITIONING_CONFIG_STATUS.to_string(),
                thing_name: None,
                thing_arn: None,
                thing_id: None,
                fuota_task_id: None,
                multicast_group_id: None,
                event_configuration: ResourceEventConfiguration::default(),
                tags: Vec::new(),
                created_at: at,
                last_uplink_received_at: None,
                position: None,
            };
            if device_type == SIDEWALK_DEVICE_TYPE {
                device.sidewalk = Some(SidewalkDevice {
                    sidewalk_id: identifier.map(ToString::to_string),
                    ..SidewalkDevice::default()
                });
            } else {
                device.lorawan = Some(LoRaWANDevice {
                    dev_eui: identifier.map(ToString::to_string),
                    ..LoRaWANDevice::default()
                });
            }

            let document = uplink_document(&device, payload, at);
            let parsed: ::serde_json::Value =
                ::serde_json::from_str(&document).expect("the message is a JSON document");
            let mut sections = ::serde_json::Map::new();
            sections.insert(device_type.to_string(), metadata());
            let expected = ::serde_json::json!({
                "WirelessDeviceId": device.id,
                "PayloadData": encoded,
                "WirelessMetadata": sections,
            });
            assert_eq!(
                parsed, expected,
                "case {case:?}: expected {expected}, got {parsed}"
            );
        }
    }
}
