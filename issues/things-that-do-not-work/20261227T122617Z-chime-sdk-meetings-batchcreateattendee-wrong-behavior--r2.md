Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 2cb412a52056611e36ceb68e98e6eaaa3fb92f29

# The bound table in state.rs names only CreateAttendee as refused by the per-meeting attendee ceiling, while both batch creation routes are refused by it and attendee_capacity_refusal's own doc four hundred lines below says so

_Filed: 2026-12-27T12:26:17Z_
_Operation: BatchCreateAttendee | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2cb412a52056611e36ceb68e98e6eaaa3fb92f29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs`'s module header is the crate's one record of WHICH operations each bounded store concerns: the "Every store here is bounded" table states, per store, the ceiling and what RELEASES it or is REFUSED by it. Its two rows are written to different standards and the second one is wrong.

The `meetings` row enumerates every creator the store ceiling refuses — "either create — `CreateMeeting` and `CreateMeetingWithAttendees`". The row immediately under it, for `StoredMeeting::attendees` under `attendee_ceiling`, names `CreateAttendee` alone. But all THREE creation routes are refused by that per-meeting ceiling: `BatchCreateAttendee` and `CreateMeetingWithAttendees` each read `crate::state::attendee_capacity_refusal` over their whole request before anything is minted, and `admit_attendee` reads it again per item for the single-item route. So the table's per-meeting row omits two of the three operations whose refusal it exists to record — and it is contradicted twice inside the same crate: by `attendee_capacity_refusal`'s own doc ("Every operation that adds attendees to a meeting — one at a time or in a batch — reads this one verdict") and by `attendee_admission`'s step 4 ("a batch judges its WHOLE request against it before anything is minted ([`attendee_capacity_refusal`]) and refuses the batch as a whole").

The same header's opening sentence has the same defect: it names `CreateMeeting`, `GetMeeting`, `DeleteMeeting`, `CreateAttendee`, `GetAttendee`, `ListAttendees` and `DeleteAttendee` as the operations that "all read and write the one [`StoredMeeting`] map held here", while `CreateMeetingWithAttendees`, `BatchCreateAttendee`, `UpdateAttendeeCapabilities`, `BatchUpdateAttendeeCapabilitiesExcept`, `StartMeetingTranscription` and `StopMeetingTranscription` all write that very map too (and the three tagging routes read it through `tagging_refusal`).

No response changes. The defect is that the crate's own record of which operations are governed by this store's ceiling cannot be trusted by the next reader or fixer: a fixer changing the attendee ceiling, or auditing which routes it bounds, is told by the table that only `CreateAttendee` is refused by it, which the crate's own tests disprove — the same census drift this crate already records having suffered over the per-item attendee rule (`src/state/attendee_admission.rs:33-38`).

## Evidence

The table — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:23-26`:
```
//! | store | ceiling | release |
//! |---|---|---|
//! | [`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meetings`] | [`MAX_MEETINGS`] | `DeleteMeeting`, or either create — `CreateMeeting` and `CreateMeetingWithAttendees` — is refused ([`meeting_capacity_refusal`]) |
//! | [`StoredMeeting::attendees`] | [`attendee_ceiling`] per meeting | `DeleteAttendee`/`DeleteMeeting`, or `CreateAttendee` is refused |
```

The same file, contradicting that row — `src/state.rs:529-530` (doc of `attendee_capacity_refusal`):
```
/// still fit. Every operation that adds attendees to a meeting — one at a time or in a
/// batch — reads this one verdict, so none of them can admit what another would refuse.
```

And a third statement — `src/state/attendee_admission.rs:21-24`:
```
//! 4. the meeting's attendee ceiling refuses the item that would take it past it, so no
//!    path mints an attendee a meeting's quota does not admit. The ceiling limits the
//!    MEETING rather than an item, so a batch judges its WHOLE request against it before
//!    anything is minted ([`attendee_capacity_refusal`]) and refuses the batch as a whole;
```

The two omitted call sites, both answering the ceiling's `LimitExceededException`:

`src/ops/batch_create_attendee.rs:251-257`:
```
        if let Some(refusal) =
            crate::state::attendee_capacity_refusal(meeting.attendees.len(), incoming, ceiling)
        {
            return Err(
                BatchCreateAttendeeErrorModeled::LimitExceededException(refusal).into(),
            );
        }
```

`src/ops/create_meeting_with_attendees.rs:341-345`:
```
        if let Some(refusal) = crate::state::attendee_capacity_refusal(0, incoming, ceiling) {
            return Err(
                CreateMeetingWithAttendeesErrorModeled::LimitExceededException(refusal).into(),
            );
        }
```

The opening census — `src/state.rs:5-8`:
```
//! The meeting is this service's primary resource and its attendees live INSIDE it, so
//! `CreateMeeting`, `GetMeeting`, `DeleteMeeting`, `CreateAttendee`, `GetAttendee`,
//! `ListAttendees` and `DeleteAttendee` all read and write the one [`StoredMeeting`] map
//! held here.
```
while e.g. `src/ops/batch_update_attendee_capabilities_except.rs:251-259` writes that map (`meeting.attendees.iter_mut()` … `attendee.capabilities = Some(...)`) and `src/ops/start_meeting_transcription.rs:234-239` writes it (`stored.transcription = Some(...)`).

Test coverage that must stay unchanged, and which pins the behaviour the table misstates: `tests/all/attendee_capacity_admissible_items.rs:17` ("(`BatchCreateAttendee` into a stored meeting and `CreateMeetingWithAttendees` into the …"), its `Route::BatchCreateAttendee` / `Route::CreateMeetingWithAttendees` rows and its expected sentence at line 57 (`"Exceeded maximum number of attendees ({ceiling}) in a meeting"`), plus `tests/all/meeting_ceiling_one_verdict.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs and read the "Every store here is bounded" table (lines 18-28): the `meetings` row names both creates, the `StoredMeeting::attendees` row names only `CreateAttendee`.
2. Read the doc of `attendee_capacity_refusal` in the same file (lines 522-540): "Every operation that adds attendees to a meeting — one at a time or in a batch — reads this one verdict".
3. Run `grep -rn 'attendee_capacity_refusal' services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src`: three callers — src/ops/batch_create_attendee.rs:252, src/ops/create_meeting_with_attendees.rs:341 and src/state/attendee_admission.rs:445 (the per-item step the single-item route reaches) — against the one name the table row carries.
4. Read src/state/attendee_admission.rs:21-24, which states the batch half of the rule the table row omits.
5. Read state.rs:5-8 and compare its seven-operation list against the writers of `store.meetings` / `meeting.attendees`: `grep -rn 'meetings.get_mut\|attendees.iter_mut\|attendees.remove\|stored.transcription' services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops` names BatchUpdateAttendeeCapabilitiesExcept, UpdateAttendeeCapabilities, DeleteAttendee and both transcription operations, five of which the sentence does not list.
