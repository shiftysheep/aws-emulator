// SPDX-License-Identifier: CC0-1.0

//! What a signaling channel does with an Alexa offer NO master was attached to take, driven
//! over the channel's own WebSocket data plane.
//!
//! The rule these cases assert, one level above the recorded exchange (one channel, one offer,
//! one master connecting afterwards):
//!
//! > `SendAlexaOfferToMaster` accepts an offer whether or not a master holds the channel's
//! > socket — "the offer is delivered as soon as the master is connected to the specified
//! > signaling channel… If the master is not connected to the signaling channel, redelivery
//! > requests are made until the message expires"
//! > (`smithy_query(query="doc",shape="SendAlexaOfferToMaster")`) — so an offer no master took
//! > is RETAINED by the channel for its control-plane
//! > `SingleMasterConfiguration$MessageTtlSeconds`, "the period of time (in seconds) a
//! > signaling channel retains undelivered messages before they are discarded", and handed to
//! > the master that connects to that channel inside that window as the same signaling event
//! > the sender's own call would have delivered: `messageType` `SDP_OFFER`, `messagePayload`
//! > the base64 offer byte for byte, `senderClientId` the request's `SenderClientId`. Once the
//! > window has passed the offer is DISCARDED and no master is handed it.
//!
//! The rows differ along what the rule generalises over: the retention the channel was created
//! with (both published bounds of that member, 5..120, and a value between them), the sender-id
//! forms, the payload sizes, how many offers are held at once, and whether the window still
//! covers the offer when a master connects.
//!
//! The window boundary is driven on STATE rather than by waiting: a retained record carries
//! the instant the channel took it, so a case states that instant and reads what the attaching
//! master is handed, which needs no clock to pass. The end-to-end cases therefore run on
//! retentions far wider than the exchange they drive, so a loaded host costs nothing.
//!
//! The socket harness — the emulator, the control plane's create, the announced address, the
//! opening handshake and the frame reader — is this crate's one copy, in
//! [`crate::wss_signaling_plane`], so this suite drives the SAME plane that suite does.

use std::time::{Duration, SystemTime};

use serde_json::Value;
use service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice as signaling;
use signaling::state::session::{PeerConnection, SDP_OFFER};
use signaling::state::{
    ComAmazonawsKinesisvideosignalingAwsacuitysignalingserviceState as SignalingState,
    RetainedOffer, MAX_MESSAGE_TTL_SECS, MIN_MESSAGE_TTL_SECS,
};

use crate::wss_signaling_plane::{
    announced, b64, emulator, handshake, member, next_frame, register, ClientSocket,
};

/// One channel an end-to-end case runs on.
struct Row {
    case: &'static str,
    arn: &'static str,
    /// `SingleMasterConfiguration$MessageTtlSeconds` the channel is created with.
    message_ttl_secs: i32,
    /// The offers sent while NO master holds the channel's socket, in order: the sender and
    /// the base64 payload of each.
    offers: Vec<(&'static str, String)>,
}

/// The master's own connection to the channel's announced socket, as the camera's WebSocket
/// client opens it.
async fn master_socket(case: &str, announced: &str, channel_arn: &str) -> ClientSocket {
    handshake(case, announced, channel_arn, None)
        .await
        .unwrap_or_else(|status| {
            panic!("case {case:?}: the master's handshake must be completed, got HTTP {status}")
        })
}

/// RULE: an offer accepted with no master attached is handed to the master that connects
/// afterwards, as the same `SDP_OFFER` event, in the order the channel took them.
#[tokio::test]
async fn an_offer_held_with_no_master_reaches_the_master_that_connects_next() {
    let rows = vec![
        Row {
            case: "two senders held at once, at the highest retention",
            arn: "arn:aws:kinesisvideo:us-west-2:123456789012:channel/held-offer/1700000000",
            // The highest retention the control plane's own member admits (5..120).
            message_ttl_secs: MAX_MESSAGE_TTL_SECS,
            offers: vec![
                (
                    "alexa-1",
                    b64("v=0\r\no=- 1 1 IN IP4 203.0.113.1\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n"),
                ),
                (
                    "alexa.sender_2-X9",
                    b64(&"a=candidate:1 1 udp 2130706431 192.0.2.4 51820 typ host\r\n".repeat(20)),
                ),
            ],
        },
        Row {
            case: "a one-character sender at a retention between the bounds",
            arn: "arn:aws:kinesisvideo:ap-northeast-1:999999999999:channel/held-middling/7",
            message_ttl_secs: 60,
            offers: vec![("a", b64("v=0\r\na=recvonly\r\n"))],
        },
    ];

    let (engine, router) = emulator();
    for row in &rows {
        register(&engine, row.arn, row.message_ttl_secs);
    }
    let announced = announced(&engine).await;

    for row in &rows {
        // With NO peer attached every offer is still ACCEPTED, and carries no answer: no peer
        // described a session for it.
        for (sender, payload) in &row.offers {
            let case = format!("{}: the offer of {sender}", row.case);
            let (status, body) =
                crate::wss_signaling_plane::served_offer(&case, &router, row.arn, sender, payload)
                    .await;
            assert_eq!(
                status, 200,
                "case {case:?}: an offer with no master attached must be accepted, got \
                 {status} with {body}"
            );
            let answered = body.get("Answer").unwrap_or_else(|| {
                panic!("case {case:?}: the Answer member must be stated, got {body}")
            });
            assert!(
                answered.is_null(),
                "case {case:?}: no master answered, so Answer must carry no value, got \
                 {answered}"
            );
        }

        // The camera connects to the channel's announced MASTER socket afterwards, and is
        // handed what the channel was holding — in the order it took them.
        let mut master = master_socket(row.case, &announced, row.arn).await;
        for (sender, payload) in &row.offers {
            let case = format!("{}: the held offer of {sender}", row.case);
            let delivered = next_frame(&case, &mut master).await.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no SDP_OFFER reached the master the channel was holding an \
                     offer for"
                )
            });
            assert_eq!(
                member(&delivered, "messageType").as_deref(),
                Some(SDP_OFFER),
                "case {case:?}: expected an SDP offer, got {delivered}"
            );
            assert_eq!(
                member(&delivered, "senderClientId").as_deref(),
                Some(*sender),
                "case {case:?}: expected the request's SenderClientId, got {delivered}"
            );
            assert_eq!(
                member(&delivered, "messagePayload").as_deref(),
                Some(payload.as_str()),
                "case {case:?}: expected the offer as sent, byte for byte, got {delivered}"
            );
        }
        drop(master);
    }
}

