Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c8b898c99b86d840561d5c3a46000b46e6b2cd07

# Create-time Tags bypass the reserved system-tag-key refusal that TagResource applies to the same directory

_Filed: 2026-12-26T03:33:51Z_
_Operation: CreateChannelFlow | Class: validation_

> _Note: this issue was identified against the code base at commit `c8b898c99b86d840561d5c3a46000b46e6b2cd07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate writes the `Tags` a create carries, and the tags a `TagResource` call carries, into the SAME shared ARN-keyed Chime tag directory, and `ListTagsForResource` reads them back from that one place. `TagResource` refuses the WHOLE call, before the directory is touched, when any supplied key lies in the reserved `aws:` namespace, using the family's single statement of that rule (`::service_common::chime_tags::mutates_a_system_tag`) and answering the modelled `BadRequestException` with `SYSTEM_TAG_MUTATION_REFUSED`.

The two create handlers that carry `Tags` — `CreateChannelFlow` and `CreateChannel` — never ask that question. They map the caller's pairs straight into `tag_directory.tag(&arn, tags)`. So a key such as `aws:owner` is refused 400 on the tagging route but accepted and PERSISTED on the create route against the identical directory, and `ListTagsForResource` then reports it — one rule, one directory, two answers depending on which route wrote the pair. A grep for `mutates_a_system_tag` across this crate matches exactly one line (`src/ops/tag_resource.rs:207`); neither create file mentions it, and no comment, doc or test in the crate justifies the divergence.

The check belongs on the create paths too, before anything is written, refusing with the same modelled `BadRequestException` payload `TagResource` already serves.

## Evidence

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/tag_resource.rs:202-217` — "// The reserved tag-key namespace is the platform's own: a call that would write a key\n// in it is refused as a WHOLE — before the directory is touched — so an ordinary key\n// sent in the same list is not applied either." followed by `if ::service_common::chime_tags::mutates_a_system_tag(input.tags.iter().map(|tag| tag.key.as_str())) { return Err(TagResourceErrorModeled::BadRequestException(BadRequestException { code: Some("BadRequest".to_string()), message: Some(::service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED.to_string()), }).into()); }`

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel_flow.rs:340-350` — `let tags: Vec<(String, String)> = input.tags.unwrap_or_default().into_iter().map(|tag| (tag.key, tag.value)).collect(); let mut tag_directory = tag_directory.lock(); if !tags.is_empty() { tag_directory.tag(&arn, tags); }` — no `mutates_a_system_tag` call anywhere in the file.

* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/create_channel.rs:510-519` — the identical write: "// `TagList` is `@length(min: 1)`, so the member is either absent or non-empty.\n// The pairs go to the family's shared directory, which is the one place any\n// tagging call reads them from." followed by `tag_directory.tag(&arn, tags);` — again no `mutates_a_system_tag`.

* A grep for `mutates_a_system_tag` over this crate's `src/` matches exactly one line: `src/ops/tag_resource.rs:207`.

* `services/common/src/chime_tags.rs:118-119` — "/// Whether `keys` asks for a SYSTEM tag to be written or removed, so the whole request is\n/// refused with [`SYSTEM_TAG_MUTATION_REFUSED`] before anything is written." and `services/common/src/chime_tags.rs:102-103` — `pub const SYSTEM_TAG_MUTATION_REFUSED: &str = "Caller is an end user and not allowed to mutate system tags";`

* Test coverage proving the two routes share one directory: `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/resource_tagging.rs:365` — `async fn tags_supplied_at_create_time_are_listed_and_can_be_changed()`. No test in `tests/all/` exercises a reserved `aws:` key on any route (grep for `SYSTEM_TAG` / `"aws:` over `tests/all/` matches only ARN literals).

## Steps to Reproduce

1. chime-sdk-identity: CreateAppInstance -> <instance>, so the app-instance scope resolves.
2. chime-sdk-messaging: CreateChannelFlow(AppInstanceArn=<instance>, Name='f1', ClientRequestToken=<token>, Processors=[one resolvable Lambda processor], Tags=[{Key:'aws:owner', Value:'platform'}]) -> 200, the flow is created and the reserved key is stored.
3. chime-sdk-messaging: ListTagsForResource(ResourceARN=<flow arn>) -> 200 carrying Tags=[{Key:'aws:owner', Value:'platform'}].
4. chime-sdk-messaging: TagResource(ResourceARN=<flow arn>, Tags=[{Key:'aws:owner', Value:'platform'}]) -> 400 BadRequestException, Code 'BadRequest', Message 'Caller is an end user and not allowed to mutate system tags' — the identical key on the identical ARN.
5. Expected (by the rule the sibling handler enforces and `mutates_a_system_tage` documents for keys 'written or removed'): step 2 is refused 400 with the same payload and nothing is written.
6. The same sequence with CreateChannel(..., Tags=[{Key:'aws:owner', ...}]) reproduces it on the channel create path.
