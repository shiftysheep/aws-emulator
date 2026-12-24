// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the instant a channel reports as its last update.
//!
//! RULE under test: `LastUpdatedTimestamp` is "the time at which a channel was last updated"
//! (`smithy_query(query="doc", shape="Channel", member="LastUpdatedTimestamp")`), so EVERY
//! accepted write to a member of the modelled `Channel` projection — whichever operation
//! carries it — becomes that channel's last update and the instant every later reader
//! reports; a write the service REFUSES changes nothing, the stamp included.
//!
//! The rows span what the rule generalises over: which operation carries the write
//! (`UpdateChannel`, `PutChannelExpirationSettings`, `AssociateChannelFlow`,
//! `DisassociateChannelFlow`), which projection member it lands on (`Name`, `Metadata`,
//! `ExpirationSettings` written and cleared, `ChannelFlowArn` associated, re-associated,
//! replaced and removed), and every way a write is refused (a channel flow that is not the
//! one the channel carries, a channel flow held under another app instance, and a caller
//! holding no role on the channel).
//!
//! No case waits for a clock: the stored channel's own stamp is placed at a fixed past
//! instant before each write (nothing in the API writes it), which is the store the service
//! would hold had the channel last been updated then, so an accepted write moves the stamp
//! off that instant and a refused one leaves it exactly there.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::ComAmazonawsChimesdkmessagingChimemessagingserviceState;

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR, OUTSIDER};
use crate::channel_messaging::encode;

/// The fixed instant each row's channel is made to report as its last update before the
/// write under test, in epoch milliseconds — far enough in the past that an accepted write,
/// which stamps the channel with the instant it ran at, cannot land on it.
const SEEDED_LAST_UPDATE_MILLIS: i64 = 1_700_000_000_000;
/// The same instant as the restJson1 wire carries it: epoch SECONDS.
const SEEDED_LAST_UPDATE_SECONDS: f64 = 1_700_000_000.0;
/// How close two wire instants may be and still count as the same one: the wire carries
/// epoch seconds with millisecond resolution, so half a millisecond is below anything the
/// stamp can distinguish.
const SAME_INSTANT_TOLERANCE: f64 = 0.000_5;

/// The `ResourceArn` every channel flow below names in its processor — the `AWS_LAMBDA`
/// function a processor invokes.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact-profanity";

/// A second app instance of the same account, so a row can name a channel flow held
/// somewhere OTHER than the channel's app instance — a flow this service holds, but not one
/// the channel under test can be associated with.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";

/// Which of a row's channel flows a write names.
#[derive(Clone, Copy, Debug)]
enum Flow {
    First,
    Second,
    /// A flow held under [`OTHER_APP_INSTANCE`] rather than the channel's own app instance.
    Foreign,
}

/// The write under test, as the operation that carries it.
#[derive(Clone, Copy, Debug)]
enum Write {
    /// `PUT /channels/{ChannelArn}`, supplying the members the row names.
    UpdateChannel {
        name: Option<&'static str>,
        metadata: Option<&'static str>,
        /// The `x-amz-chime-bearer` the request is made as.
        bearer: &'static str,
    },
    /// `PUT /channels/{ChannelArn}/expiration-settings`, writing the day count the row
    /// names and clearing the settings when it names none.
    PutChannelExpirationSettings { days: Option<i64> },
    /// `PUT /channels/{ChannelArn}/channel-flow`, made as the bearer the row names.
    AssociateChannelFlow {
        flow: Flow,
        /// The `x-amz-chime-bearer` the request is made as.
        bearer: &'static str,
    },
    /// `DELETE /channels/{ChannelArn}/channel-flow/{ChannelFlowArn}`.
    DisassociateChannelFlow { flow: Flow },
}

/// One row: the write, the association the channel carries before it, and the answer and the
/// `ChannelFlowArn` the channel must report afterwards.
#[derive(Clone, Copy, Debug)]
struct Case {
    label: &'static str,
    /// The flow associated with the channel before the stamp is seeded, and `None` for a
    /// channel that carries none.
    associated_before: Option<Flow>,
    write: Write,
    expected_status: u16,
    /// The flow the channel must carry once the write has been answered.
    expected_flow_after: Option<Flow>,
}

