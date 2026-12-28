Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 0d5e8c8a4144b858af22ac29505aa6b7bab5edff

# UpdateSignalingChannel judges the stored channel's status before the request's own documented-required members, the opposite order its sibling endpoint announcement states as the rule

_Filed: 2026-12-27T22:21:06Z_
_Operation: UpdateSignalingChannel | Class: error-response_

> _Note: this issue was identified against the code base at commit `0d5e8c8a4144b858af22ac29505aa6b7bab5edff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateSignalingChannel` and `GetSignalingChannelEndpoint` are the two channel-surface operations of this crate that refuse a request which left a member the model documents as REQUIRED FOR a `SINGLE_MASTER` channel unnamed, and both word that refusal through the one shared sentence `crate::state::member_required_for_channel_type_message`. They disagree about WHEN that refusal is reached relative to the stored record's `ACTIVE` gate.

`GetSignalingChannelEndpoint` states the ordering as its rule in so many words: the request's own members are read FIRST, because they "name no endpoint to resolve whatever the stored record says", and only then is the channel's status consulted. `UpdateSignalingChannel` does the reverse: it returns `ResourceInUseException` for a channel that is not `ACTIVE` BEFORE it ever looks at whether the request named a `SingleMasterConfiguration`/`MessageTtlSeconds` at all — while its own comment claims it applies "The same rule, worded the same way, as the sibling endpoint announcement's own documented-required structure", and justifies the placement with "these two members are read off the request alone", which is precisely the reasoning the sibling uses to put the member checks first.

The caller-visible consequence: one and the same malformed request — an `UpdateSignalingChannel` that names no update at all — is reported as `InvalidArgumentException` (400) when the channel happens to be `ACTIVE`, and as `ResourceInUseException` (400) when the clock still owes the channel its move out of `CREATING` or `UPDATING`. `ResourceInUseException` is the transient class this crate reserves for "wait and try again" (the record is "already carrying an asynchronous change of its own"), so a client that retries on it keeps retrying a request that can never succeed, and then gets a different code once the channel settles. The same combination against `GetSignalingChannelEndpoint` — no `SingleMasterChannelEndpointConfiguration` and a channel that is not `ACTIVE` — answers `InvalidArgumentException`, so the two channel operations answer the same shape of broken request with two different classes.

All the information `UpdateSignalingChannel` needs for the member refusal (the stored `channel_type`, which the message names) is already in hand at the point the status gate runs — it is read off the same resolved record — so the member check can be moved ahead of the `is_active` gate without reading anything new, exactly as the sibling does.

## Evidence

The sibling that states the ordering as its rule — services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/get_signaling_channel_endpoint.rs:291-300:
```
        // Whether the channel can be acted on at all is read AFTER the members of the
        // request itself, which name no endpoint to resolve whatever the stored record
        // says, and BEFORE the record's media-storage configuration is consulted: "if the
        // provided input StreamARN or ChannelARN is not in Active status, try one of the
        // following … The DescribeStream or DescribeSignalingChannel API to determine the
        // status of the resource" is what `ResourceInUseException` is modeled for, ...
        if !channel_active {
```
(its documented-required member checks sit ahead of that, at get_signaling_channel_endpoint.rs:236 `let Some(configuration) = input.single_master_channel_endpoint_configuration else {`, get_signaling_channel_endpoint.rs:252 `if protocols.is_empty() {` and get_signaling_channel_endpoint.rs:271 `if configuration.role.is_none() {`).

