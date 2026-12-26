Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 13c45ef7bba9ac3610331366f30972021c096b60

# Create-time Tags bypass the reserved `aws:` tag-key refusal TagResource applies to the same directory

_Filed: 2026-12-26T00:58:10Z_
_Operation: CreateMeeting | Class: validation_

> _Note: this issue was identified against the code base at commit `13c45ef7bba9ac3610331366f30972021c096b60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TagResource` in this crate refuses, as a whole, any tagging call whose list carries a key in the reserved `aws:` namespace, using the family helper `::service_common::chime_tags::mutates_a_system_tag`. The two creates write their `Tags` into the very same ARN-keyed directory through `crate::state::create_meeting`, and that path never asks that helper: `tags.tag(&arn, pairs)` is called with the pairs exactly as supplied. So `CreateMeeting` (and `CreateMeetingWithAttendees`, which shares the same helper) happily persists a reserved system tag such as `aws:owner` under the meeting's ARN, which `ListTagsForResource` then reports — while a `TagResource` call writing the identical key against the identical ARN is refused 400. One rule, one directory, two answers depending on which route wrote the pair.

The key is reachable: `TagKey` is `@length(1..128)` with pattern `^[a-zA-Z+-=._:/]+$` (the `+-=` range covers `:`), so `aws:owner` passes the boundary validator and reaches the handler. Nothing in this crate states a reason for the create path to diverge — the only mention of the namespace anywhere in the crate is the check inside `TagResource`.

Fix: have the create path ask the same helper for its create-time keys before anything is minted or written, and refuse with the same modelled `BadRequestException` the sibling route serves.

## Evidence

The rule, applied by one route — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/ops/tag_resource.rs:185-197:
```
// The reserved tag-key namespace is the platform's own: a call that would write a key
// in it is refused as a WHOLE — before the directory is touched — so an ordinary key
// sent in the same list is not applied either. The namespace, its casing and the
// sentence are the family's one statement of the rule
// (`::service_common::chime_tags`); the shape and the `Code` are this model's.
if ::service_common::chime_tags::mutates_a_system_tag(
    input.tags.iter().map(|tag| tag.key.as_str()),
) {
    return Err(TagResourceErrorModeled::BadRequestException(
        crate::state::bad_request(::service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED),
    )
    .into());
}
```

The same directory, written by the create path with no such check — services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs:198-209:
```
// The pairs go to the family's shared directory, which is the one place any tagging
// call reads them from. `Tag$Value` may be empty but a tag always has both members, so
// the pairs are stored exactly as supplied.
let pairs: Vec<(String, String)> = request
    .tags
    .unwrap_or_default()
    .into_iter()
    .map(|tag| (tag.key, tag.value))
    .collect();
if !pairs.is_empty() {
    tags.tag(&arn, pairs);
}
```
and the two handlers that hand it `input.tags`: src/ops/create_meeting.rs:281 (`tags: input.tags,`) and src/ops/create_meeting_with_attendees.rs:362 (`tags: input.tags,`).

The helper's own contract — services/common/src/chime_tags.rs:118-130:
```
/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is
/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written.
```
and services/common/src/chime_tags.rs:89-95: "The tag-key PREFIX reserved for the tags the platform itself sets on a resource, which no end user writes or removes" / `pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";`

Reachability of the key — `smithy_query(query="shape",shape="TagKey")`: `{"type": "string", "length": {"min": 1, "max": 128}, "pattern": "^[a-zA-Z+-=._:/]+$"}`.

No justification in this crate: grep for `system tag|reserved tag|RESERVED_TAG` across the crate matches only src/ops/tag_resource.rs:185. Test coverage: tests/all/resource_tagging.rs covers the create-time tag round trip (`tags_supplied_at_create_time_are_listed_and_can_be_changed`, line 441) but pins no tag-key namespace rule — no test in this crate exercises a reserved key at all.

## Steps to Reproduce

1. POST /meetings with a valid ClientRequestToken/MediaRegion/ExternalMeetingId and Tags: [{"Key": "aws:owner", "Value": "platform"}]
2. Observe HTTP 200: the meeting is created and the reserved pair is written under its ARN (crate::state::create_meeting -> tags.tag)
3. GET /tags?arn=<the meeting's MeetingArn> — ListTagsForResource reports the `aws:owner` tag
4. Now POST /tags?operation=tag-resource with the same ARN and Tags: [{"Key": "aws:owner", "Value": "platform"}] — the same write is refused 400 BadRequestException "Caller is an end user and not allowed to mutate system tags"
5. The same two answers for the same key under the same ARN prove the create path skips the rule TagResource applies
