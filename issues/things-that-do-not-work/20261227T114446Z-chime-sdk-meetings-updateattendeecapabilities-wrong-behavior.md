Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# The absent-meeting refusal census in state.rs names five readers while ten call sites raise it, and contradicts the sibling census four lines of code away

_Filed: 2026-12-27T11:44:46Z_
_Operation: UpdateAttendeeCapabilities | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` carries two censuses of WHICH operations raise the two halves of the single-attendee lookup rule, and they disagree with each other and with the code.

`not_found` (the `NotFoundException` every absent-meeting refusal is worded by) claims its readers are exactly five operations: `GetMeeting`, `ListAttendees`, `CreateAttendee`, `GetAttendee`, `DeleteAttendee`. The sibling payload `attendee_not_in_meeting` — the OTHER arm of the very same `addressed_attendee` rule — names three: `GetAttendee`, `DeleteAttendee`, `UpdateAttendeeCapabilities`. Both arms are returned by the one function `ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::addressed_attendee`, so every operation that reads it reaches BOTH: `UpdateAttendeeCapabilities` is named in one census and omitted from the other although it raises the absent-meeting refusal through exactly the same call.

Beyond that pair, four more handlers and the media plane raise `meeting_absent` and appear in neither list: `BatchCreateAttendee`, `BatchUpdateAttendeeCapabilitiesExcept`, `StartMeetingTranscription`, `StopMeetingTranscription` and `service/media_plane.rs`. Ten call sites, a census of five. `meeting_absent`'s own doc states the correct scope ("for every operation that resolves a `MeetingId`"), so the crate contains three mutually inconsistent statements of one fact — the same drift this crate records having already suffered over the per-item attendee rule (`src/state/attendee_admission.rs:33-38`). No response changes; the defect is that the crate's own record of which operations share this refusal cannot be trusted by the next reader or fixer.

## Evidence

Census A — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:402-405`:
```
/// of the ids it passed was the absent one. One function so every reader of a missing
/// meeting (`GetMeeting`, `ListAttendees`, `CreateAttendee`, `GetAttendee`,
/// `DeleteAttendee`) words the refusal identically. An `AttendeeId` absent from a meeting
/// that EXISTS is not this refusal: see [`attendee_not_in_meeting`].
```

Census B, the other arm of the same rule — `src/state.rs:470-473`:
```
/// reading it stops retrying the id and re-joins instead. Every operation that resolves an
/// `AttendeeId` inside a live meeting (`GetAttendee`, `DeleteAttendee`,
/// `UpdateAttendeeCapabilities`) raises THIS payload, so the three cannot word one refusal
/// three ways.
```

Both arms come from ONE function — `src/state/attendee_lookup.rs:74-83`:
```
            return Err(AddressedAttendeeRefusal::NotInMeeting(
                attendee_not_in_meeting(attendee_id, meeting_id),
            ));
        }
        // Step (2): nothing about the attendee is known here, so the absent meeting is the
        // only fact there is to report.
        Err(AddressedAttendeeRefusal::MeetingAbsent(
            self.meeting_absent(meeting_id),
        ))
```
and `UpdateAttendeeCapabilities` reads it — `src/ops/update_attendee_capabilities.rs:265-269`:
```
        if let Some(refusal) =
            store.addressed_attendee_refusal(&input.meeting_id, &input.attendee_id)
        {
            return Err(refused(refusal));
        }
```

The correct scope is stated a third time, differently — `src/state.rs:919-920`:
```
    /// distinction is the store's to make, so it is made once, here, for every operation
    /// that resolves a `MeetingId`.
```

Call sites census A omits entirely (`grep -n 'meeting_absent' src/`):
- `src/ops/batch_create_attendee.rs:219`: `store.meeting_absent(&input.meeting_id),`
- `src/ops/batch_update_attendee_capabilities_except.rs:214`: `store.meeting_absent(&input.meeting_id),`
- `src/ops/start_meeting_transcription.rs:243`: `store.meeting_absent(&input.meeting_id),`
- `src/ops/stop_meeting_transcription.rs:203`: `store.meeting_absent(&input.meeting_id),`
- `src/service/media_plane.rs:264`: `let absent = store.meeting_absent(meeting_id);`

Test coverage of the refusal itself, which must stay unchanged: `tests/all/not_found_message.rs`, `tests/all/attendee_outside_its_meeting.rs`, `tests/all/meeting_transcription.rs:1027-1028` (asserts `Meeting <{UNKNOWN_MEETING_ID}> not found` for `StartMeetingTranscription`, an operation census A does not list).

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs and read the doc of `not_found` (lines 397-405): it enumerates five readers of a missing meeting.
2. Read the doc of `attendee_not_in_meeting` in the same file (lines 460-481): it enumerates three operations, including `UpdateAttendeeCapabilities`, which census A omits.
3. Open src/state/attendee_lookup.rs and confirm both payloads are returned by the single `addressed_attendee` function (lines 56-84), so every one of its three readers raises both arms.
4. Run `grep -n 'meeting_absent' services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src -r`: ten call sites (seven handlers directly, plus attendee_lookup for the three single-attendee operations, plus media_plane.rs) against the five census A names.
5. Read `meeting_absent`'s own doc (lines 914-930): "for every operation that resolves a `MeetingId`" — a third, broader statement of the same fact.
