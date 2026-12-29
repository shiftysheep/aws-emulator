// SPDX-License-Identifier: CC0-1.0

//! The ONE derivation behind every identifier this crate MINTS, driven through an operation on
//! each path that used to state it.
//!
//! The rule under test: an id this crate mints — a `MeetingId`, an `AttendeeId`, or the `id` of a
//! meeting-notification record — is the SHA-256 digest of the label it is derived from, cut to its
//! leading sixteen bytes and rendered in the workspace's one version-4 UUID layout, so the value
//! carries RFC 4122's version and variant bits and differs between two ids only because their
//! labels differ.
//!
//! Both paths that mint such an id are driven in ONE run, because each used to state that
//! derivation for itself: the store's own minting primitive, reached here through `CreateMeeting`
//! and `CreateAttendee`, and the record id rendered for the notification targets of that same
//! meeting, over every event kind a control-plane call makes due. What this suite states that
//! [`crate::minted_id_one_uuid_rendering`] does not is the DERIVATION rather than the rendering:
//! the version nibble and the variant bits in the positions RFC 4122 puts them, bytes that are a
//! digest's rather than a placeholder's, and a record id for each of the four event kinds — so the
//! sibling suite's creation routes are left to it and nothing of its table is restated here.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::call;

/// The Region every call below is signed for and every meeting is created in.
const REGION: &str = "us-east-1";

/// The version an id this crate mints carries, in the high nibble of its seventh byte: RFC 4122's
/// version 4, which is what the shared rendering stamps in.
const UUID_VERSION: u8 = 4;

/// The bits RFC 4122's variant occupies in the ninth byte, and the value they must carry.
const UUID_VARIANT_MASK: u8 = 0b1100_0000;
const UUID_VARIANT: u8 = 0b1000_0000;

/// The emulator under test, with the engine the store it wrote is read back through.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A `NotificationsConfiguration` naming one resource target of this emulator, so the meeting's
/// lifecycle changes are owed records — and therefore record ids — at all.
fn notification_targets() -> Value {
    json!({
        "SnsTopicArn": format!(
            "arn:aws:sns:{REGION}:{}:chime-meeting-events",
            ::engine::emulator_account_id()
        )
    })
}

/// `POST /meetings` with a configured notification target; answers the minted `MeetingId`.
async fn create_meeting(router: &MultiServiceRouter, token: &str) -> String {
    let reply = call(
        router,
        "POST",
        "/meetings",
        Some(&json!({
            "ClientRequestToken": token,
            "MediaRegion": REGION,
            "ExternalMeetingId": format!("ext-{token}"),
            "NotificationsConfiguration": notification_targets(),
        })),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "CreateMeeting {token:?}: expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    reply.body["Meeting"]["MeetingId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateMeeting {token:?}: no MeetingId in {:?}", reply.body))
        .to_string()
}

/// `POST /meetings/{MeetingId}/attendees`; answers the minted `AttendeeId`.
async fn create_attendee(router: &MultiServiceRouter, meeting_id: &str, user: &str) -> String {
    let reply = call(
        router,
        "POST",
        &format!("/meetings/{meeting_id}/attendees"),
        Some(&json!({ "ExternalUserId": user })),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "CreateAttendee {user:?}: expected 200, got {} with {:?}",
        reply.status, reply.body
    );
    reply.body["Attendee"]["AttendeeId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateAttendee {user:?}: no AttendeeId in {:?}", reply.body))
        .to_string()
}