/// RULE, the window's two sides: an offer the channel's `MessageTtlSeconds` still covers is
/// handed to the master that attaches, and one it no longer covers is DISCARDED and handed to
/// nobody.
///
/// Driven on the channel record, so the instant the offer was taken is stated rather than
/// waited for: the rows span both published bounds of that member and a value between them,
/// each with an offer inside the window, at its edge and past it.
#[tokio::test]
async fn the_retention_window_decides_what_an_attaching_master_is_handed() {
    const ARN: &str = "arn:aws:kinesisvideo:us-east-1:123456789012:channel/window/1700000000";

    let cases: &[(&str, i32, u64, bool)] = &[
        ("the lowest retention, a fresh offer", MIN_MESSAGE_TTL_SECS, 0, true),
        ("the lowest retention, one second left", MIN_MESSAGE_TTL_SECS, 4, true),
        ("the lowest retention, at the edge", MIN_MESSAGE_TTL_SECS, 5, false),
        ("the lowest retention, past it", MIN_MESSAGE_TTL_SECS, 6, false),
        ("a retention between the bounds, inside", 60, 59, true),
        ("a retention between the bounds, past it", 60, 61, false),
        ("the highest retention, inside", MAX_MESSAGE_TTL_SECS, 119, true),
        ("the highest retention, past it", MAX_MESSAGE_TTL_SECS, 121, false),
    ];

    let (engine, _router) = emulator();
    let state = engine.state::<SignalingState>();
    let payload = b64("v=0\r\no=- 9 9 IN IP4 198.51.100.21\r\n");

    for (case, message_ttl_secs, taken_secs_ago, delivered) in cases {
        register(&engine, ARN, *message_ttl_secs);
        let now = SystemTime::now();
        let (peer, mut queued) = PeerConnection::new();
        {
            let mut store = state.lock();
            let channel = store
                .resolve_channel_mut(ARN)
                .unwrap_or_else(|error| panic!("case {case:?}: {error:?}"));
            channel.retain_offer(RetainedOffer {
                sender_client_id: "alexa-1".to_string(),
                message_payload: payload.clone(),
                received_at: now - Duration::from_secs(*taken_secs_ago),
            });
            assert!(
                channel.attach_master(peer, now).is_some(),
                "case {case:?}: the channel must take the master that connected"
            );
            assert!(
                channel.retained.is_empty(),
                "case {case:?}: the channel must hold nothing back after an attach, got {:?} \
                 retained",
                channel.retained.len()
            );
        }

        let handed = queued.try_recv().ok();
        assert_eq!(
            handed.is_some(),
            *delivered,
            "case {case:?}: expected the attaching master to be handed the offer == \
             {delivered}, got {handed:?}"
        );
        if let Some(frame) = handed {
            let frame: Value = serde_json::from_str(&frame)
                .unwrap_or_else(|error| panic!("case {case:?}: frame is not JSON ({error})"));
            assert_eq!(
                (
                    member(&frame, "messageType"),
                    member(&frame, "senderClientId"),
                    member(&frame, "messagePayload"),
                ),
                (
                    Some(SDP_OFFER.to_string()),
                    Some("alexa-1".to_string()),
                    Some(payload.clone()),
                ),
                "case {case:?}: expected the offer as sent, got {frame}"
            );
        }

        // The channel is dropped between rows, so each one runs on a channel of its own
        // retention with no peer attached.
        let mut store = state.lock();
        assert!(
            store.forget_channel(ARN),
            "case {case:?}: the channel must have been registered"
        );
    }
}
