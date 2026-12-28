Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 13c2fa0f07fe56fbbb09d4b262065ac714355bb4

# GetMeeting's handler comment says its MediaPlacement is composed on "the address this caller reached the emulator at", which the projection it calls, its own file header and the suite that pins the rule all contradict

_Filed: 2026-12-27T16:20:28Z_
_Operation: GetMeeting | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `13c2fa0f07fe56fbbb09d4b262065ac714355bb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetMeeting` projects a meeting through `StoredMeeting::announced_meeting`, whose authority comes from `crate::state::announced_authority` -> `service_common::data_plane_addressing::emulator_endpoint_authority(ctx)`. That value is the emulator's one published base and is explicitly documented as NOT depending on which host the reading request carried; the crate relies on that to make `GetMeeting` report exactly the endpoints the create returned.

The comment sitting directly over the projection in `get_meeting.rs` states the opposite rule: that the `MediaPlacement` is composed "on the address this caller reached the emulator at", and that it equals the create's answer only "to a caller reached there". That makes `GetMeeting`'s reported endpoints a function of the request's Host, and makes equality with the create conditional on both callers having used the same host.

The contradiction is three-fold inside this crate: (1) the same file's own header says the read is "byte-for-byte the record `CreateMeeting` returned" — unconditionally, with no host qualifier; (2) `src/state/media_endpoints.rs` states the rule the code actually implements, in the doc of the very function `announced_meeting` calls; (3) the crate's own suite pins the implemented rule, reading one meeting through three different `Host` values and asserting the same `MediaPlacement` every time.

No response changes — the behaviour is the one `media_endpoints.rs` and the suite describe. The defect is that the crate's record of this rule is self-contradictory at the one handler a reader goes to first: a fixer who trusts `get_meeting.rs:153-155` would take `announced_authority` to be Host-derived (or "fix" it to be), which would break the guarantee the sibling doc states and the suite pins. Either the comment is wrong, or the handler is — and the test says it is the comment.

## Evidence

The handler comment — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/get_meeting.rs:152-155`:
```
        // A pure read: it returns the stored record and changes nothing, so a later
        // caller sees exactly what this one did. The `MediaPlacement` it reports is
        // composed for THIS request, on the address this caller reached the emulator at,
        // which is the same set the create announced to a caller reached there.
```
and the call it sits over, `src/ops/get_meeting.rs:163-165`:
```
        Ok(GetMeetingOutput {
            meeting: Some(stored.announced_meeting(ctx)),
        })
```

The same file's own header, with no host qualifier — `src/ops/get_meeting.rs:3-5`:
```
//! @op GetMeeting
//! Reports the PERSISTED meeting: a pure read of the store, byte-for-byte the record
//! `CreateMeeting` returned.
```

The projection's own doc, stating the opposite rule — `src/state/media_endpoints.rs:240-242` (doc of `announced_authority`, which `announced_meeting` calls at line 96):
```
/// It does not depend on which host the request that read the meeting carried, so every
/// reader of one meeting is told the same endpoints — which is what makes `GetMeeting` equal
/// to what `CreateMeeting` returned, and what lets one client hand a `MeetingId` to another.
```

And the value it returns — `src/state/media_endpoints.rs:244-246`:
```
pub fn announced_authority(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx)
}
```
whose own definition reads only the published base, never the request host — `services/common/src/data_plane_addressing.rs:458-466`:
```
/// It is the data port's own published base, so it does not depend on which host the
/// request that read it carried: an endpoint discovered through an in-process call is
/// published at the same address as one a client discovered itself.
#[must_use]
pub fn emulator_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    url_authority(ctx.endpoint().as_str()).to_string()
}
```

Test coverage that pins the implemented rule and must stay unchanged — `tests/all/meeting_projection.rs:718-723`:
```
/// Rule 3's other half: the announced endpoints are the DEPLOYMENT's one address, so two
/// clients that reached this emulator at different hosts are told the same set for one
```
with `src/.../tests/all/meeting_projection.rs:744-762` reading one meeting through three hosts and asserting the create's set each time, and `tests/all/meeting_projection.rs:521-563`, whose rows pair a client `host: Some("127.0.0.1:9297")` with `authority: "emulator.invalid"` — the announced authority differing from the host the client addressed. The suite header states the rule at `tests/all/meeting_projection.rs:20-23`: "never an address that depends on which host one request addressed."

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/get_meeting.rs and read lines 152-155: the MediaPlacement is said to be composed "on the address this caller reached the emulator at", equal to the create's answer only "to a caller reached there".
2. Read lines 3-5 of the same file: the read is "byte-for-byte the record `CreateMeeting` returned" — unconditional, with no such qualifier.
3. Follow the call at line 164 (`stored.announced_meeting(ctx)`) into src/state/media_endpoints.rs:90-101, then into `announced_authority` at lines 244-246, and read its doc at lines 240-242: "It does not depend on which host the request that read the meeting carried."
4. Follow that into services/common/src/data_plane_addressing.rs:449-466: `emulator_endpoint_authority` reads `ctx.endpoint()` — the published base — and its doc repeats that it does not depend on the request's host.
5. Run the suite that pins it: tests/all/meeting_projection.rs::two_callers_of_one_meeting_are_told_the_same_endpoints reads one meeting through `127.0.0.1:40305`, `localhost:9297` and a third host and asserts the identical MediaPlacement each time (line 759 asserts the authority `"127.0.0.1:40305"` for all of them), and ::every_announced_media_endpoint_names_an_address_this_emulator_answers_on drives rows whose client `host` differs from the asserted `authority` (lines 529-533).
