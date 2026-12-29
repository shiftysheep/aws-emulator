Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 832ef0fd983a6117785bfd5b6106a916f80cda95

# Delete the unused StoredMeeting::capability_write_refusal that two module docs still name as the verdict the creation routes read

_Filed: 2026-12-28T13:10:24Z_
_Operation: CreateAttendee | Class: maintainability_

> _Note: this issue was identified against the code base at commit `832ef0fd983a6117785bfd5b6106a916f80cda95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate keeps TWO entry points to the one replica capability-write verdict, and the one the documentation points readers at is dead code.

`crate::state::replica_capability_write_refusal(replica)` is the verdict itself. Every route that writes an attendee's capability set reaches it through `requested_capability_refusal(..)` — the two update handlers through `StoredMeeting::requested_capability_refusal`, the three creation routes through `attendee_capability_refusal` inside `admit_attendee`. `StoredMeeting::capability_write_refusal` is a second accessor for the same verdict that NO code in the crate calls any more: it was the pre-refactor entry point (see the fixed issue `20261206T045622Z-chime-sdk-meetings-createattendee-validation--r2`, whose fix folded the replica verdict into `requested_capability_refusal`), and the refactor left the accessor behind.

It is not merely unused: `src/state/attendee_admission.rs:12` and `src/ops/create_attendee.rs:16` both still tell a reader that step 2 of the attendee admission rule — the replica half — is judged by `StoredMeeting::capability_write_refusal`, and `src/state.rs:748` states that that accessor "reads it for a meeting the store holds". A reader following those links lands on a function that nothing in the request path executes, and a later change made to the dead accessor (its message, its `is_replica()` reading) would silently not reach any operation. The two copies can drift.

The fix is confined to the dead accessor and the doc links that name it: delete `StoredMeeting::capability_write_refusal` and point the two module docs and the `replica_capability_write_refusal` doc at the live path (`StoredMeeting::requested_capability_refusal` / `attendee_capability_refusal`). No response body, status, message or ordering changes, and no existing test changes.

## Evidence

The dead accessor and its claim — `src/state.rs:679-695`:
```
    /// The refusal a call that would set this meeting's attendees' capabilities earns, or
    /// `None` when the meeting is one whose capabilities may be set.
    ///
    /// A replica's attendees take their media from the primary ([`is_replica`]), so the
    /// capability set is not the replica's to write; every operation that writes an
    /// attendee's capability set reads this one verdict — the two update routes, and the
    /// three creation routes through [`admit_attendee`] — so neither a batch nor a create
    /// can set what a single-attendee update may not.
    pub fn capability_write_refusal(&self) -> Option<BadRequestException> {
        replica_capability_write_refusal(self.is_replica())
    }
```
The verdict the code actually reads — `src/state.rs:729-736`:
```
pub fn requested_capability_refusal(
    capabilities: &AttendeeCapabilities,
    replica: bool,
    features: Option<&MeetingFeaturesConfiguration>,
) -> Option<BadRequestException> {
    replica_capability_write_refusal(replica)
        .or_else(|| capability_problem(capabilities, features).map(bad_request))
}
```
and `src/state.rs:748-749`, which still names the dead accessor as the reader: "The one place that verdict is worded. [`StoredMeeting::capability_write_refusal`] reads it for a meeting the store holds".

The two docs that send a reader to it:
- `src/state/attendee_admission.rs:10-13`: "a capability set the ITEM carries is judged against the MEETING — first against whether that meeting's attendees' capabilities are its to set at all ([`StoredMeeting::capability_write_refusal`]), then against its features"
- `src/ops/create_attendee.rs:14-17`: "A `Capabilities` set this meeting's attendees' capabilities are not the meeting's to hold — a meeting that REPLICATES another's media ([`crate::state::StoredMeeting::capability_write_refusal`]) — or that the meeting's `MeetingFeatures` do not admit is refused the same way"

What the request paths really call:
- `src/state/attendee_admission.rs:422-424` (step 2 of `admit_attendee`): `if let Some(refusal) = attendee_capability_refusal(item.capabilities.as_ref(), replica, features)` → `src/state/attendee_admission.rs:234`: `requested_capability_refusal(requested, replica, features).map(AttendeeRefusal::BadRequest)`
- `src/ops/update_attendee_capabilities.rs:251-254`: `store.meetings.get(&input.meeting_id).and_then(|meeting| meeting.requested_capability_refusal(&input.capabilities))`
- `src/ops/batch_update_attendee_capabilities_except.rs:227`: `if let Some(refusal) = meeting.requested_capability_refusal(&input.capabilities)`

`grep -n 'capability_write_refusal'` over the crate matches only the definition (`src/state.rs:693`) and three DOC references (`src/state.rs:748`, `src/state/attendee_admission.rs:12`, `src/ops/create_attendee.rs:16`) — no call site; `replica_capability_write_refusal` is matched at `src/state.rs:722`, `:734`, `:751` and `:694`.

Test coverage that must stay unchanged: `tests/all/replica_attendee_capability_creation.rs`, `tests/all/batch_update_attendee_capabilities_except.rs` (`a_replica_meeting_refuses_every_capability_write`, `REPLICA_REFUSAL = "Cannot set capabilities for replica meeting attendees"`), `tests/all/capability_set_precedence.rs`, `tests/all/capability_refusal_message.rs` and `tests/all/attendee_capabilities.rs` — all of them exercise the live path only.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_attendee.rs:16` and follow the doc link it gives for the replica refusal, `crate::state::StoredMeeting::capability_write_refusal`.
2. Run `grep -rn 'capability_write_refusal' services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice` — the only hits are the definition at `src/state.rs:693` and three doc comments; no handler and no state function calls it.
3. Read the path `CreateAttendee` really takes: `src/ops/create_attendee.rs:223` → `admit_attendee` → `src/state/attendee_admission.rs:422` `attendee_capability_refusal` → `src/state.rs:734` `replica_capability_write_refusal` — the verdict is reached without the documented accessor.
4. Delete `StoredMeeting::capability_write_refusal` and re-point the three doc references at `StoredMeeting::requested_capability_refusal` / `attendee_capability_refusal`; the crate's test suite passes unchanged.