impl Case {
    /// Whether the service ACCEPTED the write, which is what decides whether the stamp owes
    /// this call's instant: only an accepted write is an update of the channel.
    fn accepted(&self) -> bool {
        (200..300).contains(&self.expected_status)
    }
}

/// `CreateChannelFlow` under `app_instance` with one processor, answering the minted ARN.
async fn channel_flow(
    emulator: &Emulator,
    case: &str,
    app_instance: &str,
    token: &str,
) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            "/channel-flows",
            Some(&json!({
                "AppInstanceArn": app_instance,
                "Name": token,
                "ClientRequestToken": token,
                "Processors": [{
                    "Name": token,
                    "ExecutionOrder": 1,
                    "FallbackAction": "ABORT",
                    "Configuration": {
                        "Lambda": {
                            "ResourceArn": PROCESSOR_LAMBDA,
                            "InvocationType": "ASYNC",
                        }
                    }
                }],
            })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: CreateChannelFlow must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelFlowArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateChannelFlow must return a ChannelFlowArn"))
        .to_string()
}

/// `AssociateChannelFlow` as [`CREATOR`].
async fn associate(emulator: &Emulator, bearer: &str, channel: &str, flow: &str) -> Reply {
    emulator
        .call(
            bearer,
            "PUT",
            &format!("/channels/{}/channel-flow", encode(channel)),
            Some(&json!({ "ChannelFlowArn": flow })),
        )
        .await
}

/// The `Channel` `DescribeChannel` reports for `channel`, read as [`CREATOR`].
async fn described_channel(emulator: &Emulator, case: &str, channel: &str) -> Value {
    let reply = emulator
        .call(CREATOR, "GET", &format!("/channels/{}", encode(channel)), None)
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: DescribeChannel must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Channel"].clone()
}

/// Place the stored channel's own last-update instant at [`SEEDED_LAST_UPDATE_MILLIS`] — the
/// store the service would hold had the channel last been updated then.
///
/// No operation of the API writes that stamp directly, and a test must not wait for a clock,
/// so this is what lets a case tell a write that stamped the channel from one that did not.
fn seed_last_update(emulator: &Emulator, case: &str, channel: &str) {
    let store = emulator
        .engine()
        .state::<ComAmazonawsChimesdkmessagingChimemessagingserviceState>();
    let mut store = store.lock();
    let record = store
        .channels
        .get_mut(channel)
        .unwrap_or_else(|| panic!("case {case:?}: the channel under test must be stored"));
    record.last_updated_millis = SEEDED_LAST_UPDATE_MILLIS;
}

/// The `LastUpdatedTimestamp` of a reported channel, as the wire carries it.
fn last_updated(case: &str, channel: &Value) -> f64 {
    channel["LastUpdatedTimestamp"]
        .as_f64()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: LastUpdatedTimestamp must be a number, got {:?}",
                channel["LastUpdatedTimestamp"]
            )
        })
}

