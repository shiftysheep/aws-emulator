Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 105736ec2ee39b705670a7430510349118d9d442

# Collapse the second copy of the digest-to-UUID and epoch-nanos computations in the state module

_Filed: 2026-12-24T11:50:54Z_
_Operation: CreateMeeting | Class: maintainability_

> _Note: this issue was identified against the code base at commit `105736ec2ee39b705670a7430510349118d9d442`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate computes "SHA-256 a label, take the leading sixteen bytes, render them through the workspace's shared version-4 UUID layout" in TWO places, and "nanoseconds since the Unix epoch, 0 when the clock is before the epoch" in two places as well.

`state.rs::guid_from` mints every `MeetingId` and `AttendeeId` this service hands out (reached from `CreateMeeting` through `create_meeting` -> `mint_meeting_id`, and from every attendee-creating route through `mint_attendee_id`). `state/meeting_notifications.rs::record_id` mints the `id` of every notification record the SAME handlers render (`CreateMeeting` renders `MeetingEvent::MeetingStarted` in the same call), and it re-states the identical three steps inline: digest, leading sixteen bytes, `uuid_from_random_bytes`. Likewise `state.rs::clock_nanos` and `meeting_notifications.rs::nanos_since_epoch` are the same `duration_since(UNIX_EPOCH).map_or(0, as_nanos)` computation, one reading the clock itself and one taking the instant.

The crate already recognised this class of drift once: the id-rendering LAYOUT was consolidated into `service_common::uuid_from_random_bytes` after each path stated it for itself (see the test's own history note). What is left is the derivation around it, and the two copies can drift the same way the layout did — a change to how many digest bytes an id is built from, or to how a pre-epoch clock is handled, would reach one minting path and not the other.

`record_id` can call `guid_from(&format!("chime meeting event/..."))` (a child module reaches its parent's private items through the existing `use super::*`), and `clock_nanos()` can be `nanos_since_epoch(SystemTime::now())`. Both copies produce byte-identical output today, so no response and no test changes.

## Evidence

Copy 1 — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:1225-1230:
```
fn guid_from(label: &str) -> String {
    let digest = Sha256::digest(label.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    ::service_common::uuid_from_random_bytes(bytes)
}
```
Copy 2 — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_notifications.rs:366-385:
```
fn record_id(stored: &StoredMeeting, event: &MeetingEvent<'_>, at: SystemTime) -> String {
    ...
    let digest = Sha256::digest(
        format!(
            "chime meeting event/{}/{}/{attendee}/{}",
            stored.meeting.meeting_arn.as_deref().unwrap_or_default(),
            event.event_type(),
            nanos_since_epoch(at)
        )
        .as_bytes(),
    );
    let mut bytes = [0_u8; 16];
    for (slot, byte) in bytes.iter_mut().zip(digest) {
        *slot = byte;
    }
    ::service_common::uuid_from_random_bytes(bytes)
}
```
The state module's own doc already names the pairing — state.rs:1222-1224: "comes from [`::service_common::uuid_from_random_bytes`], the one statement of it this workspace keeps, which is also what this crate renders an event record's id with."

Second pair — state.rs:1234-1238:
```
fn clock_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos())
}
```
versus state/meeting_notifications.rs:395-398:
```
fn nanos_since_epoch(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos())
}
```

Test coverage that must stay unchanged: tests/all/minted_id_one_uuid_rendering.rs drives BOTH paths in one run — its module doc says "Both id-minting paths of this crate are driven, since each used to state that layout for itself: the store's own minting primitive, reached through every creation route (`CreateMeeting`, `CreateAttendee`, `BatchCreateAttendee`, `CreateMeetingWithAttendees`), and the record id rendered for a meeting's notification targets" (tests/all/minted_id_one_uuid_rendering.rs:15-18), and it asserts each id re-renders from the bytes it spells (lines 103-108) and that no two calls mint the same value (lines 109-113). tests/all/minted_attendee_events_one_rendering.rs covers the record ids of the attendee events the two list routes owe.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs and read `guid_from` (lines 1225-1230) and `clock_nanos` (lines 1234-1238).
2. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_notifications.rs and read `record_id` (lines 366-385) and `nanos_since_epoch` (lines 395-398).
3. Observe that `record_id` repeats `guid_from`'s three steps (SHA-256 of a label, leading 16 bytes, `service_common::uuid_from_random_bytes`) inline instead of calling it, and that the epoch-nanos computation exists twice.
4. Confirm the copies are reachable from one call: `CreateMeeting` mints its `MeetingId` through `guid_from` and renders the `MeetingStarted` record id through `record_id` in the same handler (src/ops/create_meeting.rs:266-302).
5. Confirm a fix is behaviour-preserving: both copies take the leading sixteen bytes of the same digest and hand them to the same shared renderer, so routing `record_id` through `guid_from` leaves every payload byte-identical and tests/all/minted_id_one_uuid_rendering.rs still passes unchanged.
