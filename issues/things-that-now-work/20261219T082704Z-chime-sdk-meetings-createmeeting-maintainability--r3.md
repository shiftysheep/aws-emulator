Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: abdcb997f0ade3852dbc5b4239e6f3c3a833d2b5

# State the two creates' request-refusal sequence once instead of twice

_Filed: 2026-12-19T08:27:04Z_
_Operation: CreateMeeting | Class: maintainability_

> _Note: this issue was identified against the code base at commit `abdcb997f0ade3852dbc5b4239e6f3c3a833d2b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateMeeting` and `CreateMeetingWithAttendees` each carry their OWN copy of the same three-step, request-level refusal sequence that a create applies before anything is resolved, minted or stored:

1. `crate::state::external_identifier_refusal(EXTERNAL_MEETING_ID_MEMBER, &input.external_meeting_id)`
2. `crate::state::media_region_refusal(MEDIA_REGION_MEMBER, &input.media_region)`
3. `crate::state::attendee_max_count_refusal(input.meeting_features.as_ref())`

Each individual rule already lives in exactly one shared place (`state/media_region.rs`, `state/attendee_max_count.rs`, `state.rs::external_identifier_refusal`), and each handler's own comment says so. What is NOT stated once is the SEQUENCE that composes them: which three facts a create reads about its request, and in which order. Because the composition exists twice, one create can gain a check, lose one, or swap two of them without the other — the same drift this crate has already eliminated three times elsewhere, and whose elimination it explicitly argues for.

The fix is a single `state`-side helper (e.g. `meeting_create_refusal(external_meeting_id, media_region, meeting_features) -> Option<BadRequestException>`) that both handlers call, each lifting the one returned payload into its own `BadRequestException` variant. The order, the payloads, every response byte and every existing test stay exactly as they are — the handlers keep the per-operation error-enum lifting, which is the only part that genuinely differs between them.

## Evidence

Copy 1 — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_meeting.rs:219-244`:

```
        // The documented rules on `ExternalMeetingId` — its character pattern and the
        // reserved prefix — applied before anything is resolved, minted or stored.
        if let Some(refusal) = crate::state::external_identifier_refusal(
            crate::state::EXTERNAL_MEETING_ID_MEMBER,
            &input.external_meeting_id,
        ) {
            return Err(CreateMeetingErrorModeled::BadRequestException(refusal).into());
        }
        // And the closed list of Regions the model documents on `MediaRegion` — the other
        // caller-supplied member this operation's own summary calls out — from the one
        // place it is stated for both creates, before the Region is resolved or stored.
        if let Some(refusal) = crate::state::media_region_refusal(
            crate::state::MEDIA_REGION_MEMBER,
            &input.media_region,
        ) {
            return Err(CreateMeetingErrorModeled::BadRequestException(refusal).into());
        }
        // And the co-requirement the model documents on the TOP value of each
        // maximum-resolution axis of `MeetingFeatures` ...
        if let Some(refusal) = crate::state::attendee_max_count_refusal(
            input.meeting_features.as_ref(),
        ) {
            return Err(CreateMeetingErrorModeled::BadRequestException(refusal).into());
        }
```

Copy 2 — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_meeting_with_attendees.rs:225-256`: the identical three checks, in the identical order, over the identical helpers:

```
        if let Some(refusal) = crate::state::external_identifier_refusal(
            crate::state::EXTERNAL_MEETING_ID_MEMBER,
            &input.external_meeting_id,
        ) { ... }
        // And the closed list of Regions the model documents on `MediaRegion`, from the one
        // place it is stated for both creates, before the Region is resolved or stored.
        if let Some(refusal) = crate::state::media_region_refusal(
            crate::state::MEDIA_REGION_MEMBER,
            &input.media_region,
        ) { ... }
        if let Some(refusal) =
            crate::state::attendee_max_count_refusal(input.meeting_features.as_ref())
        { ... }
```

The crate itself states the rule this duplication breaks. `src/state/tagging.rs:17-20`:

```
//! One decision for the three routes is the point: the same ARN has to earn the same verdict
//! whichever of them a client happened to call, and a copy of the branch per handler is a
//! copy that can gain a case or swap the two steps on its own. The payloads these refusals
//! carry are already stated once in [`super`]; the ORDER they are chosen in is stated here.
```

And `src/state/attendee_admission.rs:33-38`, which records that this exact drift already happened once in this crate:

```
//! One function for the three routes is the point: `CreateAttendee`,
//! `BatchCreateAttendee` and `CreateMeetingWithAttendees` each used to carry their own
//! copy of these steps, and the ORDER of steps 2 and 3 is exactly what each copy's
//! comment promised the other two also followed — a promise nothing enforced.
```

Both create handlers make precisely that unenforced promise about each other: `create_meeting.rs:228-229` and `create_meeting_with_attendees.rs:235-236` both read "from the one place it is stated for both creates" — true of each individual rule, but not of the sequence the two handlers compose them into.

Test coverage that pins the behaviour the fix must not change (every one of these drives BOTH creates):
- `tests/all/media_region_available_values.rs:25` — "operation supplies the member (`CreateMeeting` and `CreateMeetingWithAttendees`)"
- `tests/all/attendee_max_count_co_requirement.rs:33` — "`CreateMeetingWithAttendees`)"
- `tests/all/external_identifier_pattern_property.rs:86` — "The input member of `CreateMeeting`/`CreateMeetingWithAttendees` the rules are ..."
- `tests/all/external_user_id_rules.rs:37`, `tests/all/published_pattern_refusals.rs`, `tests/all/meeting_creation_one_record.rs:6` — "`CreateMeeting` and `CreateMeetingWithAttendees` mint the SAME ..."

## Steps to Reproduce

1. Open `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_meeting.rs` and read lines 219-244.
2. Open `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/create_meeting_with_attendees.rs` and read lines 225-256.
3. Observe the same three refusals, in the same order, over the same three shared helpers, with only the error-enum name differing.
4. Read `src/state/tagging.rs:17-20` and `src/state/attendee_admission.rs:33-38`, where the crate states that an order composed per handler is 'a copy that can gain a case or swap the two steps on its own' and records that this crate already suffered that drift for the attendee admission steps.
5. Add a fourth request-level rule to one create only (or reorder two of them) and observe that nothing in the crate makes the other create disagree visibly — the two sequences are independent.