/// RULE: every accepted write to a member of the `Channel` projection makes that call the
/// channel's last update, so the channel reports the instant the write ran at as its
/// `LastUpdatedTimestamp` from then on; a refused write leaves the stamp where it was.
#[tokio::test]
async fn every_accepted_write_to_a_channel_member_stamps_its_last_update() {
    let cases = [
        Case {
            label: "UpdateChannel supplying Name",
            associated_before: None,
            write: Write::UpdateChannel {
                name: Some("renamed"),
                metadata: None,
                bearer: CREATOR,
            },
            expected_status: 200,
            expected_flow_after: None,
        },
        Case {
            label: "UpdateChannel supplying Metadata alone",
            associated_before: None,
            write: Write::UpdateChannel {
                name: None,
                metadata: Some("{\"topic\":\"ops\"}"),
                bearer: CREATOR,
            },
            expected_status: 200,
            expected_flow_after: None,
        },
        Case {
            label: "PutChannelExpirationSettings writing settings",
            associated_before: None,
            write: Write::PutChannelExpirationSettings { days: Some(30) },
            expected_status: 200,
            expected_flow_after: None,
        },
        Case {
            label: "PutChannelExpirationSettings clearing the settings",
            associated_before: None,
            write: Write::PutChannelExpirationSettings { days: None },
            expected_status: 200,
            expected_flow_after: None,
        },
        Case {
            label: "AssociateChannelFlow on a channel carrying none",
            associated_before: None,
            write: Write::AssociateChannelFlow {
                flow: Flow::First,
                bearer: CREATOR,
            },
            expected_status: 200,
            expected_flow_after: Some(Flow::First),
        },
        Case {
            label: "AssociateChannelFlow replacing the flow the channel carried",
            associated_before: Some(Flow::First),
            write: Write::AssociateChannelFlow {
                flow: Flow::Second,
                bearer: CREATOR,
            },
            expected_status: 200,
            expected_flow_after: Some(Flow::Second),
        },
        Case {
            label: "AssociateChannelFlow naming the flow the channel already carries",
            associated_before: Some(Flow::First),
            write: Write::AssociateChannelFlow {
                flow: Flow::First,
                bearer: CREATOR,
            },
            expected_status: 200,
            expected_flow_after: Some(Flow::First),
        },
        Case {
            label: "AssociateChannelFlow naming a flow held under another app instance",
            associated_before: Some(Flow::First),
            write: Write::AssociateChannelFlow {
                flow: Flow::Foreign,
                bearer: CREATOR,
            },
            // A flow this service holds, but not under the channel's app instance, is an
            // absent dependency of the association.
            expected_status: 404,
            expected_flow_after: Some(Flow::First),
        },
        Case {
            label: "AssociateChannelFlow from a caller holding no role on the channel",
            associated_before: Some(Flow::First),
            write: Write::AssociateChannelFlow {
                flow: Flow::Second,
                bearer: OUTSIDER,
            },
            expected_status: 403,
            expected_flow_after: Some(Flow::First),
        },
        Case {
            label: "DisassociateChannelFlow removing the flow the channel carried",
            associated_before: Some(Flow::First),
            write: Write::DisassociateChannelFlow { flow: Flow::First },
            // The model pins this operation's success status at 204.
            expected_status: 204,
            expected_flow_after: None,
        },
        Case {
            label: "DisassociateChannelFlow naming a flow the channel does not carry",
            associated_before: Some(Flow::First),
            write: Write::DisassociateChannelFlow { flow: Flow::Second },
            expected_status: 400,
            expected_flow_after: Some(Flow::First),
        },
        Case {
            label: "UpdateChannel from a caller holding no role on the channel",
            associated_before: Some(Flow::First),
            write: Write::UpdateChannel {
                name: Some("not-this-callers-channel"),
                metadata: None,
                bearer: OUTSIDER,
            },
            expected_status: 403,
            expected_flow_after: Some(Flow::First),
        },
    ];

    let emulator = Emulator::new();
    // The second app instance the foreign-flow row needs is one the family HOLDS, exactly as
    // the harness publishes the app instance every channel here is created under.
    emulator.publish_app_instance(OTHER_APP_INSTANCE);
    for (index, case) in cases.iter().enumerate() {
        let channel = emulator
            .channel(
                &format!("stamped-{index}"),
                &format!("channel-token-{index}"),
                "RESTRICTED",
                "PRIVATE",
            )
            .await;
        let first = channel_flow(
            &emulator,
            case.label,
            APP_INSTANCE,
            &format!("first-flow-{index}"),
        )
        .await;
        let second = channel_flow(
            &emulator,
            case.label,
            APP_INSTANCE,
            &format!("second-flow-{index}"),
        )
        .await;
        let foreign = channel_flow(
            &emulator,
            case.label,
            OTHER_APP_INSTANCE,
            &format!("foreign-flow-{index}"),
        )
        .await;
        let flow_arn = |flow: Flow| match flow {
            Flow::First => first.clone(),
            Flow::Second => second.clone(),
            Flow::Foreign => foreign.clone(),
        };

        if let Some(flow) = case.associated_before {
            let reply = associate(&emulator, CREATOR, &channel, &flow_arn(flow)).await;
            assert_eq!(
                reply.status, 200,
                "case {:?}: the association the case starts from must be accepted, got {} {:?}",
                case.label, reply.status, reply.body
            );
        }
        // From here the channel reports the seeded instant as its last update, so what the
        // write under test does to the stamp is the only thing that can move it.
        seed_last_update(&emulator, case.label, &channel);
        let before = described_channel(&emulator, case.label, &channel).await;
        let seeded = last_updated(case.label, &before);
        assert!(
            (seeded - SEEDED_LAST_UPDATE_SECONDS).abs() < SAME_INSTANT_TOLERANCE,
            "case {:?}: the seeded channel must report {SEEDED_LAST_UPDATE_SECONDS} as its last \
             update, got {seeded}",
            case.label
        );

        let reply = match case.write {
            Write::UpdateChannel {
                name,
                metadata,
                bearer,
            } => {
                let mut body = json!({});
                if let Some(name) = name {
                    body["Name"] = json!(name);
                }
                if let Some(metadata) = metadata {
                    body["Metadata"] = json!(metadata);
                }
                emulator
                    .call(
                        bearer,
                        "PUT",
                        &format!("/channels/{}", encode(&channel)),
                        Some(&body),
                    )
                    .await
            }
            Write::PutChannelExpirationSettings { days } => {
                let body = match days {
                    Some(days) => json!({
                        "ExpirationSettings": {
                            "ExpirationDays": days,
                            "ExpirationCriterion": "CREATED_TIMESTAMP",
                        }
                    }),
                    None => json!({}),
                };
                emulator
                    .call(
                        CREATOR,
                        "PUT",
                        &format!("/channels/{}/expiration-settings", encode(&channel)),
                        Some(&body),
                    )
                    .await
            }
            Write::AssociateChannelFlow { flow, bearer } => {
                associate(&emulator, bearer, &channel, &flow_arn(flow)).await
            }
            Write::DisassociateChannelFlow { flow } => {
                emulator
                    .call(
                        CREATOR,
                        "DELETE",
                        &format!(
                            "/channels/{}/channel-flow/{}",
                            encode(&channel),
                            encode(&flow_arn(flow))
                        ),
                        None,
                    )
                    .await
            }
        };
        assert_eq!(
            reply.status, case.expected_status,
            "case {:?}: expected HTTP {}, got {} {:?}",
            case.label, case.expected_status, reply.status, reply.body
        );

        let after = described_channel(&emulator, case.label, &channel).await;
        // The write itself is read back first: a stamp that moved without the member being
        // written would say nothing about the rule.
        let expected_flow = case.expected_flow_after.map(flow_arn);
        assert_eq!(
            after["ChannelFlowArn"].as_str(),
            expected_flow.as_deref(),
            "case {:?}: wrong ChannelFlowArn after the write, got {:?}",
            case.label,
            after["ChannelFlowArn"]
        );
        let stamped = last_updated(case.label, &after);
        if case.accepted() {
            assert!(
                stamped > seeded,
                "case {:?}: the accepted write must stamp the channel past the seeded \
                 {seeded}, got {stamped}",
                case.label
            );
        } else {
            assert!(
                (stamped - seeded).abs() < SAME_INSTANT_TOLERANCE,
                "case {:?}: a refused write must leave the last update at {seeded}, got \
                 {stamped}",
                case.label
            );
        }
        // Nothing here touches the channel's creation instant, whatever the write did.
        assert_eq!(
            after["CreatedTimestamp"].as_f64(),
            before["CreatedTimestamp"].as_f64(),
            "case {:?}: CreatedTimestamp must survive the write, got {:?}",
            case.label,
            after["CreatedTimestamp"]
        );
    }
}
