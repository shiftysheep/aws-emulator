Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 83c63d38d6e357ff996ee1786479198009402302

# CHANNEL_NOT_FOUND_MESSAGE's census says "the four channel readers", while six operations of this crate word their 404 from it (nine counting the ARN-keyed tagging surface)

_Filed: 2026-12-28T20:48:44Z_
_Operation: DescribeSignalingChannel | Class: error-response_

> _Note: this issue was identified against the code base at commit `83c63d38d6e357ff996ee1786479198009402302`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::CHANNEL_NOT_FOUND_MESSAGE` carries the one sentence this service answers a channel `ResourceNotFoundException` with, and its doc states how many callers it is stated once for: "the four channel readers". The crate has six operations that resolve a signaling channel and word that 404 from this constant, and three more that reach it indirectly through `resource_not_found_message`, so the census undercounts its own readers by at least two.

The count is the doc's only statement of the constant's scope, so it is what a later reader uses to decide whether a new channel-addressed operation belongs on this sentence or needs one of its own — and it already disagrees with the code beneath it. (`STREAM_NOT_FOUND_MESSAGE`, the stream-shaped companion written immediately below it, avoids the problem by saying "every stream operation" rather than a number.)

## Evidence

The census:
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:399-404` —
"/// How this service words a `ResourceNotFoundException` for a signaling channel.
///
/// Stated once so the four channel readers word one failure one way. ...
pub const CHANNEL_NOT_FOUND_MESSAGE: &str = \"The requested channel is not found or not active.\";"

The operations that word their 404 from it — six, not four:
1. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/describe_signaling_channel.rs:193`
2. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/describe_media_storage_configuration.rs:193`
3. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/get_signaling_channel_endpoint.rs:212`
4. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/update_signaling_channel.rs:194` and `:277`
5. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/update_media_storage_configuration.rs:186` and `:333`
6. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/delete_signaling_channel.rs:184` and `:270`

Plus three more reached through the ARN-keyed tagging surface:
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:479-483` — `pub fn resource_not_found_message(resource_arn: &str) -> &'static str { match arn_resource_kind(resource_arn) { Some(RESOURCE_KIND_STREAM) => STREAM_NOT_FOUND_MESSAGE, _ => CHANNEL_NOT_FOUND_MESSAGE, } }`, whose own doc at `state.rs:472` names its callers: "Those operations (`ListTagsForResource`, `TagResource`, `UntagResource`)" — see `src/ops/list_tags_for_resource.rs:195`, `src/ops/tag_resource.rs:180`, `src/ops/untag_resource.rs:173`.

The companion constant written directly below states no count and so stays true:
`services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:408-409` — "The stream-shaped companion of [`CHANNEL_NOT_FOUND_MESSAGE`], stated once so every / stream operation words one failure one way."

Test coverage: `tests/all/signaling_channel_lifecycle.rs:507` pins the 404 wording "stated the same way by every reader that takes the pair", i.e. the suite itself also declines to fix a count.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:399-404` and note the claim "Stated once so the four channel readers word one failure one way."
2. Run `grep -rn CHANNEL_NOT_FOUND_MESSAGE services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/` and count the distinct handler files: describe_signaling_channel, describe_media_storage_configuration, get_signaling_channel_endpoint, update_signaling_channel, update_media_storage_configuration, delete_signaling_channel — six.
3. Run `grep -rn resource_not_found_message services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/` and note three further operations (ListTagsForResource, TagResource, UntagResource) that fall through to the same constant for a channel ARN.
4. Compare with the stream-shaped companion at `state.rs:408-409`, which states no count.
