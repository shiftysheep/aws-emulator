Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: d0f4e7aa9064921e7fcffa21e0d2e3efcf84ef23

# Publish the `meeting` resource kind when the service is mounted, not only from a create

_Filed: 2026-12-24T03:37:57Z_
_Operation: CreateMeeting | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d0f4e7aa9064921e7fcffa21e0d2e3efcf84ef23`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate records only HALF of what the Amazon Chime family's shared ARN-keyed tag directory needs about the one resource type it owns. `create_meeting` calls `ChimeTagDirectory::publish_live_resource` for each meeting it mints, but NOTHING in the crate ever calls `ChimeTagDirectory::publish_resource_kind` to state that `meeting` is a kind this service owns.

Because the directory answers an absent ARN only from a publication of its KIND (`withdrawn_refusal` does `self.published.get(&resource_kind(resource_arn)?)?` and returns `None` when the kind was never published), the kind `meeting` exists in the directory only AFTER the first `CreateMeeting`/`CreateMeetingWithAttendees` has run in the process. Until then a `ResourceARN` of the form `arn:aws:chime:<region>:<account>:meeting/<guid>` is `withdrawn_refusal(..) == None` and `addresses_taggable_resource(arn, None) == true`, so the family's declared tagging owner (`CHIME_FAMILY_TAGGING_ENDPOINT = "identity-chime"`, which serves every `/tags` request that names no family endpoint host and cannot read this crate's store) SERVES the call: `ListTagsForResource` answers 200 with an empty `Tags` list and `TagResource` stores tags under an ARN that names nothing — while this service's own endpoint refuses the very same ARN with `BadRequestException` 400 `Invalid meeting id`.

That is exactly the outcome the comment above the publication says publishing rules out, and exactly the hole `publish_resource_kind`'s own documentation describes. The sibling Chime crate that faces the same problem states both halves (kinds at mount + live ARNs per create); this one states only the second. The fix is to publish `MEETING_RESOURCE_TYPE` with `absent_meeting_refusal` as the service is mounted, so one ARN earns one verdict from the first call onwards rather than from the first create onwards.

## Evidence

This crate's own promise, at the line that keeps only half of it — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs:144-151`:

    // The meeting's ARN is PUBLISHED as one this service now holds, which is what a SIBLING
    // reads: the family's five members bind the same three tagging routes, a request naming
    // no family endpoint host is served by whichever one owns that shared space, and that
    // member cannot read this store — so without the publication it takes every ARN of the
    // meeting resource type at its word and reports a meeting nothing ever created as a live,
    // untagged resource, while this service refuses the very same ARN. Publishing the type is
    // what makes one ARN earn one verdict whichever member serves the call.
    tags.publish_live_resource(&arn, absent_meeting_refusal);

And the same claim restated in `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/tagging.rs:76-80`:

    /// ONE value for the two halves of that publication, because it answers one question — this
    /// service holds no meeting under this ARN — however the ARN came to name none: a create
    /// publishes it beside the live ARNs of the meeting type
    /// ([`::service_common::chime_tags::ChimeTagDirectory::publish_live_resource`]), so an ARN of
    /// the type that was NEVER minted earns it, and a delete records it for the ARN it has just
    /// stopped holding

The directory API this crate calls documents the precise gap left by publishing only from a create — `services/common/src/chime_tags.rs:531-537` (`publish_resource_kind`):

    /// What the owning member states as it is MOUNTED, because which kinds it mints is a fact
    /// about the member and not about what a caller has done with it: a publication made only
    /// by a create speaks for an absent ARN of its kind only once some OTHER resource of that
    /// kind exists, so until the first create every ARN of the kind is still taken at its word
    /// and a sibling serving the family's shared tagging routes reports a resource nothing was
    /// ever created at as a live, untagged one — which is exactly the state a client that
    /// created nothing is in.

and the lookup that returns nothing without such a publication — `services/common/src/chime_tags.rs:479-486`:

    pub fn withdrawn_refusal(&self, resource_arn: &str) -> Option<Withdrawal> {
        if let Some(withdrawn) = self.withdrawn.get(resource_arn) {
            return Some(withdrawn.clone());
        }
        let published = self.published.get(&resource_kind(resource_arn)?)?;
        (!published.abandoned && !published.live.contains(resource_arn))
            .then(|| (published.refusal)(resource_arn))
    }

with the serving predicate taking an unpublished kind at its word — `services/common/src/chime_tags.rs:652-655`:

    pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
        crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
            && own_resource_exists.unwrap_or(true)
    }

Proof the call is absent from this crate: a repo-wide grep for `publish_resource_kind` matches only `services/common/src/chime_tags.rs`, `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/src/state/tag_directory.rs:78` and a chimesdkidentity test — never this crate (a grep for `publish|MEETING_RESOURCE_TYPE` across the whole crate shows `tags.publish_live_resource(&arn, absent_meeting_refusal);` at `src/state/meeting_creation.rs:151` as the only publication).

Who serves the diverging call: `services/common/src/chime_family.rs:162` — `pub const CHIME_FAMILY_TAGGING_ENDPOINT: &str = "identity-chime";`

Test coverage, and why it misses this: `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/tests/all/published_meeting_resource_type.rs:6-8` states the rule as "the member that owns a resource type publishes, **from the create that mints one**, that resource's ARN as a LIVE resource of that type", and line 196 creates a meeting (`let (meeting_id, arn) = emulator.meeting(case, with_attendees).await;`) before any absent ARN is probed. The router suite does the same: `core/router/tests/all/chime_deleted_meeting_tagging.rs:317-334` issues `CreateMeeting` first, then asserts at line 367 that `"an id nothing ever minted"` is refused. Neither suite probes an absent meeting ARN on a freshly mounted router, which is the window this defect lives in.

## Steps to Reproduce

1. Mount a `MultiServiceRouter` with both `service_com_amazonaws_chimesdkidentity_chimeidentityservice::EmulatedService` and `service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService` over one `engine::InMemoryEngine` (exactly as `core/router/tests/all/chime_deleted_meeting_tagging.rs::router()` does), and create NO meeting.
2. Call `GET /tags?arn=arn%3Aaws%3Achime%3Aus-east-1%3A000000000000%3Ameeting%2F00000000-0000-4000-8000-000000000000` with the family SigV4 credential scope and `Host: localhost:9297` (no family endpoint host), so the family's declared tagging owner `identity-chime` serves it.
3. Observe HTTP 200 with `{"Tags": []}` — a meeting nothing ever created reported as a live, untagged resource.
4. Send the same ARN to `POST /tags?operation=tag-resource` at that host and observe the call succeed, persisting tags under an ARN that names no resource.
5. Now send the identical `GET /tags?arn=...` to `Host: meetings-chime.us-east-1.amazonaws.com`, so this service serves it, and observe HTTP 400 `BadRequestException` / `Code: BadRequest` / `Message: Invalid meeting id` — one ARN, two opposite verdicts.
6. Repeat the whole sequence after one successful `POST /meetings` (any meeting): both hosts now answer 400 for the absent ARN, showing the divergence lasts exactly until the first create publishes the `meeting` kind.
