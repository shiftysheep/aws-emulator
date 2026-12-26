Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 5e5206cd919452fd4b0095dd772a6a80d9fc5054

# Channels and channel flows are never published as live resources in the family's shared tag directory

_Filed: 2026-12-22T00:09:05Z_
_Operation: CreateChannel | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5e5206cd919452fd4b0095dd772a6a80d9fc5054`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate implements only HALF of the owner-side protocol of the family's shared ARN-keyed tag directory. `DeleteChannel` / `DeleteChannelFlow` WITHDRAW the ARN they stop holding (so a sibling that serves the next tagging call answers this service's refusal), but `CreateChannel` and `CreateChannelFlow` never PUBLISH the ARN as a live resource of its kind: `ChimeTagDirectory::publish_live_resource` is called nowhere in this crate (`grep -r publish_live_resource` over this crate: no matches, while chimesdkidentity, chimesdkvoice and chimesdkmeetings all call it from their creates).

Two consequences, both of them exactly what the publication exists to prevent:

1. The kinds this service mints (`app-instance/channel`, `app-instance/channel-flow`) are unpublished, so `addresses_taggable_resource(arn, None)` takes them AT THEIR WORD when the shared tagging route is served by any other Chime member. Tagging `arn:aws:chime:…:app-instance/ai1/channel/never-created` through a sibling's endpoint answers 200 and `ListTagsForResource` there reports it as a live resource — while this service refuses the very same ARN with `NotFound`.
2. The withdrawal record a delete writes is bounded (`MAX_WITHDRAWN_RESOURCES`); once it is evicted, the publication is what is supposed to keep answering, and there is none, so a deleted channel's ARN reads as live again.

The fix is the missing `publish_live_resource` call beside the tag write the two creates already make.

## Evidence

This crate states the problem and solves only the delete half — `src/state/tagging_refusal.rs:13-19`:
```
//! * FORWARDS — the three tagging handlers of this crate, which refuse an ARN of a resource type
//!   this service mints when this store holds nothing under it;
//! * BACKWARDS — this service's own deletes, which PUBLISH that same refusal in the family's
//!   shared ARN-keyed directory ([`::service_common::chime_tags::ChimeTagDirectory::withdraw`])
//!   for the ARN they have just stopped holding, so a sibling serving the next tagging call
//!   named by that ARN answers the owner's refusal instead of reporting a deleted resource as
//!   a live, untagged one.
```
The shared directory names THIS service as the publisher of the channel kind — `services/common/src/chime_tags.rs:276-280`:
```
/// because members of this family SHARE a resource type: a Chime SDK Messaging channel hangs
/// off a Chime SDK Identity app instance as `app-instance/<id>/channel/<id>`, so a publication
/// keyed by `app-instance` would have the identity member's live set answer for a channel its
/// own owner holds and report a live resource as an absent one. A KIND belongs to one member,
/// and only the member that mints a kind publishes it.
```
and `services/common/src/chime_tags.rs:475-481`:
```
/// What the member OWNING a resource kind calls from its create, the counterpart of
/// [`Self::release_live_resource`] on its delete. … that member cannot read a
/// sibling's store, so without this it takes every ARN of a sibling's kind at its word and
/// reports a resource nothing holds as a live, untagged one.
```
and the "taken at its word" default — `services/common/src/chime_tags.rs:599-602`:
```
pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
    crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
        && own_resource_exists.unwrap_or(true)
}
```
and the bounded withdrawal whose durable half is the publication — `services/common/src/chime_tags.rs:422-426`:
```
/// A withdrawal also RELEASES the ARN from the live set published for its kind
/// ([`Self::release_live_resource`]) … so once this bounded record is forgotten the publication
/// of its kind is what goes on answering that the ARN names nothing.
```
What the create actually does — `src/ops/create_channel.rs:515-525` (tag + readmit, no publication):
```
        let mut tag_directory = tag_directory.lock();
        if !tags.is_empty() {
            tag_directory.tag(&arn, tags);
        }
        …
        tag_directory.readmit(&arn);
```
Same in `src/ops/create_channel_flow.rs:326-334`. Test coverage of the half that IS wired: `tests/all/resource_tagging.rs`, `tests/all/deleted_resource_withdrawal.rs`.

## Steps to Reproduce

1. Mount this service together with another Chime SDK member that binds the shared tagging routes (e.g. chimesdkidentity), as the router does.
2. Create nothing in Chime SDK Messaging.
3. POST the shared route `/tags?operation=tag-resource` with `ResourceArn = arn:aws:chime:us-east-1:111122223333:app-instance/ai1/channel/never-created` so that the SIBLING serves it.
4. Observe 200: `addresses_taggable_resource(arn, None)` admits the ARN because no member published the `app-instance/channel` kind.
5. GET `/tags?arn=…` on the sibling: the tags come back, i.e. a channel that was never created is reported as a live, tagged resource — while the same ARN on this service's own `ListTagsForResource` is refused with `Code: NotFound`.
6. Repeat with a channel that WAS created and deleted, after more than MAX_WITHDRAWN_RESOURCES later deletions: the withdrawal has been evicted and the deleted ARN reads as live again, with nothing left to say otherwise.