/// Assert `id` came from the one derivation, and that no earlier minting in this run produced it.
///
/// The bytes are read back out of the id itself: re-rendering them through the workspace's one
/// statement of the layout and getting the id back is what pins the grouping and the alphabet, and
/// the two bit assertions beside it pin the version and variant the derivation stamps in.
fn assert_one_derivation(case: &str, id: &str, seen: &mut BTreeSet<String>) {
    let decoded = hex::decode(id.replace('-', ""))
        .unwrap_or_else(|_| panic!("case {case:?}: expected hexadecimal groups, got {id:?}"));
    let bytes = <[u8; 16]>::try_from(decoded.as_slice())
        .unwrap_or_else(|_| panic!("case {case:?}: expected sixteen bytes, got {id:?}"));
    assert_eq!(
        &::service_common::uuid_from_random_bytes(bytes),
        id,
        "case {case:?}: expected the shared version-4 UUID rendering of the bytes the id spells, \
         got {id:?}"
    );
    assert_eq!(
        bytes[6] >> 4,
        UUID_VERSION,
        "case {case:?}: expected version {UUID_VERSION} in the high nibble of byte 6, got {id:?}"
    );
    assert_eq!(
        bytes[8] & UUID_VARIANT_MASK,
        UUID_VARIANT,
        "case {case:?}: expected the RFC 4122 variant bits in byte 8, got {id:?}"
    );
    // The remaining bits are digest bytes, so they are not a placeholder: an id derived from
    // nothing would render as the all-zero bytes with the layout stamped on top.
    assert!(
        bytes.iter().any(|byte| *byte != 0),
        "case {case:?}: expected the leading bytes of a digest, got {id:?}"
    );
    assert!(
        seen.insert(id.to_string()),
        "case {case:?}: expected an id no earlier minting in this run produced, got {id:?}"
    );
}

/// The ids `CreateMeeting` and `CreateAttendee` mint, and the `id` of every record the same
/// meeting's notification target is owed, all come from the one derivation this crate keeps.
#[tokio::test]
async fn every_minted_identifier_comes_from_the_one_derivation() {
    let (router, engine) = emulator();
    let store = state::service_state(&*engine).expect("the Chime SDK Meetings store");
    // Every id minted anywhere in this run: no two mintings, on either path, may produce the same
    // value.
    let mut seen = BTreeSet::new();

    // The first path: the ids the store mints, through the operations that mint them.
    let meeting_id = create_meeting(&router, "tok-derivation").await;
    let mut attendees = Vec::new();
    for user in ["first", "second"] {
        attendees.push((user, create_attendee(&router, &meeting_id, user).await));
    }
    assert_one_derivation("CreateMeeting: MeetingId", &meeting_id, &mut seen);
    for (user, attendee_id) in &attendees {
        assert_one_derivation(
            &format!("CreateAttendee {user}: AttendeeId"),
            attendee_id,
            &mut seen,
        );
    }

    // The second path: the record ids the same meeting's configured target is owed, rendered
    // against the meeting AS STORED, over every event kind a control-plane call makes due. The
    // guard is taken and released inside this block, exactly as the handlers render under it.
    let record_ids: Vec<(String, String)> = {
        let held_store = store.lock();
        let stored = held_store
            .meetings
            .get(&meeting_id)
            .expect("the store holds the created meeting");
        let mut events = vec![state::MeetingEvent::MeetingStarted];
        for attendee in stored.attendees.values() {
            events.push(state::MeetingEvent::AttendeeAdded(attendee));
            events.push(state::MeetingEvent::AttendeeDeleted(attendee));
        }
        events.push(state::MeetingEvent::MeetingEnded);
        state::meeting_notifications(stored, events, REGION)
            .iter()
            .map(|record| {
                let payload: Value =
                    serde_json::from_str(record.payload()).expect("a rendered record is JSON");
                let attendee = payload["detail"]["attendeeId"]
                    .as_str()
                    .unwrap_or("the meeting itself")
                    .to_string();
                let case = format!("record id of {} for {attendee}", record.event_type());
                let id = payload["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no id in {payload:?}"))
                    .to_string();
                (case, id)
            })
            .collect()
    };
    // One record per event: the meeting starting and ending, and each attendee being added and
    // deleted.
    assert_eq!(
        record_ids.len(),
        2 + 2 * attendees.len(),
        "expected one record per event owed to the configured target, got {record_ids:?}"
    );
    for (case, id) in &record_ids {
        assert_one_derivation(case, id, &mut seen);
    }
}