The handler that reverses it while claiming the same rule — src/ops/update_signaling_channel.rs:200-215:
```
        // The state gate, before the version guard, as every other write of a stored
        // channel record reads it ([`crate::state::SignalingChannel::is_active`]): a
        // channel in any other status is already carrying an asynchronous change of its
        // own, which is the condition `ResourceInUseException` is modeled for ...
        if !channel.is_active() {
            return Err(
                UpdateSignalingChannelErrorModeled::ResourceInUseException(
                    ResourceInUseException {
                        message: Some(crate::state::CHANNEL_NOT_ACTIVE_MESSAGE.to_string()),
                    },
                )
                .into(),
            );
        }
```
and only afterwards, at src/ops/update_signaling_channel.rs:226-231:
```
        // record into a non-terminal status. Checked before the version guard, which
        // compares the request against the store, because these two members are read off the
        // request alone. The same rule, worded the same way, as the sibling endpoint
        // announcement's own documented-required structure.
        let configuration = input.single_master_configuration.as_ref();
        let Some(message_ttl_seconds) = configuration.and_then(|c| c.message_ttl_seconds) else {
```

Both refusals are the SAME documented class, worded through one helper — src/state.rs:506-520:
```
/// How this service words the `InvalidArgumentException` of a request that left a member
/// the model documents as REQUIRED FOR a channel of a given type unnamed.
...
/// One sentence for that whole class, stated once so every
/// operation of the channel surface words it one way
...
pub fn member_required_for_channel_type_message(member: &str, channel_type: &str) -> String {
```

The crate elsewhere states the same "form of the request before its effect on the store" principle it is breaking here — src/ops/create_stream.rs:208-213:
```
        // A create reaches the same `ResourceTags` map `TagStream` does, whose KEY the
        // request walk reads as a path segment rather than as a constrained value, so
        // the key shape's modelled bounds and character class are enforced here — ahead
        // of anything this operation asks about the store, the way the form of a request
        // is judged before its effect (see `crate::state::tag_map_key_violation`).
```

Test coverage: the missing-member refusal for `UpdateSignalingChannel` is pinned only from an `ACTIVE` channel, so nothing pins today's precedence for the non-`ACTIVE` combination — tests/all/signaling_channel_lifecycle.rs:2590-2592:
```
            // A write of a stored channel is served in `ACTIVE` only, so every row reaches
            // the request's own members from that status and quotes the LIVE version.
            let live = wait_until_active(&router, &name).await;
```
and the expected refusal at tests/all/signaling_channel_lifecycle.rs:2634-2637 (`format!("{member} is required for {channel_type} channels.")`, `(400, "InvalidArgumentException")`). The not-active refusal is pinned separately at tests/all/signaling_channel_lifecycle.rs:3080-3083 and 4028-4030, never in combination with a request that names no configuration.

## Steps to Reproduce

1. POST /createSignalingChannel {"ChannelName": "precedence-probe"} and keep the returned ChannelARN
2. POST /describeSignalingChannel {"ChannelName": "precedence-probe"} immediately (inside crate::state::CHANNEL_ACTIVATION_SPAN, 500 ms) — ChannelInfo.ChannelStatus is CREATING; keep ChannelInfo.Version
3. POST /updateSignalingChannel {"ChannelARN": "<that ARN>", "CurrentVersion": "<that Version>"} with NO SingleMasterConfiguration — answers 400 ResourceInUseException "The requested channel is not active.", a transient class, although the request names no update at all and will never succeed as sent
4. Wait for the channel to settle to ACTIVE (poll /describeSignalingChannel), then send the SAME request again — now answers 400 InvalidArgumentException "SingleMasterConfiguration is required for SINGLE_MASTER channels.": one unchanged malformed request, two different error classes
5. Contrast the sibling: POST /updateSignalingChannel {"ChannelARN": ..., "CurrentVersion": ..., "SingleMasterConfiguration": {"MessageTtlSeconds": 73}} to drive the channel into UPDATING, then immediately POST /getSignalingChannelEndpoint {"ChannelARN": "<that ARN>"} with no SingleMasterChannelEndpointConfiguration — answers 400 InvalidArgumentException "SingleMasterChannelEndpointConfiguration is required for SINGLE_MASTER channels.", i.e. the request's own members are judged first on that operation and the not-active gate never fires
