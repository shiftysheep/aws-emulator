Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 4320aea44d518a1cb959f266cf445a8df5caf742

# state.rs's census of the StoredMeeting map's readers and writers says GetAttendee/GetMeeting/ListAttendees WRITE it — the three handlers say they change nothing — and omits the nine other operations that do touch it

_Filed: 2026-12-28T16:10:06Z_
_Operation: GetAttendee | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4320aea44d518a1cb959f266cf445a8df5caf742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs`'s module header carries the crate's one census of which operations touch the single `StoredMeeting` map. It names seven operations and says they "all read and write" it. Both halves of that sentence are wrong against the code it sits above.

(1) Three of the seven it names are PURE READS, and each of those three handlers says so in its own body: `GetAttendee`, `GetMeeting` and `ListAttendees` each carry the comment "A pure read: ... changes nothing". So the state module asserts these operations write the map while the handlers assert they do not. For `GetAttendee` in particular the whole access path is `addressed_attendee`, which `src/state/attendee_lookup.rs:28-29` itself closes with "Reading only: nothing here writes".

(2) Nine further operations read or write that very map and appear in no census row: `CreateMeetingWithAttendees` and `BatchCreateAttendee` (both insert attendees through `admit_attendees`), `UpdateAttendeeCapabilities` and `BatchUpdateAttendeeCapabilitiesExcept` (both assign `attendee.capabilities`), `StartMeetingTranscription` and `StopMeetingTranscription` (both write `StoredMeeting::transcription`), and `TagResource`/`UntagResource`/`ListTagsForResource` (all three read the map through `tagging_address_refusal`). `service/media_plane.rs` reads it too.

No response changes. The defect is that the crate's one record of which operations share this map — the record a reader or fixer consults before changing the map's shape, its locking, or its bounds — names the wrong set in both directions, exactly the drift `src/state/attendee_admission.rs:33-38` records this crate as having already suffered once over the per-item attendee rule.

## Evidence

The census — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:5-10`:
```
//! The meeting is this service's primary resource and its attendees live INSIDE it, so
//! `CreateMeeting`, `GetMeeting`, `DeleteMeeting`, `CreateAttendee`, `GetAttendee`,
//! `ListAttendees` and `DeleteAttendee` all read and write the one [`StoredMeeting`] map
//! held here.
```

The three handlers it names as writers, which say they write nothing:
- `src/ops/get_attendee.rs:175`: `// A pure read: it returns the stored record and changes nothing.`
- `src/ops/get_meeting.rs:152-153`: `// A pure read: it returns the stored record and changes nothing, so a later` / `// caller sees exactly what this one did.`
- `src/ops/list_attendees.rs:169`: `// A pure read: it returns stored records and changes nothing.`

And the rule `GetAttendee` reaches the map through — `src/state/attendee_lookup.rs:28-29`:
```
//! Reading only: nothing here writes, so the three operations' refusals cost the caller
//! after them nothing.
```

Operations that touch the map and are in no row of the census:
- `src/ops/create_meeting_with_attendees.rs:386`: `} = crate::state::admit_attendees(` (inserts attendee records)
- `src/ops/batch_create_attendee.rs:272`: `} = crate::state::admit_attendees(`
- `src/ops/update_attendee_capabilities.rs:278`: `attendee.capabilities = Some(input.capabilities);`
- `src/ops/batch_update_attendee_capabilities_except.rs:258`: `attendee.capabilities = Some(input.capabilities.clone());`
- `src/ops/start_meeting_transcription.rs:239`: `stored.transcription = Some(input.transcription_configuration);`
- `src/ops/stop_meeting_transcription.rs:210`: `store.stop_transcription(&input.meeting_id);`
- `src/ops/tag_resource.rs:169`, `src/ops/untag_resource.rs:170`, `src/ops/list_tags_for_resource.rs:167`: `crate::state::tagging_address_refusal(&store, &tags, &input.resource_arn)` — which reads the map at `src/state/tagging.rs:187` (`store.tagging_refusal(resource_arn)` -> `self.meetings.get(id)`, `src/state.rs:981`)
- `src/service/media_plane.rs:261`: `let Some(meeting) = store.meetings.get(meeting_id) else {`

The crate's own record of this drift happening before — `src/state/attendee_admission.rs:33-38`:
```
//! One function for the three routes is the point: `CreateAttendee`,
//! `BatchCreateAttendee` and `CreateMeetingWithAttendees` each used to carry their own
//! copy of these steps, and the ORDER of steps 2 and 3 is exactly what each copy's
//! comment promised the other two also followed — a promise nothing enforced.
```

Test coverage of the behaviour, which must stay unchanged: `tests/all/meeting_attendee_lifecycle.rs`, `tests/all/attendee_outside_its_meeting.rs`, `tests/all/state_roundtrip.rs`, `tests/all/resource_tagging.rs`, `tests/all/meeting_transcription.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs and read lines 5-10: seven operations are said to "all read and write the one StoredMeeting map".
2. Open src/ops/get_attendee.rs (line 175), src/ops/get_meeting.rs (lines 152-153) and src/ops/list_attendees.rs (line 169): each of those three, named as a writer by the census, states "A pure read: ... changes nothing".
3. Open src/state/attendee_lookup.rs lines 28-29: the rule GetAttendee reaches the map through states "Reading only: nothing here writes".
4. Run `grep -rn 'store.meetings\|admit_attendees\|stop_transcription\|stored.transcription\|attendee.capabilities =' services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src` and compare the handler files it reports against the seven names in the census: CreateMeetingWithAttendees, BatchCreateAttendee, UpdateAttendeeCapabilities, BatchUpdateAttendeeCapabilitiesExcept, StartMeetingTranscription, StopMeetingTranscription, the three tagging routes and service/media_plane.rs all touch the map and appear in none of the four census rows at state.rs:23-28 either.
