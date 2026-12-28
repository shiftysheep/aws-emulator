Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# default_capabilities' own doc says every undocumented meeting defaults all three capabilities to SendReceive, while the code under it defaults content and video to None

_Filed: 2026-12-27T11:44:46Z_
_Operation: CreateAttendee | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::default_capabilities` is the one place this crate resolves the capability set an attendee created WITHOUT a `Capabilities` member gets — reached from `CreateAttendee`, `BatchCreateAttendee` and `CreateMeetingWithAttendees` through `admit_attendee`. Its doc comment states the rule in two sentences: the documented `Video:None`/`Content:not-None` case, and then "Every other meeting defaults all three to `SendReceive`."

The code immediately under that sentence does not do that. A meeting whose effective `Content.MaxResolution` is `None` gets `content = CAPABILITY_NONE`, and a meeting whose video AND content resolutions are both `None` additionally gets `video = CAPABILITY_NONE`. The paragraph that follows admits the content half ("A meeting whose CONTENT resolution is `None` is the case the documentation does not name. Its default content capability is `None` here") but says nothing about the `video` arm, so the `(true, true) => CAPABILITY_NONE` branch is described by no sentence of the comment and is flatly contradicted by the "all three to `SendReceive`" claim it sits under.

The defect is the crate's own record of what an attendee created with no capability set receives: a reader or fixer who trusts the sentence will expect `SendReceive` on all three axes for any meeting outside the one documented case, and will read back `None` for content (and for video, when both axes are `None`). Two of the three sentences describing one computation disagree with the computation.

## Evidence

The claim — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:1073-1078`:
```
/// From `AttendeeCapabilities`: "If meeting features is defined as
/// `Video:MaxResolution:None` but `Content:MaxResolution` is defined as something other
/// than `None` and attendee capabilities are not defined in the API request, then the
/// default attendee video capability is set to `Receive` and attendee content capability
/// is set to `SendReceive`. This is because content `SendReceive` requires video to be at
/// least `Receive`." Every other meeting defaults all three to `SendReceive`.
```

The code under it — `src/state.rs:1085-1104`:
```
pub fn default_capabilities(features: Option<&MeetingFeaturesConfiguration>) -> AttendeeCapabilities {
    let video_none = video_max_resolution(features) == RESOLUTION_NONE;
    let content_none = content_max_resolution(features) == RESOLUTION_NONE;
    let content = if content_none {
        CAPABILITY_NONE
    } else {
        CAPABILITY_SEND_RECEIVE
    };
    let video = match (video_none, content_none) {
        // Documented: content `SendReceive` requires video to be at least `Receive`.
        (true, false) => CAPABILITY_RECEIVE,
        (true, true) => CAPABILITY_NONE,
        (false, _) => CAPABILITY_SEND_RECEIVE,
    };
```
So for a meeting with `Content.MaxResolution: None` the content default is `None`, not `SendReceive`; and for a meeting with both `Video.MaxResolution: None` and `Content.MaxResolution: None` the video default is `None` too.

The following paragraph covers only ONE of the two divergences — `src/state.rs:1080-1084`:
```
/// A meeting whose CONTENT resolution is `None` is the case the documentation does not
/// name. Its default content capability is `None` here, because a default the service
/// picks has to be a value a request could have supplied — and
/// [`capability_problem`] refuses `Send`/`Receive`/`SendReceive` content for exactly
/// that meeting.
```
Nothing in the comment accounts for the `(true, true) => CAPABILITY_NONE` video arm.

The reachability of this function from `CreateAttendee` — `src/state/attendee_admission.rs:430-433`:
```
    let capabilities = match item.capabilities {
        Some(requested) => requested,
        None => default_capabilities(features),
    };
```

Test coverage of the resolved defaults that must stay unchanged: `tests/all/capability_resolution_catalog.rs`, `tests/all/attendee_capabilities.rs`, `tests/all/replica_attendee_capability_creation.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs and read the doc of `default_capabilities` (lines 1071-1084), ending in "Every other meeting defaults all three to `SendReceive`."
2. Read the function body immediately under it (lines 1085-1104).
3. Take a meeting whose effective `Content.MaxResolution` is `None` (e.g. created with MeetingFeatures.Content.MaxResolution = None): the code assigns `content = CAPABILITY_NONE`, contradicting the quoted sentence.
4. Take a meeting whose effective `Video.MaxResolution` and `Content.MaxResolution` are both `None`: the `(true, true)` arm additionally assigns `video = CAPABILITY_NONE`, a branch no sentence of the comment describes.
5. Confirm the path is live for `CreateAttendee`: src/ops/create_attendee.rs:223-232 calls `crate::state::admit_attendee`, which resolves an absent `Capabilities` through `default_capabilities` at src/state/attendee_admission.rs:430-433.
