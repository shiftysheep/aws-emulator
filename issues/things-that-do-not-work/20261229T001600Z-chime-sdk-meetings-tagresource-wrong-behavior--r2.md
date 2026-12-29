Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 2dc233c6ac01a3d57e32c63c02f8ad40808f405d

# The absent-meeting census in state.rs claims DeleteMeeting is the ONE call that resolves a MeetingId without serving the census sentence, while the three tagging routes resolve one and serve a different class and sentence

_Filed: 2026-12-29T00:16:00Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2dc233c6ac01a3d57e32c63c02f8ad40808f405d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meeting_absent` carries the crate's single statement of WHICH calls report an absent meeting, and it is written as a closed census with exactly one exception: every call that "must resolve a `MeetingId` before it can be served" reports it through that one sentence, and "The one operation that resolves a `MeetingId` and does NOT refuse is `DeleteMeeting`".

That census is false for the three generic tagging routes. `TagResource`, `UntagResource` and `ListTagsForResource` all reach `tagging_address_refusal`, which calls `ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::tagging_refusal` — a function whose own doc says the id taken out of the `ResourceARN` "is then what the store looks the meeting up under", and whose body does `self.meetings.get(id)`. So these three calls DO resolve a `MeetingId` before they can be served, and they are not `DeleteMeeting`. Yet none of them serves the census sentence: the refusal is the modelled `BadRequestException` (HTTP 400) worded `Invalid meeting id`, and — unlike the census sentence, which the same doc says "still tells an id that never named a meeting from one that ended" — it is the SAME sentence for both, so a tagging caller cannot tell a meeting that ended from an id that never named one.

The crate states the exception in a second place (`invalid_meeting_id`'s own doc explicitly covers "one that never named a meeting here, or one that has ended"), which is what makes this an internal contradiction rather than an undocumented behaviour: the two docs in the same file disagree about whether a tagging call that resolves a meeting id is inside the census or outside it. The crate's own honest statement of the condition lives in the test that is supposed to keep the census honest — `tests/all/absent_meeting_one_sentence.rs` narrows it to "every route of this service whose REQUEST CARRIES a `MeetingId` it must resolve", which excludes the tagging routes — so the `meeting_absent` sentence over-claims relative to the test it points at.

The behaviour is deliberate and pinned; the defect is the census sentence, which is the one place the scope is stated and is therefore what a maintainer adding a new `MeetingId`-resolving call reads. Fix = narrow the sentence to the condition the test states (a request carrying a `MeetingId` member) and name the tagging routes' own refusal as the other reading, leaving every response and every existing test unchanged.

## Evidence

Census side — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:934-947`:

    /// That scope is the whole census, and this doc is the only place it is stated: every
    /// call this service serves that must resolve a `MeetingId` before it can be served —
    /// whichever resource the call is about, whether it reads or writes, whether it names
    /// one attendee or a list of them, and the published media address a client dials as
    /// well — reports an absent meeting through this one sentence. ...
    /// The one operation that resolves a `MeetingId` and does NOT refuse is
    /// `DeleteMeeting`, which states an outcome that already holds and answers its modelled
    /// 204 instead.
    ///
    /// What keeps the census honest is a test rather than a comment: the suite
    /// `tests/all/absent_meeting_one_sentence.rs` drives every operation the condition
    /// selects and asserts the one sentence from each.

and `state.rs:951-957`:

    pub fn meeting_absent(&self, meeting_id: &str) -> NotFoundException {
        if self.has_ended(meeting_id) {
            meeting_ended()
        } else {
            meeting_not_found(meeting_id)
        }
    }

Code side — the same file, `state.rs:989-991` and `state.rs:998-1020`:

    /// ... The id is then what the store looks the meeting up under, and no id can be the id
    /// of a meeting — so one absent meeting cannot earn opposite verdicts by being spelled
    /// two ways.
    pub fn tagging_refusal(&self, arn: &str) -> Option<TaggingRefusal> {
        ...
                    self.meetings
                        .get(id)
                        .is_some_and(|stored| stored.meeting.meeting_arn.as_deref() == Some(arn))
        ...
        if own_resource_exists == Some(false) {
            return Some(TaggingRefusal::InvalidMeetingId);
        }

which `src/state/tagging.rs:187-195` maps to a DIFFERENT class and sentence for all three tagging routes:

        if let Some(refusal) = store.tagging_refusal(resource_arn) {
            return Some(match refusal {
                TaggingRefusal::InvalidMeetingId => {
                    TaggingAddressRefusal::BadRequest(invalid_meeting_id())
                }

with `state.rs:362-373` confirming the same sentence covers BOTH halves the census promises to distinguish:

    /// A meeting's tags live exactly as long as the meeting, so an ARN whose meeting this
    /// store does not hold — one that never named a meeting here, or one that has ended —
    /// addresses no resource and the refusal reports the id in it as invalid. Entirely fixed
    /// text: it interpolates nothing from the request.
    pub const INVALID_MEETING_ID_MESSAGE: &str = "Invalid meeting id";

The handler call sites that reach it: `src/ops/tag_resource.rs:168-170`, `src/ops/untag_resource.rs:169-171`, `src/ops/list_tags_for_resource.rs:166-168` (all `crate::state::tagging_address_refusal(&store, &tags, &input.resource_arn)`).

Test coverage: `tests/all/absent_meeting_one_sentence.rs:79-90` lists the census as exactly ten operations (`MEETING_ID_OPERATIONS`), none of them a tagging route, and `:28-30` names `DeleteMeeting` as "the one call the rule does not select" — so the suite the census points at does not cover the three routes the census sentence sweeps in. The tagging behaviour itself is pinned by `tests/all/resource_tagging.rs` and `tests/all/deleted_meeting_tagging_by_any_member.rs`, which must keep passing unchanged.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs` and read the doc on `meeting_absent` (lines 934-947): it states the census over "every call ... that must resolve a `MeetingId` before it can be served" and names `DeleteMeeting` as the single exception.
2. In the same file, read `tagging_refusal` (lines 989-1020): the doc says the id out of the ARN "is then what the store looks the meeting up under" and the body does `self.meetings.get(id)` — i.e. a tagging call resolves a `MeetingId` before it can be served.
3. Follow `src/state/tagging.rs:187-195`: `TaggingRefusal::InvalidMeetingId` becomes `BadRequestException` (HTTP 400) with `INVALID_MEETING_ID_MESSAGE` (`state.rs:368`), not the `meeting_absent` sentence and not a 204.
4. Create a meeting, read its `MeetingArn`, `DeleteMeeting` it, then call `GET /tags?arn=<that ARN>`: the answer is 400 `BadRequestException` / `Invalid meeting id`, while `GET /meetings/<that id>` answers 404 `NotFoundException` / `The meeting has ended` — two different readings of one absent meeting, where the census promises one sentence that "still tells an id that never named a meeting from one that ended".
5. Compare with `tests/all/absent_meeting_one_sentence.rs:79-90`, the suite the census names as what keeps it honest: its `MEETING_ID_OPERATIONS` list contains ten operations and no tagging route, so nothing checks the three calls the census sentence claims.
