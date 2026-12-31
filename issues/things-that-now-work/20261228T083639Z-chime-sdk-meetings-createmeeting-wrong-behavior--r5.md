Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 3842dc46a1edabaafa998f68f5b93c4d5055971b

# The shared create path's own comment says a meeting's MediaPlacement "names the address that request reached this emulator at", which the authority function it points at, the create handler's own header and the suite that pins the rule all contradict

_Filed: 2026-12-28T08:36:39Z_
_Operation: CreateMeeting | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3842dc46a1edabaafa998f68f5b93c4d5055971b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::create_meeting` in `src/state/meeting_creation.rs` is the ONE place both creates mint and persist the meeting record (`CreateMeeting` calls it at `src/ops/create_meeting.rs:271`, `CreateMeetingWithAttendees` at `src/ops/create_meeting_with_attendees.rs:351`). The comment over the `Meeting` literal it builds states the rule for the member it deliberately leaves unstored: `MediaPlacement` "is composed for the request that reads the meeting (`StoredMeeting::announced_meeting`) and names the address that request reached this emulator at."

The function it names does not do that. `announced_meeting` composes the set on `announced_authority(ctx)`, which is `service_common::data_plane_addressing::emulator_endpoint_authority(ctx)` — the emulator's one published base — and whose own doc says in as many words that it "does not depend on which host the request that read the meeting carried, so every reader of one meeting is told the same endpoints". So the create path's record of the rule makes the announced endpoints a function of the reading request's Host, which is the opposite of what the code under it implements.

The contradiction is also internal to the create path itself: `create_meeting.rs`'s own header promises the `MediaPlacement` is "derived from that id (so every later read reports the same values)", and the handler's own comment at the projection says the answer is "exactly what a later `GetMeeting` reads back" — both unconditional, and both false if the authority came from the reading request's host.

No response changes: the behaviour is the one `media_endpoints.rs` states and the suite pins. The defect is that the crate's statement of this rule at the place the record is MINTED is self-contradictory, so a fixer who trusts `meeting_creation.rs:159-163` would take the authority to be Host-derived — or "fix" it to be — and break the guarantee the sibling doc states and the suite pins.

Note on scope: an already-open issue (`20261227T162028Z-chime-sdk-meetings-getmeeting-wrong-behavior`) records the SAME false claim in a different file and a different wording, `src/ops/get_meeting.rs:152-155` ("on the address this caller reached the emulator at"); its reproduction steps enumerate only that file, so this second copy — on the shared create/mint path, with different wording — survives a fix of that one.

## Evidence

The claim, on the shared create path — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs:158-164:
```
    let meeting = Meeting {
        // Server-owned: the ARN is DERIVED from the minted id, never taken from the
        // request. `MediaPlacement` is NOT stored: every one of its members is an address
        // a client dials, so it is composed for the request that reads the meeting
        // (`StoredMeeting::announced_meeting`) and names the address that request reached
        // this emulator at.
        media_placement: None,
```

The projection it names — src/state/media_endpoints.rs:90-101:
```
    pub fn announced_meeting(
        &self,
        ctx: &::smithy_server_runtime::OperationContext<'_>,
    ) -> Meeting {
        let mut meeting = self.meeting.clone();
        meeting.media_placement = Some(media_placement(
            &announced_authority(ctx),
            meeting.meeting_id.as_deref().unwrap_or_default(),
        ));
```

and the authority it composes on, whose doc states the OPPOSITE rule — src/state/media_endpoints.rs:240-246:
```
/// It does not depend on which host the request that read the meeting carried, so every
/// reader of one meeting is told the same endpoints — which is what makes `GetMeeting` equal
/// to what `CreateMeeting` returned, and what lets one client hand a `MeetingId` to another.
#[must_use]
pub fn announced_authority(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx)
}
```

The create handler's own header, unconditional — src/ops/create_meeting.rs:4-6:
```
//! Mints a meeting and PERSISTS it: the `MeetingId` is a fresh `GuidString`, the
//! `MediaPlacement` and the `MeetingArn` are derived from that id (so every later read
//! reports the same values), and the record the response carries is the one read back out
//! of the store.
```
and the comment over its own projection — src/ops/create_meeting.rs:290-291:
```
        // Project the response from the STORED record, so what the caller sees is exactly
        // what a later `GetMeeting` reads back.
```

That `create_meeting` is the path both creates take — src/ops/create_meeting.rs:271 `let meeting_id = crate::state::create_meeting(` and src/ops/create_meeting_with_attendees.rs:351 `let meeting_id = crate::state::create_meeting(`.

Test coverage of the implemented rule, which must stay unchanged: tests/all/meeting_projection.rs — its header states "never an address that depends on which host one request addressed" (lines 20-23), and its suite reads one meeting through three different `Host` values asserting the identical `MediaPlacement` each time (lines 744-762).

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs and read the comment at lines 159-163: the MediaPlacement "names the address that request reached this emulator at".
2. Follow the function it names into src/state/media_endpoints.rs:90-101 (`announced_meeting`) and then into `announced_authority` at lines 244-246.
3. Read `announced_authority`'s doc at lines 240-242: "It does not depend on which host the request that read the meeting carried" — and services/common/src/data_plane_addressing.rs's `emulator_endpoint_authority`, which reads `ctx.endpoint()` (the published base), never the request's Host.
4. Read src/ops/create_meeting.rs:4-6 and 290-291: both state the guarantee unconditionally ("every later read reports the same values", "exactly what a later `GetMeeting` reads back"), which cannot hold if the authority were the reading request's host.
5. Confirm the comment governs BOTH creates: src/ops/create_meeting.rs:271 and src/ops/create_meeting_with_attendees.rs:351 both call `crate::state::create_meeting`.
6. Run tests/all/meeting_projection.rs: one meeting read through three different `Host` values is asserted to report the identical MediaPlacement (lines 744-762), so the implemented rule is the sibling doc's, not this comment's.
